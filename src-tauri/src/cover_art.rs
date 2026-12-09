//! Larger covers for an album: what the sites have, as someone asks on the album's page or as
//! Tidy up asks about an album without one, and the one they pick, kept in Tycho like a fix.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use serde::Serialize;
use tauri::{AppHandle, State};
use tycho_core::{
    Song,
    cover_art::{self, Offered},
    lookup::Site,
    tidy::{Change, Field},
};

use crate::{Tycho, library, tidy};

/// How large a cover is, in pixels.
#[derive(Serialize, Clone, Copy)]
pub struct Size {
    width: u32,
    height: u32,
}

/// An album's cover now, and those the sites have.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CoversView {
    /// The one it has, or the one picked for it.
    yours: Option<Size>,
    offers: Vec<Offered>,
    /// The sites that were asked, whether they had one or not.
    asked: Vec<Site>,
}

/// The paths of an album's songs.
fn files(tycho: &Tycho, album: i64) -> Result<Vec<PathBuf>> {
    let library = tycho.library();
    let album = library.album(album).context("No album")?;
    Ok(library.songs_of(album).map(|song| song.path.clone()).collect())
}

/// What the sites have for an album, asked once until Tycho closes: the Cover Art Archive, for
/// the album MusicBrainz knows, and Discogs, for someone who gave Tycho a token.
#[tauri::command(async)]
pub fn find_covers(tycho: State<'_, Tycho>, album: i64) -> Result<CoversView, String> {
    let find = || -> Result<CoversView> {
        anyhow::ensure!(tycho.lookups.allowed(), "Looking things up online isn’t allowed.");
        let asked = tidy::asked(&tycho, album)?;
        let sites = tycho.lookups.sites();
        let kept = tycho.lookups.offers().get(&asked.key).cloned();
        let offers = match kept {
            Some(offers) => offers,
            None => {
                let mut offers = Vec::new();
                for site in &sites {
                    let Some(known) = tidy::album_at(&tycho, &asked, *site)? else { continue };
                    let offer = match site {
                        Site::MusicBrainz => cover_art::archive(&known)?,
                        Site::Discogs => {
                            let token = tycho.lookups.discogs().context("Discogs has no token.")?;
                            cover_art::discogs(&token, &known)?
                        }
                    };
                    offers.extend(offer);
                }
                tycho.lookups.offers().insert(asked.key.clone(), offers.clone());
                offers
            }
        };
        let files = files(&tycho, album)?;
        let files: Vec<&Path> = files.iter().map(PathBuf::as_path).collect();
        let picked = tycho.covers.picked(&files);
        let yours = match picked {
            Some(picked) => tycho_core::measure_file(&picked),
            None => tycho_core::measure(&files).map(|cover| (cover.width, cover.height)),
        };
        let yours = yours.map(|(width, height)| Size { width, height });
        Ok(CoversView { yours, offers, asked: sites })
    };
    find().map_err(|e| format!("{e:#}"))
}

/// How large an album's cover is, by the shorter of its sides, or `None` if it has none.
#[derive(Serialize)]
pub struct Side {
    album: i64,
    side: Option<u32>,
}

/// How large every album's cover is, for the albums that have small ones. Each is measured as
/// its small cover is made, once, so after the first time this only reads what was kept.
#[tauri::command(async)]
pub fn cover_sides(tycho: State<'_, Tycho>) -> Result<Vec<Side>, String> {
    let albums: Vec<(i64, Vec<PathBuf>)> = {
        let library = tycho.library();
        let albums = library.albums().iter().filter(|album| !album.loose);
        albums
            .map(|album| {
                (album.id, library.songs_of(album).map(|song| song.path.clone()).collect())
            })
            .collect()
    };
    let sides = albums.into_iter().filter_map(|(album, files)| {
        let files: Vec<&Path> = files.iter().map(PathBuf::as_path).collect();
        let side = tycho.covers.side(&files).ok()?;
        Some(Side { album, side })
    });
    Ok(sides.collect())
}

/// Whether a cover someone picked for an album is only in Tycho so far, or in its files.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Picked {
    Kept,
    Applied,
}

