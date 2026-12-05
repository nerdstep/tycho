//! A small player on the desktop, behind all windows, docked to ROCI's overlay if that's there.
//!
//! This began as a copy of ROCI's `overlay/mod.rs`, and costs as little: Windows draws it directly
//! instead of a web page, and while something covers it, nothing is drawn. Unlike ROCI's, it takes
//! clicks, and a hotkey brings it in front of other windows for a moment.

mod paint;

use std::{
    mem::size_of,
    ptr::{null, null_mut},
    sync::{Arc, Mutex, PoisonError, mpsc::channel},
    thread::JoinHandle,
    time::{Duration, Instant},
};

use anyhow::{Context, Result, bail};
use image::RgbImage;
use serde::{Deserialize, Serialize};
use windows_sys::{
    Win32::{
        Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM},
        System::{LibraryLoader::GetModuleHandleW, Threading::GetCurrentThreadId},
        UI::{
            Accessibility::{HWINEVENTHOOK, SetWinEventHook, UnhookWinEvent},
            Controls::WM_MOUSELEAVE,
            HiDpi::{
                DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForWindow,
                SetThreadDpiAwarenessContext,
            },
            Input::KeyboardAndMouse::{
                MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, RegisterHotKey, TME_LEAVE, TRACKMOUSEEVENT,
                TrackMouseEvent, UnregisterHotKey,
            },
            WindowsAndMessaging::{
                CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW,
                EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_MINIMIZEEND, EVENT_SYSTEM_MINIMIZESTART,
                FindWindowExW, FindWindowW, GA_ROOT, GW_HWNDPREV, GetAncestor, GetClassNameW,
                GetMessageW, GetWindow, GetWindowRect, HWND_NOTOPMOST, HWND_TOPMOST, IDC_ARROW,
                IDC_HAND, IsWindowVisible, LoadCursorW, MSG, PostThreadMessageW, RegisterClassW,
                SPI_GETWORKAREA, SW_SHOWNOACTIVATE, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE,
                SetCursor, SetTimer, SetWindowPos, ShowWindow, SystemParametersInfoW,
                WINEVENT_OUTOFCONTEXT, WM_APP, WM_DISPLAYCHANGE, WM_DPICHANGED, WM_HOTKEY,
                WM_LBUTTONUP, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_QUIT, WM_SETTINGCHANGE, WM_TIMER,
                WNDCLASSW, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_POPUP,
                WindowFromPoint,
            },
        },
    },
    w,
};

use paint::Spot;

/// How often it looks where ROCI's overlay is, and whether it's still where it should be.
const LOOK_EVERY_MS: u32 = 2000;
/// How long it stays in front after the hotkey, unless the mouse is on it.
const IN_FRONT: Duration = Duration::from_secs(6);
/// How long the volume is shown after it was changed here.
const NOTE: Duration = Duration::from_millis(1500);
/// One step of the mouse wheel.
const VOLUME_STEP: f32 = 0.05;
const WHEEL_STEP: f32 = 120.0;
/// Between the two panels, and between a panel and the edge of the screen. In units.
const GAP: f32 = 8.0;
const MARGIN: f32 = 16.0;

/// Something happened to the windows, so it may be covered or not any more.
const WINDOWS_CHANGED: u32 = WM_APP;
/// There's something else to show.
const CONTENT_CHANGED: u32 = WM_APP + 1;
const COME_FORWARD: u32 = WM_APP + 2;

/// As people know it.
pub const HOTKEY: &str = "Ctrl+Alt+T";

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Corner {
    TopLeft,
    TopRight,
    BottomLeft,
    #[default]
    BottomRight,
}

/// What the panel shows.
#[derive(Debug, Clone, Default)]
pub struct Content {
    pub title: String,
    /// Below the title.
    pub about: String,
    pub cover: Option<Arc<RgbImage>>,
    /// How bright the cover is, from 0 to 1.
    pub lit: f32,
    pub now: Now,
    /// Instead of the time.
    note: Option<String>,
}

