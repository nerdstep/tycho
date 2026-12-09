//! The player together with what's up next and the history. Whoever shows it only has to say
//! what people pressed, and look at it when it changed.

use std::{
    collections::HashSet,
    sync::{Arc, Mutex, MutexGuard, PoisonError, mpsc::Receiver},
    thread::JoinHandle,
};

use anyhow::Result;

use crate::{
    Recorder,
    db::{Db, Ended},
    player::{Command, Event, Item, Player, Pulse},
    queue::Queue,
};

/// Up to here, "previous" means the song before, and then the start of this one.
const BACK_MS: u64 = 3000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Change {
    /// Another song, or something else is up next.
    Songs,
    /// The position, the volume, or whether it's paused.
    Progress,
    /// A track counts as heard, as of now.
    Heard { track: i64 },
}

#[derive(Debug, Default)]
pub struct State {
    pub queue: Queue,
    pub position_ms: u64,
    pub listened_ms: u64,
    /// The position when it counted as heard, if that was this time.
    pub heard_at_ms: Option<u64>,
    pub paused: bool,
    /// From 0 to 1.
    pub volume: f32,
    /// Why there's no sound, though it should play.
    pub no_device: Option<String>,
    /// The last song that couldn't be played, and why.
    pub failed: Option<(i64, String)>,
}

impl State {
    /// With another song.
    fn start_over(&mut self) {
        (self.position_ms, self.listened_ms, self.paused) = (0, 0, false);
        self.heard_at_ms = None;
    }
}

pub struct Deck {
    state: Arc<Mutex<State>>,
    /// Both are gone once it's shut down.
    player: Mutex<Option<Player>>,
    listener: Mutex<Option<JoinHandle<()>>>,
    on_change: OnChange,
}

type OnChange = Arc<dyn Fn(Change) + Send + Sync>;

impl Deck {
    /// `on_change` is called from several threads.
    pub fn start(
        db: Db,
        volume: f32,
        on_change: impl Fn(Change) + Send + Sync + 'static,
    ) -> Result<Self> {
        Self::with(Player::start(volume)?, db, volume, Arc::new(on_change))
    }

    fn with(
        (player, events): (Player, Receiver<Event>),
        db: Db,
        volume: f32,
        on_change: OnChange,
    ) -> Result<Self> {
        let state = Arc::new(Mutex::new(State { volume, ..State::default() }));
        let listener = {
            let (state, on_change) = (state.clone(), on_change.clone());
            std::thread::Builder::new()
                .name("history".into())
                .spawn(move || listen(&events, &db, &state, &on_change))?
        };
        Ok(Self {
            state,
            player: Mutex::new(Some(player)),
            listener: Mutex::new(Some(listener)),
            on_change,
        })
    }

    pub fn state(&self) -> MutexGuard<'_, State> {
        lock(&self.state)
    }

    /// Plays these now. If it's endless, someone has to add more in time.
    pub fn play(&self, items: Vec<Item>, endless: bool) {
        if items.is_empty() {
            return;
        }
        self.change(Change::Songs, |state| {
            let items = state.queue.play(items, endless);
            Some(begin(state, items))
        });
    }

    pub fn play_from(&self, id: u64) {
        self.change(Change::Songs, |state| {
            let items = state.queue.play_from(id)?;
            Some(begin(state, items))
        });
    }

    /// Right after the current song, or right away if there's none.
    pub fn play_next(&self, items: Vec<Item>) {
        self.change(Change::Songs, |state| {
            state.queue.insert(items);
            Some(follow(state))
        });
    }

    /// After everything else that's up next.
    pub fn add(&self, items: Vec<Item>) {
        self.change(Change::Songs, |state| {
            state.queue.add(items);
            Some(follow(state))
        });
    }

    pub fn remove(&self, id: u64) {
        self.change(Change::Songs, |state| {
            state.queue.remove(id);
            Some(follow(state))
        });
    }

    pub fn clear(&self) {
        self.change(Change::Songs, |state| {
            state.queue.clear();
            Some(follow(state))
        });
    }

    /// Takes these tracks out of what's up next, and skips the current song if it's one of them.
    pub fn leave_out(&self, tracks: &HashSet<i64>) {
        self.change(Change::Songs, |state| {
            state.queue.leave_out(tracks);
            Some(follow(state))
        });
        let current = self.state().queue.current().map(|item| item.track);
        if current.is_some_and(|track| tracks.contains(&track)) {
            self.skip();
        }
    }

    pub fn back(&self) {
        self.change(Change::Songs, |state| {
            state.queue.current()?;
            if state.position_ms <= BACK_MS
                && let Some(items) = state.queue.back()
            {
                return Some(begin(state, items));
            }
            Some(Command::SeekTo(0))
        });
    }

    pub fn skip(&self) {
        self.send(Command::Next);
    }

    pub fn play_pause(&self) {
        self.send(Command::PlayPause);
    }

    pub fn pause(&self, paused: bool) {
        self.send(Command::Pause(paused));
    }

    pub fn seek(&self, to_ms: u64) {
        self.send(Command::SeekTo(to_ms));
    }

    pub fn set_volume(&self, volume: f32) {
        self.change(Change::Progress, |state| {
            state.volume = volume.clamp(0.0, 1.0);
            Some(Command::Volume(state.volume))
        });
    }

    /// Someone saw what went wrong.
    pub fn dismiss(&self) {
        self.state().failed = None;
        (self.on_change)(Change::Progress);
    }

    /// The beat of what's playing, until it's shut down.
    pub fn pulse(&self) -> Option<Arc<Pulse>> {
        lock(&self.player).as_ref().map(Player::pulse)
    }

    /// Stops, and returns once everything is in the history.
    pub fn shut_down(&self) {
        drop(lock(&self.player).take());
        if let Some(listener) = lock(&self.listener).take() {
            let _ = listener.join();
        }
    }

    fn send(&self, command: Command) {
        if let Some(player) = &*lock(&self.player) {
            player.send(command);
        }
    }

    /// Commands have to reach the player in the order of their changes.
    fn change(&self, change: Change, act: impl FnOnce(&mut State) -> Option<Command>) {
        let mut state = self.state();
        let command = act(&mut state);
        let changed = command.is_some();
        if let Some(command) = command {
            self.send(command);
        }
        drop(state);
        if changed {
            (self.on_change)(change);
        }
    }
}