/// An album's cover: how large it is, and whether it's one someone picked.
#[derive(Serialize)]
pub struct CoverOf {
    size: Option<Size>,
    picked: Option<Picked>,
}

#[tauri::command(async)]
pub fn cover_of(tycho: State<'_, Tycho>, album: i64) -> Result<CoverOf, String> {
    let find = || -> Result<CoverOf> {
        let files = files(&tycho, album)?;
        let paths: Vec<&Path> = files.iter().map(PathBuf::as_path).collect();
        let size = match tycho.covers.picked(&paths) {
            Some(picked) => tycho_core::measure_file(&picked),
            None => tycho_core::measure(&paths).map(|cover| (cover.width, cover.height)),
        };
        let fixes = tycho.open_db()?.fixes()?;
        let fixes: Vec<_> = fixes
            .iter()
            .filter(|fix| fix.field == Field::Cover && files.contains(&fix.path))
            .collect();
        let picked = match fixes.is_empty() {
            true => None,
            false if fixes.iter().all(|fix| fix.applied_at.is_some()) => Some(Picked::Applied),
            false => Some(Picked::Kept),
        };
        Ok(CoverOf { size: size.map(|(width, height)| Size { width, height }), picked })
    };
    find().map_err(|e| format!("{e:#}"))
}

/// A cover a site has for an album, as found, to show before it's picked.
pub fn offer(tycho: &Tycho, album: i64, site: &str) -> Option<(Vec<u8>, &'static str)> {
    let key = tidy::asked(tycho, album).ok()?.key;
    let offers = tycho.lookups.offers();
    let offer = offers.get(&key)?.iter().find(|offer| site_name(offer.site) == site)?;
    let kind = if offer.extension == "png" { "image/png" } else { "image/jpeg" };
    Some((offer.picture.clone(), kind))
}

/// As the window names a site.
fn site_name(site: Site) -> &'static str {
    match site {
        Site::MusicBrainz => "musicBrainz",
        Site::Discogs => "discogs",
    }
}

/// Picks a cover a site has for an album. It's kept in Tycho, and shown everywhere straight away,
/// as a fix to each of its songs and to a `cover.jpg` in each of its folders. Applying it writes
/// it into them.
#[tauri::command(async)]
pub fn choose_cover(
    app: AppHandle,
    tycho: State<'_, Tycho>,
    album: i64,
    site: Site,
) -> Result<(), String> {
    let choose = || -> Result<()> {
        let asked = tidy::asked(&tycho, album)?;
        let offer = tycho
            .lookups
            .offers()
            .get(&asked.key)
            .and_then(|offers| offers.iter().find(|offer| offer.site == site).cloned());
        let offer = offer.context("That cover isn’t there any more. Look again.")?;
        let picture = tycho_core::as_jpeg(&offer.picture)?;
        let kept = tycho_core::keep(&tidy::pictures(&tycho, "picked"), &picture)?;
        let kept = kept.to_string_lossy().into_owned();
        let (changes, title) = {
            let library = tycho.library();
            let album = library.album(album).context("No album")?;
            let songs: Vec<&Song> = library.songs_of(album).collect();
            (covered(&songs, &kept), album.title.clone())
        };
        let source = match site {
            Site::MusicBrainz => "musicbrainz",
            Site::Discogs => "discogs",
        };
        tycho.open_db()?.fix(&changes, source, &format!("Cover of {title}"))?;
        library::reload(&app)
    };
    choose().map_err(|e| format!("{e:#}"))
}

/// The cover at `picked` for each song, and as `cover.jpg` in each of their folders.
fn covered(songs: &[&Song], picked: &str) -> Vec<Change> {
    let change = |song: i64, path: PathBuf| Change {
        song,
        path,
        field: Field::Cover,
        before: None,
        after: Some(picked.to_owned()),
    };
    let mut changes: Vec<Change> =
        songs.iter().map(|song| change(song.id, song.path.clone())).collect();
    let mut folders: Vec<&Path> = Vec::new();
    for song in songs {
        if let Some(folder) = song.path.parent()
            && !folders.contains(&folder)
        {
            folders.push(folder);
            changes.push(change(song.id, folder.join("cover.jpg")));
        }
    }
    changes
}
