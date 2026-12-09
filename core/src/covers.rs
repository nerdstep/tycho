//! Album covers, from the music files or from pictures next to them, or one someone picked in
//! Tycho, which comes first until it's undone.

use std::{
    collections::{HashMap, HashSet},
    fs,
    io::Cursor,
    path::{Path, PathBuf},
    sync::{PoisonError, RwLock},
    time::UNIX_EPOCH,
};

use anyhow::{Context, Result};
use image::{DynamicImage, ImageReader, RgbImage, codecs::jpeg::JpegEncoder, imageops::FilterType};
use lofty::{
    config::ParseOptions,
    file::TaggedFileExt,
    picture::{Picture, PictureType},
    probe::Probe,
};
use sha2::{Digest, Sha256};

/// Enough for an album in a list, on a sharp screen.
const SMALL: u32 = 360;
/// And for the one that's playing.
const LARGE: u32 = 640;
/// And for the panel, which makes it smaller itself.
const TINY: u32 = 132;
const QUALITY: u8 = 82;
/// The largest a picked cover is, as it goes into every music file of an album: sharp in the
/// player on a sharp screen, and about 150 KB a song, where 1200 px was about 470 KB.
const PICKED: u32 = 800;
const PICKED_QUALITY: u8 = 88;
/// How many songs of a folder are asked. The rest is unlikely to know more.
const ASKED: usize = 3;

/// Finds covers, and keeps small ones so they aren't made twice.
pub struct Covers {
    folder: PathBuf,
    /// The picture someone picked for a song, by its path, as a fix to its cover says.
    chosen: RwLock<HashMap<PathBuf, PathBuf>>,
}

impl Covers {
    pub fn new(folder: PathBuf) -> Self {
        Self { folder, chosen: RwLock::default() }
    }

    /// The pictures someone picked, by the songs they're for, which come before any other.
    pub fn choose(&self, chosen: HashMap<PathBuf, PathBuf>) {
        *self.chosen.write().unwrap_or_else(PoisonError::into_inner) = chosen;
    }

    /// The picture picked for the first of these files that has one.
    pub fn picked(&self, files: &[&Path]) -> Option<PathBuf> {
        let chosen = self.chosen.read().unwrap_or_else(PoisonError::into_inner);
        files.iter().find_map(|file| chosen.get(*file).cloned())
    }

    /// A small JPEG for an album with these files, or `None` if there's no cover.
    pub fn small(&self, files: &[&Path]) -> Result<Option<Vec<u8>>> {
        Ok(self.kept(files)?.0)
    }

    /// How large an album's cover is, as it was before it was made small: the shorter of its
    /// sides, or `None` if there's no cover. It's kept with the small one.
    pub fn side(&self, files: &[&Path]) -> Result<Option<u32>> {
        Ok(self.kept(files)?.1)
    }

    /// The small cover and how large it was, made once and kept.
    fn kept(&self, files: &[&Path]) -> Result<(Option<Vec<u8>>, Option<u32>)> {
        let chosen = self.picked(files);
        let name = name(files, chosen.as_deref());
        let kept = self.folder.join(format!("{name}.jpg"));
        let sized = self.folder.join(format!("{name}.side"));
        // One kept before sizes were, is made again.
        if let (Ok(jpeg), Ok(side)) = (fs::read(&kept), fs::read_to_string(&sized)) {
            // An empty one says that there's none.
            return Ok((Some(jpeg).filter(|jpeg| !jpeg.is_empty()), side.trim().parse().ok()));
        }
        let cover = chosen.as_deref().and_then(picture).or_else(|| find(files));
        let side = cover.as_ref().map(|cover| cover.width().min(cover.height()));
        let jpeg = cover.map(|cover| square(cover, SMALL)).transpose()?;
        fs::create_dir_all(&self.folder)?;
        // Under another name until it's complete, the size first.
        let side_text = side.map(|side| side.to_string()).unwrap_or_default();
        fs::write(&sized, side_text)?;
        let partial = kept.with_extension("partial");
        fs::write(&partial, jpeg.as_deref().unwrap_or_default())?;
        fs::rename(&partial, &kept)?;
        Ok((jpeg, side))
    }

    /// A larger JPEG for a song. Its own cover comes first, as the songs of a compilation can
    /// have different ones.
    pub fn large(&self, song: &Path, album: &[&Path]) -> Result<Option<Vec<u8>>> {
        self.cover(song, album).map(|cover| square(cover, LARGE)).transpose()
    }

