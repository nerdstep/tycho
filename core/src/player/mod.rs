//! Plays one song after another, and keeps exact count of what was listened to.

pub(crate) mod output;
mod pulse;

use std::{
    collections::VecDeque,
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
        mpsc::{Receiver, RecvTimeoutError, Sender, channel},
    },
    thread::JoinHandle,
    time::Duration,
};

use crate::{
    db::{Ended, From, Song},
    source::Source,
};
use output::{Open, Output};
pub use pulse::{BANDS, Levels, Pulse};
use pulse::{Listener, Spectrum};

/// How long the player rests once the buffer is full.
const REST: Duration = Duration::from_millis(250);
/// While the last of a track plays out, so what follows isn't late.
const SHORT_REST: Duration = Duration::from_millis(20);
/// What's dropped after a jump is gone as soon as the device asks for more.
const DROP_REST: Duration = Duration::from_millis(5);
/// What the device has taken takes a moment to be heard.
const TAIL: Duration = Duration::from_millis(60);
/// How often to look for a sound device when there's none.
const RETRY: Duration = Duration::from_secs(1);

/// A song's turn. The same song can have more than one.
#[derive(Debug, Clone, PartialEq)]
pub struct Item {
    /// No other item ever has the same.
    pub id: u64,
    pub song: i64,
    pub track: i64,
    pub from: From,
    pub path: PathBuf,
    /// 0 if it's unknown.
    pub duration_ms: u64,
}

impl Item {
    pub fn new(song: &Song, from: From) -> Self {
        static LAST: AtomicU64 = AtomicU64::new(0);
        Self {
            id: LAST.fetch_add(1, Ordering::Relaxed) + 1,
            song: song.id,
            track: song.track,
            from,
            path: song.path.clone(),
            duration_ms: song.tags.duration_ms,
        }
    }
}

#[derive(Debug, Clone)]
pub enum Command {
    /// Plays these instead of what it was playing.
    Play(Vec<Item>),
    /// What comes after the current one, instead of what would have.
    UpNext(Vec<Item>),
    PlayPause,
    Pause(bool),
    /// In milliseconds. Past the end, it's the same as `Next`.
    SeekBy(i64),
    SeekTo(u64),
    Next,
    /// From 0 to 1.
    Volume(f32),
    Stop,
}

/// Every item that starts also ends, before the next starts.
#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    Started(Item),
    /// About once a second, and whenever something was changed.
    Progress {
        id: u64,
        position_ms: u64,
        /// Without pauses and skipped parts.
        listened_ms: u64,
        paused: bool,
    },
    Ended {
        id: u64,
        listened_ms: u64,
        /// What it turned out to be, if it was played to the end.
        duration_ms: u64,
        how: Ended,
        error: Option<String>,
    },
    /// There's no sound device. The player goes on once there is.
    NoDevice(String),
    /// Nothing is left to play, or it was stopped. It waits for something new.
    Done {
        /// How often the sound broke off because the PC couldn't keep up.
        gaps: u64,
    },
}

/// Works until it's dropped. While there's nothing to play, it does nothing at all.
pub struct Player {
    commands: Option<Sender<Command>>,
    thread: Option<JoinHandle<()>>,
    pulse: Arc<Pulse>,
}

impl Player {
    /// Plays through the speakers, once it's told what.
    pub fn start(volume: f32) -> std::io::Result<(Self, Receiver<Event>)> {
        Self::start_with(output::speakers(), volume)
    }

    pub(crate) fn start_with(open: Open, volume: f32) -> std::io::Result<(Self, Receiver<Event>)> {
        let (commands, received) = channel();
        let (sent, events) = channel();
        let pulse = Arc::new(Pulse::default());
        let beats = pulse.clone();
        let thread = std::thread::Builder::new()
            .name("player".into())
            .spawn(move || Engine::new(open, volume, sent, beats).run(&received))?;
        Ok((Self { commands: Some(commands), thread: Some(thread), pulse }, events))
    }

    /// The beat of what's playing.
    pub fn pulse(&self) -> Arc<Pulse> {
        self.pulse.clone()
    }

