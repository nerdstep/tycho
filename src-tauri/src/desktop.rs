//! The tray icon, and the window it opens.

#[cfg(windows)]
use std::os::windows::process::CommandExt;
use std::{path::Path, process::Command};

use anyhow::{Context, Result, ensure};
use medina::desktop;
pub use medina::desktop::MAIN_WINDOW;
use tauri::{
    AppHandle, Manager, Theme, WebviewUrl, WebviewWindow, WebviewWindowBuilder,
    menu::{IsMenuItem, MenuItem, PredefinedMenuItem},
    window::Color,
};

#[cfg(windows)]
use tauri::menu::CheckMenuItem;
#[cfg(windows)]
use tycho_core::panel::HOTKEY;

#[cfg(windows)]
use crate::panel;
use crate::{Tycho, library, player};

/// The theme's `--background` in light and in dark, so nothing flashes while the page loads.
const LIGHT: Color = Color(0xf5, 0xf6, 0xfa, 0xff);
const DARK: Color = Color(0x0b, 0x0d, 0x1a, 0xff);

/// Opens the window, or brings it to the front.
pub fn show_main(app: &AppHandle) {
    desktop::show_main(app, build);
}

/// Builds the window, when there's none. It's left hidden: Medina shows it once it has its
/// colors and window-state has put it back where it was.
fn build(app: &AppHandle) -> tauri::Result<WebviewWindow> {
    /// What it was designed for.
    const WANTED: (f64, f64) = (1180.0, 800.0);
    // Something may have changed since it was last open.
    library::refresh(app, false);
    let (width, height) = desktop::fit_screen(app, WANTED);
    // No theme of its own, so it takes the app's: the system's until the page sets the one
    // someone chose, and theirs for every window after that. The first window of a run still
    // opens in the system's colors when they chose the other one, as only the page knows that.
    let window = WebviewWindowBuilder::new(app, MAIN_WINDOW, WebviewUrl::default())
        .title("Tycho")
        .inner_size(width, height)
        .min_inner_size(360.0, 480.0)
        .visible(false)
        .build()?;
    let background = match window.theme() {
        Ok(Theme::Light) => LIGHT,
        _ => DARK,
    };
    // A window without it still works, and a hidden one would stay hidden.
    if let Err(e) = window.set_background_color(Some(background)) {
        eprintln!("coloring the window failed: {e}");
    }
    Ok(window)
}

pub fn setup_tray(app: &AppHandle) -> tauri::Result<()> {
    let item = |id, text| MenuItem::with_id(app, id, text, true, None::<&str>);
    let separator = || PredefinedMenuItem::separator(app);
    // Only Windows has the panel so far.
    #[cfg(windows)]
    let has_panel = app.state::<Tycho>().panel.is_on();
    #[cfg(windows)]
    let panel =
        CheckMenuItem::with_id(app, "panel", "Desktop widget", true, has_panel, None::<&str>)?;
    #[cfg(windows)]
    let forward =
        MenuItem::with_id(app, "forward", "Bring the widget forward", has_panel, Some(HOTKEY))?;
    let (pause, skip, shuffle) =
        (item("pause", "Play or pause")?, item("skip", "Next")?, item("shuffle", "Shuffle")?);
    let separators = [
        separator()?,
        separator()?,
        #[cfg(windows)]
        separator()?,
    ];
    // Between "Open Tycho" and "Quit Tycho", which every app's tray menu has.
    let between: &[&dyn IsMenuItem<tauri::Wry>] = &[
        &separators[0],
        &pause,
        &skip,
        &shuffle,
        &separators[1],
        #[cfg(windows)]
        &panel,
        #[cfg(windows)]
        &forward,
        #[cfg(windows)]
        &separators[2],
    ];
    #[cfg(windows)]
    let (panel, forward) = (panel.clone(), forward.clone());
    desktop::setup_tray(app, "Tycho", between, show_main, move |app, item| match item {
        "pause" => in_background(app, |tycho| tycho.deck.play_pause()),
        "skip" => in_background(app, |tycho| tycho.deck.skip()),
        "shuffle" => in_background(app, player::start_shuffle),
        // The click has already changed the check mark.
        #[cfg(windows)]
        "panel" => {
            if let Err(e) = panel::set(app, panel.is_checked().unwrap_or(false)) {
                eprintln!("showing the panel failed: {e:#}");
            }
            let tycho = app.state::<Tycho>();
            let is_on = tycho.panel.is_on();
            let _ = panel.set_checked(is_on);
            let _ = forward.set_enabled(is_on);
            tycho.save_settings();
        }
        #[cfg(windows)]
        "forward" => app.state::<Tycho>().panel.come_forward(),
        _ => {}
    })?;
    Ok(())
}