    /// The same as a tiny picture, for the panel.
    pub fn tiny(&self, song: &Path, album: &[&Path]) -> Option<RgbImage> {
        Some(middle(self.cover(song, album)?, TINY).to_rgb8())
    }

    /// A song's cover: one picked for it, its own, or its album's.
    fn cover(&self, song: &Path, album: &[&Path]) -> Option<DynamicImage> {
        let chosen = self.picked(&[song]).or_else(|| self.picked(album));
        chosen.as_deref().and_then(picture).or_else(|| embedded(song)).or_else(|| find(album))
    }
}

/// A picture as a JPEG, which every player and kind of tag takes. One that is already stays as
/// it was.
pub fn as_jpeg(picture: &[u8]) -> Result<Vec<u8>> {
    let reader = ImageReader::new(Cursor::new(picture)).with_guessed_format()?;
    let is_jpeg = reader.format() == Some(image::ImageFormat::Jpeg);
    let cover = reader.decode().context("the cover isn't a picture")?;
    let fits = cover.width().max(cover.height()) <= PICKED;
    if is_jpeg && fits {
        return Ok(picture.to_vec());
    }
    let cover = match fits {
        true => cover,
        false => cover.resize(PICKED, PICKED, FilterType::Lanczos3),
    };
    let mut jpeg = Vec::new();
    JpegEncoder::new_with_quality(&mut jpeg, PICKED_QUALITY)
        .encode_image(&cover.to_rgb8())
        .context("making it a JPEG failed")?;
    Ok(jpeg)
}

/// Keeps a picture in a folder, named by what's in it, and says where. One that's kept already
/// isn't written again.
pub fn keep(folder: &Path, picture: &[u8]) -> Result<PathBuf> {
    let hash: String =
        Sha256::digest(picture).iter().take(16).map(|byte| format!("{byte:02x}")).collect();
    let extension = if picture.starts_with(b"\x89PNG") { "png" } else { "jpg" };
    fs::create_dir_all(folder)?;
    let path = folder.join(format!("{hash}.{extension}"));
    if !path.exists() {
        fs::write(&path, picture)?;
    }
    Ok(path)
}

/// A picture in a file of its own.
fn picture(path: &Path) -> Option<DynamicImage> {
    decode(&fs::read(path).ok()?)
}

/// Where an album's cover was found, and how large it is, in pixels.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Measured {
    pub width: u32,
    pub height: u32,
    /// A music file it's in, or a picture next to the songs.
    pub path: PathBuf,
    pub is_picture: bool,
}

/// How large the cover of an album with these files is, without decoding it, where it's found as
/// the album's cover is.
pub fn measure(files: &[&Path]) -> Option<Measured> {
    let embedded = asked(files).into_iter().find_map(|path| {
        let (width, height) = embedded_size(path)?;
        Some(Measured { width, height, path: path.to_owned(), is_picture: false })
    });
    embedded.or_else(|| {
        folders(files).into_iter().flat_map(pictures).find_map(|path| {
            let reader = ImageReader::open(&path).ok()?.with_guessed_format().ok()?;
            let (width, height) = reader.into_dimensions().ok()?;
            Some(Measured { width, height, path, is_picture: true })
        })
    })
}

/// How large the cover in a music file is, or a picture in a file of its own.
pub fn measure_file(path: &Path) -> Option<(u32, u32)> {
    let extension = path.extension()?.to_str()?.to_lowercase();
    if ["jpg", "jpeg", "png"].contains(&extension.as_str()) {
        let reader = ImageReader::open(path).ok()?.with_guessed_format().ok()?;
        return reader.into_dimensions().ok();
    }
    embedded_size(path)
}

/// The size of the picture in a music file, as `embedded` would choose it.
fn embedded_size(path: &Path) -> Option<(u32, u32)> {
    let options = ParseOptions::new().read_properties(false);
    let file = Probe::open(path).ok()?.options(options).guess_file_type().ok()?.read().ok()?;
    let mut pictures: Vec<&Picture> = file.tags().iter().flat_map(|tag| tag.pictures()).collect();
    pictures.sort_by_key(|picture| picture.pic_type() != PictureType::CoverFront);
    pictures.into_iter().find_map(|picture| {
        let reader = ImageReader::new(Cursor::new(picture.data())).with_guessed_format().ok()?;
        reader.into_dimensions().ok()
    })
}