    pub fn send(&self, command: Command) {
        if let Some(commands) = &self.commands {
            let _ = commands.send(command);
        }
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        // Without anyone to take commands from, it stops.
        self.commands = None;
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// A track's place in what's sent to the output.
struct Segment {
    index: usize,
    /// The output's frame it starts at, and the position in the track that is.
    start: u64,
    from_ms: u64,
    /// Why it ends early, or never began.
    error: Option<String>,
}

struct Engine {
    open: Open,
    items: Vec<Item>,
    volume: f32,
    events: Sender<Event>,
    output: Option<Output>,
    /// What's being decoded, and its index. That's ahead of what's heard.
    source: Option<(usize, Source)>,
    /// The next track, if it has to wait for an output with another sample rate.
    waiting: Option<(usize, Source)>,
    /// Decoded, but not all in the output's buffer yet.
    chunk: Vec<f32>,
    chunk_used: usize,
    /// What's in the output, with what's heard now at the front. Empty only at the very end.
    segments: VecDeque<Segment>,
    /// How much of the front segment's track was listened to.
    listened: Duration,
    /// How much of what the output played is counted in `listened`.
    counted: u64,
    paused: bool,
    playing: bool,
    /// Whether it was said that there's no device.
    lost: bool,
    last_second: Option<u64>,
    gaps: u64,
    /// The last item that ended.
    last_id: u64,
    /// The beat, for whoever wants it, and what listens for it while they do.
    pulse: Arc<Pulse>,
    listener: Option<Listener>,
    spectra: Vec<Spectrum>,
}

impl Engine {
    fn new(open: Open, volume: f32, events: Sender<Event>, pulse: Arc<Pulse>) -> Self {
        Self {
            open,
            items: Vec::new(),
            volume,
            events,
            output: None,
            source: None,
            waiting: None,
            chunk: Vec::new(),
            chunk_used: 0,
            segments: VecDeque::new(),
            listened: Duration::ZERO,
            counted: 0,
            paused: false,
            playing: false,
            lost: false,
            last_second: None,
            gaps: 0,
            last_id: 0,
            pulse,
            listener: None,
            spectra: Vec::new(),
        }
    }

    fn run(mut self, commands: &Receiver<Command>) {
        loop {
            if self.segments.is_empty() {
                match commands.recv() {
                    Ok(command) => self.obey(command),
                    Err(_) => return,
                }
                // It may have been about something that's over by now.
                continue;
            }
            let rest = self.step();
            let command = if self.segments.is_empty() {
                self.finish();
                continue;
            } else if self.paused {
                commands.recv().map_err(|_| RecvTimeoutError::Disconnected)
            } else {
                commands.recv_timeout(rest)
            };
            match command {
                Ok(command) => self.obey(command),
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => self.obey(Command::Stop),
            }
            if self.segments.is_empty() {
                self.finish();
            }
        }
    }

    /// Lets go of everything until there's something to play again.
    fn finish(&mut self) {
        self.close_output();
        self.forget();
        self.items.clear();
        let gaps = std::mem::take(&mut self.gaps);
        self.send(Event::Done { gaps });
    }

    /// Drops what's decoded or about to be.
    fn forget(&mut self) {
        self.source = None;
        self.waiting = None;
        self.chunk.clear();
        self.chunk_used = 0;
    }

    fn send(&self, event: Event) {
        // Playing goes on even if nobody listens to what's said about it.
        let _ = self.events.send(event);
    }

    /// Does what's due, and returns how long nothing else will be.
    fn step(&mut self) -> Duration {
        if self.paused {
            return REST;
        }
        // It couldn't even be opened, so there's nothing to wait for.
        let nothing = |start| self.output.as_ref().is_none_or(|output| output.written() <= start);
        if self.segments.front().is_some_and(|f| f.error.is_some() && nothing(f.start)) {
            self.skip();
            return Duration::ZERO;
        }
        if self.output.as_ref().is_some_and(Output::is_broken) {
            self.count();
            self.reopen();
        } else if self.output.is_none() {
            self.reopen();
        }
        if self.output.is_none() {
            return RETRY;
        }
        self.advance();
        if self.segments.is_empty() {
            return Duration::ZERO;
        }
        // After a jump, the buffer is still full of what was before.
        let front = self.segments.front().map_or(0, |front| front.start);
        let dropping = self.output.as_ref().is_some_and(|output| output.taken() < front);
        if !dropping {
            self.fill();
        }
        if let Some(output) = &self.output
            && !self.playing
        {
            if let Err(e) = output.play() {
                self.lose_output(&e);
                return RETRY;
            }
            self.playing = true;
        }
        self.report(false);
        match () {
            () if dropping => DROP_REST,
            () if self.source.is_some() => REST,
            () => SHORT_REST,
        }
    }

    fn obey(&mut self, command: Command) {
        self.advance();
        match command {
            Command::Play(items) => return self.play(items),
            Command::Volume(volume) => {
                self.volume = volume.clamp(0.0, 1.0);
                if let Some(output) = &self.output {
                    output.set_volume(self.volume);
                }
                return;
            }
            _ => {}
        }
        // The rest is about what's playing.
        if self.segments.is_empty() {
            // Whoever sent this didn't know yet that it had run out.
            if let Command::UpNext(items) = command {
                self.play(after(items, self.last_id));
            }
            return;
        }
        match command {
            Command::Play(_) | Command::Volume(_) => {}
            Command::UpNext(items) => self.up_next(items),
            Command::PlayPause => self.pause(!self.paused),
            Command::Pause(paused) => self.pause(paused),
            Command::SeekBy(by) => self.seek(self.position_ms().saturating_add_signed(by)),
            Command::SeekTo(to) => self.seek(to),
            Command::Next => self.skip(),
            Command::Stop => {
                self.end_front(Ended::Stopped);
                self.segments.clear();
            }
        }
    }

    fn play(&mut self, items: Vec<Item>) {
        self.end_front(Ended::Skipped);
        self.segments.clear();
        self.forget();
        self.items = items;
        self.begin(0);
    }

    fn begin(&mut self, index: usize) {
        let Some(item) = self.items.get(index).cloned() else { return };
        self.paused = false;
        self.pulse.set_paused(false);
        self.jump(index, 0);
        self.send(Event::Started(item));
    }

    fn up_next(&mut self, items: Vec<Item>) {
        let Some(index) = self.segments.front().map(|front| front.index) else { return };
        // It can have got further than whoever sent this knew.
        let items = after(items, self.items[index].id);
        // What's prepared already can stay if it's still what follows.
        let prepared = self.waiting.as_ref().map(|(at, _)| *at);
        let prepared = prepared.or(self.segments.back().map(|back| back.index)).unwrap_or(index);
        let ahead = &self.items[index + 1..=prepared];
        let stays =
            ahead.len() <= items.len() && ahead.iter().zip(&items).all(|(a, b)| a.id == b.id);
        let keep = if stays { ahead.len() } else { 0 };
        self.items.truncate(index + 1 + keep);
        self.items.extend(items.into_iter().skip(keep));
        if !stays {
            self.jump(index, self.position_ms());
        }
    }

    fn pause(&mut self, paused: bool) {
        if paused == self.paused {
            return;
        }
        self.paused = paused;
        self.pulse.set_paused(paused);
        if paused
            && self.playing
            && let Some(output) = &self.output
        {
            let _ = output.pause();
            // Up to a moment ago it still played.
            self.count();
        }
        self.playing = false;
        self.report(true);
    }

    fn seek(&mut self, to: u64) {
        let Some(index) = self.segments.front().map(|front| front.index) else { return };
        let forward = to > self.position_ms();
        let duration = self.items[index].duration_ms;
        if forward && duration > 0 && to >= duration {
            return self.skip();
        }
        self.jump(index, to);
        // The tags can promise more than there is.
        if forward
            && let Some(front) = self.segments.front_mut()
            && front.error.take().is_some()
        {
            return self.skip();
        }
        self.report(true);
    }

    fn skip(&mut self) {
        let Some(index) = self.segments.front().map(|front| front.index + 1) else { return };
        self.end_front(Ended::Skipped);
        self.segments.clear();
        self.begin(index);
    }

    /// Drops everything that's prepared, and goes on from somewhere else.
    fn jump(&mut self, index: usize, to_ms: u64) {
        self.count();
        self.waiting = None;
        self.chunk.clear();
        self.chunk_used = 0;
        let reused = self.source.take().filter(|(at, _)| *at == index);
        let ready = match reused {
            Some((_, mut source)) => source.seek(to_ms).map(|from_ms| (source, from_ms)),
            None => Source::open(&self.items[index].path).and_then(|mut source| {
                let from_ms = if to_ms == 0 { 0 } else { source.seek(to_ms)? };
                Ok((source, from_ms))
            }),
        };
        let (from_ms, error) = match ready {
            Ok((source, from_ms)) => {
                let rate = source.rate();
                self.source = Some((index, source));
                self.use_output(rate);
                (from_ms, None)
            }
            Err(e) => (to_ms, Some(format!("{e:#}"))),
        };
        let start = self.output.as_ref().map_or(0, |output| {
            output.set_steady(false);
            output.drop_rest();
            output.written()
        });
        // What it heard is gone, and what follows doesn't follow on from it.
        self.pulse.clear();
        self.listener = None;
        self.segments = [Segment { index, start, from_ms, error }].into();
    }

    /// Makes sure there's an output with this rate.
    fn use_output(&mut self, rate: u32) {
        if self.output.as_ref().is_some_and(|output| output.rate() == rate && !output.is_broken()) {
            return;
        }
        self.close_output();
        match Output::open(&mut self.open, rate, self.volume) {
            Ok(output) => {
                self.pulse.set_clock(Some(output.clock()));
                self.output = Some(output);
                self.lost = false;
            }
            Err(e) => self.lose_output(&e),
        }
    }

    fn close_output(&mut self) {
        self.pulse.set_clock(None);
        self.listener = None;
        self.gaps += self.output.take().map_or(0, |output| output.gaps());
        self.counted = 0;
        self.playing = false;
    }

    fn lose_output(&mut self, e: &anyhow::Error) {
        let position_ms = self.position_ms();
        self.close_output();
        if let Some(front) = self.segments.front_mut() {
            (front.start, front.from_ms) = (0, position_ms);
        }
        if !self.lost {
            self.lost = true;
            self.send(Event::NoDevice(format!("{e:#}")));
        }
    }

    /// Goes on where it was, with a new output.
    fn reopen(&mut self) {
        let Some(front) = self.segments.front() else { return };
        if front.error.is_some() {
            return;
        }
        let (index, position_ms) = (front.index, self.position_ms());
        self.close_output();
        self.jump(index, position_ms);
    }

    /// Adds what was played since the last time to what was listened to. Returns the frames.
    fn count(&mut self) -> u64 {
        let Some(output) = &self.output else { return 0 };
        let played = output.played();
        let new = played - self.counted;
        self.counted = played;
        self.listened += time(new, output.rate());
        new
    }

    /// Notices when the next track is heard, or the end is reached.
    fn advance(&mut self) {
        let mut new = self.count();
        loop {
            let (taken, written, rate) = match &self.output {
                Some(output) => (output.taken(), output.written(), output.rate()),
                None => return,
            };
            if let Some(next) = self.segments.get(1) {
                if taken < next.start {
                    return;
                }
                // What was played after the change belongs to the next track.
                let after = (taken - next.start).min(new);
                let carried = time(after, rate);
                new = after;
                self.listened = self.listened.saturating_sub(carried);
                self.finish_front(next.start);
                self.listened = carried;
            } else {
                let decoding = self.source.is_some() || self.chunk_used < self.chunk.len();
                let is_last = self.waiting.is_some() || self.next_index().is_none();
                if decoding || !is_last || taken < written || self.segments.is_empty() {
                    return;
                }
                std::thread::sleep(TAIL);
                self.finish_front(written);
                let Some((index, source)) = self.waiting.take() else { return };
                self.use_output(source.rate());
                self.source = Some((index, source));
                self.segments = [Segment { index, start: 0, from_ms: 0, error: None }].into();
            }
            if let Some(front) = self.segments.front() {
                self.send(Event::Started(self.items[front.index].clone()));
            }
        }
    }

    /// The front track ended by itself, at that frame.
    fn finish_front(&mut self, end: u64) {
        let Some(front) = self.segments.front() else { return };
        if front.error.is_none()
            && let Some(output) = &self.output
        {
            let rest = time(end.saturating_sub(front.start), output.rate());
            self.items[front.index].duration_ms = front.from_ms + rest.as_millis() as u64;
        }
        self.end_front(Ended::Finished);
    }

    fn end_front(&mut self, how: Ended) {
        let Some(front) = self.segments.pop_front() else { return };
        let how = if front.error.is_some() { Ended::Failed } else { how };
        self.send(Event::Ended {
            id: self.items[front.index].id,
            listened_ms: self.listened.as_millis() as u64,
            duration_ms: self.items[front.index].duration_ms,
            how,
            error: front.error,
        });
        self.last_id = self.items[front.index].id;
        self.listened = Duration::ZERO;
        self.last_second = None;
    }

    /// The track after the last one that's prepared.
    fn next_index(&self) -> Option<usize> {
        Some(self.segments.back()?.index + 1).filter(|index| *index < self.items.len())
    }

    /// Decodes until the buffer is full, across tracks, so there's no gap between them.
    fn fill(&mut self) {
        let Some(output) = &mut self.output else { return };
        loop {
            if self.chunk_used < self.chunk.len() {
                let (from, frame) = (self.chunk_used, output.written());
                self.chunk_used += output.write(&self.chunk[from..]);
                // Listened to as it's sent, while anyone wants the pulse.
                if self.pulse.is_wanted() {
                    let rate = output.rate();
                    let listener = self.listener.get_or_insert_with(|| Listener::new(rate));
                    listener.hear(&self.chunk[from..self.chunk_used], frame, &mut self.spectra);
                    self.pulse.add(self.spectra.drain(..));
                } else {
                    self.listener = None;
                }
                if self.chunk_used < self.chunk.len() {
                    output.set_steady(true);
                    return;
                }
            }
            if let Some((_, source)) = &mut self.source {
                self.chunk_used = 0;
                match source.read(&mut self.chunk) {
                    Ok(true) => continue,
                    Ok(false) => {}
                    Err(e) => {
                        if let Some(back) = self.segments.back_mut() {
                            back.error = Some(format!("{e:#}"));
                        }
                    }
                }
                self.chunk.clear();
                self.source = None;
            }
            let next = self.segments.back().map(|back| back.index + 1);
            let next = next.filter(|index| *index < self.items.len() && self.waiting.is_none());
            let Some(index) = next else {
                // The buffer runs empty now, and that's fine.
                output.set_steady(false);
                return;
            };
            let error = match Source::open(&self.items[index].path) {
                Ok(source) if source.rate() != output.rate() => {
                    self.waiting = Some((index, source));
                    continue;
                }
                Ok(source) => {
                    self.source = Some((index, source));
                    None
                }
                Err(e) => Some(format!("{e:#}")),
            };
            self.segments.push_back(Segment { index, start: output.written(), from_ms: 0, error });
        }
    }

    fn position_ms(&self) -> u64 {
        let Some(front) = self.segments.front() else { return 0 };
        let Some(output) = &self.output else { return front.from_ms };
        let since = time(output.taken().saturating_sub(front.start), output.rate());
        front.from_ms + since.as_millis() as u64
    }

    fn report(&mut self, changed: bool) {
        let Some(front) = self.segments.front() else { return };
        let position_ms = self.position_ms();
        let second = Some(position_ms / 1000);
        if !changed && second == self.last_second {
            return;
        }
        self.last_second = second;
        self.send(Event::Progress {
            id: self.items[front.index].id,
            position_ms,
            listened_ms: self.listened.as_millis() as u64,
            paused: self.paused,
        });
    }
}

/// What follows the one with that ID, or all if it isn't there.
fn after(mut items: Vec<Item>, id: u64) -> Vec<Item> {
    if let Some(at) = items.iter().position(|item| item.id == id) {
        items.drain(..=at);
    }
    items
}

fn time(frames: u64, rate: u32) -> Duration {
    Duration::from_nanos((u128::from(frames) * 1_000_000_000 / u128::from(rate)) as u64)
}

#[cfg(test)]
pub(crate) mod tests;
