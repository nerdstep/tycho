//! What the window can do with the player, and what it's told about it.

use std::{collections::HashSet, path::PathBuf};

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, State};
use tycho_core::{Change, From, Library, enough_ms, now, player::Item};

use crate::{Tycho, desktop, signal};
#[cfg(windows)]
use crate::{media::MediaKeys, panel};

/// How many songs a shuffle has up next, and when it gets more.
const SHUFFLED: usize = 40;
const FEW: usize = 20;

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct PlayerView {
    songs: SongsView,
    progress: ProgressView,
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
struct SongsView {
    current: Option<ItemView>,
    next: Vec<ItemView>,
    /// Whether more will follow at random.
    endless: bool,
}

/// A song's turn.
#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
struct ItemView {
    id: u64,
    song: i64,
    track: i64,
    /// Missing if the song is gone from the library. It still plays.
    album: Option<i64>,
    title: String,
    artist: String,
    album_title: String,
    duration_ms: u64,
    /// How much of it has to be listened to.
    enough_ms: u64,
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
struct ProgressView {
    position_ms: u64,
    listened_ms: u64,
    paused: bool,
    /// From 0 to 1.
    volume: f32,
    /// What's wrong, for people.
    problem: Option<String>,
    /// The file that it's about, if any.
    file: Option<PathBuf>,
}

/// The window says that a track was heard, and when.
#[derive(Serialize, Clone)]
struct HeardView {
    track: i64,
    at: i64,
}

fn item(library: &Library, item: &Item) -> ItemView {
    let (song, album) = (library.song(item.song), library.album_of(item.song));
    let file = || item.path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
    ItemView {
        id: item.id,
        song: item.song,
        track: item.track,
        album: album.map(|album| album.id),
        title: song.map_or_else(file, |song| song.title()),
        artist: song.map(|song| song.artist()).unwrap_or_default(),
        album_title: album.map(|album| album.title.clone()).unwrap_or_default(),
        duration_ms: item.duration_ms,
        enough_ms: enough_ms(item.duration_ms),
    }
}

fn songs(tycho: &Tycho) -> SongsView {
    // The library first, everywhere, so nobody waits for each other.
    let library = tycho.library();
    let state = tycho.deck.state();
    SongsView {
        current: state.queue.current().map(|current| item(&library, current)),
        next: state.queue.next().map(|next| item(&library, next)).collect(),
        endless: state.queue.is_endless(),
    }
}

fn progress(tycho: &Tycho) -> ProgressView {
    let library = tycho.library();
    let state = tycho.deck.state();
    let failed = state.failed.as_ref().map(|(song, e)| {
        let title = library.song(*song).map_or("A track".into(), |s| format!("“{}”", s.title()));
        format!("{title} couldn’t be played: {e}")
    });
    let no_device = state.no_device.as_ref();
    let waiting = no_device.map(|_| "No sound device. It goes on once there is one.".to_owned());
    ProgressView {
        position_ms: state.position_ms,
        listened_ms: state.listened_ms,
        paused: state.paused,
        volume: state.volume,
        file: failed_song(&library, &state).filter(|_| waiting.is_none()),
        problem: waiting.or(failed),
    }
}

fn failed_song(library: &Library, state: &tycho_core::State) -> Option<PathBuf> {
    let (song, _) = state.failed.as_ref()?;
    Some(library.song(*song)?.path.clone())
}

/// The last file that couldn't be played, unless someone has seen that.
pub fn failed_file(tycho: &Tycho) -> Option<PathBuf> {
    let library = tycho.library();
    let state = tycho.deck.state();
    failed_song(&library, &state)
}

/// Called whenever something about the player changed, from whatever thread that was.
pub fn changed(app: &AppHandle, change: Change) {
    let Some(tycho) = app.try_state::<Tycho>() else { return };
    match change {
        Change::Songs => {
            more(&tycho);
            let _ = app.emit("songs", songs(&tycho));
            let _ = app.emit("progress", progress(&tycho));
            // Not from here: quitting waits for this thread on the main one, which the tray needs.
            let handle = app.clone();
            let _ = app.run_on_main_thread(move || desktop::show_playing(&handle));
        }
        Change::Progress => {
            let _ = app.emit("progress", progress(&tycho));
        }
        Change::Heard { track } => {
            let at = now();
            let mut library = tycho.library.write().unwrap_or_else(|e| e.into_inner());
            library.heard(track, at);
            drop(library);
            let _ = app.emit("heard", HeardView { track, at });
        }
    }
    // Only Windows has these so far.
    #[cfg(windows)]
    {
        panel::update(app);
        if let Some(keys) = app.try_state::<MediaKeys>() {
            keys.show(&tycho, change);
        }
    }
}

/// Keeps a shuffle going.
fn more(tycho: &Tycho) {
    let (few, here) = {
        let state = tycho.deck.state();
        let few = state.queue.is_endless() && state.queue.next().len() < FEW;
        (few, state.queue.tracks().collect::<HashSet<i64>>())
    };
    if few {
        let more = shuffled(tycho, &here);
        if !more.is_empty() {
            tycho.deck.add(more);
        }
    }
}

fn shuffled(tycho: &Tycho, except: &HashSet<i64>) -> Vec<Item> {
    let library = tycho.library();
    let songs = library.shuffled(SHUFFLED, except, now());
    songs.into_iter().map(|song| Item::new(song, From::Shuffle)).collect()
}

pub fn start_shuffle(tycho: &Tycho) {
    tycho.deck.play(shuffled(tycho, &HashSet::new()), true);
}

/// For the panel. Without the songs that were retired.
#[cfg(windows)]
pub fn play_album(app: &AppHandle, tycho: &Tycho, album: i64) {
    let songs: Vec<i64> = {
        let library = tycho.library();
        let album = library.album(album);
        let songs = album.into_iter().flat_map(|album| library.songs_of(album));
        songs.filter(|song| !song.retired).map(|song| song.id).collect()
    };
    tycho.deck.play(picked(app, tycho, &songs), false);
}

fn picked(app: &AppHandle, tycho: &Tycho, songs: &[i64]) -> Vec<Item> {
    let from = if signal::takes(app, tycho, songs) { From::Signal } else { From::Picked };
    let library = tycho.library();
    let songs = songs.iter().filter_map(|id| library.song(*id));
    songs.map(|song| Item::new(song, from)).collect()
}

#[tauri::command(async)]
pub fn get_player(tycho: State<'_, Tycho>) -> PlayerView {
    PlayerView { songs: songs(&tycho), progress: progress(&tycho) }
}

/// Plays these instead of what was up next.
#[tauri::command(async)]
pub fn play(app: AppHandle, tycho: State<'_, Tycho>, songs: Vec<i64>) {
    tycho.deck.play(picked(&app, &tycho, &songs), false);
}

/// Plays this now, and then what was up next.
#[tauri::command(async)]
pub fn play_now(app: AppHandle, tycho: State<'_, Tycho>, song: i64) {
    let items = picked(&app, &tycho, &[song]);
    let Some(id) = items.first().map(|item| item.id) else { return };
    tycho.deck.play_next(items);
    tycho.deck.play_from(id);
}

#[tauri::command(async)]
pub fn play_next(app: AppHandle, tycho: State<'_, Tycho>, songs: Vec<i64>) {
    tycho.deck.play_next(picked(&app, &tycho, &songs));
}

#[tauri::command(async)]
pub fn add(app: AppHandle, tycho: State<'_, Tycho>, songs: Vec<i64>) {
    tycho.deck.add(picked(&app, &tycho, &songs));
}

#[tauri::command(async)]
pub fn play_from(tycho: State<'_, Tycho>, item: u64) {
    tycho.deck.play_from(item);
}

#[tauri::command(async)]
pub fn remove(tycho: State<'_, Tycho>, item: u64) {
    tycho.deck.remove(item);
}

#[tauri::command(async)]
pub fn clear(tycho: State<'_, Tycho>) {
    tycho.deck.clear();
}

#[tauri::command(async)]
pub fn shuffle(tycho: State<'_, Tycho>) {
    start_shuffle(&tycho);
}

#[tauri::command(async)]
pub fn back(tycho: State<'_, Tycho>) {
    tycho.deck.back();
}

#[tauri::command(async)]
pub fn skip(tycho: State<'_, Tycho>) {
    tycho.deck.skip();
}

#[tauri::command(async)]
pub fn play_pause(tycho: State<'_, Tycho>) {
    tycho.deck.play_pause();
}

#[tauri::command(async)]
pub fn seek(tycho: State<'_, Tycho>, to_ms: u64) {
    tycho.deck.seek(to_ms);
}

#[tauri::command(async)]
pub fn set_volume(tycho: State<'_, Tycho>, volume: f32) {
    tycho.deck.set_volume(volume);
}

/// Someone saw what went wrong.
#[tauri::command(async)]
pub fn dismiss(tycho: State<'_, Tycho>) {
    tycho.deck.dismiss();
}
