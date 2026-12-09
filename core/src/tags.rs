//! What a file says about itself.

use std::{fs, path::Path};

use anyhow::{Context, Result, ensure};
use lofty::{
    config::{ParseOptions, WriteOptions},
    file::{AudioFile, TaggedFileExt},
    picture::{Picture, PictureType},
    probe::Probe,
    tag::{
        Accessor, ItemKey, Tag, TagItem, TagType,
        items::{Timestamp, UNKNOWN_LANGUAGE},
    },
};

use crate::{fingerprint::fingerprint, tidy::Field};

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Tags {
    pub title: Option<String>,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub album_artist: Option<String>,
    pub genre: Option<String>,
    pub year: Option<u16>,
    pub disc: Option<u32>,
    pub number: Option<u32>,
    pub duration_ms: u64,
}

pub fn read(path: &Path) -> Result<Tags> {
    let options = ParseOptions::new().read_cover_art(false);
    let file = Probe::open(path)?.options(options).guess_file_type()?.read()?;
    // The main kind of tag first, then older ones for what it leaves out.
    let mut tags: Vec<&Tag> = file.primary_tag().into_iter().collect();
    tags.extend(
        file.tags().iter().filter(|t| Some(t.tag_type()) != file.primary_tag().map(Tag::tag_type)),
    );

    let text = |key: ItemKey| {
        tags.iter()
            .filter_map(|tag| tag.get_string(key))
            .map(str::trim)
            .find(|text| !text.is_empty())
            .map(str::to_owned)
    };
    Ok(Tags {
        title: text(ItemKey::TrackTitle),
        artist: text(ItemKey::TrackArtist),
        album: text(ItemKey::AlbumTitle),
        album_artist: text(ItemKey::AlbumArtist),
        genre: tags
            .iter()
            .filter_map(|tag| tag.genre())
            .map(|genre| genre.trim().to_owned())
            .find(|genre| !genre.is_empty()),
        year: [ItemKey::RecordingDate, ItemKey::Year, ItemKey::ReleaseDate]
            .into_iter()
            .filter_map(text)
            .find_map(|date| year(&date)),
        disc: tags.iter().find_map(|tag| tag.disk()).filter(|disc| *disc > 0),
        number: tags.iter().find_map(|tag| tag.track()).filter(|number| *number > 0),
        duration_ms: file.properties().duration().as_millis() as u64,
    })
}

/// Writes fixes into a file: each tag set to a value, or taken away. Every kind of tag in the
/// file gets them, so an older one can't still show the old value. If the audio comes out any
/// different, or writing fails halfway, the file is put back as it was.
pub fn write(path: &Path, changes: &[(Field, Option<&str>)]) -> Result<()> {
    let original = fs::read(path).context("reading it failed")?;
    let before = fingerprint(path)?;
    let written = write_tags(path, changes).and_then(|()| {
        let after = fingerprint(path)?;
        ensure!(after == before, "its audio came out different, so it was put back");
        Ok(())
    });
    if let Err(e) = written {
        fs::write(path, &original).context("putting it back failed")?;
        return Err(e);
    }
    Ok(())
}

fn write_tags(path: &Path, changes: &[(Field, Option<&str>)]) -> Result<()> {
    // Pictures too, or they'd be lost when the tags are written back.
    let mut file = Probe::open(path)?.guess_file_type()?.read()?;
    let primary = file.primary_tag_type();
    if file.tag(primary).is_none() {
        file.insert_tag(Tag::new(primary));
    }
    let kinds: Vec<TagType> = file.tags().iter().map(Tag::tag_type).collect();
    for kind in kinds {
        let Some(tag) = file.tag_mut(kind) else { continue };
        mend_languages(tag);
        let is_primary = kind == primary;
        for (field, value) in changes {
            // An older kind of tag only gets what it has already, so it doesn't contradict.
            if is_primary || has(tag, *field) {
                set(tag, *field, *value)?;
            }
        }
    }
    file.save_to_path(path, WriteOptions::default()).context("writing its tags failed")?;
    Ok(())
}

