//! The panel on the desktop, for as long as it's turned on.

use std::{
    path::Path,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
};

use anyhow::Result;
use tauri::{AppHandle, Manager};
use tycho_core::{
    Library, enough_ms,
    panel::{Action, Content, Corner, Mark, Now, Panel},
    player::Item,
};

use crate::{Tycho, desktop, player, signal};

/// How bright the cover of an uncharted track starts out, as in the window.
const DARK: f32 = 0.1;

type Picture = Arc<image::RgbImage>;

#[derive(Default)]
pub struct DesktopPanel {
    shown: Mutex<Option<Panel>>,
    /// Where it is, or goes without ROCI.
    corner: Mutex<Corner>,
    /// The last song's, as the rest changes every second.
    cover: Mutex<Option<(i64, Option<Picture>)>>,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl DesktopPanel {
    pub fn new(corner: Corner) -> Self {
        Self { corner: Mutex::new(corner), ..Self::default() }
    }

    pub fn is_on(&self) -> bool {
        lock(&self.shown).is_some()
    }

    pub fn corner(&self) -> Corner {
        *lock(&self.corner)
    }

    pub fn come_forward(&self) {
        if let Some(panel) = &*lock(&self.shown) {
            panel.come_forward();
        }
    }

    pub fn turn_off(&self) {
        // Unlocked before it waits for the panel's thread, which can be busy here.
        let panel = lock(&self.shown).take();
        drop(panel);
    }
}

/// Turns it on or off.
pub fn set(app: &AppHandle, on: bool) -> Result<()> {
    let tycho = app.state::<Tycho>();
    if !on {
        tycho.panel.turn_off();
        return Ok(());
    }
    let content = content(app, &tycho);
    let handle = app.clone();
    let mut shown = lock(&tycho.panel.shown);
    if shown.is_none() {
        let corner = tycho.panel.corner();
        *shown = Some(Panel::start(corner, content, move |action| act(&handle, action))?);
    }
    Ok(())
}

/// Shows what's playing now, or the daily signal.
pub fn update(app: &AppHandle) {
    let tycho = app.state::<Tycho>();
    if tycho.panel.is_on() {
        let content = content(app, &tycho);
        if let Some(panel) = &*lock(&tycho.panel.shown) {
            panel.show(content);
        }
    }
}

fn content(app: &AppHandle, tycho: &Tycho) -> Content {
    let is_idle = tycho.deck.state().queue.current().is_none();
    // Before the library is locked, as it needs that itself.
    let signal = if is_idle { signal::today(app, tycho) } else { None };
    let library = tycho.library();
    if let Some(content) = playing(tycho, &library) {
        return content;
    }
    let offered = signal.and_then(|signal| Some((library.album(signal.album)?, signal.reason)));
    let Some((album, reason)) = offered else {
        return Content::new("Nothing is playing".into(), "Tycho".into(), Now::Nothing);
    };
    let now = Now::Signal { reason };
    let mut content = Content::new(album.title.clone(), album.artist.clone(), now);
    content.cover = cover(tycho, &library, album.id);
    content
}

fn playing(tycho: &Tycho, library: &Library) -> Option<Content> {
    let state = tycho.deck.state();
    let item: &Item = state.queue.current()?;
    let (position_ms, duration_ms) = (state.position_ms, item.duration_ms);
    let duration = duration_ms.max(position_ms).max(1);
    let enough = enough_ms(duration_ms);
    let song = library.song(item.song);
    let heard = song.map_or(0, |song| song.heard);

    let share = |at: u64| at as f32 / duration as f32;
    let mark = match state.heard_at_ms {
        Some(at) if heard == 1 => Some(Mark::Charted(share(at))),
        None if heard == 0 => {
            // Where that will be if it goes on from here, as skipped parts don't count.
            let goal = position_ms + enough.saturating_sub(state.listened_ms);
            (goal < duration).then(|| Mark::Goal(share(goal)))
        }
        _ => None,
    };
    let lit = match heard {
        0 => DARK + (1.0 - DARK) * (state.listened_ms as f32 / enough as f32).min(1.0),
        _ => 1.0,
    };
    let file = || item.path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
    let title = song.map_or_else(file, |song| song.title());
    let about = match &state.no_device {
        Some(_) => "Waiting for a sound device".into(),
        None => song.map(|song| song.artist()).unwrap_or_default(),
    };
    let now = Now::Playing { position_ms, duration_ms, paused: state.paused, mark };
    let id = item.song;
    drop(state);
    let mut content = Content::new(title, about, now);
    (content.cover, content.lit) = (cover(tycho, library, id), lit);
    Some(content)
}

fn cover(tycho: &Tycho, library: &Library, song: i64) -> Option<Picture> {
    let mut last = lock(&tycho.panel.cover);
    if let Some((of, cover)) = &*last
        && *of == song
    {
        return cover.clone();
    }
    let files: Vec<&Path> = library
        .album_of(song)
        .into_iter()
        .flat_map(|album| library.songs_of(album))
        .map(|song| song.path.as_path())
        .collect();
    let path = library.song(song).map(|song| song.path.as_path());
    let cover = path.and_then(|path| tycho.covers.tiny(path, &files)).map(Arc::new);
    *last = Some((song, cover.clone()));
    cover
}

/// Called from the panel's thread. Returns the volume if that was changed.
fn act(app: &AppHandle, action: Action) -> Option<f32> {
    let tycho = app.state::<Tycho>();
    let (duration_ms, is_idle) = {
        let state = tycho.deck.state();
        let current = state.queue.current();
        (current.map_or(0, |item| item.duration_ms), current.is_none())
    };
    match action {
        Action::Open => desktop::show_main(app),
        Action::Back => tycho.deck.back(),
        Action::Play if !is_idle => tycho.deck.play_pause(),
        Action::Play => match signal::current(&tycho) {
            Some(signal) => player::play_album(app, &tycho, signal.album),
            None => player::start_shuffle(&tycho),
        },
        Action::Next if !is_idle => tycho.deck.skip(),
        Action::Next => {
            if let Err(e) = signal::swap(app, &tycho) {
                eprintln!("{e:#}");
            }
        }
        Action::Seek(share) => tycho.deck.seek((duration_ms as f32 * share) as u64),
        Action::Volume(by) => {
            let volume = (tycho.deck.state().volume + by).clamp(0.0, 1.0);
            tycho.deck.set_volume(volume);
            return Some(volume);
        }
        Action::Moved(corner) => *lock(&tycho.panel.corner) = corner,
    }
    None
}
