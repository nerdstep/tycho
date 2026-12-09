mod cover_art;
mod covers;
mod desktop;
mod library;
#[cfg(windows)]
mod media;
#[cfg(windows)]
mod panel;
mod player;
mod pulse;
mod signal;
mod tidy;
mod updates;

use std::{path::PathBuf, sync::RwLock};

use medina::store;
use serde::{Deserialize, Serialize};
use tauri::{Manager, RunEvent, WindowEvent};
use tauri_plugin_window_state::StateFlags;
use tycho_core::{Covers, Db, Deck, Library, panel::Corner};

/// What window-state remembers. Not visibility: the window only exists while it's open.
const WINDOW_STATE: StateFlags = StateFlags::all().difference(StateFlags::VISIBLE);

pub struct Tycho {
    /// Everything that's kept is in here.
    folder: PathBuf,
    library: RwLock<Library>,
    scans: library::Scans,
    deck: Deck,
    signal: signal::Current,
    #[cfg(windows)]
    panel: panel::DesktopPanel,
    covers: Covers,
    /// Whether someone said yes to looking things up online, and what was found.
    lookups: tidy::Lookups,
    /// The beat of what's playing, while the star field wants it.
    beats: pulse::Beats,
}

impl Tycho {
    fn open_db(&self) -> anyhow::Result<Db> {
        open_db(&self.folder)
    }

    fn save_settings(&self) {
        #[cfg(windows)]
        let (panel, corner) = (self.panel.is_on(), self.panel.corner());
        // No panel here yet, so what was saved stays.
        #[cfg(not(windows))]
        let Settings { panel, corner, .. } = store::load(&self.folder.join(SETTINGS));
        let settings = Settings {
            volume: self.deck.state().volume,
            panel,
            corner,
            lookups: self.lookups.allowed(),
            discogs: self.lookups.discogs(),
        };
        if let Err(e) = store::save(&self.folder.join(SETTINGS), &settings) {
            eprintln!("saving the settings failed: {e:#}");
        }
    }
}

/// What quitting does last. An update's installer ends Tycho without the usual exit, so it
/// does this first.
fn shut_down(app: &tauri::AppHandle) {
    let tycho = app.state::<Tycho>();
    tycho.save_settings();
    #[cfg(windows)]
    tycho.panel.turn_off();
    tycho.deck.shut_down();
}

/// Every thread that needs the database has a connection of its own.
fn open_db(folder: &std::path::Path) -> anyhow::Result<Db> {
    Db::open(&folder.join("tycho.db"))
}

const SETTINGS: &str = "settings.json";

#[derive(Serialize, Deserialize)]
#[serde(default)]
struct Settings {
    /// From 0 to 1.
    volume: f32,
    /// Whether it's on the desktop, and in which corner without ROCI.
    panel: bool,
    corner: Corner,
    /// Whether things may be looked up online, which needs a yes first.
    lookups: bool,
    /// The token someone made at Discogs for Tycho, so Discogs is asked too.
    #[serde(skip_serializing_if = "Option::is_none")]
    discogs: Option<String>,
}

impl Default for Settings {
    fn default() -> Self {
        Self { volume: 0.6, panel: false, corner: Corner::default(), lookups: false, discogs: None }
    }
}

