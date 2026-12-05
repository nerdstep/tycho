//! Media keys, and what's playing in Windows' own controls.

use std::{
    path::Path,
    sync::{Mutex, PoisonError},
    time::{Duration, Instant},
};

use anyhow::Result;
use tauri::{AppHandle, Manager};
use tycho_core::{Change, Song, State};
use windows::{
    Foundation::{TimeSpan, TypedEventHandler},
    Media::{
        MediaPlaybackStatus, MediaPlaybackType, PlaybackPositionChangeRequestedEventArgs,
        SystemMediaTransportControls, SystemMediaTransportControlsButton as Button,
        SystemMediaTransportControlsButtonPressedEventArgs,
        SystemMediaTransportControlsTimelineProperties,
    },
    Storage::Streams::{DataWriter, InMemoryRandomAccessStream, RandomAccessStreamReference},
    Win32::{
        System::WinRT::ISystemMediaTransportControlsInterop,
        UI::WindowsAndMessaging::{CreateWindowExW, WINDOW_EX_STYLE, WINDOW_STYLE},
    },
    core::{HSTRING, factory, w},
};

use crate::Tycho;

/// Windows moves the position by itself, and only needs to hear it now and then.
const TELL_EVERY: Duration = Duration::from_secs(5);
/// More than that isn't just imprecise.
const JUMP_MS: u64 = 1500;

pub struct MediaKeys {
    controls: SystemMediaTransportControls,
    told: Mutex<Told>,
}

/// What Windows knows.
#[derive(Default)]
struct Told {
    /// The item, and whether it's paused.
    playing: Option<(u64, bool)>,
    position_ms: u64,
    at: Option<Instant>,
}

impl MediaKeys {
    /// Has to be called on the main thread, which takes care of the window's messages.
    pub fn new(app: &AppHandle) -> Result<Self> {
        // The controls belong to a window, and Tycho's own comes and goes. This one is never seen.
        // SAFETY: a window of a class that Windows brings along. It lives as long as the app.
        let window = unsafe {
            CreateWindowExW(
                WINDOW_EX_STYLE(0),
                w!("STATIC"),
                w!("Tycho media keys"),
                WINDOW_STYLE(0),
                0,
                0,
                0,
                0,
                None,
                None,
                None,
                None,
            )
        }?;
        let interop =
            factory::<SystemMediaTransportControls, ISystemMediaTransportControlsInterop>()?;
        // SAFETY: the window exists.
        let controls: SystemMediaTransportControls = unsafe { interop.GetForWindow(window) }?;
        controls.SetIsEnabled(false)?;
        controls.SetIsPlayEnabled(true)?;
        controls.SetIsPauseEnabled(true)?;
        controls.SetIsNextEnabled(true)?;
        controls.SetIsPreviousEnabled(true)?;

        let handle = app.clone();
        controls.ButtonPressed(&TypedEventHandler::new(
            move |_,
                  pressed: windows::core::Ref<
                SystemMediaTransportControlsButtonPressedEventArgs,
            >| {
                let tycho = handle.state::<Tycho>();
                match pressed.ok()?.Button()? {
                    Button::Play => tycho.deck.pause(false),
                    Button::Pause | Button::Stop => tycho.deck.pause(true),
                    Button::Next => tycho.deck.skip(),
                    Button::Previous => tycho.deck.back(),
                    _ => {}
                }
                Ok(())
            },
        ))?;
        let handle = app.clone();
        controls.PlaybackPositionChangeRequested(&TypedEventHandler::new(
            move |_, asked: windows::core::Ref<PlaybackPositionChangeRequestedEventArgs>| {
                let to = asked.ok()?.RequestedPlaybackPosition()?.Duration / 10_000;
                handle.state::<Tycho>().deck.seek(to.max(0) as u64);
                Ok(())
            },
        ))?;
        Ok(Self { controls, told: Mutex::default() })
    }

