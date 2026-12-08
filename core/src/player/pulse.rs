//! The beat and the spectrum of what's playing, for the star field to pulse with.
//!
//! The player listens to the music as it goes into the sound device's buffer, up to two seconds
//! before it's heard. It notes where it hits: a sudden rise in the bass, measured against how much
//! it rises and falls lately. And it measures how loud it is from the lowest notes to the highest,
//! in bands. Each is kept by its place in what was sent to the device, which then says when that
//! place will be heard. So pauses, seeks and skips need nothing more.

use std::{
    collections::VecDeque,
    sync::{
        Arc, Mutex, PoisonError,
        atomic::{AtomicBool, Ordering::Relaxed},
    },
    time::Duration,
};

use rustfft::{Fft, FftPlanner, num_complex::Complex};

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

/// How many bands the spectrum has, from the lowest notes to the highest, a third of an octave
/// or so each.
pub const BANDS: usize = 32;
const LOWEST_HZ: f32 = 40.0;
const HIGHEST_HZ: f32 = 16_000.0;
/// How much music the spectrum is measured over: about 46 ms, enough for the bass to show.
const MEASURED_SECONDS: f32 = 0.04;
/// How many decibels the spectrum shows, down from the loudest lately.
const RANGE_DB: f32 = 30.0;
/// How fast what's loudest lately falls in a quieter part, in decibels a second.
const SETTLES_DB: f32 = 4.0;
/// Quieter than this, in decibels of a full-scale sine, nothing shows.
const SILENT_DB: f32 = -70.0;
/// Notes above 1 kHz are lifted this much an octave, as music is quieter up there.
const LIFT_DB: f32 = 2.0;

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

/// How loud each band is, at a frame of what was sent to the sound device.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Spectrum {
    pub frame: u64,
    pub bands: [u8; BANDS],
}

/// How loud each band of the spectrum is about to be.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Levels {
    /// How long until it's heard.
    pub after: Duration,
    /// From the lowest notes to the highest, each from 0 to 255.
    pub bands: [u8; BANDS],
}

/// What was found in the music, for the player to hand over.
#[derive(Default)]
pub(crate) struct Heard {
    pub beats: Vec<Beat>,
    pub spectra: Vec<Spectrum>,
}

/// The beats and the spectrum of what's playing, shared by the player and whoever pulses with
/// them.
#[derive(Default)]
pub struct Pulse {
    /// Whether anyone wants them. Without, the music isn't listened to at all.
    wanted: AtomicBool,
    state: Mutex<State>,
}