/// Medina's, for what only needs Tycho.
fn in_background(app: &AppHandle, act: impl FnOnce(&Tycho) + Send + 'static) {
    desktop::in_background(app, |app| {
        act(&app.state::<Tycho>());
        Ok(())
    });
}

/// Opens the file's folder in Explorer or Finder, with the file selected.
pub fn show_file(path: &Path) -> Result<()> {
    ensure!(path.exists(), "{} isn’t there anymore.", path.display());
    reveal(path)
}

#[cfg(windows)]
fn reveal(path: &Path) -> Result<()> {
    // Explorer has its own idea of quotes. A path can't have any.
    let select = format!("/select,\"{}\"", path.display());
    Command::new("explorer.exe").raw_arg(select).spawn().context("opening Explorer failed")?;
    Ok(())
}

/// `open` hands the file to Finder and quits. Waiting for it means no zombie is left behind.
#[cfg(target_os = "macos")]
fn reveal(path: &Path) -> Result<()> {
    let status = Command::new("open").arg("-R").arg(path).status();
    ensure!(status.context("opening Finder failed")?.success(), "Finder couldn’t show it.");
    Ok(())
}

/// Quits, from the settings menu, as "Quit Tycho" in the tray does. The music stops, and what was
/// listened to is saved first.
#[tauri::command]
pub fn quit(app: AppHandle) {
    app.exit(0);
}

/// Opens a web page in the browser. Only Tycho's own: nothing from a page or a tag.
pub fn open_web(url: &str) -> Result<()> {
    ensure!(url.starts_with("https://") && !url.contains(['"', ' ']), "That isn’t a web page.");
    ensure!(browse(url), "Opening the browser didn’t work.");
    Ok(())
}

/// Whether the browser opened it.
#[cfg(windows)]
fn browse(url: &str) -> bool {
    use windows::{
        Win32::{
            System::Com::{
                COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoInitializeEx, CoUninitialize,
            },
            UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL},
        },
        core::{HSTRING, PCWSTR, w},
    };
    let url = HSTRING::from(url);
    // Explorer opens a folder instead of a web address with a query, so Windows itself is asked,
    // which opens it in the browser someone chose. That needs COM on the thread that asks, which
    // a thread of Tauri's may not have, or have the other kind of.
    std::thread::spawn(move || {
        // SAFETY: COM is set up and taken down on this thread only, and the strings outlive the
        // call, which needs no window.
        unsafe {
            let com = CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE);
            let opened = ShellExecuteW(
                None,
                w!("open"),
                &url,
                PCWSTR::null(),
                PCWSTR::null(),
                SW_SHOWNORMAL,
            );
            if com.is_ok() {
                CoUninitialize();
            }
            // Anything above 32 says it worked.
            opened.0 as usize > 32
        }
    })
    .join()
    .unwrap_or(false)
}

/// `open` hands it to the browser someone chose, as an argument and not through a shell.
#[cfg(target_os = "macos")]
fn browse(url: &str) -> bool {
    Command::new("open").arg(url).status().is_ok_and(|status| status.success())
}

/// Text to go in a web address, with everything but letters, digits and "-._~" written as bytes.
pub fn url_encoded(text: &str) -> String {
    let mut encoded = String::new();
    for byte in text.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                encoded.push(char::from(byte));
            }
            byte => encoded.push_str(&format!("%{byte:02X}")),
        }
    }
    encoded
}

/// Says what's playing when someone points at the tray icon. Only for the main thread.
pub fn show_playing(app: &AppHandle) {
    /// Windows cuts it off there.
    const LONGEST: usize = 127;
    let Some(tray) = desktop::tray(app) else { return };
    let tycho = app.state::<Tycho>();
    let playing = {
        let library = tycho.library();
        let song = tycho.deck.state().queue.current().map(|current| current.song);
        song.and_then(|id| library.song(id))
            .map(|song| format!("{} – {}", song.title(), song.artist()))
    };
    let text: String = playing.unwrap_or("Tycho".into()).chars().take(LONGEST).collect();
    let _ = tray.set_tooltip(Some(text));
}
