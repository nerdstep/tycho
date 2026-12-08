//! The beat of what's playing, for the star field to pulse with.
//!
//! The player listens to the music as it goes into the sound device's buffer, up to two seconds
//! before it's heard, and notes where it hits: a sudden rise in the bass, measured against how
//! much it rises and falls lately. Each beat is kept by its place in what was sent to the device,
//! which then says when that place will be heard. So pauses, seeks and skips need nothing more.

use std::{
    collections::VecDeque,
    sync::{
        Mutex, PoisonError,
        atomic::{AtomicBool, Ordering::Relaxed},
    },
    time::Duration,
};

use super::output::Clock;

/// Below this, the bass is too low to say anything, as in a quiet intro.
const LOW_HZ: f32 = 150.0;
/// How often the music is measured: about 86 times a second, every 11.6 ms at 44.1 kHz.
const HOPS_A_SECOND: usize = 86;
/// How long what's usual takes to change: a beat has to stand out from about this much before it.
const USUAL_SECONDS: f32 = 1.5;
/// At least this long between beats, about 210 a minute.
const SHORTEST_GAP: f32 = 0.28;
/// How long after starting somewhere before beats are trusted, while the usual is learned.
const SETTLING: f32 = 0.6;
/// How much the bass has to rise in one step at least, as a ratio's logarithm: about 35%.
const SMALLEST_RISE: f32 = 0.3;
/// How loud the music has to be at all, as a mean square: about -50 dB.
const QUIETEST: f32 = 1e-5;
/// How many gaps between beats say how steady the beat is.
const REMEMBERED: usize = 8;
/// A beat that should have been heard this long ago is dropped instead of pulsed late.
const LATE: Duration = Duration::from_millis(40);

/// A beat, at a frame of what was sent to the sound device.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Beat {
    pub frame: u64,
    /// From 0 to 1: how much it stood out, and how steady the beat around it is.
    pub strength: f32,
}

/// A beat that's about to be heard.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Due {
    /// How long until it's heard.
    pub after: Duration,
    /// From 0 to 1. Music without a clear beat has weak ones.
    pub strength: f32,
}

/// The beats of what's playing, shared by the player and whoever pulses with them.
#[derive(Default)]
pub struct Pulse {
    /// Whether anyone wants beats. Without, the music isn't listened to at all.
    wanted: AtomicBool,
    state: Mutex<State>,
}

#[derive(Default)]
struct State {
    beats: VecDeque<Beat>,
    clock: Option<Clock>,
    paused: bool,
    /// What the clock said before playing went on again. Until it says something new, it can't
    /// be trusted, as it's about the moment playing stopped.
    stale: Option<u64>,
}

impl Pulse {
    /// Starts or stops listening. What's heard in the next moment is already in the buffer, so
    /// beats start a little after.
    pub fn want(&self, wanted: bool) {
        self.wanted.store(wanted, Relaxed);
        if !wanted {
            self.state().beats.clear();
        }
    }

    pub(crate) fn is_wanted(&self) -> bool {
        self.wanted.load(Relaxed)
    }

    /// The beats that will be heard within that long, in order. They're taken, so each is only
    /// given once. Those that were missed are dropped.
    pub fn due(&self, within: Duration) -> Vec<Due> {
        let mut state = self.state();
        let State { beats, clock, paused, stale } = &mut *state;
        let mut due = Vec::new();
        let Some(clock) = clock.as_ref().filter(|_| !*paused) else { return due };
        if stale.is_some() && clock.stamp() == *stale {
            return due;
        }
        while let Some(beat) = beats.front() {
            // Not heard yet, or not even started.
            let Some(until) = clock.until(beat.frame) else { break };
            match until {
                Until::Ago(ago) if ago > LATE => {}
                Until::Ago(_) => due.push(Due { after: Duration::ZERO, strength: beat.strength }),
                Until::In(after) if after <= within => {
                    due.push(Due { after, strength: beat.strength });
                }
                Until::In(_) => break,
            }
            beats.pop_front();
        }
        due
    }

    pub(crate) fn add(&self, beats: impl IntoIterator<Item = Beat>) {
        self.state().beats.extend(beats);
    }

