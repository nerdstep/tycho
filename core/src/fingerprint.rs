//! What a track is recognized by, so its history survives moving and retagging the file.

use std::{
    fs::File,
    io::{Read, Seek, SeekFrom},
    path::Path,
};

use anyhow::Result;
use sha2::{Digest, Sha256};

use crate::source::Source;

/// Enough audio to tell tracks apart, without reading whole files.
const BYTES: usize = 256 * 1024;

/// A hash of the first audio in the file, without its tags.
pub fn fingerprint(path: &Path) -> Result<Vec<u8>> {
    let is_mp3 = path.extension().is_some_and(|e| e.eq_ignore_ascii_case("mp3"));
    let audio = if is_mp3 { mp3_audio(&mut File::open(path)?)? } else { packets(path)? };
    anyhow::ensure!(!audio.is_empty(), "there's no audio in it");
    Ok(Sha256::digest(&audio).to_vec())
}

/// An MP3 is bare audio between its tags, so it can be read as it is. That's faster, and works
/// for damaged files too.
fn mp3_audio(file: &mut (impl Read + Seek)) -> Result<Vec<u8>> {
    let mut start = 0;
    loop {
        file.seek(SeekFrom::Start(start))?;
        let mut header = Vec::new();
        file.by_ref().take(10).read_to_end(&mut header)?;
        match id3v2_len(&header) {
            Some(len) => start += len,
            None => break,
        }
    }
    file.seek(SeekFrom::Start(start))?;
    let mut audio = Vec::new();
    file.by_ref().take(BYTES as u64).read_to_end(&mut audio)?;
    if audio.len() < BYTES {
        // So short that the tags at the end were read too.
        if let Some(tag) = audio.windows(8).position(|w| w == b"APETAGEX") {
            audio.truncate(tag);
        }
        if audio.len() >= 128 && audio[audio.len() - 128..].starts_with(b"TAG") {
            audio.truncate(audio.len() - 128);
        }
    }
    Ok(audio)
}

/// The length of the ID3v2 tag that starts with this header.
fn id3v2_len(header: &[u8]) -> Option<u64> {
    let &[b'I', b'D', b'3', _, _, flags, a, b, c, d] = header else { return None };
    let size = [a, b, c, d].iter().fold(0, |size, byte| size << 7 | u64::from(byte & 0x7f));
    let footer = if flags & 0x10 != 0 { 10 } else { 0 };
    Some(10 + size + footer)
}

/// Other formats mix tags and audio, so their audio packets are taken out first.
fn packets(path: &Path) -> Result<Vec<u8>> {
    let mut source = Source::open(path)?;
    let mut audio = Vec::with_capacity(BYTES);
    while audio.len() < BYTES {
        let Some(packet) = source.next_packet()? else { break };
        audio.extend_from_slice(&packet.data);
    }
    Ok(audio)
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use super::*;

    fn id3v2(content: usize) -> Vec<u8> {
        let size = [(content >> 7) as u8 & 0x7f, content as u8 & 0x7f];
        let mut tag = vec![b'I', b'D', b'3', 3, 0, 0, 0, 0, size[0], size[1]];
        tag.resize(10 + content, 1);
        tag
    }

    fn audio_of(file: Vec<u8>) -> Vec<u8> {
        mp3_audio(&mut Cursor::new(file)).unwrap()
    }

    #[test]
    fn tags_are_left_out() {
        let audio: Vec<u8> = (0..50_000).map(|i| (i % 251) as u8).collect();
        let mut id3v1 = b"TAG".to_vec();
        id3v1.resize(128, 0);

        assert_eq!(audio_of(audio.clone()), audio);
        assert_eq!(audio_of([id3v2(300), audio.clone()].concat()), audio);
        assert_eq!(audio_of([id3v2(5), id3v2(9000), audio.clone(), id3v1].concat()), audio);
        let ape = b"APETAGEX and what follows".to_vec();
        assert_eq!(audio_of([audio.clone(), ape].concat()), audio);
    }

    #[test]
    fn only_the_start_is_read() {
        assert_eq!(audio_of(vec![7; BYTES * 2]).len(), BYTES);
    }

    #[test]
    fn an_empty_file_has_no_audio() {
        assert!(audio_of(Vec::new()).is_empty());
        assert!(audio_of(id3v2(100)).is_empty());
    }
}
