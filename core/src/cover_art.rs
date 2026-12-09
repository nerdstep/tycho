//! Front covers found online, for an album someone asks a larger cover for, or that has none:
//! from the Cover Art Archive, MusicBrainz's, and from Discogs for someone who gave Tycho a
//! token. Each is downloaded whole, so what it shows is what's saved, and how large it is known.

use std::{collections::HashMap, io::Cursor};

use anyhow::{Context, Result};
use image::{ImageFormat, ImageReader};
use serde::{Deserialize, Serialize};

use crate::lookup::{self, Known, Site};

const ARCHIVE: &str = "https://coverartarchive.org/release-group";
const DISCOGS: &str = "https://api.discogs.com";

/// A front cover a site has for an album.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Offered {
    pub site: Site,
    pub width: u32,
    pub height: u32,
    /// The picture, as it was downloaded.
    #[serde(skip)]
    pub picture: Vec<u8>,
    /// "jpg" or "png", as it's saved.
    #[serde(skip)]
    pub extension: &'static str,
}

#[derive(Deserialize)]
struct Archived {
    #[serde(default)]
    images: Vec<ArchivedImage>,
}

#[derive(Deserialize)]
struct ArchivedImage {
    #[serde(default)]
    front: bool,
    image: String,
    #[serde(default)]
    thumbnails: HashMap<String, String>,
}

/// The front cover the Cover Art Archive has for an album MusicBrainz knows, at most 1200 px, as
/// the largest it keeps can be many megabytes.
pub fn archive(known: &Known) -> Result<Option<Offered>> {
    let Some(group) = known.id.strip_prefix("release-group/") else { return Ok(None) };
    let url = format!("{ARCHIVE}/{group}");
    let Some(body) = lookup::fetch(Site::MusicBrainz, &url, &[], None, "application/json")? else {
        return Ok(None);
    };
    let Some(url) = front_of(&body)? else { return Ok(None) };
    download(Site::MusicBrainz, &url, None)
}

/// Where the archive's front cover is, as large as 1200 px.
fn front_of(body: &[u8]) -> Result<Option<String>> {
    let found: Archived =
        serde_json::from_slice(body).context("the Cover Art Archive answered with nonsense")?;
    let Some(front) = found.images.into_iter().find(|image| image.front) else { return Ok(None) };
    let thumbnail = ["1200", "large"].iter().find_map(|size| front.thumbnails.get(*size));
    let url = thumbnail.cloned().unwrap_or(front.image);
    Ok(Some(url.replacen("http://", "https://", 1)))
}

#[derive(Deserialize)]
struct Pictured {
    #[serde(default)]
    images: Vec<DiscogsImage>,
}

#[derive(Deserialize)]
struct DiscogsImage {
    /// "primary", or "secondary" for the back and the rest.
    #[serde(rename = "type", default)]
    kind: String,
    #[serde(default)]
    uri: String,
}

/// The main picture of the record Discogs found for an album, which is its front.
pub fn discogs(token: &str, known: &Known) -> Result<Option<Offered>> {
    let url = format!("{DISCOGS}/{}", known.id);
    let body = lookup::get(Site::Discogs, &url, &[], Some(token))?;
    let Some(url) = primary_of(&body)? else { return Ok(None) };
    download(Site::Discogs, &url, Some(token))
}

fn primary_of(body: &str) -> Result<Option<String>> {
    let found: Pictured = serde_json::from_str(body).context("Discogs answered with nonsense")?;
    let primary = found.images.into_iter().find(|image| image.kind == "primary");
    Ok(primary.map(|image| image.uri).filter(|uri| !uri.is_empty()))
}

fn download(site: Site, url: &str, token: Option<&str>) -> Result<Option<Offered>> {
    let Some(picture) = lookup::fetch(site, url, &[], token, "image/jpeg, image/png")? else {
        return Ok(None);
    };
    Ok(offered(site, picture))
}

/// A picture as an offer, if it is a JPEG or a PNG, which every kind of tag can hold.
fn offered(site: Site, picture: Vec<u8>) -> Option<Offered> {
    let reader = ImageReader::new(Cursor::new(&picture)).with_guessed_format().ok()?;
    let extension = match reader.format()? {
        ImageFormat::Jpeg => "jpg",
        ImageFormat::Png => "png",
        _ => return None,
    };
    let (width, height) = reader.into_dimensions().ok()?;
    Some(Offered { site, width, height, picture, extension })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_archives_front_is_taken_at_1200_px() {
        let body = br#"{"images": [
            {"front": false, "image": "http://coverartarchive.org/release/a/1.jpg",
             "thumbnails": {"1200": "http://coverartarchive.org/release/a/1-1200.jpg"}},
            {"front": true, "image": "http://coverartarchive.org/release/a/2.jpg",
             "thumbnails": {"250": "x", "1200": "http://coverartarchive.org/release/a/2-1200.jpg"}}
        ]}"#;
        let url = front_of(body).unwrap();
        assert_eq!(url.as_deref(), Some("https://coverartarchive.org/release/a/2-1200.jpg"));
        assert_eq!(front_of(br#"{"images": []}"#).unwrap(), None);
    }

    #[test]
    fn discogs_main_picture_is_its_front() {
        let body = r#"{"images": [{"type": "secondary", "uri": "back"},
                                  {"type": "primary", "uri": "front"}]}"#;
        assert_eq!(primary_of(body).unwrap().as_deref(), Some("front"));
        assert_eq!(primary_of("{}").unwrap(), None);
    }

    #[test]
    fn only_a_jpeg_or_png_is_offered() {
        let mut png = Vec::new();
        image::DynamicImage::new_rgb8(30, 20)
            .write_to(&mut Cursor::new(&mut png), ImageFormat::Png)
            .unwrap();
        let offer = offered(Site::MusicBrainz, png).unwrap();
        assert_eq!((offer.width, offer.height, offer.extension), (30, 20, "png"));
        assert_eq!(offered(Site::MusicBrainz, b"not a picture".to_vec()), None);
    }
}