    /// What's sent to the device now, if there's a device. Beats from before are gone.
    pub(crate) fn set_clock(&self, clock: Option<Clock>) {
        let mut state = self.state();
        state.beats.clear();
        state.clock = clock;
    }

    /// What was sent to the device won't be heard after all, as after a jump.
    pub(crate) fn clear(&self) {
        let mut state = self.state();
        state.beats.clear();
        state.stale = state.clock.as_ref().and_then(Clock::stamp);
    }

    pub(crate) fn set_paused(&self, paused: bool) {
        let mut state = self.state();
        if state.paused && !paused {
            state.stale = state.clock.as_ref().and_then(Clock::stamp);
        }
        state.paused = paused;
    }

    fn state(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// When a frame is heard.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Until {
    In(Duration),
    Ago(Duration),
}

/// Finds beats in what's sent to the device, for one sample rate.
pub(crate) struct Listener {
    rate: f32,
    /// Frames in each measurement.
    hop: usize,
    /// The bass, filtered out of the music, and how fast the filter follows it.
    low: f32,
    follow: f32,
    /// Sums for the measurement under way, and how many frames are in it.
    bass: f32,
    all: f32,
    filled: usize,
    /// The frame the measurement under way started at.
    start: u64,
    /// The last measurement's bass, as a logarithm.
    last: f32,
    /// How much the bass usually rises, and how much that varies.
    mean: f32,
    var: f32,
    /// Frames since starting somewhere, and since the last beat.
    heard: u64,
    since: u64,
    gaps: VecDeque<u64>,
}

impl Listener {
    pub fn new(rate: u32) -> Self {
        let rate_f = rate as f32;
        Self {
            rate: rate_f,
            hop: (rate as usize / HOPS_A_SECOND).max(64),
            low: 0.0,
            follow: 1.0 - (-2.0 * std::f32::consts::PI * LOW_HZ / rate_f).exp(),
            bass: 0.0,
            all: 0.0,
            filled: 0,
            start: 0,
            last: QUIETEST.ln(),
            mean: 0.0,
            var: 0.0,
            heard: 0,
            since: u64::MAX / 2,
            gaps: VecDeque::new(),
        }
    }

    /// Listens to interleaved stereo starting at that frame, and adds the beats in it.
    pub fn hear(&mut self, samples: &[f32], frame: u64, beats: &mut Vec<Beat>) {
        for (i, pair) in samples.as_chunks::<2>().0.iter().enumerate() {
            if self.filled == 0 {
                self.start = frame + i as u64;
            }
            let mono = (pair[0] + pair[1]) * 0.5;
            self.low += self.follow * (mono - self.low);
            self.bass += self.low * self.low;
            self.all += mono * mono;
            self.filled += 1;
            if self.filled == self.hop {
                beats.extend(self.measure());
            }
        }
    }

    /// Ends a measurement, and says whether a beat starts in it.
    fn measure(&mut self) -> Option<Beat> {
        let n = self.filled as f32;
        let bass = (self.bass / n).max(QUIETEST * 1e-3).ln();
        let loud = self.all / n;
        let (start, hop) = (self.start, self.filled as u64);
        (self.bass, self.all, self.filled) = (0.0, 0.0, 0);
        self.heard += hop;
        self.since = self.since.saturating_add(hop);

        let rise = (bass - self.last).max(0.0);
        self.last = bass;
        let spread = self.var.sqrt();
        let threshold = (self.mean + 2.0 * spread).max(SMALLEST_RISE);
        let settled = self.heard as f32 >= SETTLING * self.rate;
        let apart = self.since as f32 >= SHORTEST_GAP * self.rate;
        let beat = (settled && apart && loud >= QUIETEST && rise > threshold).then(|| {
            if self.since < u64::MAX / 4 {
                self.gaps.push_back(self.since);
                if self.gaps.len() > REMEMBERED {
                    self.gaps.pop_front();
                }
            }
            self.since = 0;
            // How far over it went, eased in, and how steady the beat around it is.
            let over = ((rise - threshold) / threshold).clamp(0.0, 1.0);
            let strength = (0.35 + 0.65 * over.sqrt()) * (0.45 + 0.55 * self.steadiness());
            Beat { frame: start, strength: strength.clamp(0.0, 1.0) }
        });

        // What's usual follows along, a beat included, so a loud song's beats aren't all strong.
        let k = hop as f32 / (USUAL_SECONDS * self.rate);
        let off = rise - self.mean;
        self.mean += k * off;
        self.var += k * (off * off - self.var);
        beat
    }

