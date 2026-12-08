//! Getting decoded audio to the speakers.
//!
//! The player fills a buffer ahead of time, and the sound device empties it from a thread of its
//! own, which must never wait for anything.

use std::{
    sync::{
        Arc, OnceLock,
        atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering::Relaxed},
    },
    time::{Duration, Instant},
};

use anyhow::{Context, Result};
use cpal::{
    BufferSize, ErrorKind, StreamConfig,
    traits::{DeviceTrait, HostTrait, StreamTrait},
};
use rtrb::{Consumer, Producer, RingBuffer};

use super::pulse::Until;

const CHANNELS: usize = 2;
/// Enough to get through a busy moment, and to let the player rest in between.
const SECONDS: usize = 2;

pub trait Device {
    fn play(&self) -> Result<()>;
    fn pause(&self) -> Result<()>;
}

/// Opens a device for a sample rate. It starts out paused.
pub type Open = Box<dyn FnMut(u32, Feed) -> Result<Box<dyn Device>> + Send>;

/// What both sides know. Everything is counted in frames, so one sample for each channel.
#[derive(Default)]
struct Shared {
    /// Taken out of the buffer, whether it was played or dropped.
    taken: AtomicU64,
    played: AtomicU64,
    /// Everything before this is to be dropped instead of played.
    drop_until: AtomicU64,
    /// An `f32`.
    gain: AtomicU32,
    /// Whether the buffer should have enough in it.
    steady: AtomicBool,
    /// How often it didn't.
    gaps: AtomicU64,
    broken: AtomicBool,
    /// The first frame the device was last given, and when that's heard, in nanoseconds of
    /// [`clock_now`]. Zero until it's given any.
    heard_from: AtomicU64,
    heard_at: AtomicU64,
}

/// Nanoseconds since Tycho first asked, never zero.
fn clock_now(at: Instant) -> u64 {
    static START: OnceLock<Instant> = OnceLock::new();
    let start = *START.get_or_init(Instant::now);
    (at.saturating_duration_since(start).as_nanos() as u64).max(1)
}

/// The device's side.
pub struct Feed {
    buffer: Consumer<f32>,
    shared: Arc<Shared>,
}

impl Feed {
    /// Fills `out` with what's next, or silence. It starts to be heard `ahead` from now, as the
    /// device says.
    pub fn fill(&mut self, out: &mut [f32], ahead: Duration) {
        let shared = &self.shared;
        let mut taken = shared.taken.load(Relaxed);
        let ready = (self.buffer.slots() / CHANNELS) as u64;

        let dropped = shared.drop_until.load(Relaxed).saturating_sub(taken).min(ready);
        if let Ok(chunk) = self.buffer.read_chunk(dropped as usize * CHANNELS) {
            chunk.commit_all();
            taken += dropped;
        }

        let wanted = out.len() / CHANNELS;
        let frames = wanted.min((ready - dropped) as usize);
        let gain = f32::from_bits(shared.gain.load(Relaxed));
        let (audio, silence) = out.split_at_mut(frames * CHANNELS);
        if let Ok(chunk) = self.buffer.read_chunk(audio.len()) {
            let (a, b) = chunk.as_slices();
            for (out, sample) in audio.iter_mut().zip(a.iter().chain(b)) {
                *out = sample * gain;
            }
            chunk.commit_all();
        }
        silence.fill(0.0);

        if frames > 0 {
            shared.heard_from.store(taken, Relaxed);
            shared.heard_at.store(clock_now(Instant::now() + ahead), Relaxed);
        }
        if frames < wanted && dropped == 0 && shared.steady.load(Relaxed) {
            shared.gaps.fetch_add(1, Relaxed);
        }
        shared.played.fetch_add(frames as u64, Relaxed);
        shared.taken.store(taken + frames as u64, Relaxed);
    }

    /// For reporting trouble while `fill` is in use elsewhere.
    pub fn breaker(&self) -> Breaker {
        Breaker(self.shared.clone())
    }
}

pub struct Breaker(Arc<Shared>);

impl Breaker {
    /// The device can't go on and has to be opened again.
    pub fn broke(&self) {
        self.0.broken.store(true, Relaxed);
    }
}

/// The player's side.
pub struct Output {
    device: Box<dyn Device>,
    buffer: Producer<f32>,
    shared: Arc<Shared>,
    rate: u32,
    /// Put into the buffer so far.
    written: u64,
}