impl Drop for Deck {
    fn drop(&mut self) {
        self.shut_down();
    }
}

fn begin(state: &mut State, items: Vec<Item>) -> Command {
    state.start_over();
    state.failed = None;
    Command::Play(items)
}

/// The player has to know what's up next now.
fn follow(state: &mut State) -> Command {
    let next: Vec<Item> = state.queue.next().cloned().collect();
    if state.queue.current().is_some() || next.is_empty() {
        return Command::UpNext(next);
    }
    let endless = state.queue.is_endless();
    let items = state.queue.play(next, endless);
    begin(state, items)
}

fn listen(events: &Receiver<Event>, db: &Db, state: &Mutex<State>, on_change: &OnChange) {
    let mut recorder = Recorder::default();
    for event in events {
        let heard = recorder.record(db, &event).unwrap_or_else(|e| {
            eprintln!("saving the history failed: {e:#}");
            None
        });
        // On its own line, so it's unlocked again for whoever looks at it now.
        let change = note(&mut lock(state), event);
        if let Some(track) = heard {
            mark_heard(&mut lock(state), track);
            on_change(Change::Heard { track });
        }
        if let Some(change) = change {
            on_change(change);
        }
    }
}

/// Unless something else plays by now.
fn mark_heard(state: &mut State, track: i64) {
    if state.queue.current().is_some_and(|item| item.track == track) {
        state.heard_at_ms = Some(state.position_ms);
    }
}

fn note(state: &mut State, event: Event) -> Option<Change> {
    let current = state.queue.current().map(|item| (item.id, item.song));
    match event {
        Event::Started(item) => {
            state.queue.started(&item);
            state.start_over();
            Some(Change::Songs)
        }
        Event::Progress { id, position_ms, listened_ms, paused } => {
            // It can be about a song that was just replaced.
            current.filter(|(current, _)| *current == id)?;
            (state.position_ms, state.listened_ms, state.paused) =
                (position_ms, listened_ms, paused);
            state.no_device = None;
            Some(Change::Progress)
        }
        Event::Ended { id, how: Ended::Failed, error, .. } => {
            let (_, song) = current.filter(|(current, _)| *current == id)?;
            state.failed = Some((song, error.unwrap_or_default()));
            Some(Change::Progress)
        }
        Event::Ended { .. } => None,
        Event::NoDevice(e) => {
            state.no_device = Some(e);
            Some(Change::Progress)
        }
        Event::Done { .. } => {
            state.queue.done();
            state.no_device = None;
            state.start_over();
            Some(Change::Songs)
        }
    }
}

/// A panic elsewhere is no reason to stop the music.
fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

#[cfg(test)]
mod tests {
    use std::{
        sync::{
            OnceLock,
            mpsc::{Receiver, channel},
        },
        time::Duration,
    };

    use super::*;
    use crate::{
        db::{From, tests::with_songs},
        player::tests::{Fake, wav},
    };

    struct Setup {
        deck: Deck,
        changes: Receiver<Change>,
        items: Vec<Item>,
        path: std::path::PathBuf,
        _folder: tempfile::TempDir,
    }

    /// A deck, and a song for each of the durations.
    fn setup(durations: &[u32]) -> Setup {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("test.db");
        let names = ["a", "b", "c", "d"];
        // Only for its tracks, which the history needs.
        let songs = with_songs(&names[..durations.len()]).copy_to(&path).songs().unwrap();
        let items = songs.iter().zip(durations).zip(1..).map(|((song, ms), sample)| {
            let file = wav(folder.path(), sample * 1000, *ms, 8000);
            Item { path: file.path, duration_ms: file.duration_ms, ..Item::new(song, From::Picked) }
        });
        let items = items.collect();
        let (sent, changes) = channel();
        let fake = Arc::new(Fake::default());
        let player = Player::start_with(fake.opener(), 1.0).unwrap();
        let on_change: OnChange = Arc::new(move |change| {
            let _ = sent.send(change);
        });
        let deck = Deck::with(player, Db::open(&path).unwrap(), 1.0, on_change).unwrap();
        Setup { deck, changes, items, path, _folder: folder }
    }