    /// From 0 to 1: how many of the last gaps between beats are about the same as most, or
    /// twice or half that, as a beat that skips one still keeps time.
    fn steadiness(&self) -> f32 {
        if self.gaps.len() < 3 {
            return 0.5;
        }
        let mut sorted: Vec<u64> = self.gaps.iter().copied().collect();
        sorted.sort_unstable();
        let usual = sorted[sorted.len() / 2] as f32;
        let fits = |gap: u64| {
            let gap = gap as f32;
            [usual, usual * 2.0, usual / 2.0].iter().any(|like| (gap - like).abs() <= like * 0.15)
        };
        self.gaps.iter().filter(|gap| fits(**gap)).count() as f32 / self.gaps.len() as f32
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: u32 = 44_100;

    /// Seconds of stereo: a kick drum every `every` seconds, a quiet high hum, and a little noise.
    fn music(seconds: f32, every: Option<f32>) -> Vec<f32> {
        let frames = (seconds * RATE as f32) as usize;
        let mut noise = 12345_u32;
        let mut samples = Vec::with_capacity(frames * 2);
        for i in 0..frames {
            let t = i as f32 / RATE as f32;
            noise = noise.wrapping_mul(1_103_515_245).wrapping_add(12345);
            let hiss = ((noise >> 16) as f32 / 32768.0 - 1.0) * 0.01;
            let hum = (t * 2.0 * std::f32::consts::PI * 880.0).sin() * 0.05;
            let kick = every.map_or(0.0, |every| {
                let since = t % every;
                (since * 2.0 * std::f32::consts::PI * 55.0).sin() * 0.8 * (-since * 18.0).exp()
            });
            let sample = hiss + hum + kick;
            samples.extend([sample, sample]);
        }
        samples
    }

    fn beats(samples: &[f32]) -> Vec<Beat> {
        let mut listener = Listener::new(RATE);
        let mut found = Vec::new();
        // In pieces, as the player sends it.
        for (k, piece) in samples.chunks(4410 * 2).enumerate() {
            listener.hear(piece, (k * 4410) as u64, &mut found);
        }
        found
    }

    #[test]
    fn a_kick_drum_is_a_beat_where_it_hits() {
        let found = beats(&music(8.0, Some(0.5)));
        // None while it settles, then one for each kick.
        assert!((13..=15).contains(&found.len()), "{} beats", found.len());
        let hop = (RATE as usize / HOPS_A_SECOND) as u64;
        for beat in &found {
            let kick = (beat.frame as f32 / (RATE as f32 * 0.5)).round() * RATE as f32 * 0.5;
            assert!((beat.frame as f32 - kick).abs() <= hop as f32 * 1.5, "{beat:?}");
        }
        // A steady beat is a strong one.
        assert!(found.iter().skip(4).all(|beat| beat.strength > 0.6), "{found:?}");
    }

    #[test]
    fn a_hum_without_a_beat_has_none() {
        assert!(beats(&music(6.0, None)).is_empty());
        assert!(beats(&vec![0.0; RATE as usize * 4]).is_empty());
    }

    #[test]
    fn beats_too_close_together_are_one() {
        let found = beats(&music(6.0, Some(0.1)));
        for pair in found.windows(2) {
            assert!(pair[1].frame - pair[0].frame >= (SHORTEST_GAP * RATE as f32) as u64);
        }
    }

    #[test]
    fn nothing_is_due_without_a_device_or_while_paused() {
        let pulse = Pulse::default();
        pulse.add([Beat { frame: 10, strength: 1.0 }]);
        assert!(pulse.due(Duration::from_secs(1)).is_empty());
        pulse.set_paused(true);
        assert!(pulse.due(Duration::from_secs(1)).is_empty());
    }
}
