//! The daily signal, as the window shows it.

use std::sync::{Mutex, MutexGuard, PoisonError};

use anyhow::Result;
use serde::Serialize;
use tauri::{AppHandle, Emitter, State};
use tycho_core::signal::{self, Answer, Signal};

use crate::Tycho;

/// The one that's on offer, as of the last time someone looked.
#[derive(Default)]
pub struct Current(Mutex<Option<Signal>>);

impl Current {
    fn lock(&self) -> MutexGuard<'_, Option<Signal>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[derive(Serialize, Clone)]
pub struct SignalView {
    album: i64,
    reason: String,
}

fn view(signal: &Option<Signal>) -> Option<SignalView> {
    let signal = signal.as_ref()?;
    Some(SignalView { album: signal.album, reason: signal.reason.clone() })
}

/// Today's, which is chosen when it's first asked for.
#[tauri::command(async)]
pub fn get_signal(tycho: State<'_, Tycho>) -> Result<Option<SignalView>, String> {
    // One at a time, or two would be chosen.
    let mut current = tycho.signal.lock();
    let library = tycho.library();
    let today = tycho.open_db().and_then(|db| signal::today(&db, &library));
    *current = today.map_err(|e| format!("{e:#}"))?;
    Ok(view(&current))
}

#[tauri::command(async)]
pub fn swap_signal(app: AppHandle, tycho: State<'_, Tycho>) -> Result<(), String> {
    let mut current = tycho.signal.lock();
    let Some(id) = current.as_ref().map(|signal| signal.id) else { return Ok(()) };
    let library = tycho.library();
    let next = tycho.open_db().and_then(|db| signal::swap(&db, &library, id));
    let next = next.map_err(|e| format!("{e:#}"))?;
    if next.is_none() {
        return Err("There’s no other forgotten album right now.".into());
    }
    *current = next;
    let _ = app.emit("signal", view(&current));
    Ok(())
}

/// Not today.
#[tauri::command(async)]
pub fn dismiss_signal(app: AppHandle, tycho: State<'_, Tycho>) -> Result<(), String> {
    answer(&app, &tycho, Answer::Dismissed).map_err(|e| format!("{e:#}"))
}

fn answer(app: &AppHandle, tycho: &Tycho, answer: Answer) -> Result<()> {
    let mut current = tycho.signal.lock();
    if let Some(id) = current.as_ref().map(|signal| signal.id) {
        tycho.open_db()?.answer(id, answer)?;
        *current = None;
        let _ = app.emit("signal", view(&current));
    }
    Ok(())
}

/// Whether one of these songs is on the album that's on offer. Picking it is the answer, wherever
/// that was done.
pub fn takes(app: &AppHandle, tycho: &Tycho, songs: &[i64]) -> bool {
    let album = tycho.signal.lock().as_ref().map(|signal| signal.album);
    let Some(album) = album else { return false };
    let is_on_it = {
        let library = tycho.library();
        songs.iter().any(|song| library.album_of(*song).is_some_and(|on| on.id == album))
    };
    if is_on_it && let Err(e) = answer(app, tycho, Answer::Played) {
        eprintln!("saving the answer to the signal failed: {e:#}");
    }
    is_on_it
}
