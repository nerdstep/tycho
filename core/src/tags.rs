//! What a file says about itself.

use std::path::Path;

use anyhow::Result;
use lofty::{
    config::ParseOptions,
    file::{AudioFile, TaggedFileExt},
    probe::Probe,
    tag::{Accessor, ItemKey, Tag},
};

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

/// The year a date starts with, if it can be one.
fn year(date: &str) -> Option<u16> {
    date.get(..4)?.parse().ok().filter(|year| (1900..2100).contains(year))
}

#[cfg(test)]
mod tests {
    use super::year;

    #[test]
    fn years_come_from_dates() {
        assert_eq!(year("1994"), Some(1994));
        assert_eq!(year("1994-03-08"), Some(1994));
        assert_eq!(year("0"), None);
        assert_eq!(year("0000"), None);
        assert_eq!(year("März"), None);
    }
}
