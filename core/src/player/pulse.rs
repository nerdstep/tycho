//! The spectrum of what's playing, for the star field to pulse with.
//!
//! The player listens to the music as it goes into the sound device's buffer, up to two seconds
//! before it's heard, and measures how loud it is from the lowest notes to the highest, in bands.
//! Each measurement is kept by its place in what was sent to the device, which then says when that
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

/// How often the music is measured: about 86 times a second, every 11.6 ms at 44.1 kHz.
const HOPS_A_SECOND: usize = 86;
/// How loud the music has to be at all, as a mean square: about -50 dB.
const QUIETEST: f32 = 1e-5;
/// A spectrum that should have been heard this long ago is dropped instead of shown late.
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

/// The spectrum of what's playing, shared by the player and whoever pulses with it.
#[derive(Default)]
pub struct Pulse {
    /// Whether anyone wants it. Without, the music isn't listened to at all.
    wanted: AtomicBool,
    state: Mutex<State>,
}

#[derive(Default)]
struct State {
    spectra: VecDeque<Spectrum>,
    clock: Option<Clock>,
    paused: bool,
    /// What the clock said before playing went on again. Until it says something new, it can't
    /// be trusted, as it's about the moment playing stopped.
    stale: Option<u64>,
}

impl Pulse {
    /// Starts or stops listening. What's heard in the next moment is already in the buffer, so
    /// the spectrum starts a little after.
    pub fn want(&self, wanted: bool) {
        self.wanted.store(wanted, Relaxed);
        if !wanted {
            self.state().spectra.clear();
        }
    }

    pub(crate) fn is_wanted(&self) -> bool {
        self.wanted.load(Relaxed)
    }

    /// The spectra that will be heard within that long, in order. They're taken, so each is only
    /// given once. Those that were missed are dropped.
    pub fn due(&self, within: Duration) -> Vec<Levels> {
        let mut state = self.state();
        let State { spectra, clock, paused, stale } = &mut *state;
        let mut due = Vec::new();
        let Some(clock) = clock.as_ref().filter(|_| !*paused) else { return due };
        if stale.is_some() && clock.stamp() == *stale {
            return due;
        }
        while let Some(spectrum) = spectra.front() {
            // Not heard yet, or not even started.
            let Some(until) = clock.until(spectrum.frame) else { break };
            let after = match until {
                Until::Ago(ago) if ago > LATE => None,
                Until::Ago(_) => Some(Duration::ZERO),
                Until::In(after) if after <= within => Some(after),
                Until::In(_) => break,
            };
            if let Some(after) = after {
                due.push(Levels { after, bands: spectrum.bands });
            }
            spectra.pop_front();
        }
        due
    }

    pub(crate) fn add(&self, spectra: impl IntoIterator<Item = Spectrum>) {
        self.state().spectra.extend(spectra);
    }

    /// What's sent to the device now, if there's a device. What was measured before is gone.
    pub(crate) fn set_clock(&self, clock: Option<Clock>) {
        let mut state = self.state();
        state.spectra.clear();
        state.clock = clock;
    }

