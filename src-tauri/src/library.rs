//! What the window needs to know about the library, and keeping that up to date.

use std::{
    collections::HashSet,
    path::{Path, PathBuf},
    sync::{
        Mutex, PoisonError, RwLockReadGuard,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

use anyhow::{Context, Result};
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, State};
use tauri_plugin_dialog::DialogExt;
use tycho_core::{Album, Change, Library, Region, Song, Verdict, scan};

use crate::{Tycho, desktop, player, tidy};

/// How often the window hears how far a scan is.
const REPORT_EVERY: Duration = Duration::from_millis(100);

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct LibraryView {
    folders: Vec<String>,
    albums: Vec<AlbumView>,
    scan: ScanView,
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
struct AlbumView {
    id: i64,
    title: String,
    artist: String,
    /// The same for all spellings of the artist, and what albums are sorted by.
    artist_key: String,
    year: Option<u16>,
    /// Where it is in the star field.
    region: Region,
    songs: Vec<SongView>,
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
struct SongView {
    id: i64,
    track: i64,
    title: String,
    artist: String,
    disc: Option<u32>,
    number: Option<u32>,
    duration_ms: u64,
    /// When the track was last heard, in milliseconds since 1970. Missing if it's uncharted.
    heard_at: Option<i64>,
    /// Until when the track rests, if it was rested and not brought back. It can be over.
    resting_until: Option<i64>,
    retired: bool,
}

impl AlbumView {
    fn new(library: &Library, album: &Album) -> Self {
        let song = |(disc, id): &(Option<u32>, i64)| {
            let song: &Song = library.song(*id)?;
            Some(SongView {
                id: song.id,
                track: song.track,
                title: song.title(),
                artist: song.artist(),
                disc: *disc,
                number: song.tags.number,
                duration_ms: song.tags.duration_ms,
                heard_at: song.last_heard,
                resting_until: song.resting_until,
                retired: song.retired,
            })
        };
        Self {
            id: album.id,
            title: album.title.clone(),
            artist: album.artist.clone(),
            artist_key: album.artist_key.clone(),
            year: album.year,
            region: album.region,
            songs: album.songs.iter().filter_map(song).collect(),
        }
    }
}

/// How the last scan went, or the one that's going on.
#[derive(Serialize, Clone, Default)]
#[serde(rename_all = "camelCase")]
pub struct ScanView {
    /// How many files were looked at, and how many there are.
    running: Option<(usize, usize)>,
    /// What went wrong, for people.
    problem: Option<String>,
    /// What couldn't be read.
    failed: Vec<FailedView>,
}

#[derive(Serialize, Clone)]
struct FailedView {
    path: String,
    name: String,
    folder: String,
    why: String,
}

impl FailedView {
    fn new(path: &Path, why: &str) -> Self {
        Self {
            path: path.display().to_string(),
            name: path.file_name().unwrap_or_default().to_string_lossy().into_owned(),
            folder: path.parent().unwrap_or(path).display().to_string(),
            why: why.to_owned(),
        }
    }
}

#[derive(Default)]
pub struct Scans {
    view: Mutex<ScanView>,
    running: AtomicBool,
    /// Whether to start over once it's done, as a folder was added meanwhile.
    again: AtomicBool,
    /// Whether someone wants to know what couldn't be read. Otherwise the same few files would
    /// come up every time.
    asked: AtomicBool,
}

impl Tycho {
    pub fn library(&self) -> RwLockReadGuard<'_, Library> {
        self.library.read().unwrap_or_else(PoisonError::into_inner)
    }

    fn scan_view(&self) -> ScanView {
        self.scans.view.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }
}

#[tauri::command(async)]
pub fn get_library(tycho: State<'_, Tycho>) -> Result<LibraryView, String> {
    let folders = tycho.open_db().and_then(|db| db.folders()).map_err(|e| format!("{e:#}"))?;
    let library = tycho.library();
    Ok(LibraryView {
        folders: folders.iter().map(|folder| folder.display().to_string()).collect(),
        albums: library.albums().iter().map(|album| AlbumView::new(&library, album)).collect(),
        scan: tycho.scan_view(),
    })
}

#[derive(Serialize)]
pub struct MatchesView {
    albums: Vec<i64>,
    songs: Vec<i64>,
}

#[tauri::command(async)]
pub fn search(tycho: State<'_, Tycho>, query: &str) -> MatchesView {
    let found = tycho.library().search(query);
    MatchesView { albums: found.albums, songs: found.songs }
}

/// Rests or retires the tracks of these songs, or brings them back. `verdict` is "rest", "retire"
/// or "back".
#[tauri::command(async)]
pub fn judge(
    app: AppHandle,
    tycho: State<'_, Tycho>,
    songs: Vec<i64>,
    verdict: &str,
) -> Result<(), String> {
    let verdict = match verdict {
        "rest" => Verdict::Rest,
        "retire" => Verdict::Retire,
        "back" => Verdict::Back,
        other => return Err(format!("“{other}” isn’t a verdict.")),
    };
    let tracks: HashSet<i64> = {
        let library = tycho.library();
        songs.iter().filter_map(|id| Some(library.song(*id)?.track)).collect()
    };
    let judge = || -> Result<i64> {
        let tracks: Vec<i64> = tracks.iter().copied().collect();
        tycho.open_db()?.judge(&tracks, verdict)
    };
    let at = judge().map_err(|e| format!("{e:#}"))?;
    tycho.library.write().unwrap_or_else(PoisonError::into_inner).judged(&tracks, verdict, at);
    let _ = app.emit("library", ());
    // Not now means not now.
    if verdict != Verdict::Back {
        tycho.deck.leave_out(&tracks);
    }
    Ok(())
}

/// Where Windows keeps music, if there's such a folder.
#[tauri::command(async)]
pub fn suggest_folder(app: AppHandle) -> Option<String> {
    let folder = app.path().audio_dir().ok().filter(|folder| folder.is_dir())?;
    Some(folder.display().to_string())
}

/// Lets someone choose a folder, and returns nothing if they didn't.
#[tauri::command(async)]
pub fn choose_folder(app: AppHandle) -> Option<String> {
    let mut dialog = app.dialog().file().set_title("Choose a folder with music");
    if let Some(window) = app.get_webview_window(desktop::MAIN_WINDOW) {
        dialog = dialog.set_parent(&window);
    }
    Some(dialog.blocking_pick_folder()?.to_string())
}

#[tauri::command(async)]
pub fn add_folder(app: AppHandle, tycho: State<'_, Tycho>, folder: &str) -> Result<(), String> {
    let add = || -> Result<()> {
        // The same folder must always have the same name.
        let folder: PathBuf = std::path::absolute(folder)?.components().collect();
        tycho.open_db()?.add_folder(&folder)
    };
    add().map_err(|e| format!("{e:#}"))?;
    refresh(&app, true);
    Ok(())
}

#[tauri::command(async)]
pub fn forget_folder(app: AppHandle, tycho: State<'_, Tycho>, folder: &str) -> Result<(), String> {
    let forget = || tycho.open_db()?.forget_folder(Path::new(folder));
    forget().and_then(|()| reload(&app)).map_err(|e| format!("{e:#}"))
}

/// Shows a file in Explorer, to look at it or to delete it there. Only those that something was
/// wrong with.
#[tauri::command(async)]
pub fn show_file(tycho: State<'_, Tycho>, path: &str) -> Result<(), String> {
    let unreadable = tycho.scan_view().failed.iter().any(|failed| failed.path == path);
    let unplayable = player::failed_file(&tycho).is_some_and(|failed| failed == Path::new(path));
    if !unreadable && !unplayable {
        return Err(format!("{path} isn’t one of the files with a problem."));
    }
    desktop::show_file(Path::new(path)).map_err(|e| format!("{e:#}"))
}

/// Shows a song's file in Explorer or Finder, as Tidy up offers, to see for oneself what it is.
/// Only songs in the library, by their ID.
#[tauri::command(async)]
pub fn show_song(tycho: State<'_, Tycho>, song: i64) -> Result<(), String> {
    let path = tycho.library().song(song).map(|song| song.path.clone());
    let path = path.ok_or("That song isn’t in the library anymore.")?;
    desktop::show_file(&path).map_err(|e| format!("{e:#}"))
}

#[tauri::command(async)]
pub fn look_for_changes(app: AppHandle) {
    refresh(&app, true);
}

/// Backs up the history if it's time for that.
pub fn back_up(app: &AppHandle) {
    let app = app.clone();
    std::thread::spawn(move || {
        let tycho = app.state::<Tycho>();
        let backup = tycho.open_db().and_then(|db| db.back_up(&tycho.folder.join("backups")));
        if let Err(e) = backup {
            eprintln!("backing up the history failed: {e:#}");
        }
    });
}

/// Looks for changes in all folders, in the background.
pub fn refresh(app: &AppHandle, asked: bool) {
    let app = app.clone();
    std::thread::spawn(move || {
        let tycho = app.state::<Tycho>();
        let scans = &tycho.scans;
        scans.asked.fetch_or(asked, Ordering::SeqCst);
        scans.again.store(true, Ordering::SeqCst);
        // Whoever is at it already will see that.
        while scans.again.load(Ordering::SeqCst) && !scans.running.swap(true, Ordering::SeqCst) {
            scans.again.store(false, Ordering::SeqCst);
            let view = scan_all(&app).unwrap_or_else(|e| ScanView {
                problem: Some(format!("Looking for music failed: {e:#}")),
                ..ScanView::default()
            });
            show(&app, view);
            scans.running.store(false, Ordering::SeqCst);
        }
    });
}

/// Returns what went wrong but didn't stop it.
fn scan_all(app: &AppHandle) -> Result<ScanView> {
    let tycho = app.state::<Tycho>();
    let mut db = tycho.open_db()?;
    let asked = tycho.scans.asked.swap(false, Ordering::SeqCst);
    let mut problems = Vec::new();
    let mut failed = Vec::new();
    for folder in db.folders()? {
        let mut reported = Instant::now();
        let result = scan(&mut db, &folder, |done, all| {
            if reported.elapsed() >= REPORT_EVERY {
                reported = Instant::now();
                show(app, ScanView { running: Some((done, all)), ..ScanView::default() });
            }
        });
        match result {
            Ok(found) => {
                if found.read + found.missing > 0 {
                    reload(app).context("reading the library failed")?;
                }
                if found.incomplete {
                    problems.push(format!(
                        "Not everything in {} could be read, so nothing was removed from the library.",
                        folder.display()
                    ));
                }
                if asked {
                    failed
                        .extend(found.failed.iter().map(|(path, why)| FailedView::new(path, why)));
                }
            }
            // It may be on a drive that isn't there right now.
            Err(e) => problems.push(format!("{e:#}.")),
        }
    }
    let problem = Some(problems.join(" ")).filter(|problems| !problems.is_empty());
    Ok(ScanView { running: None, problem, failed })
}

/// Reads the library again, as its files or its fixes changed.
pub fn reload(app: &AppHandle) -> Result<()> {
    let tycho = app.state::<Tycho>();
    let db = tycho.open_db()?;
    let library = Library::new(db.songs()?);
    tycho.covers.choose(tidy::chosen_covers(&db)?);
    *tycho.library.write().unwrap_or_else(PoisonError::into_inner) = library;
    app.emit("library", ())?;
    // Songs can have other names now.
    player::changed(app, Change::Songs);
    Ok(())
}

fn show(app: &AppHandle, view: ScanView) {
    let tycho = app.state::<Tycho>();
    *tycho.scans.view.lock().unwrap_or_else(PoisonError::into_inner) = view.clone();
    let _ = app.emit("scan", view);
}