#[derive(Debug, Clone, Default)]
pub enum Now {
    #[default]
    Nothing,
    /// The daily signal, while nothing plays.
    Signal {
        reason: String,
    },
    Playing {
        position_ms: u64,
        duration_ms: u64,
        paused: bool,
        mark: Option<Mark>,
    },
}

/// On the bar, with how far along it is from 0 to 1.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Mark {
    /// Where the track will be charted.
    Goal(f32),
    /// Where that happened just now.
    Charted(f32),
}

impl Content {
    pub fn new(title: String, about: String, now: Now) -> Self {
        Self { title, about, now, lit: 1.0, ..Self::default() }
    }
}

/// What someone did with the panel. The buttons mean something else while nothing plays.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Action {
    /// The song was clicked.
    Open,
    Back,
    Play,
    Next,
    /// How far along the song it is, from 0 to 1.
    Seek(f32),
    /// By how much, from 0 to 1.
    Volume(f32),
    /// It's in another corner now, as ROCI's overlay is there.
    Moved(Corner),
}

/// Shows the panel until it's dropped.
pub struct Panel {
    content: Arc<Mutex<Content>>,
    thread: Option<JoinHandle<()>>,
    thread_id: u32,
}

impl Panel {
    /// `act` is called from the panel's thread. Returns the new volume, to show it.
    pub fn start(
        corner: Corner,
        content: Content,
        act: impl Fn(Action) -> Option<f32> + Send + 'static,
    ) -> Result<Self> {
        let content = Arc::new(Mutex::new(content));
        let shared = content.clone();
        let (ready, started) = channel();
        let thread = std::thread::Builder::new().name("panel".into()).spawn(move || {
            let view = View::open(corner, shared, Box::new(act));
            // SAFETY: no arguments.
            let _ = ready.send(view.as_ref().map(|_| unsafe { GetCurrentThreadId() }).map_err(
                |e| anyhow::anyhow!("{e:#}"), // the error stays here, with the view
            ));
            if let Ok(view) = view {
                view.run();
            }
        })?;
        let thread_id = started.recv().context("the panel's thread stopped")??;
        Ok(Self { content, thread: Some(thread), thread_id })
    }

    pub fn show(&self, content: Content) {
        *self.content.lock().unwrap_or_else(PoisonError::into_inner) = content;
        self.tell(CONTENT_CHANGED);
    }

    /// In front of other windows, for a moment.
    pub fn come_forward(&self) {
        self.tell(COME_FORWARD);
    }

    fn tell(&self, message: u32) {
        // SAFETY: plain values. The thread has a message queue, since it made a window.
        unsafe { PostThreadMessageW(self.thread_id, message, 0, 0) };
    }
}