    /// What was sent to the device won't be heard after all, as after a jump.
    pub(crate) fn clear(&self) {
        let mut state = self.state();
        state.spectra.clear();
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

/// Measures how loud each band of the spectrum is, over the last moment of what's sent to the
/// device, for one sample rate.
pub(crate) struct Listener {
    /// Frames between measurements, how many have been heard since the last, and how loud they
    /// were, as a sum of squares.
    hop: usize,
    filled: usize,
    loud: f32,
    fft: Arc<dyn Fft<f32>>,
    /// The last of the music, round and round, and where the next goes.
    recent: Vec<f32>,
    at: usize,
    /// How much has been heard since starting, until it's enough to measure.
    heard: u64,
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
    /// The loudest band lately, in decibels, and how much that falls each measurement.
    loudest: f32,
    settles: f32,
}

impl Listener {
    pub fn new(rate: u32) -> Self {
        let rate_f = rate as f32;
        let hop = (rate as usize / HOPS_A_SECOND).max(64);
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
            hop,
            filled: 0,
            loud: 0.0,
            scratch: vec![Complex::default(); fft.get_inplace_scratch_len()],
            fft,
            recent: vec![0.0; size],
            at: 0,
            heard: 0,
            window,
            buffer: vec![Complex::default(); size],
            edges,
            lifts,
            scale: 4.0 / (sum * sum),
            loudest: SILENT_DB + RANGE_DB,
            settles: SETTLES_DB * hop as f32 / rate_f,
        }
    }

    /// Listens to interleaved stereo starting at that frame, and adds what's measured in it.
    pub fn hear(&mut self, samples: &[f32], frame: u64, spectra: &mut Vec<Spectrum>) {
        for (i, pair) in samples.as_chunks::<2>().0.iter().enumerate() {
            let mono = (pair[0] + pair[1]) * 0.5;
            self.recent[self.at] = mono;
            self.at = (self.at + 1) % self.recent.len();
            self.heard += 1;
            self.loud += mono * mono;
            self.filled += 1;
            if self.filled == self.hop {
                // The frame after this one.
                spectra.extend(self.measure(frame + i as u64 + 1));
            }
        }
    }

    /// The spectrum of the music up to `end`, the frame after the last one heard. None until
    /// there's enough music to measure.
    fn measure(&mut self, end: u64) -> Option<Spectrum> {
        let quiet = self.loud / self.filled as f32 <= QUIETEST;
        (self.loud, self.filled) = (0.0, 0);
        let size = self.recent.len();
        if self.heard < size as u64 {
            return None;
        }
        // Heard most in the middle of what's measured.
        let frame = end - size as u64 / 2;
        self.loudest = (self.loudest - self.settles).max(SILENT_DB + RANGE_DB);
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
        // Rounded, as the loudest band can come out a hair under its own top, and differently on
        // each processor.
        let bands =
            decibels.map(|db| ((db - floor) / RANGE_DB * 255.0).round().clamp(0.0, 255.0) as u8);
        Some(Spectrum { frame, bands })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: u32 = 44_100;

    fn hear(samples: &[f32]) -> Vec<Spectrum> {
        let mut listener = Listener::new(RATE);
        let mut spectra = Vec::new();
        // In pieces, as the player sends it.
        for (k, piece) in samples.chunks(4410 * 2).enumerate() {
            listener.hear(piece, (k * 4410) as u64, &mut spectra);
        }
        spectra
    }

    /// Seconds of stereo, each sample from its time.
    fn sound(seconds: f32, at: impl Fn(f32) -> f32) -> Vec<f32> {
        (0..(seconds * RATE as f32) as usize)
            .flat_map(|i| {
                let sample = at(i as f32 / RATE as f32);
                [sample, sample]
            })
            .collect()
    }

    fn tone(seconds: f32, hz: f32) -> Vec<f32> {
        sound(seconds, |t| (t * 2.0 * std::f32::consts::PI * hz).sin() * 0.3)
    }

    /// The band that's loudest at the end of it, and how loud the others are.
    fn loudest(samples: &[f32]) -> (usize, [u8; BANDS]) {
        let last = *hear(samples).last().expect("measured");
        let top = (0..BANDS).max_by_key(|k| last.bands[*k]).expect("bands");
        (top, last.bands)
    }

    #[test]
    fn a_low_note_shows_low_and_a_high_one_high() {
        let (low, bands) = loudest(&tone(1.0, 60.0));
        assert!(low <= 3, "60 Hz in band {low}: {bands:?}");
        assert!(bands[low] >= 250, "{bands:?}");
        // The rest falls away, well before the treble.
        assert!(bands[BANDS / 2..].iter().all(|band| *band < 40), "{bands:?}");

        let (high, bands) = loudest(&tone(1.0, 5000.0));
        assert!((22..=27).contains(&high), "5 kHz in band {high}: {bands:?}");
        assert!(bands[..BANDS / 2].iter().all(|band| *band < 40), "{bands:?}");
    }

    #[test]
    fn the_bass_rises_where_a_kick_drum_hits() {
        // A kick every half second over a quiet high hum.
        let spectra = hear(&sound(4.0, |t| {
            let since = t % 0.5;
            let kick = (since * 2.0 * std::f32::consts::PI * 55.0).sin() * (-since * 18.0).exp();
            0.8 * kick + 0.05 * (t * 2.0 * std::f32::consts::PI * 880.0).sin()
        }));
        let bass = |spectrum: &Spectrum| spectrum.bands[..6].iter().copied().max().unwrap_or(0);
        // After the first kick, the bass is loudest within a measurement of each, and low
        // between them.
        let half = RATE as u64 / 2;
        for kick in 2..8 {
            let near = |spectrum: &&Spectrum| spectrum.frame.abs_diff(kick * half) < half / 5;
            let between =
                |spectrum: &&Spectrum| spectrum.frame.abs_diff(kick * half + half / 2) < half / 10;
            let hit = spectra.iter().filter(near).map(bass).max().unwrap_or(0);
            let rest = spectra.iter().filter(between).map(bass).max().unwrap_or(255);
            assert!(hit > 220 && rest < 120, "kick {kick}: {hit} then {rest}");
        }
    }

    #[test]
    fn silence_shows_nothing() {
        let spectra = hear(&vec![0.0; RATE as usize * 2]);
        assert!(!spectra.is_empty());
        assert!(spectra.iter().all(|spectrum| spectrum.bands == [0; BANDS]));
    }

    #[test]
    fn a_spectrum_is_measured_about_every_hop_in_order() {
        let spectra = hear(&tone(2.0, 440.0));
        // 86 a second, after the first moment.
        assert!((166..=172).contains(&spectra.len()), "{}", spectra.len());
        assert!(spectra.windows(2).all(|pair| pair[0].frame < pair[1].frame));
    }

    #[test]
    fn nothing_is_due_without_a_device_or_while_paused() {
        let pulse = Pulse::default();
        pulse.add([Spectrum { frame: 10, bands: [9; BANDS] }]);
        assert!(pulse.due(Duration::from_secs(1)).is_empty());
        pulse.set_paused(true);
        assert!(pulse.due(Duration::from_secs(1)).is_empty());
    }
}