/// Some taggers write a comment or lyrics in a language that isn't one, such as three empty
/// bytes. That can be read, but not written back, so the file couldn't take any fix. It's said
/// to be in an unknown language instead, as ID3 has a code for, and its text stays as it was.
fn mend_languages(tag: &mut Tag) {
    for key in [ItemKey::Comment, ItemKey::Lyrics] {
        let broken: Vec<TagItem> =
            tag.take_filter(key, |item| !item.lang().iter().all(u8::is_ascii_alphabetic)).collect();
        for mut item in broken {
            item.set_lang(UNKNOWN_LANGUAGE);
            tag.push(item);
        }
    }
}

fn has(tag: &Tag, field: Field) -> bool {
    match field {
        Field::Year => [ItemKey::RecordingDate, ItemKey::Year, ItemKey::ReleaseDate]
            .into_iter()
            .any(|key| tag.get_string(key).is_some()),
        Field::Number => tag.track().is_some(),
        Field::Cover => !tag.pictures().is_empty(),
        _ => key(field).is_some_and(|key| tag.get_string(key).is_some()),
    }
}

/// Where a text field is kept. A cover isn't text.
fn key(field: Field) -> Option<ItemKey> {
    Some(match field {
        Field::Title => ItemKey::TrackTitle,
        Field::Artist => ItemKey::TrackArtist,
        Field::AlbumArtist => ItemKey::AlbumArtist,
        Field::Album => ItemKey::AlbumTitle,
        Field::Genre => ItemKey::Genre,
        Field::Year => ItemKey::RecordingDate,
        Field::Number => ItemKey::TrackNumber,
        Field::Cover => return None,
    })
}

/// The front cover in a music file, as it's stored there, if it has one.
pub fn front_cover(path: &Path) -> Result<Option<Vec<u8>>> {
    let file = Probe::open(path)?.guess_file_type()?.read()?;
    let front = file.tags().iter().find_map(|tag| tag.get_picture_type(PictureType::CoverFront));
    Ok(front.map(|picture| picture.data().to_vec()))
}

fn set(tag: &mut Tag, field: Field, value: Option<&str>) -> Result<()> {
    match (field, value) {
        (Field::Year, Some(year)) => {
            let year: u16 = year.trim().parse().context("a year has to be a number")?;
            tag.remove_key(ItemKey::ReleaseDate);
            tag.set_date(Timestamp { year, ..Timestamp::default() });
        }
        (Field::Year, None) => {
            tag.remove_date();
            tag.remove_key(ItemKey::ReleaseDate);
        }
        (Field::Number, Some(number)) => {
            tag.set_track(number.trim().parse().context("a track number has to be a number")?);
        }
        (Field::Number, None) => tag.remove_track(),
        // The picture at that path becomes the front cover, or there's none.
        (Field::Cover, picture) => {
            tag.remove_picture_type(PictureType::CoverFront);
            if let Some(path) = picture {
                let mut file = fs::File::open(path).context("the cover is missing")?;
                let mut picture =
                    Picture::from_reader(&mut file).context("the cover isn't a picture")?;
                picture.set_pic_type(PictureType::CoverFront);
                tag.push_picture(picture);
            }
        }
        (field, Some(text)) => {
            if let Some(key) = key(field) {
                tag.insert_text(key, text.to_owned());
            }
        }
        (field, None) => {
            if let Some(key) = key(field) {
                tag.remove_key(key);
            }
        }
    }
    Ok(())
}