    pub fn show(&self, tycho: &Tycho, change: Change) {
        if matches!(change, Change::Heard { .. }) {
            return;
        }
        if let Err(e) = self.update(tycho) {
            eprintln!("telling Windows what's playing failed: {e:#}");
        }
    }

    fn update(&self, tycho: &Tycho) -> Result<()> {
        let mut told = self.told.lock().unwrap_or_else(PoisonError::into_inner);
        let library = tycho.library();
        let (playing, song, position_ms, duration_ms) = {
            let state: &State = &tycho.deck.state();
            let Some(current) = state.queue.current() else {
                if told.playing.take().is_some() {
                    self.controls.DisplayUpdater()?.ClearAll()?;
                    self.controls.SetIsEnabled(false)?;
                }
                return Ok(());
            };
            let playing = (current.id, state.paused);
            (playing, current.song, state.position_ms, current.duration_ms)
        };
        let before = told.playing;
        if before != Some(playing) {
            let paused = playing.1;
            self.controls.SetIsEnabled(true)?;
            self.controls.SetPlaybackStatus(match paused {
                true => MediaPlaybackStatus::Paused,
                false => MediaPlaybackStatus::Playing,
            })?;
        }
        let passed = told.at.map_or(Duration::MAX, |at| at.elapsed());
        let expected = told.position_ms.saturating_add(passed.as_millis() as u64);
        let is_late = passed >= TELL_EVERY || expected.abs_diff(position_ms) > JUMP_MS;
        if before != Some(playing) || is_late {
            (told.playing, told.position_ms, told.at) =
                (Some(playing), position_ms, Some(Instant::now()));
            self.show_position(position_ms, duration_ms)?;
        }
        let is_other = before.is_none_or(|(id, _)| id != playing.0);
        drop(told);
        if is_other && let Some(song) = library.song(song).cloned() {
            let album = library.album_of(song.id);
            let files = album.iter().flat_map(|album| &album.songs);
            let files: Vec<_> =
                files.filter_map(|(_, id)| Some(library.song(*id)?.path.clone())).collect();
            let title = album.map(|album| album.title.clone()).unwrap_or_default();
            drop(library);
            let files: Vec<&Path> = files.iter().map(|path| path.as_path()).collect();
            let cover = tycho.covers.large(&song.path, &files).ok().flatten();
            self.show_song(&song, &title, cover.as_deref())?;
        }
        Ok(())
    }

    fn show_position(&self, position_ms: u64, duration_ms: u64) -> Result<()> {
        let span = |ms: u64| TimeSpan { Duration: ms as i64 * 10_000 };
        let timeline = SystemMediaTransportControlsTimelineProperties::new()?;
        timeline.SetEndTime(span(duration_ms))?;
        timeline.SetMaxSeekTime(span(duration_ms))?;
        timeline.SetPosition(span(position_ms.min(duration_ms)))?;
        Ok(self.controls.UpdateTimelineProperties(&timeline)?)
    }

    fn show_song(&self, song: &Song, album: &str, cover: Option<&[u8]>) -> Result<()> {
        let display = self.controls.DisplayUpdater()?;
        display.ClearAll()?;
        display.SetType(MediaPlaybackType::Music)?;
        let music = display.MusicProperties()?;
        music.SetTitle(&HSTRING::from(song.title()))?;
        music.SetArtist(&HSTRING::from(song.artist()))?;
        music.SetAlbumTitle(&HSTRING::from(album))?;
        if let Some(jpeg) = cover {
            let stream = InMemoryRandomAccessStream::new()?;
            let writer = DataWriter::CreateDataWriter(&stream)?;
            writer.WriteBytes(jpeg)?;
            writer.StoreAsync()?.join()?;
            writer.DetachStream()?;
            stream.Seek(0)?;
            display.SetThumbnail(&RandomAccessStreamReference::CreateFromStream(&stream)?)?;
        }
        Ok(display.Update()?)
    }
}