pub fn run() {
    // The app's version, which is the release's, and not the library's.
    tycho_core::lookup::set_version(env!("CARGO_PKG_VERSION"));
    // A folder of its own for a test copy, which can then run next to the real one.
    let test_folder = std::env::var_os("TYCHO_DATA_DIR").map(PathBuf::from);
    let mut builder = tauri::Builder::default();
    if test_folder.is_none() {
        builder = builder
            // Must be first: a second launch just opens the running app's window.
            .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| desktop::show_main(app)))
            .plugin(
                tauri_plugin_window_state::Builder::default()
                    .with_state_flags(WINDOW_STATE)
                    .build(),
            );
    }
    let is_test = test_folder.is_some();
    builder
        .plugin(tauri_plugin_dialog::init())
        .plugin(medina::updates::plugin())
        .register_asynchronous_uri_scheme_protocol("cover", covers::serve)
        .invoke_handler(tauri::generate_handler![
            pulse::set_pulse,
            library::get_library,
            library::search,
            library::judge,
            library::suggest_folder,
            library::choose_folder,
            library::add_folder,
            library::forget_folder,
            library::look_for_changes,
            library::show_file,
            library::show_song,
            player::get_player,
            player::play,
            player::play_now,
            player::play_next,
            player::add,
            player::play_from,
            player::remove,
            player::clear,
            player::shuffle,
            player::back,
            player::skip,
            player::play_pause,
            player::seek,
            player::set_volume,
            player::dismiss,
            signal::get_signal,
            signal::swap_signal,
            signal::dismiss_signal,
            tidy::get_tidy,
            tidy::accept_gap,
            tidy::skip_gap,
            tidy::undo_fixes,
            tidy::plan_writing,
            tidy::apply_fixes,
            tidy::allow_lookups,
            tidy::look_up,
            tidy::set_discogs,
            tidy::search_for,
            tidy::open_discogs_tokens,
            tidy::show_found,
            cover_art::find_covers,
            cover_art::choose_cover,
            cover_art::cover_sides,
            cover_art::cover_of,
            updates::get_updates,
            updates::set_auto_updates,
            updates::check_for_updates,
            updates::install_update,
            updates::open_release,
            desktop::quit,
        ])
        .setup(move |app| {
            let folder = match test_folder {
                Some(folder) => folder,
                None => app.path().app_data_dir()?,
            };
            let db = open_db(&folder)?;
            app.manage(updates::new(&folder, is_test));
            let library = Library::new(db.songs()?);
            let covers = Covers::new(folder.join("covers"));
            covers.choose(tidy::chosen_covers(&db)?);
            let settings: Settings = store::load(&folder.join(SETTINGS));
            let handle = app.handle().clone();
            let deck = Deck::start(db, settings.volume, move |change| {
                player::changed(&handle, change);
            })?;
            app.manage(Tycho {
                covers,
                folder,
                library: RwLock::new(library),
                scans: Default::default(),
                signal: Default::default(),
                #[cfg(windows)]
                panel: panel::DesktopPanel::new(settings.corner),
                lookups: tidy::Lookups::new(settings.lookups, settings.discogs),
                beats: pulse::Beats::default(),
                deck,
            });
            #[cfg(windows)]
            if settings.panel
                && let Err(e) = panel::set(app.handle(), true)
            {
                eprintln!("showing the panel failed: {e:#}");
            }
            desktop::setup_tray(app.handle())?;
            // There's music without it, too.
            #[cfg(windows)]
            match media::MediaKeys::new(app.handle()) {
                Ok(keys) => drop(app.manage(keys)),
                Err(e) => eprintln!("media keys won't work: {e:#}"),
            }
            library::back_up(app.handle());
            #[cfg(windows)]
            signal::watch(app.handle());
            medina::updates::start(app.handle())?;
            // After an update that installed by itself, it stays in the tray.
            if medina::desktop::starts_open(std::env::args()) {
                desktop::show_main(app.handle());
            }
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("error while starting Tycho")
        .run(|app, event| {
            // Closing the window destroys it, which frees WebView2's memory. The music goes on,
            // and the app stays in the tray. Quitting from there comes with an exit code.
            medina::desktop::stay_in_tray(&event);
            match event {
                // macOS: clicking the Dock icon while the window is closed.
                #[cfg(target_os = "macos")]
                RunEvent::Reopen { .. } => desktop::show_main(app),
                RunEvent::WindowEvent { event: WindowEvent::Destroyed, .. } => {
                    app.state::<Tycho>().save_settings();
                }
                RunEvent::Exit => shut_down(app),
                _ => {}
            }
        });
}