impl Output {
    pub fn open(open: &mut Open, rate: u32, volume: f32) -> Result<Self> {
        let (buffer, consumer) = RingBuffer::new(rate as usize * CHANNELS * SECONDS);
        let shared = Arc::new(Shared::default());
        let device = open(rate, Feed { buffer: consumer, shared: shared.clone() })?;
        let output = Self { device, buffer, shared, rate, written: 0 };
        output.set_volume(volume);
        Ok(output)
    }

    pub fn play(&self) -> Result<()> {
        self.device.play()
    }

    pub fn pause(&self) -> Result<()> {
        self.device.pause()
    }

    pub fn rate(&self) -> u32 {
        self.rate
    }

    /// From 0 to 1. Loudness isn't linear, so the middle would otherwise be too loud.
    pub fn set_volume(&self, volume: f32) {
        self.shared.gain.store((volume * volume).to_bits(), Relaxed);
    }

    /// Takes as many whole frames as there's room for, and returns how many samples that was.
    pub fn write(&mut self, samples: &[f32]) -> usize {
        let len = samples.len().min(self.buffer.slots()) / CHANNELS * CHANNELS;
        match self.buffer.push_entire_slice(&samples[..len]) {
            Ok(()) => {
                self.written += (len / CHANNELS) as u64;
                len
            }
            Err(_) => 0,
        }
    }

    /// Drops what's in the buffer, to go on with something else right away.
    pub fn drop_rest(&self) {
        self.shared.drop_until.store(self.written, Relaxed);
    }

    pub fn written(&self) -> u64 {
        self.written
    }

    pub fn taken(&self) -> u64 {
        self.shared.taken.load(Relaxed)
    }

    pub fn played(&self) -> u64 {
        self.shared.played.load(Relaxed)
    }

    pub fn set_steady(&self, steady: bool) {
        self.shared.steady.store(steady, Relaxed);
    }

    pub fn gaps(&self) -> u64 {
        self.shared.gaps.load(Relaxed)
    }

    pub fn is_broken(&self) -> bool {
        self.shared.broken.load(Relaxed)
    }

    /// When what's put into the buffer is heard.
    pub fn clock(&self) -> Clock {
        Clock { shared: self.shared.clone(), rate: self.rate }
    }
}

/// Says when a frame put into an output is heard.
pub(crate) struct Clock {
    shared: Arc<Shared>,
    rate: u32,
}

impl Clock {
    /// When a frame is heard, from what the device was last given, if it was given anything.
    pub fn until(&self, frame: u64) -> Option<Until> {
        let at = self.stamp().filter(|at| *at > 0)?;
        let from = self.shared.heard_from.load(Relaxed);
        let offset = (i128::from(frame) - i128::from(from)) * 1_000_000_000 / i128::from(self.rate);
        let until = i128::from(at) + offset - i128::from(clock_now(Instant::now()));
        let nanos = |n: i128| Duration::from_nanos(u64::try_from(n).unwrap_or(u64::MAX));
        Some(if until >= 0 { Until::In(nanos(until)) } else { Until::Ago(nanos(-until)) })
    }

    /// Changes each time the device is given more.
    pub fn stamp(&self) -> Option<u64> {
        Some(self.shared.heard_at.load(Relaxed))
    }
}

/// Plays through whatever Windows plays through, and follows it when that changes. Windows also
/// converts the sample rate and the channels.
pub fn speakers() -> Open {
    Box::new(|rate, mut feed| {
        let device = cpal::default_host().default_output_device().context("no sound device")?;
        let config = StreamConfig {
            channels: CHANNELS as u16,
            sample_rate: rate,
            buffer_size: BufferSize::Default,
        };
        let breaker = feed.breaker();
        let stream = device.build_output_stream(
            config,
            move |out: &mut [f32], info: &cpal::OutputCallbackInfo| {
                let when = info.timestamp();
                feed.fill(out, when.playback.duration_since(when.callback));
            },
            move |e| match e.kind() {
                // It goes on by itself.
                ErrorKind::DeviceChanged | ErrorKind::Xrun | ErrorKind::RealtimeDenied => {}
                _ => breaker.broke(),
            },
            None,
        )?;
        Ok(Box::new(Speakers(stream)))
    })
}

struct Speakers(cpal::Stream);

impl Device for Speakers {
    fn play(&self) -> Result<()> {
        Ok(self.0.play()?)
    }

    fn pause(&self) -> Result<()> {
        Ok(self.0.pause()?)
    }
}