impl Drop for Panel {
    fn drop(&mut self) {
        self.tell(WM_QUIT);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

struct View {
    window: HWND,
    hooks: [HWINEVENTHOOK; 2],
    act: Box<dyn Fn(Action) -> Option<f32>>,
    content: Arc<Mutex<Content>>,
    panel: paint::Panel,
    corner: Corner,
    /// Where it was drawn last, and whether something has changed since.
    place: RECT,
    stale: bool,
    /// What the mouse is on. `None` if it's nothing to press.
    pointed: Option<Spot>,
    has_mouse: bool,
    /// Until when it's in front of other windows.
    in_front: Option<Instant>,
    /// What's shown instead of the time, and until when.
    note: Option<(String, Instant)>,
    /// Less than a whole step of the mouse wheel.
    wheel: f32,
}

impl Drop for View {
    fn drop(&mut self) {
        // SAFETY: all were made on this thread, and are freed once.
        unsafe {
            UnregisterHotKey(null_mut(), 1);
            self.hooks.iter().for_each(|&hook| {
                UnhookWinEvent(hook);
            });
            DestroyWindow(self.window);
        }
    }
}

unsafe extern "system" fn window_proc(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if matches!(message, WM_DISPLAYCHANGE | WM_DPICHANGED | WM_SETTINGCHANGE) {
        tell_thread();
    }
    // SAFETY: passes on what Windows gave.
    unsafe { DefWindowProcW(window, message, wparam, lparam) }
}

unsafe extern "system" fn on_event(
    _: HWINEVENTHOOK,
    _: u32,
    _: HWND,
    _: i32,
    _: i32,
    _: u32,
    _: u32,
) {
    tell_thread();
}

/// Both of the above run on the panel's thread, in the middle of getting a message.
fn tell_thread() {
    // SAFETY: plain values.
    unsafe { PostThreadMessageW(GetCurrentThreadId(), WINDOWS_CHANGED, 0, 0) };
}

impl View {
    fn open(
        corner: Corner,
        content: Arc<Mutex<Content>>,
        act: Box<dyn Fn(Action) -> Option<f32>>,
    ) -> Result<Self> {
        let class = w!("Tycho panel");
        // SAFETY: valid pointers to texts that end with a 0. The class may exist already from
        // an earlier panel, and then it's the same.
        let window = unsafe {
            SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
            let app = GetModuleHandleW(null());
            let about = WNDCLASSW {
                lpfnWndProc: Some(window_proc),
                hInstance: app,
                lpszClassName: class,
                ..Default::default()
            };
            RegisterClassW(&about);
            // Not in the taskbar, and never active, so a click doesn't take the keyboard away
            // from another window.
            let style = WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE;
            let (none, menu) = (null_mut(), null_mut());
            CreateWindowExW(style, class, class, WS_POPUP, 0, 0, 1, 1, none, menu, app, null())
        };
        if window.is_null() {
            bail!("creating the panel failed: {}", std::io::Error::last_os_error());
        }
        // SAFETY: plain values. If something else has it already, the panel works without.
        let has_hotkey = unsafe {
            let keys = MOD_CONTROL | MOD_ALT | MOD_NOREPEAT;
            RegisterHotKey(null_mut(), 1, keys, u32::from(b'T'))
        };
        if has_hotkey == 0 {
            eprintln!("{HOTKEY} is in use by another program");
        }
        let hook = |from, to| {
            // SAFETY: the function has the right signature and lives as long as the program.
            unsafe {
                SetWinEventHook(from, to, null_mut(), Some(on_event), 0, 0, WINEVENT_OUTOFCONTEXT)
            }
        };
        let hooks = [
            hook(EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND),
            hook(EVENT_SYSTEM_MINIMIZESTART, EVENT_SYSTEM_MINIMIZEEND),
        ];
        Ok(Self {
            window,
            hooks,
            act,
            content,
            panel: paint::Panel::default(),
            corner,
            place: RECT::default(),
            stale: true,
            pointed: None,
            has_mouse: false,
            in_front: None,
            note: None,
            wheel: 0.0,
        })
    }

    fn run(mut self) {
        self.look();
        // SAFETY: an open window.
        unsafe { ShowWindow(self.window, SW_SHOWNOACTIVATE) };
        self.look();
        let mut message = MSG::default();
        // SAFETY: a valid out-pointer.
        while unsafe { GetMessageW(&mut message, null_mut(), 0, 0) } > 0 {
            match message.message {
                WM_TIMER | WINDOWS_CHANGED => self.look(),
                CONTENT_CHANGED => {
                    self.stale = true;
                    self.draw_if_seen();
                }
                WM_HOTKEY if self.in_front.is_some() => self.go_back(),
                WM_HOTKEY | COME_FORWARD => self.come_forward(),
                WM_MOUSEMOVE => self.point(position(message.lParam)),
                WM_MOUSELEAVE => self.leave(),
                WM_LBUTTONUP => self.press(position(message.lParam)),
                WM_MOUSEWHEEL => self.turn((message.wParam >> 16) as i16),
                // SAFETY: a message from GetMessageW.
                _ => {
                    unsafe { DispatchMessageW(&message) };
                }
            }
        }
    }

    /// Makes sure it's where it should be, and draws it if something has changed.
    fn look(&mut self) {
        // SAFETY: an open window. The same number replaces the timer that's there.
        unsafe { SetTimer(self.window, 1, LOOK_EVERY_MS, None) };
        let roci = roci();
        if self.in_front.is_some_and(|until| !self.has_mouse && Instant::now() >= until) {
            self.go_back();
        } else if self.in_front.is_none() {
            stay_on_desktop(self.window, roci.map(|(window, _)| window));
        }
        if self.note.as_ref().is_some_and(|(_, until)| Instant::now() >= *until) {
            self.note = None;
            self.stale = true;
        }
        let (place, corner) = self.where_to(roci.map(|(_, place)| place));
        if corner != self.corner {
            self.corner = corner;
            (self.act)(Action::Moved(corner));
        }
        if !is_same(place, self.place) {
            self.place = place;
            // Even if it's covered there, or it would stay where it was.
            self.draw();
        }
        self.draw_if_seen();
    }

    /// How many pixels one unit of the design is.
    fn scale(&self) -> f32 {
        // SAFETY: an open window.
        unsafe { GetDpiForWindow(self.window) }.max(96) as f32 / 96.0
    }

    fn where_to(&self, roci: Option<RECT>) -> (RECT, Corner) {
        let mut area = RECT::default();
        // The main screen, without the taskbar.
        // SAFETY: a valid pointer.
        unsafe { SystemParametersInfoW(SPI_GETWORKAREA, 0, (&raw mut area).cast(), 0) };
        match roci {
            Some(roci) => next_to(area, roci, self.scale()),
            None => (in_corner(area, self.corner, self.scale()), self.corner),
        }
    }

    fn draw_if_seen(&mut self) {
        if self.stale && self.can_be_seen() {
            self.draw();
        }
    }

    fn draw(&mut self) {
        self.stale = false;
        let mut content = self.content.lock().unwrap_or_else(PoisonError::into_inner).clone();
        content.note = self.note.as_ref().map(|(text, _)| text.clone());
        self.panel.draw(self.window, self.place, self.scale(), &content, self.pointed);
    }

    /// Whether any part of it isn't covered. Looks at what's on top in a few places.
    fn can_be_seen(&self) -> bool {
        let r = self.place;
        let inside = (r.right - r.left) / 10;
        let (left, right) = (r.left + inside, r.right - inside);
        let (top, bottom) = (r.top + inside, r.bottom - inside);
        let middle = ((left + right) / 2, (top + bottom) / 2);
        let places = [(left, top), (right, top), (left, bottom), (right, bottom), middle];
        places.into_iter().any(|(x, y)| {
            // SAFETY: plain values. A window can close at any time, and then this finds none.
            let top = unsafe { GetAncestor(WindowFromPoint(POINT { x, y }), GA_ROOT) };
            top == self.window || is_desktop(top)
        })
    }

    fn come_forward(&mut self) {
        self.in_front = Some(Instant::now() + IN_FRONT);
        self.set_level(HWND_TOPMOST);
        self.draw();
    }

    fn go_back(&mut self) {
        self.in_front = None;
        self.set_level(HWND_NOTOPMOST);
        stay_on_desktop(self.window, roci().map(|(window, _)| window));
    }

    fn set_level(&self, level: HWND) {
        let how = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE;
        // SAFETY: an open window.
        unsafe { SetWindowPos(self.window, level, 0, 0, 0, 0, how) };
    }

    /// What's at a place in the window, in pixels.
    fn spot(&self, (x, y): (i32, i32)) -> Option<Spot> {
        let scale = self.scale();
        let width = (self.place.right - self.place.left) as f32 / scale;
        let content = self.content.lock().unwrap_or_else(PoisonError::into_inner);
        Spot::at(x as f32 / scale, y as f32 / scale, width, &content.now)
    }

    fn point(&mut self, at: (i32, i32)) {
        if !self.has_mouse {
            self.has_mouse = true;
            let mut event = TRACKMOUSEEVENT {
                cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                dwFlags: TME_LEAVE,
                hwndTrack: self.window,
                dwHoverTime: 0,
            };
            // SAFETY: a valid pointer.
            unsafe { TrackMouseEvent(&mut event) };
        }
        let spot = self.spot(at);
        let cursor = if spot.is_some() { IDC_HAND } else { IDC_ARROW };
        // SAFETY: cursors that Windows brings along.
        unsafe { SetCursor(LoadCursorW(null_mut(), cursor)) };
        // The bar looks the same wherever it's pointed at.
        let changed = |spot: Option<Spot>| spot.filter(|spot| !matches!(spot, Spot::Bar(_)));
        if changed(spot) != changed(self.pointed) {
            self.stale = true;
        }
        self.pointed = spot;
        self.draw_if_seen();
    }

    fn leave(&mut self) {
        (self.has_mouse, self.pointed, self.stale) = (false, None, true);
        if self.in_front.is_some() {
            self.in_front = Some(Instant::now() + IN_FRONT);
        }
        self.draw_if_seen();
    }

    fn press(&mut self, at: (i32, i32)) {
        let action = match self.spot(at) {
            Some(Spot::Song) => Action::Open,
            Some(Spot::Back) => Action::Back,
            Some(Spot::Play) => Action::Play,
            Some(Spot::Next) => Action::Next,
            Some(Spot::Bar(share)) => Action::Seek(share),
            None => return,
        };
        (self.act)(action);
    }

    /// Touchpads send many small steps.
    fn turn(&mut self, by: i16) {
        self.wheel += f32::from(by) / WHEEL_STEP;
        let steps = self.wheel.trunc();
        if steps == 0.0 {
            return;
        }
        self.wheel -= steps;
        if let Some(volume) = (self.act)(Action::Volume(steps * VOLUME_STEP)) {
            let text = format!("Volume {:.0}%", volume * 100.0);
            self.note = Some((text, Instant::now() + NOTE));
            self.stale = true;
            self.draw_if_seen();
            // SAFETY: an open window. `look` sets the usual time again.
            unsafe { SetTimer(self.window, 1, NOTE.as_millis() as u32 + 50, None) };
        }
    }
}

/// In the window. Can be negative.
fn position(lparam: LPARAM) -> (i32, i32) {
    (i32::from(lparam as i16), i32::from((lparam >> 16) as i16))
}

fn is_same(a: RECT, b: RECT) -> bool {
    (a.left, a.top, a.right, a.bottom) == (b.left, b.top, b.right, b.bottom)
}

/// ROCI's overlay, and where it is.
fn roci() -> Option<(HWND, RECT)> {
    let mut place = RECT::default();
    // SAFETY: the name ends with a 0, and the pointer is valid. The window can close at any time,
    // and then these fail.
    unsafe {
        let window = FindWindowW(w!("ROCI overlay"), null());
        let is_there = !window.is_null()
            && IsWindowVisible(window) != 0
            && GetWindowRect(window, &mut place) != 0;
        is_there.then_some((window, place))
    }
}

/// On top of ROCI's overlay, or below it if that's at the top of the screen. Also which corner
/// that is.
fn next_to(area: RECT, roci: RECT, scale: f32) -> (RECT, Corner) {
    let px = |units: f32| (units * scale).round() as i32;
    let is_low = roci.top + roci.bottom > area.top + area.bottom;
    let is_right = roci.left + roci.right > area.left + area.right;
    let top = match is_low {
        true => roci.top - px(GAP) - px(paint::HEIGHT),
        false => roci.bottom + px(GAP),
    };
    let corner = match (is_low, is_right) {
        (false, false) => Corner::TopLeft,
        (false, true) => Corner::TopRight,
        (true, false) => Corner::BottomLeft,
        (true, true) => Corner::BottomRight,
    };
    (RECT { top, bottom: top + px(paint::HEIGHT), ..roci }, corner)
}

fn in_corner(area: RECT, corner: Corner, scale: f32) -> RECT {
    let px = |units: f32| (units * scale).round() as i32;
    let (width, height, margin) = (px(paint::WIDTH), px(paint::HEIGHT), px(MARGIN));
    let left = match corner {
        Corner::TopLeft | Corner::BottomLeft => area.left + margin,
        Corner::TopRight | Corner::BottomRight => area.right - margin - width,
    };
    let top = match corner {
        Corner::TopLeft | Corner::TopRight => area.top + margin,
        Corner::BottomLeft | Corner::BottomRight => area.bottom - margin - height,
    };
    RECT { left, top, right: left + width, bottom: top + height }
}

fn is_desktop(window: HWND) -> bool {
    let mut class = [0u16; 16];
    // SAFETY: `class` is writable for its length. Finds nothing if the window is gone.
    let len = unsafe { GetClassNameW(window, class.as_mut_ptr(), class.len() as i32) };
    let class = String::from_utf16_lossy(&class[..len.max(0) as usize]);
    matches!(class.as_str(), "Progman" | "WorkerW")
}

/// The window with the desktop's icons.
fn desktop() -> Option<HWND> {
    let icons = w!("SHELLDLL_DefView");
    // SAFETY: the names end with a 0. A window can close at any time, and then these return
    // null.
    unsafe {
        let main = FindWindowExW(null_mut(), null_mut(), w!("Progman"), null());
        if !main.is_null() && !FindWindowExW(main, null_mut(), icons, null()).is_null() {
            return Some(main);
        }
        // Some wallpaper changes move the icons into one of these.
        let mut worker = null_mut();
        loop {
            worker = FindWindowExW(null_mut(), worker, w!("WorkerW"), null());
            if worker.is_null() {
                return (!main.is_null()).then_some(main);
            }
            if !FindWindowExW(worker, null_mut(), icons, null()).is_null() {
                return Some(worker);
            }
        }
    }
}

/// Puts it right above the desktop. "Show desktop" raises the desktop above all windows
/// rather than hiding them, so just staying at the back isn't enough.
///
/// ROCI's overlay does the same. So this one goes above that, or they'd trade places forever.
fn stay_on_desktop(window: HWND, roci: Option<HWND>) {
    let Some(desktop) = desktop() else { return };
    // SAFETY: open windows, or errors if one just closed.
    unsafe {
        let mut above = GetWindow(desktop, GW_HWNDPREV);
        if Some(above) == roci {
            above = GetWindow(above, GW_HWNDPREV);
        }
        if above != window {
            // Null means at the top.
            SetWindowPos(window, above, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const AREA: RECT = RECT { left: 0, top: 0, right: 1000, bottom: 800 };

    fn parts(r: RECT) -> (i32, i32, i32, i32) {
        (r.left, r.top, r.right, r.bottom)
    }

    #[test]
    fn without_roci_it_has_a_corner() {
        let at = |corner, scale| parts(in_corner(AREA, corner, scale));
        let (w, h) = (paint::WIDTH as i32, paint::HEIGHT as i32);
        assert_eq!(at(Corner::TopLeft, 1.0), (16, 16, 16 + w, 16 + h));
        assert_eq!(at(Corner::BottomRight, 1.0), (984 - w, 784 - h, 984, 784));
        let (left, top, right, _) = at(Corner::TopRight, 2.0);
        assert_eq!((right - left, top, right), (2 * w, 32, 968));
    }

    #[test]
    fn it_docks_to_roci() {
        let h = paint::HEIGHT as i32;
        let low = RECT { left: 16, top: 635, right: 252, bottom: 784 };
        let (place, corner) = next_to(AREA, low, 1.0);
        assert_eq!(parts(place), (16, 627 - h, 252, 627));
        assert_eq!(corner, Corner::BottomLeft);

        // Also if it's wider than expected.
        let high = RECT { left: 684, top: 16, right: 984, bottom: 165 };
        let (place, corner) = next_to(AREA, high, 1.0);
        assert_eq!(parts(place), (684, 173, 984, 173 + h));
        assert_eq!(corner, Corner::TopRight);
    }

    #[test]
    fn positions_can_be_negative() {
        assert_eq!(position(0x0005_0003), (3, 5));
        assert_eq!(position(0xFFFE_FFFF_u32 as LPARAM), (-1, -2));
    }
}
