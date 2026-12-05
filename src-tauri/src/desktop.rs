//! The tray icon, and the window it opens.

use std::{os::windows::process::CommandExt, path::Path, process::Command};

use anyhow::{Context, Result, ensure};
use tauri::{
    AppHandle, Manager, Theme, WebviewUrl, WebviewWindowBuilder,
    menu::{CheckMenuItem, Menu, MenuItem, PredefinedMenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    window::Color,
};

use tycho_core::panel::HOTKEY;

use crate::{Tycho, library, panel, player};

pub const MAIN_WINDOW: &str = "main";
const TRAY: &str = "main";
/// The page's own, so nothing flashes while it loads.
const BACKGROUND: Color = Color(0x0b, 0x0d, 0x1a, 0xff);

/// Opens the window, or brings it to the front.
pub fn show_main(app: &AppHandle) {
    if let Some(window) = app.get_webview_window(MAIN_WINDOW) {
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
        return;
    }
    // Something may have changed since it was last open.
    library::refresh(app, false);
    let app = app.clone();
    // On its own thread: on Windows, creating a window inside an event handler deadlocks.
    std::thread::spawn(move || {
        let (width, height) = size(&app);
        let window = WebviewWindowBuilder::new(&app, MAIN_WINDOW, WebviewUrl::default())
            .title("Tycho")
            .inner_size(width, height)
            .min_inner_size(360.0, 480.0)
            .theme(Some(Theme::Dark))
            .background_color(BACKGROUND)
            .build();
        if let Err(e) = window {
            eprintln!("opening the window failed: {e}");
        }
    });
}

/// What it was designed for, or what the screen has room for.
fn size(app: &AppHandle) -> (f64, f64) {
    const WANTED: (f64, f64) = (1180.0, 800.0);
    /// The title bar, and a little space.
    const AROUND: f64 = 48.0;
    let Ok(Some(screen)) = app.primary_monitor() else { return WANTED };
    let room = screen.work_area().size.to_logical::<f64>(screen.scale_factor());
    (WANTED.0.min(room.width - AROUND), WANTED.1.min(room.height - AROUND))
}

pub fn setup_tray(app: &AppHandle) -> tauri::Result<()> {
    let item = |id, text| MenuItem::with_id(app, id, text, true, None::<&str>);
    let separator = || PredefinedMenuItem::separator(app);
    let has_panel = app.state::<Tycho>().panel.is_on();
    let panel = CheckMenuItem::with_id(
        app,
        "panel",
        "Panel on the desktop",
        true,
        has_panel,
        None::<&str>,
    )?;
    let forward =
        MenuItem::with_id(app, "forward", "Bring the panel forward", has_panel, Some(HOTKEY))?;
    let menu = Menu::with_items(
        app,
        &[
            &item("open", "Open Tycho")?,
            &separator()?,
            &item("pause", "Play or pause")?,
            &item("skip", "Next")?,
            &item("shuffle", "Shuffle")?,
            &separator()?,
            &panel,
            &forward,
            &separator()?,
            &item("quit", "Quit Tycho")?,
        ],
    )?;
    let mut tray = TrayIconBuilder::with_id(TRAY)
        .tooltip("Tycho")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(move |app, event| match event.id().as_ref() {
            "open" => show_main(app),
            "pause" => in_background(app, |tycho| tycho.deck.play_pause()),
            "skip" => in_background(app, |tycho| tycho.deck.skip()),
            "shuffle" => in_background(app, player::start_shuffle),
            // The click has already changed the check mark.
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
            "forward" => app.state::<Tycho>().panel.come_forward(),
            "quit" => app.exit(0),
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                show_main(tray.app_handle());
            }
        });
    if let Some(icon) = app.default_window_icon() {
        tray = tray.icon(icon.clone());
    }
    tray.build(app)?;
    Ok(())
}

/// Menu events arrive on the main thread. Other threads need that one to change the tray, so
/// it mustn't wait for them.
fn in_background(app: &AppHandle, act: impl FnOnce(&Tycho) + Send + 'static) {
    let app = app.clone();
    std::thread::spawn(move || act(&app.state::<Tycho>()));
}

/// Opens the file's folder in Explorer, with the file selected.
pub fn show_file(path: &Path) -> Result<()> {
    ensure!(path.exists(), "{} isn’t there anymore.", path.display());
    // Explorer has its own idea of quotes. A path can't have any.
    let select = format!("/select,\"{}\"", path.display());
    Command::new("explorer.exe").raw_arg(select).spawn().context("opening Explorer failed")?;
    Ok(())
}

/// Opens a web page in the browser. Only Tycho's own: nothing from a page or a tag.
pub fn open_web(url: &str) -> Result<()> {
    use windows::{
        Win32::{
            System::Com::{
                COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoInitializeEx, CoUninitialize,
            },
            UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL},
        },
        core::{HSTRING, PCWSTR, w},
    };
    ensure!(url.starts_with("https://") && !url.contains(['"', ' ']), "That isn’t a web page.");
    let url = HSTRING::from(url);
    // Explorer opens a folder instead of a web address with a query, so Windows itself is asked,
    // which opens it in the browser someone chose. That needs COM on the thread that asks, which
    // a thread of Tauri's may not have, or have the other kind of.
    let opened = std::thread::spawn(move || {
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
    .unwrap_or(false);
    ensure!(opened, "Opening the browser didn’t work.");
    Ok(())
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
    let Some(tray) = app.tray_by_id(TRAY) else { return };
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