#[derive(Default)]
struct State {
    beats: VecDeque<Beat>,
    spectra: VecDeque<Spectrum>,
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
            self.state().forget();
        }
    }

    pub(crate) fn is_wanted(&self) -> bool {
        self.wanted.load(Relaxed)
    }

    /// The beats and the spectra that will be heard within that long, in order. They're taken, so
    /// each is only given once. Those that were missed are dropped.
    pub fn due(&self, within: Duration) -> (Vec<Due>, Vec<Levels>) {
        let mut state = self.state();
        let State { beats, spectra, clock, paused, stale } = &mut *state;
        let Some(clock) = clock.as_ref().filter(|_| !*paused) else { return Default::default() };
        if stale.is_some() && clock.stamp() == *stale {
            return Default::default();
        }
        let beats = take(beats, clock, within, |beat| beat.frame)
            .map(|(after, beat)| Due { after, strength: beat.strength })
            .collect();
        let levels = take(spectra, clock, within, |spectrum| spectrum.frame)
            .map(|(after, spectrum)| Levels { after, bands: spectrum.bands })
            .collect();
        (beats, levels)
    }

    pub(crate) fn add(&self, heard: &mut Heard) {
        let mut state = self.state();
        state.beats.extend(heard.beats.drain(..));
        state.spectra.extend(heard.spectra.drain(..));
    }

    /// What's sent to the device now, if there's a device. Beats from before are gone.
    pub(crate) fn set_clock(&self, clock: Option<Clock>) {
        let mut state = self.state();
        state.forget();
        state.clock = clock;
    }

    /// What was sent to the device won't be heard after all, as after a jump.
    pub(crate) fn clear(&self) {
        let mut state = self.state();
        state.forget();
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

impl State {
    fn forget(&mut self) {
        self.beats.clear();
        self.spectra.clear();
    }
}

/// Takes what's heard within that long from the front of a queue, with how long until it is.
fn take<'a, T>(
    queue: &'a mut VecDeque<T>,
    clock: &'a Clock,
    within: Duration,
    frame: impl Fn(&T) -> u64 + 'a,
) -> impl Iterator<Item = (Duration, T)> + 'a {
    std::iter::from_fn(move || {
        loop {
            // Not heard yet, or not even started.
            let until = clock.until(frame(queue.front()?))?;
            let after = match until {
                Until::Ago(ago) if ago > LATE => None,
                Until::Ago(_) => Some(Duration::ZERO),
                Until::In(after) if after <= within => Some(after),
                Until::In(_) => return None,
            };
            let item = queue.pop_front()?;
            if let Some(after) = after {
                return Some((after, item));
            }
        }
    })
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
    spectrum: Analyser,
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
            spectrum: Analyser::new(rate),
        }
    }

    /// Listens to interleaved stereo starting at that frame, and adds what's in it.
    pub fn hear(&mut self, samples: &[f32], frame: u64, heard: &mut Heard) {
        for (i, pair) in samples.as_chunks::<2>().0.iter().enumerate() {
            if self.filled == 0 {
                self.start = frame + i as u64;
            }
            let mono = (pair[0] + pair[1]) * 0.5;
            self.low += self.follow * (mono - self.low);
            self.bass += self.low * self.low;
            self.all += mono * mono;
            self.spectrum.push(mono);
            self.filled += 1;
            if self.filled == self.hop {
                let (end, quiet) = (self.start + self.hop as u64, self.all / self.hop as f32);
                heard.beats.extend(self.measure());
                heard.spectra.extend(self.spectrum.measure(end, quiet < QUIETEST, self.hop));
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

/// Measures how loud each band of the spectrum is, over the last moment of the music.
struct Analyser {
    fft: Arc<dyn Fft<f32>>,
    /// The last of the music, round and round, and where the next goes.
    recent: Vec<f32>,
    at: usize,
    /// How much has been pushed, until it's enough to measure.
    pushed: usize,
    /// Softens the edges of what's measured, so the bands don't bleed into each other.
    window: Vec<f32>,
    buffer: Vec<Complex<f32>>,
    scratch: Vec<Complex<f32>>,
    /// Where each band starts and ends, in the measurement's bins, from low to high.
    edges: [f32; BANDS + 1],
    /// How much each band is lifted, in decibels.
    lifts: [f32; BANDS],
    /// Makes a full-scale sine 0 dB.
    scale: f32,
    /// The loudest band lately, in decibels, and how much that falls each frame.
    loudest: f32,
    settles: f32,
}

impl Analyser {
    fn new(rate: u32) -> Self {
        let rate_f = rate as f32;
        let size = ((rate_f * MEASURED_SECONDS) as usize).next_power_of_two().max(256);
        let fft = FftPlanner::new().plan_fft_forward(size);
        let window: Vec<f32> = (0..size)
            .map(|i| 0.5 - 0.5 * (2.0 * std::f32::consts::PI * i as f32 / size as f32).cos())
            .collect();
        let sum: f32 = window.iter().sum();
        let bin_hz = rate_f / size as f32;
        let highest = HIGHEST_HZ.min(rate_f * 0.45);
        let hz = |k: usize| LOWEST_HZ * (highest / LOWEST_HZ).powf(k as f32 / BANDS as f32);
        let edges = std::array::from_fn(|k| hz(k) / bin_hz);
        let lifts = std::array::from_fn(|k| {
            let middle = (hz(k) * hz(k + 1)).sqrt();
            LIFT_DB * (middle / 1000.0).log2().max(0.0)
        });
        Self {
            scratch: vec![Complex::default(); fft.get_inplace_scratch_len()],
            fft,
            recent: vec![0.0; size],
            at: 0,
            pushed: 0,
            window,
            buffer: vec![Complex::default(); size],
            edges,
            lifts,
            scale: 4.0 / (sum * sum),
            loudest: SILENT_DB + RANGE_DB,
            settles: SETTLES_DB / rate_f,
        }
    }

    fn push(&mut self, mono: f32) {
        self.recent[self.at] = mono;
        self.at = (self.at + 1) % self.recent.len();
        self.pushed = self.pushed.saturating_add(1);
    }

    /// The spectrum of the music up to `end`, the frame after the last one pushed, which spans
    /// `hop` frames since the last. None until there's enough music to measure.
    fn measure(&mut self, end: u64, quiet: bool, hop: usize) -> Option<Spectrum> {
        let size = self.recent.len();
        if self.pushed < size {
            return None;
        }
        // Heard most in the middle of what's measured.
        let frame = end - size as u64 / 2;
        self.loudest = (self.loudest - self.settles * hop as f32).max(SILENT_DB + RANGE_DB);
        if quiet {
            return Some(Spectrum { frame, bands: [0; BANDS] });
        }
        let (newer, older) = self.recent.split_at(self.at);
        for ((into, sample), weight) in
            self.buffer.iter_mut().zip(older.iter().chain(newer)).zip(&self.window)
        {
            *into = Complex::new(sample * weight, 0.0);
        }
        self.fft.process_with_scratch(&mut self.buffer, &mut self.scratch);
        let power = |bin: usize| self.buffer.get(bin).map_or(0.0, Complex::norm_sqr) * self.scale;

        // Each band adds up what's in the bins it covers, and the share of those it covers in
        // part. So a band narrower than a bin, low down, takes its share of that bin.
        let mut decibels = [SILENT_DB; BANDS];
        for (k, db) in decibels.iter_mut().enumerate() {
            let (from, to) = (self.edges[k] + 0.5, self.edges[k + 1] + 0.5);
            let mut sum = 0.0;
            let mut bin = from.floor();
            while bin < to {
                let covered = (bin + 1.0).min(to) - bin.max(from);
                sum += power(bin as usize) * covered;
                bin += 1.0;
            }
            *db = 10.0 * sum.max(1e-12).log10() + self.lifts[k];
        }
        let top = decibels.iter().copied().fold(f32::MIN, f32::max);
        self.loudest = self.loudest.max(top);
        let floor = self.loudest - RANGE_DB;
        let bands = decibels.map(|db| ((db - floor) / RANGE_DB * 255.0).clamp(0.0, 255.0) as u8);
        Some(Spectrum { frame, bands })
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

    fn hear(samples: &[f32]) -> Heard {
        let mut listener = Listener::new(RATE);
        let mut heard = Heard::default();
        // In pieces, as the player sends it.
        for (k, piece) in samples.chunks(4410 * 2).enumerate() {
            listener.hear(piece, (k * 4410) as u64, &mut heard);
        }
        heard
    }

    fn beats(samples: &[f32]) -> Vec<Beat> {
        hear(samples).beats
    }

    /// Seconds of a sine at that pitch, in stereo.
    fn tone(seconds: f32, hz: f32) -> Vec<f32> {
        (0..(seconds * RATE as f32) as usize)
            .flat_map(|i| {
                let sample = (i as f32 / RATE as f32 * 2.0 * std::f32::consts::PI * hz).sin() * 0.3;
                [sample, sample]
            })
            .collect()
    }

    /// The band that's loudest at the end of it, and how loud the others are.
    fn loudest(samples: &[f32]) -> (usize, [u8; BANDS]) {
        let last = *hear(samples).spectra.last().expect("measured");
        let top = (0..BANDS).max_by_key(|k| last.bands[*k]).expect("bands");
        (top, last.bands)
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
    fn a_low_note_shows_low_and_a_high_one_high() {
        let (low, bands) = loudest(&tone(1.0, 60.0));
        assert!(low <= 3, "60 Hz in band {low}: {bands:?}");
        assert_eq!(bands[low], 255);
        // The rest falls away, well before the treble.
        assert!(bands[BANDS / 2..].iter().all(|band| *band < 40), "{bands:?}");

        let (high, bands) = loudest(&tone(1.0, 5000.0));
        assert!((22..=27).contains(&high), "5 kHz in band {high}: {bands:?}");
        assert!(bands[..BANDS / 2].iter().all(|band| *band < 40), "{bands:?}");
    }

    #[test]
    fn silence_shows_nothing() {
        let heard = hear(&vec![0.0; RATE as usize * 2]);
        assert!(!heard.spectra.is_empty());
        assert!(heard.spectra.iter().all(|spectrum| spectrum.bands == [0; BANDS]));
    }

    #[test]
    fn a_spectrum_is_measured_about_every_hop_in_order() {
        let spectra = hear(&tone(2.0, 440.0)).spectra;
        // 86 a second, after the first moment.
        assert!((166..=172).contains(&spectra.len()), "{}", spectra.len());
        assert!(spectra.windows(2).all(|pair| pair[0].frame < pair[1].frame));
    }

    #[test]
    fn nothing_is_due_without_a_device_or_while_paused() {
        let pulse = Pulse::default();
        let mut heard = Heard {
            beats: vec![Beat { frame: 10, strength: 1.0 }],
            spectra: vec![Spectrum { frame: 10, bands: [9; BANDS] }],
        };
        pulse.add(&mut heard);
        assert!(heard.beats.is_empty() && heard.spectra.is_empty());
        assert_eq!(pulse.due(Duration::from_secs(1)), (vec![], vec![]));
        pulse.set_paused(true);
        assert_eq!(pulse.due(Duration::from_secs(1)), (vec![], vec![]));
    }
}
