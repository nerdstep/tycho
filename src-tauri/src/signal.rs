//! The daily signal, as the window shows it.

use std::sync::{Mutex, MutexGuard, PoisonError};
#[cfg(windows)]
use std::time::Duration;

use anyhow::{Result, ensure};
use serde::Serialize;
use tauri::{AppHandle, Emitter, State};
use tycho_core::signal::{self, Answer, Signal};

use crate::Tycho;
#[cfg(windows)]
use crate::panel;

#[cfg(windows)]
const LOOK_EVERY: Duration = Duration::from_secs(10 * 60);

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
fn look(tycho: &Tycho) -> Result<Option<Signal>> {
    // One at a time, or two would be chosen.
    let mut current = tycho.signal.lock();
    let library = tycho.library();
    *current = signal::today(&tycho.open_db()?, &library)?;
    Ok(current.clone())
}

/// The same for the panel. Tells the window as well if that's another one than before.
#[cfg(windows)]
pub fn today(app: &AppHandle, tycho: &Tycho) -> Option<Signal> {
    let before = current(tycho);
    let today = look(tycho).unwrap_or_else(|e| {
        eprintln!("looking for a signal failed: {e:#}");
        None
    });
    if today != before {
        let _ = app.emit("signal", view(&today));
    }
    today
}

/// As of the last time someone looked.
#[cfg(windows)]
pub fn current(tycho: &Tycho) -> Option<Signal> {
    tycho.signal.lock().clone()
}

/// The panel is always there, so it has to notice when a new day starts.
#[cfg(windows)]
pub fn watch(app: &AppHandle) {
    let app = app.clone();
    std::thread::spawn(move || {
        loop {
            std::thread::sleep(LOOK_EVERY);
            panel::update(&app);
        }
    });
}

#[tauri::command(async)]
pub fn get_signal(tycho: State<'_, Tycho>) -> Result<Option<SignalView>, String> {
    look(&tycho).map(|signal| view(&signal)).map_err(|e| format!("{e:#}"))
}

#[tauri::command(async)]
pub fn swap_signal(app: AppHandle, tycho: State<'_, Tycho>) -> Result<(), String> {
    swap(&app, &tycho).map_err(|e| format!("{e:#}"))
}

pub fn swap(app: &AppHandle, tycho: &Tycho) -> Result<()> {
    let next = {
        let mut current = tycho.signal.lock();
        let Some(id) = current.as_ref().map(|signal| signal.id) else { return Ok(()) };
        let next = signal::swap(&tycho.open_db()?, &tycho.library(), id)?;
        ensure!(next.is_some(), "There’s no other forgotten album right now.");
        *current = next;
        view(&current)
    };
    let _ = app.emit("signal", next);
    #[cfg(windows)]
    panel::update(app);
    Ok(())
}

/// Not today.
#[tauri::command(async)]
pub fn dismiss_signal(app: AppHandle, tycho: State<'_, Tycho>) -> Result<(), String> {
    answer(&app, &tycho, Answer::Dismissed).map_err(|e| format!("{e:#}"))
}

fn answer(app: &AppHandle, tycho: &Tycho, answer: Answer) -> Result<()> {
    {
        let mut current = tycho.signal.lock();
        let Some(id) = current.as_ref().map(|signal| signal.id) else { return Ok(()) };
        tycho.open_db()?.answer(id, answer)?;
        *current = None;
    }
    let _ = app.emit("signal", None::<SignalView>);
    #[cfg(windows)]
    panel::update(app);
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
