//! Automatic updates, through Medina's crate, which checks, downloads and installs.
//!
//! What's Tycho's is when nobody would notice an update: with the window closed and nothing
//! playing. Then it installs by itself, on Windows, and Tycho comes back in the tray. With the
//! window open, or music on, it waits for the person to choose.
//!
//! This is a connection that Tycho makes by itself, so it can be turned off.

use std::path::Path;

use medina::updates::{self, Info, Updates};
use tauri::{AppHandle, Emitter, Manager, State};
use tauri_plugin_window_state::AppHandleExt;

use crate::{Tycho, WINDOW_STATE, desktop};

const RELEASES: &str = "https://github.com/nerdstep/tycho/releases/tag/v";
/// Tells the window the version that's ready, once it's downloaded.
const READY: &str = "update-ready";

/// With the setting saved in `folder`. A test copy never replaces itself.
pub fn new(folder: &Path, is_test: bool) -> Updates {
    Updates::saved_in(updates::installed() && !is_test, folder)
        .on_ready(|app, version| {
            let _ = app.emit(READY, version);
        })
        // The installer ends Tycho without the usual exit.
        .before_exit(|app| {
            let _ = app.save_window_state(WINDOW_STATE);
            crate::shut_down(app);
        })
        .unseen_unless(|app| medina::desktop::is_open(app) || is_playing(app))
}

fn is_playing(app: &AppHandle) -> bool {
    let tycho = app.state::<Tycho>();
    let state = tycho.deck.state();
    state.queue.current().is_some() && !state.paused
}

/// Mirrored in `ui/src/api.ts`.
#[tauri::command(async)]
pub fn get_updates(updates: State<Updates>) -> Info {
    updates.info()
}

#[tauri::command(async)]
pub fn set_auto_updates(updates: State<Updates>, on: bool) -> Result<(), String> {
    updates.set_auto(on).map_err(|e| format!("{e:#}"))
}

/// Checks now. Returns the version that's ready to install.
///
/// An `async fn`, which waits for the check. A plain one would have to block on it, and that
/// panics on the thread a command runs on, so the window would wait forever for an answer.
#[tauri::command]
pub async fn check_for_updates(app: AppHandle) -> Result<Option<String>, String> {
    updates::check(&app).await.map_err(|e| format!("{e:#}"))
}

/// Installs the downloaded update and comes back with the window open.
#[tauri::command(async)]
pub fn install_update(app: AppHandle) -> Result<(), String> {
    updates::install(&app, true).map_err(|e| format!("{e:#}"))
}

/// Opens what's new in the version that's ready, in the browser.
#[tauri::command(async)]
pub fn open_release(updates: State<Updates>) -> Result<(), String> {
    let version = updates.ready().ok_or("There’s no update.")?;
    desktop::open_web(&format!("{RELEASES}{version}")).map_err(|e| format!("{e:#}"))
}
