//! The beat of what's playing, handed to the star field just before it's heard, while it shows.

use std::{
    sync::{
        Mutex, PoisonError,
        atomic::{AtomicBool, Ordering::Relaxed},
    },
    thread::{self, Thread},
    time::Duration,
};

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, State};

use crate::{Tycho, desktop::MAIN_WINDOW};

/// How long before a beat is heard it's handed over, so it arrives in time.
const AHEAD: Duration = Duration::from_millis(120);
/// How often to look for beats that are due.
const EVERY: Duration = Duration::from_millis(30);

/// Whether the star field wants the beat, and the thread that hands it over, once there is one.
#[derive(Default)]
pub struct Beats {
    on: AtomicBool,
    thread: Mutex<Option<Thread>>,
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
struct BeatView {
    /// How long until it's heard.
    in_ms: u32,
    /// From 0 to 1.
    strength: f32,
}

/// The star field shows, with something playing, or not anymore.
#[tauri::command]
pub fn set_pulse(app: AppHandle, tycho: State<'_, Tycho>, on: bool) {
    let Some(pulse) = tycho.deck.pulse() else { return };
    pulse.want(on);
    tycho.beats.on.store(on, Relaxed);
    let mut thread = tycho.beats.thread.lock().unwrap_or_else(PoisonError::into_inner);
    match &*thread {
        Some(waiting) => waiting.unpark(),
        None if on => {
            let started =
                thread::Builder::new().name("pulse".into()).spawn(move || hand_over(&app));
            *thread = started.ok().map(|started| started.thread().clone());
        }
        None => {}
    }
}

/// Hands over the beats as they come due, and sleeps while they're not wanted, or once the
/// window is closed without saying so.
fn hand_over(app: &AppHandle) {
    loop {
        let tycho = app.state::<Tycho>();
        let Some(pulse) = tycho.deck.pulse() else { return };
        if !tycho.beats.on.load(Relaxed) || app.get_webview_window(MAIN_WINDOW).is_none() {
            pulse.want(false);
            tycho.beats.on.store(false, Relaxed);
            thread::park();
            continue;
        }
        for due in pulse.due(AHEAD) {
            let in_ms = u32::try_from(due.after.as_millis()).unwrap_or(u32::MAX);
            let _ = app.emit_to(MAIN_WINDOW, "beat", BeatView { in_ms, strength: due.strength });
        }
        thread::sleep(EVERY);
    }
}