/// Another one when a song or something in its folder changes, or another cover is picked.
fn name(files: &[&Path], chosen: Option<&Path>) -> String {
    let mut hash = Sha256::new();
    if let Some(chosen) = chosen {
        hash.update(chosen.to_string_lossy().as_bytes());
    }
    for path in asked(files).into_iter().chain(folders(files)) {
        let modified = fs::metadata(path).and_then(|metadata| metadata.modified()).ok();
        let modified = modified.and_then(|at| at.duration_since(UNIX_EPOCH).ok());
        hash.update(path.to_string_lossy().as_bytes());
        hash.update(modified.unwrap_or_default().as_millis().to_le_bytes());
    }
    hash.finalize().iter().take(16).map(|byte| format!("{byte:02x}")).collect()
}

/// The first few songs of each folder.
fn asked<'a>(files: &[&'a Path]) -> Vec<&'a Path> {
    let first = |folder| files.iter().filter(move |file| file.parent() == Some(folder)).take(ASKED);
    folders(files).into_iter().flat_map(first).copied().collect()
}

fn folders<'a>(files: &[&'a Path]) -> Vec<&'a Path> {
    let mut seen = HashSet::new();
    files.iter().filter_map(|file| file.parent()).filter(|folder| seen.insert(*folder)).collect()
}

fn find(files: &[&Path]) -> Option<DynamicImage> {
    asked(files).into_iter().find_map(embedded).or_else(|| {
        let mut pictures = folders(files).into_iter().flat_map(pictures);
        pictures.find_map(|path| decode(&fs::read(path).ok()?))
    })
}

/// The picture in a music file.
fn embedded(path: &Path) -> Option<DynamicImage> {
    let options = ParseOptions::new().read_properties(false);
    let file = Probe::open(path).ok()?.options(options).guess_file_type().ok()?.read().ok()?;
    let mut pictures: Vec<&Picture> = file.tags().iter().flat_map(|tag| tag.pictures()).collect();
    pictures.sort_by_key(|picture| picture.pic_type() != PictureType::CoverFront);
    pictures.into_iter().find_map(|picture| decode(picture.data()))
}

/// The pictures in a folder, with the likeliest cover first.
fn pictures(folder: &Path) -> Vec<PathBuf> {
    let Ok(entries) = fs::read_dir(folder) else { return Vec::new() };
    let picture = |path: PathBuf| {
        let extension = path.extension()?.to_str()?.to_lowercase();
        let name = path.file_stem()?.to_str()?.to_lowercase();
        let is_picture = ["jpg", "jpeg", "png"].contains(&extension.as_str());
        is_picture.then(|| (unlikeliness(&name), name, path))
    };
    let mut found: Vec<_> = entries.flatten().filter_map(|entry| picture(entry.path())).collect();
    found.sort();
    found.into_iter().map(|(_, _, path)| path).collect()
}

fn unlikeliness(name: &str) -> u8 {
    let has = |words: &[&str]| words.iter().any(|word| name.contains(word));
    match () {
        () if has(&["back", "inside", "inlay", "booklet", "small"]) => 2,
        () if has(&["cover", "front", "folder"]) => 0,
        () => 1,
    }
}

fn decode(data: &[u8]) -> Option<DynamicImage> {
    // By what's in it, as names and tags can be wrong about that.
    ImageReader::new(Cursor::new(data)).with_guessed_format().ok()?.decode().ok()
}

/// The middle of it, if it isn't square. It's never made larger.
fn middle(cover: DynamicImage, size: u32) -> DynamicImage {
    let side = cover.width().min(cover.height());
    let (x, y) = ((cover.width() - side) / 2, (cover.height() - side) / 2);
    let cover = cover.crop_imm(x, y, side, side);
    match side > size {
        true => cover.resize_exact(size, size, FilterType::CatmullRom),
        false => cover,
    }
}