/// The year a date starts with, if it can be one.
fn year(date: &str) -> Option<u16> {
    date.get(..4)?.parse().ok().filter(|year| (1900..2100).contains(year))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A second of a tone, as a WAV file without tags.
    fn wav(path: &Path) {
        let samples: Vec<u8> = (0..44_100)
            .flat_map(|i| (((i as f32 * 0.06).sin() * 8000.0) as i16).to_le_bytes())
            .collect();
        let mut file = b"RIFF".to_vec();
        file.extend((36 + samples.len() as u32).to_le_bytes());
        file.extend(b"WAVEfmt ");
        file.extend(16u32.to_le_bytes());
        file.extend(1u16.to_le_bytes());
        file.extend(1u16.to_le_bytes());
        file.extend(44_100u32.to_le_bytes());
        file.extend(88_200u32.to_le_bytes());
        file.extend(2u16.to_le_bytes());
        file.extend(16u16.to_le_bytes());
        file.extend(b"data");
        file.extend((samples.len() as u32).to_le_bytes());
        file.extend(samples);
        fs::write(path, file).unwrap();
    }

    #[test]
    fn fixes_are_written_and_the_audio_stays() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("a.wav");
        wav(&path);
        let print = fingerprint(&path).unwrap();

        let changes = [
            (Field::Title, Some("Song")),
            (Field::Artist, Some("Someone")),
            (Field::Year, Some("1993")),
            (Field::Number, Some("4")),
        ];
        write(&path, &changes).unwrap();
        let tags = read(&path).unwrap();
        assert_eq!(tags.title.as_deref(), Some("Song"));
        assert_eq!(tags.artist.as_deref(), Some("Someone"));
        assert_eq!(tags.year, Some(1993));
        assert_eq!(tags.number, Some(4));
        assert_eq!(fingerprint(&path).unwrap(), print);

        // And taken away again.
        write(&path, &[(Field::Year, None), (Field::Title, None)]).unwrap();
        let tags = read(&path).unwrap();
        assert_eq!((tags.year, tags.title), (None, None));
        assert_eq!(tags.artist.as_deref(), Some("Someone"));
    }

    #[test]
    fn a_cover_is_written_and_taken_away_and_the_audio_stays() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("a.wav");
        wav(&path);
        let print = fingerprint(&path).unwrap();
        let cover = folder.path().join("cover.png");
        image::DynamicImage::new_rgb8(12, 10).save(&cover).unwrap();
        let cover_text = cover.to_string_lossy().into_owned();

        write(&path, &[(Field::Cover, Some(&cover_text)), (Field::Title, Some("Song"))]).unwrap();
        assert_eq!(front_cover(&path).unwrap(), Some(fs::read(&cover).unwrap()));
        assert_eq!(read(&path).unwrap().title.as_deref(), Some("Song"));
        assert_eq!(fingerprint(&path).unwrap(), print);

        write(&path, &[(Field::Cover, None)]).unwrap();
        assert_eq!(front_cover(&path).unwrap(), None);
        assert_eq!(read(&path).unwrap().title.as_deref(), Some("Song"));
    }

    #[test]
    fn a_file_that_cant_be_written_stays_as_it_was() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("a.wav");
        wav(&path);
        let before = fs::read(&path).unwrap();
        assert!(write(&path, &[(Field::Year, Some("not a year"))]).is_err());
        assert_eq!(fs::read(&path).unwrap(), before);
    }

    #[test]
    fn years_come_from_dates() {
        assert_eq!(year("1994"), Some(1994));
        assert_eq!(year("1994-03-08"), Some(1994));
        assert_eq!(year("0"), None);
        assert_eq!(year("0000"), None);
        assert_eq!(year("März"), None);
    }

    #[test]
    fn a_comment_in_no_language_is_mended_and_kept() {
        let mut tag = Tag::new(TagType::Id3v2);
        let mut comment = TagItem::new(
            ItemKey::Comment,
            lofty::tag::ItemValue::Text("Ripped by a friend".to_owned()),
        );
        comment.set_lang([0, 0, 0]);
        tag.push(comment);
        mend_languages(&mut tag);
        let comment = tag.get_items(ItemKey::Comment).next().unwrap();
        assert_eq!(comment.lang(), &UNKNOWN_LANGUAGE);
        assert_eq!(comment.value().text(), Some("Ripped by a friend"));
    }
}
