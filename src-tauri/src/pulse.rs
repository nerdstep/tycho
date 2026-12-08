//! The beat and the spectrum of what's playing, handed to the star field just before they're
//! heard, while it shows.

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

/// How long before something is heard it's handed over, so it arrives in time.
const AHEAD: Duration = Duration::from_millis(120);
/// How often to look for what's due.
const EVERY: Duration = Duration::from_millis(30);

/// Whether the star field wants the pulse, and the thread that hands it over, once there is one.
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

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
struct LevelsView {
    in_ms: u32,
    /// From the lowest notes to the highest, each from 0 to 255.
    bands: Vec<u8>,
}

/// What's about to be heard.
#[derive(Serialize, Clone)]
struct SoundView {
    beats: Vec<BeatView>,
    levels: Vec<LevelsView>,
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

/// Hands over the beats and the spectrum as they come due, and sleeps while they're not wanted,
/// or once the window is closed without saying so.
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
        let (beats, levels) = pulse.due(AHEAD);
        if !beats.is_empty() || !levels.is_empty() {
            let in_ms = |after: Duration| u32::try_from(after.as_millis()).unwrap_or(u32::MAX);
            let sound = SoundView {
                beats: beats
                    .iter()
                    .map(|due| BeatView { in_ms: in_ms(due.after), strength: due.strength })
                    .collect(),
                levels: levels
                    .iter()
                    .map(|due| LevelsView { in_ms: in_ms(due.after), bands: due.bands.to_vec() })
                    .collect(),
            };
            let _ = app.emit_to(MAIN_WINDOW, "sound", sound);
        }
        thread::sleep(EVERY);
    }
}
