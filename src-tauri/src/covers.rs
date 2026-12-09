//! Gives the window its covers, as `http://cover.localhost/small/<album>` and `/large/<song>`,
//! and the covers a site has for an album, as `/offer/<album>/<site>`.
//! On macOS the same paths are under `cover://localhost/`.

use std::{
    path::Path,
    sync::{Mutex, PoisonError},
};

use tauri::{
    Manager, Runtime, UriSchemeContext, UriSchemeResponder,
    http::{Request, Response, StatusCode, header},
};

use crate::Tycho;

/// How many covers are made at once. A list asks for dozens.
static WORKERS: [Mutex<()>; 4] = [const { Mutex::new(()) }; 4];

pub fn serve<R: Runtime>(
    context: UriSchemeContext<'_, R>,
    request: Request<Vec<u8>>,
    responder: UriSchemeResponder,
) {
    let app = context.app_handle().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let tycho = app.state::<Tycho>();
        let path = request.uri().path();
        // A cover a site has, which changes when it's looked for again.
        let offered = path.strip_prefix("/offer/").and_then(|rest| {
            let (album, site) = rest.split_once('/')?;
            crate::cover_art::offer(&tycho, album.parse().ok()?, site)
        });
        let response = match offered {
            Some((picture, kind)) => Response::builder()
                .header(header::CONTENT_TYPE, kind)
                .header(header::CACHE_CONTROL, "no-store")
                .body(picture),
            None => match find(&tycho, path) {
                Some(jpeg) => Response::builder()
                    .header(header::CONTENT_TYPE, "image/jpeg")
                    // Until the window is closed, about. Tycho keeps its own copy.
                    .header(header::CACHE_CONTROL, "max-age=3600")
                    .body(jpeg),
                None => Response::builder().status(StatusCode::NOT_FOUND).body(Vec::new()),
            },
        };
        if let Ok(response) = response {
            responder.respond(response);
        }
    });
}

fn find(tycho: &Tycho, path: &str) -> Option<Vec<u8>> {
    let (size, id) = path.trim_start_matches('/').split_once('/')?;
    let id: i64 = id.parse().ok()?;
    let (song, album) = {
        // Only for a moment, as making a cover takes longer.
        let library = tycho.library.read().unwrap_or_else(PoisonError::into_inner);
        let album = if size == "large" { library.album_of(id) } else { library.album(id) }?;
        let files = album.songs.iter().filter_map(|(_, song)| library.song(*song));
        let files: Vec<_> = files.map(|song| song.path.clone()).collect();
        (library.song(id)?.path.clone(), files)
    };
    let album: Vec<&Path> = album.iter().map(|path| path.as_path()).collect();
    let worker = &WORKERS[id.unsigned_abs() as usize % WORKERS.len()];
    let _turn = worker.lock().unwrap_or_else(PoisonError::into_inner);
    let cover = match size {
        "large" => tycho.covers.large(&song, &album),
        _ => tycho.covers.small(&album),
    };
    cover.unwrap_or_else(|e| {
        eprintln!("no cover for {}: {e:#}", song.display());
        None
    })
}