    impl Setup {
        fn wait_for(&self, reached: impl Fn(&State) -> bool) {
            while !reached(&self.deck.state()) {
                let wait = Duration::from_secs(20);
                self.changes.recv_timeout(wait).expect("it never came to that");
            }
        }

        fn current(&self) -> Option<u64> {
            self.deck.state().queue.current().map(|item| item.id)
        }
    }

    #[test]
    fn what_was_played_is_in_the_history() {
        let setup = setup(&[500, 500]);
        setup.deck.play(setup.items.clone(), false);
        let mut heard = Vec::new();
        while setup.current().is_some() {
            let change = setup.changes.recv_timeout(Duration::from_secs(20)).unwrap();
            if let Change::Heard { track } = change {
                heard.push(track);
            }
        }
        assert_eq!(heard, setup.items.iter().map(|item| item.track).collect::<Vec<_>>());
        let db = Db::open(&setup.path).unwrap();
        assert_eq!(db.totals().unwrap().charted, 2);
        assert!(db.history(9).unwrap().iter().all(|p| p.ended_by.as_deref() == Some("finished")));
    }

    #[test]
    fn it_can_be_looked_at_when_it_changes() {
        let Setup { items, path, _folder, .. } = setup(&[500]);
        let deck = Arc::new(OnceLock::<Deck>::new());
        let (sent, seen) = channel();
        let on_change: OnChange = {
            let deck = deck.clone();
            Arc::new(move |change| {
                let Some(deck) = deck.get() else { return };
                let playing = deck.state().queue.current().is_some();
                let _ = sent.send((change, playing));
            })
        };
        let player = Player::start_with(Arc::new(Fake::default()).opener(), 1.0).unwrap();
        let new = Deck::with(player, Db::open(&path).unwrap(), 1.0, on_change).unwrap();
        deck.get_or_init(|| new).play(items, false);
        while seen.recv_timeout(Duration::from_secs(20)).expect("it got stuck")
            != (Change::Songs, false)
        {}
        deck.get().unwrap().shut_down();
    }

    #[test]
    fn quitting_saves_what_was_listened_to() {
        let setup = setup(&[60_000]);
        setup.deck.play(setup.items.clone(), false);
        setup.wait_for(|state| state.position_ms >= 2000);
        setup.deck.shut_down();
        let play = Db::open(&setup.path).unwrap().history(1).unwrap().remove(0);
        assert_eq!(play.ended_by.as_deref(), Some("stopped"));
        assert!(play.listened_ms >= 2000);
    }

    #[test]
    fn adding_to_nothing_plays_it() {
        let setup = setup(&[60_000, 60_000]);
        setup.deck.add(setup.items.clone());
        assert_eq!(setup.current(), Some(setup.items[0].id));
        setup.wait_for(|state| state.position_ms > 0);
        assert_eq!(setup.deck.state().queue.next().len(), 1);
    }

    #[test]
    fn previous_is_the_start_first_and_then_the_song_before() {
        let setup = setup(&[60_000, 60_000]);
        setup.deck.play(setup.items.clone(), false);
        setup.deck.skip();
        setup.wait_for(|state| {
            state.queue.current().is_some_and(|item| item.id == setup.items[1].id)
                && state.position_ms > BACK_MS
        });
        setup.deck.pause(true);
        setup.wait_for(|state| state.paused);
        setup.deck.back();
        setup.wait_for(|state| state.position_ms == 0);
        assert_eq!(setup.current(), Some(setup.items[1].id));
        setup.deck.back();
        assert_eq!(setup.current(), Some(setup.items[0].id));
        setup.wait_for(|state| state.position_ms > 0);
        assert_eq!(setup.deck.state().queue.next().len(), 1);
    }

    #[test]
    fn leaving_out_what_plays_skips_it() {
        let setup = setup(&[60_000, 60_000, 60_000]);
        setup.deck.play(setup.items.clone(), false);
        setup.wait_for(|state| state.position_ms > 0);
        let (first, last) = (&setup.items[0], &setup.items[2]);
        setup.deck.leave_out(&HashSet::from([first.track, last.track]));
        setup.wait_for(|state| {
            state.queue.current().is_some_and(|item| item.id == setup.items[1].id)
        });
        assert_eq!(setup.deck.state().queue.next().len(), 0);
    }

    #[test]
    fn a_broken_file_is_remembered() {
        let mut setup = setup(&[500, 60_000]);
        setup.items[0].path = "nowhere.mp3".into();
        setup.items[0].song = 7;
        setup.deck.play(setup.items.clone(), false);
        setup.wait_for(|state| state.position_ms > 0);
        assert_eq!(setup.current(), Some(setup.items[1].id));
        assert_eq!(setup.deck.state().failed.as_ref().unwrap().0, 7);
        setup.deck.dismiss();
        assert!(setup.deck.state().failed.is_none());
    }
}
