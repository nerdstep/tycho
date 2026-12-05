//! A music file being decoded.

use std::{
    fs::File,
    path::{Path, PathBuf},
};

use anyhow::{Context, Result, anyhow, bail};
use symphonia::core::{
    codecs::audio::{AudioDecoder, AudioDecoderOptions},
    errors::Error,
    formats::{FormatOptions, FormatReader, SeekMode, SeekTo, TrackType, probe::Hint},
    io::MediaSourceStream,
    meta::MetadataOptions,
    packet::Packet,
    units::{Time, TimeBase},
};

/// More damaged packets than this in a row, and the rest isn't worth trying.
const MAX_DAMAGED: u32 = 100;

pub struct Source {
    path: PathBuf,
    format: Box<dyn FormatReader>,
    decoder: Box<dyn AudioDecoder>,
    track: u32,
    time_base: TimeBase,
    rate: u32,
    /// As decoded, with however many channels the file has.
    decoded: Vec<f32>,
}

impl Source {
    pub fn open(path: &Path) -> Result<Self> {
        let file = File::open(path)?;
        let mut hint = Hint::new();
        if let Some(extension) = path.extension().and_then(|e| e.to_str()) {
            hint.with_extension(extension);
        }
        let stream = MediaSourceStream::new(Box::new(file), Default::default());
        let (format, metadata) = (FormatOptions::default(), MetadataOptions::default());
        // What it says about that isn't for people.
        let format = symphonia::default::get_probe()
            .probe(&hint, stream, format, metadata)
            .map_err(|_| anyhow!("it’s damaged, or not a kind of file that Tycho can play"))?;
        let track = format.default_track(TrackType::Audio).context("there's no audio in it")?;
        let params =
            track.codec_params.as_ref().and_then(|p| p.audio()).context("unknown codec")?;
        let rate = params.sample_rate.context("unknown sample rate")?;
        let time_base =
            track.time_base.or(TimeBase::try_from_recip(rate)).context("no time base")?;
        let decoder = symphonia::default::get_codecs()
            .make_audio_decoder(params, &AudioDecoderOptions::default())?;
        Ok(Self {
            path: path.to_owned(),
            track: track.id,
            decoder,
            time_base,
            rate,
            decoded: Vec::new(),
            format,
        })
    }

    pub fn rate(&self) -> u32 {
        self.rate
    }

    /// The next piece of the file, still encoded. `None` at the end.
    pub(crate) fn next_packet(&mut self) -> Result<Option<Packet>> {
        loop {
            match self.format.next_packet() {
                Ok(Some(packet)) if packet.track_id == self.track => return Ok(Some(packet)),
                Ok(Some(_)) => {}
                Ok(None) => return Ok(None),
                // A file that was cut off still plays up to there.
                Err(Error::IoError(e)) if e.kind() == std::io::ErrorKind::UnexpectedEof => {
                    return Ok(None);
                }
                // Another stream follows in the same file, such as a chained Ogg.
                Err(Error::ResetRequired) => return Ok(None),
                Err(e) => return Err(e.into()),
            }
        }
    }

    /// Decodes the next samples into `stereo`, interleaved, replacing what was in it. `false` at
    /// the end.
    pub fn read(&mut self, stereo: &mut Vec<f32>) -> Result<bool> {
        stereo.clear();
        let mut damaged = 0;
        while stereo.is_empty() {
            let Some(packet) = self.next_packet()? else { return Ok(false) };
            let audio = match self.decoder.decode(&packet) {
                Ok(audio) => audio,
                // Expected right after a seek, and no reason to stop otherwise either.
                Err(Error::DecodeError(_) | Error::IoError(_)) => {
                    damaged += 1;
                    if damaged > MAX_DAMAGED {
                        bail!("too much of it is damaged");
                    }
                    continue;
                }
                Err(e) => return Err(e.into()),
            };
            let channels = audio.num_planes();
            audio.copy_to_vec_interleaved(&mut self.decoded);
            match channels {
                0 => {}
                1 => stereo.extend(self.decoded.iter().flat_map(|&s| [s, s])),
                2 => stereo.extend_from_slice(&self.decoded),
                // Front left and right come first.
                _ => stereo.extend(self.decoded.chunks_exact(channels).flat_map(|f| [f[0], f[1]])),
            }
        }
        Ok(true)
    }

    /// Continues from about there. Returns where exactly.
    pub fn seek(&mut self, to_ms: u64) -> Result<u64> {
        let to = SeekTo::Time { time: Time::from_millis_u64(to_ms), track_id: Some(self.track) };
        match self.format.seek(SeekMode::Accurate, to) {
            Ok(seeked) => {
                self.decoder.reset();
                let time = self.time_base.calc_time_saturating(seeked.actual_ts);
                Ok(time.as_millis().max(0) as u64)
            }
            // Some files are damaged in ways that only matter for this.
            Err(_) => self.decode_to(to_ms),
        }
    }

    /// The slow way to get somewhere: from the start, through everything before it.
    fn decode_to(&mut self, to_ms: u64) -> Result<u64> {
        *self = Self::open(&self.path)?;
        let target = to_ms * u64::from(self.rate) / 1000;
        let (mut frames, mut stereo) = (0, Vec::new());
        while frames < target {
            if !self.read(&mut stereo)? {
                bail!("it ends before that");
            }
            frames += stereo.len() as u64 / 2;
        }
        Ok(frames * 1000 / u64::from(self.rate))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::player::tests::wav;

    #[test]
    fn both_ways_of_seeking_arrive() {
        let folder = tempfile::tempdir().unwrap();
        let item = wav(folder.path(), 1000, 10_000, 8000);
        let mut source = Source::open(&item.path).unwrap();
        for ms in [source.seek(6000).unwrap(), source.decode_to(6000).unwrap()] {
            assert!(ms.abs_diff(6000) <= 200, "{ms}");
        }
        assert!(source.decode_to(11_000).is_err());
    }
}