fn square(cover: DynamicImage, size: u32) -> Result<Vec<u8>> {
    let mut jpeg = Vec::new();
    JpegEncoder::new_with_quality(&mut jpeg, QUALITY)
        .encode_image(&middle(cover, size).to_rgb8())
        .context("making a smaller cover failed")?;
    Ok(jpeg)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn picture(path: &Path, width: u32, height: u32) {
        DynamicImage::new_rgb8(width, height).save(path).unwrap();
    }

    fn size(jpeg: &[u8]) -> (u32, u32) {
        let cover = decode(jpeg).unwrap();
        (cover.width(), cover.height())
    }

    #[test]
    fn a_picture_next_to_the_songs_is_the_cover() {
        let folder = tempfile::tempdir().unwrap();
        let song = folder.path().join("a.mp3");
        fs::write(&song, "no picture").unwrap();
        picture(&folder.path().join("back.png"), 10, 10);
        picture(&folder.path().join("Folder.jpg"), 900, 1000);
        let kept = tempfile::tempdir().unwrap();
        let covers = Covers::new(kept.path().into());

        let small = covers.small(&[&song]).unwrap().unwrap();
        assert_eq!(size(&small), (SMALL, SMALL));
        assert_eq!(size(&covers.large(&song, &[&song]).unwrap().unwrap()), (LARGE, LARGE));
        assert_eq!(covers.small(&[&song]).unwrap().unwrap(), small);
        // The small cover, and how large it was.
        assert_eq!(fs::read_dir(kept.path()).unwrap().count(), 2);
    }

    #[test]
    fn a_picked_cover_comes_first_until_its_undone() {
        let folder = tempfile::tempdir().unwrap();
        let song = folder.path().join("a.mp3");
        fs::write(&song, "no picture").unwrap();
        picture(&folder.path().join("cover.jpg"), 100, 100);
        let picked = folder.path().join("picked.png");
        picture(&picked, 1200, 1200);
        let kept = tempfile::tempdir().unwrap();
        let covers = Covers::new(kept.path().into());
        assert_eq!(size(&covers.large(&song, &[&song]).unwrap().unwrap()), (100, 100));

        covers.choose(HashMap::from([(song.clone(), picked)]));
        assert_eq!(size(&covers.small(&[&song]).unwrap().unwrap()), (SMALL, SMALL));
        assert_eq!(size(&covers.large(&song, &[&song]).unwrap().unwrap()), (LARGE, LARGE));
        covers.choose(HashMap::new());
        assert_eq!(size(&covers.small(&[&song]).unwrap().unwrap()), (100, 100));
    }

    #[test]
    fn a_picked_cover_is_at_most_800_px() {
        let mut png = Vec::new();
        DynamicImage::new_rgb8(1200, 1200)
            .write_to(&mut Cursor::new(&mut png), image::ImageFormat::Png)
            .unwrap();
        assert_eq!(size(&as_jpeg(&png).unwrap()), (PICKED, PICKED));
        let small = square(DynamicImage::new_rgb8(500, 500), 500).unwrap();
        assert_eq!(as_jpeg(&small).unwrap(), small);
    }

    #[test]
    fn how_large_a_cover_was_is_kept() {
        let kept = tempfile::tempdir().unwrap();
        let covers = Covers::new(kept.path().into());
        // Two albums, as one changed within a millisecond can be taken for the same.
        let (bare, covered) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let (without, with) = (bare.path().join("a.mp3"), covered.path().join("a.mp3"));
        fs::write(&without, "no picture").unwrap();
        fs::write(&with, "no picture").unwrap();
        picture(&covered.path().join("cover.jpg"), 300, 280);
        assert_eq!(covers.side(&[&without]).unwrap(), None);
        assert_eq!(covers.side(&[&with]).unwrap(), Some(280));
        // And read again from what was kept.
        assert_eq!(covers.side(&[&with]).unwrap(), Some(280));
        assert_eq!(fs::read_dir(kept.path()).unwrap().count(), 4);
    }

    #[test]
    fn a_missing_cover_is_remembered() {
        let folder = tempfile::tempdir().unwrap();
        let song = folder.path().join("a.mp3");
        fs::write(&song, "no picture").unwrap();
        fs::write(folder.path().join("cover.jpg"), "not a picture").unwrap();
        let kept = tempfile::tempdir().unwrap();
        let covers = Covers::new(kept.path().into());
        assert_eq!(covers.small(&[&song]).unwrap(), None);
        // The small cover, and how large it was.
        assert_eq!(fs::read_dir(kept.path()).unwrap().count(), 2);
        assert_eq!(covers.small(&[&song]).unwrap(), None);
    }

    #[test]
    fn the_front_comes_first() {
        let folder = tempfile::tempdir().unwrap();
        for name in ["a.jpg", "AlbumArtSmall.jpg", "Front.PNG", "notes.txt"] {
            fs::write(folder.path().join(name), "").unwrap();
        }
        let pictures = pictures(folder.path());
        let names: Vec<_> = pictures.iter().map(|path| path.file_name().unwrap()).collect();
        assert_eq!(names, ["Front.PNG", "a.jpg", "AlbumArtSmall.jpg"]);
    }
}
