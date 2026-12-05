//! Draws the panel: a see-through card like ROCI's, with the song and its controls.
//!
//! This began as a copy of ROCI's `overlay/paint.rs`. GDI knows nothing about transparency, so it
//! only draws the shapes of letters. They're colored and put together with the rest here.

use std::{mem::size_of, ptr::null_mut, sync::Arc};

use image::{
    RgbImage,
    imageops::{FilterType, resize},
};
use windows_sys::{
    Win32::{
        Foundation::{HWND, POINT, RECT, SIZE},
        Graphics::Gdi::{
            AC_SRC_ALPHA, AC_SRC_OVER, ANTIALIASED_QUALITY, BITMAPINFO, BITMAPINFOHEADER,
            BLENDFUNCTION, CreateCompatibleDC, CreateDIBSection, CreateFontW, DIB_RGB_COLORS,
            DT_END_ELLIPSIS, DT_NOPREFIX, DT_RIGHT, DT_SINGLELINE, DT_VCENTER, DeleteDC,
            DeleteObject, DrawTextW, GdiFlush, HBITMAP, HDC, HFONT, SelectObject, SetBkMode,
            SetTextColor, TRANSPARENT,
        },
        UI::WindowsAndMessaging::{ULW_ALPHA, UpdateLayeredWindow},
    },
    w,
};

use super::{Content, Mark, Now};

/// In units of the design, which are pixels at 100%. ROCI's overlay has the same width.
pub const WIDTH: f32 = 236.0;
pub const HEIGHT: f32 = 118.0;
const PADDING: f32 = 14.0;
const CORNER: f32 = 12.0;
const COVER: f32 = 44.0;
const COVER_CORNER: f32 = 6.0;
const FONT: f32 = 13.0;
/// Where the text next to the cover starts.
const TEXT_LEFT: f32 = PADDING + COVER + 10.0;
const BAR: f32 = 4.0;
/// Where the bar and the buttons have their middle.
const BAR_MIDDLE: f32 = 71.0;
const BUTTONS_MIDDLE: f32 = 95.0;
const BUTTON: f32 = 13.0;

type Color = [f32; 3];
const CARD: Color = [11.0, 13.0, 26.0];
const CARD_ALPHA: f32 = 0.72;
const LABEL: Color = [168.0, 172.0, 198.0];
const VALUE: Color = [232.0, 234.0, 245.0];
const DATA: Color = [124.0, 220.0, 247.0];
const STAR: Color = [230.0, 248.0, 255.0];
const EMPTY: Color = [27.0, 31.0, 56.0];

/// What can be pressed.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Spot {
    /// The cover and the text next to it.
    Song,
    Back,
    Play,
    Next,
    /// How far along it is, from 0 to 1.
    Bar(f32),
}

impl Spot {
    /// What's at a place, in units. Not everything is there all the time.
    pub fn at(x: f32, y: f32, width: f32, now: &Now) -> Option<Self> {
        let is_playing = matches!(now, Now::Playing { .. });
        let near = |middle: f32| (x - middle).hypot(y - BUTTONS_MIDDLE) <= BUTTON;
        let Buttons { back, play, next } = Buttons::new(now);
        let inside = (PADDING..=width - PADDING).contains(&x);
        match () {
            () if near(play) => Some(Self::Play),
            () if back.is_some_and(near) => Some(Self::Back),
            () if next.is_some_and(near) => Some(Self::Next),
            () if is_playing && inside && (y - BAR_MIDDLE).abs() <= 8.0 => {
                Some(Self::Bar((x - PADDING) / (width - 2.0 * PADDING)))
            }
            () if inside && (PADDING..=PADDING + COVER).contains(&y) => Some(Self::Song),
            () => None,
        }
    }
}

/// Where their middle is, for those that are there.
struct Buttons {
    back: Option<f32>,
    play: f32,
    next: Option<f32>,
}

impl Buttons {
    fn new(now: &Now) -> Self {
        let first = PADDING + BUTTON;
        match now {
            Now::Playing { .. } => {
                Self { back: Some(first), play: first + 31.0, next: Some(first + 62.0) }
            }
            Now::Signal { .. } => Self { back: None, play: first, next: Some(first + 31.0) },
            Now::Nothing => Self { back: None, play: first, next: None },
        }
    }

    /// Where there's room for text.
    fn end(&self) -> f32 {
        self.next.unwrap_or(self.play) + BUTTON + 6.0
    }
}

/// What it's drawn with, for as long as the size stays the same.
#[derive(Default)]
pub struct Panel(Option<Surfaces>);

struct Surfaces {
    card: Surface,
    /// White letters on black, before they're colored.
    letters: Surface,
    bold: HFONT,
    plain: HFONT,
    /// The cover as it was given, and as it's shown.
    cover: Option<(Arc<RgbImage>, RgbImage)>,
}

impl Drop for Surfaces {
    fn drop(&mut self) {
        // SAFETY: the surface that used them goes after this, and they're deleted once. Until
        // then Windows keeps the one in use.
        unsafe {
            DeleteObject(self.bold);
            DeleteObject(self.plain);
        }
    }
}

impl Panel {
    pub fn draw(
        &mut self,
        window: HWND,
        place: RECT,
        scale: f32,
        content: &Content,
        pointed: Option<Spot>,
    ) {
        let (width, height) = (place.right - place.left, place.bottom - place.top);
        if self.0.as_ref().is_none_or(|s| (s.card.width, s.card.height) != (width, height)) {
            self.0 = Surfaces::new(width, height, scale);
        }
        let Some(surfaces) = &mut self.0 else { return };
        surfaces.paint(scale, content, pointed);
        let (at, size) = (POINT { x: place.left, y: place.top }, SIZE { cx: width, cy: height });
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: 255,
            AlphaFormat: AC_SRC_ALPHA as u8,
        };
        let from = POINT::default();
        let (dc, screen) = (surfaces.card.dc, null_mut());
        // SAFETY: an open window, and valid pointers.
        unsafe { UpdateLayeredWindow(window, screen, &at, &size, dc, &from, 0, &blend, ULW_ALPHA) };
    }
}

impl Surfaces {
    fn new(width: i32, height: i32, scale: f32) -> Option<Self> {
        let card = Surface::new(width, height)?;
        let letters = Surface::new(width, height)?;
        let font = |weight| {
            // Negative for the height of the letters, without the space above them.
            let size = -(FONT * scale).round() as i32;
            let quality = ANTIALIASED_QUALITY.into();
            let name = w!("Segoe UI");
            // SAFETY: the name ends with a 0.
            unsafe { CreateFontW(size, 0, 0, 0, weight, 0, 0, 0, 1, 0, 0, quality, 0, name) }
        };
        // SAFETY: plain values.
        unsafe {
            SetBkMode(letters.dc, TRANSPARENT as i32);
            SetTextColor(letters.dc, 0x00FF_FFFF);
        }
        Some(Self { card, letters, bold: font(600), plain: font(500), cover: None })
    }

    fn paint(&mut self, scale: f32, content: &Content, pointed: Option<Spot>) {
        self.card.pixels().fill(0);
        let (width, height) = (self.card.width as f32, self.card.height as f32);
        self.card.fill([0.0, 0.0, width, height], CORNER * scale, CARD, CARD_ALPHA);
        let width = width / scale;
        let right = width - PADDING;

        self.paint_cover(scale, content);
        let line =
            |top: f32, left: f32| [left * scale, top * scale, right * scale, (top + 19.0) * scale];
        self.text(&content.title, line(16.0, TEXT_LEFT), VALUE, true, false);
        self.text(&content.about, line(36.0, TEXT_LEFT), LABEL, false, false);

        let buttons = Buttons::new(&content.now);
        let beside = line(BUTTONS_MIDDLE - 10.0, buttons.end());
        let paused = match &content.now {
            Now::Playing { position_ms, duration_ms, paused, mark, .. } => {
                let duration = (*duration_ms).max(*position_ms).max(1) as f32;
                self.paint_bar(scale, right, *position_ms as f32 / duration, *mark);
                let time = format!("{} / {}", clock(*position_ms), clock(*duration_ms));
                let note = content.note.as_ref().unwrap_or(&time);
                self.text(note, beside, LABEL, false, true);
                *paused
            }
            Now::Signal { reason } => {
                self.text(reason, line(BAR_MIDDLE - 12.0, PADDING), LABEL, false, false);
                self.text("Today’s signal", beside, LABEL, false, true);
                true
            }
            Now::Nothing => {
                self.text("Shuffle", beside, LABEL, false, false);
                true
            }
        };

        let mut button = |x: f32, spot: Spot, icon: &[&[(f32, f32)]]| {
            let is_play = spot == Spot::Play;
            let area = [x - BUTTON, BUTTONS_MIDDLE - BUTTON, x + BUTTON, BUTTONS_MIDDLE + BUTTON];
            let area = area.map(|v| v * scale);
            match (is_play, pointed == Some(spot)) {
                (true, true) => self.card.fill(area, f32::MAX, [255.0; 3], 1.0),
                (true, false) => self.card.fill(area, f32::MAX, VALUE, 1.0),
                (false, true) => self.card.fill(area, f32::MAX, VALUE, 0.16),
                (false, false) => {}
            }
            let color = if is_play { CARD } else { VALUE };
            for shape in icon {
                self.card.shape(shape, [x, BUTTONS_MIDDLE], scale, color);
            }
        };
        if let Some(x) = buttons.back {
            button(x, Spot::Back, &[&[(5.0, -5.5), (5.0, 5.5), (-3.5, 0.0)], &bar_shape(-5.0)]);
        }
        button(
            buttons.play,
            Spot::Play,
            match paused {
                true => &[&[(-3.5, -5.5), (-3.5, 5.5), (5.5, 0.0)]],
                false => &[
                    &[(-4.5, -5.0), (-1.2, -5.0), (-1.2, 5.0), (-4.5, 5.0)],
                    &[(1.2, -5.0), (4.5, -5.0), (4.5, 5.0), (1.2, 5.0)],
                ],
            },
        );
        if let Some(x) = buttons.next {
            button(x, Spot::Next, &[&[(-5.0, -5.5), (-5.0, 5.5), (3.5, 0.0)], &bar_shape(3.5)]);
        }
    }

    fn paint_cover(&mut self, scale: f32, content: &Content) {
        let area = [PADDING, PADDING, PADDING + COVER, PADDING + COVER].map(|v| v * scale);
        let corner = COVER_CORNER * scale;
        let Some(cover) = &content.cover else {
            self.cover = None;
            self.card.fill(area, corner, EMPTY, 1.0);
            let middle = PADDING + COVER / 2.0;
            self.card.shape(
                &SPARK.map(|(x, y)| (x * 1.4, y * 1.4)),
                [middle, middle],
                scale,
                LABEL,
            );
            return;
        };
        if self.cover.as_ref().is_none_or(|(given, _)| !Arc::ptr_eq(given, cover)) {
            let size = (COVER * scale).round() as u32;
            let shown = resize(cover.as_ref(), size, size, FilterType::CatmullRom);
            self.cover = Some((cover.clone(), shown));
        }
        if let Some((_, shown)) = &self.cover {
            self.card.picture(shown, [area[0], area[1]], corner, content.lit);
        }
    }

    fn paint_bar(&mut self, scale: f32, right: f32, share: f32, mark: Option<Mark>) {
        let (top, bottom) = (BAR_MIDDLE - BAR / 2.0, BAR_MIDDLE + BAR / 2.0);
        let mut bar = |to: f32, alpha: f32| {
            self.card.fill([PADDING, top, to, bottom].map(|v| v * scale), BAR * scale, DATA, alpha);
        };
        bar(right, 0.18);
        let at = |share: f32| PADDING + (right - PADDING) * share.clamp(0.0, 1.0);
        if share > 0.0 {
            bar(at(share).max(PADDING + BAR), 1.0);
        }
        let middle = |share: f32| [at(share), BAR_MIDDLE];
        match mark {
            Some(Mark::Charted(share)) => self.card.shape(&SPARK, middle(share), scale, STAR),
            Some(Mark::Goal(share)) => {
                let [x, y] = middle(share);
                for (radius, color) in [(4.5, LABEL), (3.0, CARD)] {
                    let ring = [x - radius, y - radius, x + radius, y + radius].map(|v| v * scale);
                    self.card.fill(ring, f32::MAX, color, 1.0);
                }
            }
            None => {}
        }
    }

    /// Cut off with dots if it's too long.
    fn text(&mut self, text: &str, area: [f32; 4], color: Color, bold: bool, to_right: bool) {
        let [left, top, right, bottom] = area.map(|v| v.round() as i32);
        let mut area = RECT { left, top, right, bottom };
        // Nothing outside of it changes, so the rest can be left alone.
        let (top, bottom) = (top.max(0), bottom.min(self.card.height));
        let rows = (top * self.card.width) as usize..(bottom * self.card.width) as usize;
        self.letters.pixels()[rows.clone()].fill(0);
        let text: Vec<u16> = text.encode_utf16().collect();
        let side = if to_right { DT_RIGHT } else { 0 };
        // SAFETY: the text has as many characters as it says. GDI may draw later, until it's
        // asked to finish.
        unsafe {
            SelectObject(self.letters.dc, if bold { self.bold } else { self.plain });
            let how = DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX | DT_END_ELLIPSIS | side;
            DrawTextW(self.letters.dc, text.as_ptr(), text.len() as i32, &mut area, how);
            GdiFlush();
        }
        let letters = &self.letters.pixels()[rows.clone()];
        for (pixel, letter) in self.card.pixels()[rows].iter_mut().zip(letters) {
            if letter & 0xFF != 0 {
                *pixel = over(*pixel, color, (letter & 0xFF) as f32 / 255.0);
            }
        }
    }
}

/// The star from the window, which is drawn with curves there.
const SPARK: [(f32, f32); 8] = [
    (0.0, -8.0),
    (1.7, -1.7),
    (8.0, 0.0),
    (1.7, 1.7),
    (0.0, 8.0),
    (-1.7, 1.7),
    (-8.0, 0.0),
    (-1.7, -1.7),
];

fn bar_shape(left: f32) -> [(f32, f32); 4] {
    [(left, -5.5), (left + 1.6, -5.5), (left + 1.6, 5.5), (left, 5.5)]
}

fn clock(ms: u64) -> String {
    let (minutes, seconds) = (ms / 60_000, ms / 1000 % 60);
    match minutes / 60 {
        0 => format!("{minutes}:{seconds:02}"),
        hours => format!("{hours}:{:02}:{seconds:02}", minutes % 60),
    }
}

/// A bitmap in memory that GDI can draw on too.
struct Surface {
    dc: HDC,
    bitmap: HBITMAP,
    pixels: *mut u32,
    width: i32,
    height: i32,
}

impl Drop for Surface {
    fn drop(&mut self) {
        // SAFETY: both are freed once, the bitmap after what uses it.
        unsafe {
            DeleteDC(self.dc);
            DeleteObject(self.bitmap);
        }
    }
}

impl Surface {
    fn new(width: i32, height: i32) -> Option<Self> {
        let header = BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: width,
            biHeight: -height, // from the top down
            biPlanes: 1,
            biBitCount: 32,
            ..Default::default()
        };
        let info = BITMAPINFO { bmiHeader: header, ..Default::default() };
        let mut pixels = null_mut();
        // SAFETY: valid pointers. What was made is freed if something is missing.
        unsafe {
            let dc = CreateCompatibleDC(null_mut());
            let bitmap = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut pixels, null_mut(), 0);
            let surface = Self { dc, bitmap, pixels: pixels.cast(), width, height };
            if dc.is_null() || bitmap.is_null() {
                return None;
            }
            SelectObject(dc, bitmap);
            Some(surface)
        }
    }

    /// Each is `0xAARRGGBB`, with the colors already multiplied by the first.
    fn pixels(&mut self) -> &mut [u32] {
        let len = (self.width * self.height) as usize;
        // SAFETY: the bitmap has that many pixels, and lives as long as this.
        unsafe { std::slice::from_raw_parts_mut(self.pixels, len) }
    }

    /// Puts a color on every pixel of an area, as much as `cover` says for its middle.
    fn blend(
        &mut self,
        area: [f32; 4],
        color: impl Fn(i32, i32) -> Color,
        cover: impl Fn(f32, f32) -> f32,
    ) {
        let (width, height) = (self.width, self.height);
        let pixels = self.pixels();
        let [left, top, right, bottom] = area;
        for y in (top.floor() as i32).max(0)..(bottom.ceil() as i32).min(height) {
            for x in (left.floor() as i32).max(0)..(right.ceil() as i32).min(width) {
                let cover = cover(x as f32 + 0.5, y as f32 + 0.5);
                if cover > 0.0 {
                    let pixel = &mut pixels[(y * width + x) as usize];
                    *pixel = over(*pixel, color(x, y), cover);
                }
            }
        }
    }

    /// Fills a box with round corners: left, top, right and bottom.
    fn fill(&mut self, area: [f32; 4], corner: f32, color: Color, alpha: f32) {
        self.blend(area, |_, _| color, |x, y| cover([x, y], area, corner) * alpha);
    }

    /// A shape with straight edges around a middle, both in units.
    fn shape(&mut self, points: &[(f32, f32)], middle: [f32; 2], scale: f32, color: Color) {
        /// How many places in a pixel are looked at, in each direction.
        const FINE: usize = 4;
        let points: Vec<(f32, f32)> = points
            .iter()
            .map(|(x, y)| ((middle[0] + x) * scale, (middle[1] + y) * scale))
            .collect();
        let by = |pick: fn(&(f32, f32)) -> f32, most: fn(f32, f32) -> f32, start: f32| {
            points.iter().map(pick).fold(start, most)
        };
        let area = [
            by(|p| p.0, f32::min, f32::MAX),
            by(|p| p.1, f32::min, f32::MAX),
            by(|p| p.0, f32::max, f32::MIN),
            by(|p| p.1, f32::max, f32::MIN),
        ];
        let cover = |x: f32, y: f32| {
            let step = |n: usize| (n as f32 + 0.5) / FINE as f32 - 0.5;
            let places = (0..FINE * FINE).map(|n| (x + step(n % FINE), y + step(n / FINE)));
            places.filter(|place| is_inside(*place, &points)).count() as f32 / (FINE * FINE) as f32
        };
        self.blend(area, |_, _| color, cover);
    }

    /// A picture with round corners, as bright as the window shows a cover that's `lit`.
    fn picture(&mut self, picture: &RgbImage, [left, top]: [f32; 2], corner: f32, lit: f32) {
        let (left, top) = (left.round(), top.round());
        let area = [left, top, left + picture.width() as f32, top + picture.height() as f32];
        let (brightness, saturation) = (0.5 + 0.5 * lit, 0.4 + 0.6 * lit);
        let color = |x: i32, y: i32| {
            let [r, g, b] = picture.get_pixel((x - left as i32) as u32, (y - top as i32) as u32).0;
            let [r, g, b] = [r, g, b].map(|part| f32::from(part) * brightness);
            let gray = 0.213 * r + 0.715 * g + 0.072 * b;
            [r, g, b].map(|part| (gray + (part - gray) * saturation).clamp(0.0, 255.0))
        };
        self.blend(area, color, |x, y| cover([x, y], area, corner));
    }
}

/// Whether a line from there to the side crosses the edge an odd number of times.
fn is_inside((x, y): (f32, f32), points: &[(f32, f32)]) -> bool {
    let next = points.iter().cycle().skip(1);
    let crossed = points.iter().zip(next).filter(|((ax, ay), (bx, by))| {
        (*ay > y) != (*by > y) && x < (bx - ax) * (y - ay) / (by - ay) + ax
    });
    crossed.count() % 2 == 1
}

/// How much of a pixel a box with round corners covers, from its distance to the edge.
fn cover([x, y]: [f32; 2], [left, top, right, bottom]: [f32; 4], corner: f32) -> f32 {
    let corner = corner.min((right - left) / 2.0).min((bottom - top) / 2.0);
    // From the middle of the box to the middle of its corners' circles.
    let dx = (x - (left + right) / 2.0).abs() - ((right - left) / 2.0 - corner);
    let dy = (y - (top + bottom) / 2.0).abs() - ((bottom - top) / 2.0 - corner);
    let outside = dx.max(0.0).hypot(dy.max(0.0)) + dx.max(dy).min(0.0) - corner;
    (0.5 - outside).clamp(0.0, 1.0)
}

/// Puts a color on top of a pixel.
fn over(below: u32, color: Color, alpha: f32) -> u32 {
    let part = |shift: u32, new: f32| {
        let old = (below >> shift & 0xFF) as f32;
        ((new * alpha + old * (1.0 - alpha)).round() as u32).min(255) << shift
    };
    part(24, 255.0) | part(16, color[0]) | part(8, color[1]) | part(0, color[2])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn playing() -> Now {
        Now::Playing {
            position_ms: 60_000,
            duration_ms: 120_000,
            paused: false,
            mark: Some(Mark::Goal(0.75)),
        }
    }

    #[test]
    fn every_button_can_be_pressed() {
        let spot = |x, y, now: &Now| Spot::at(x, y, WIDTH, now);
        let now = playing();
        let Buttons { back, play, next } = Buttons::new(&now);
        assert_eq!(spot(back.unwrap(), BUTTONS_MIDDLE, &now), Some(Spot::Back));
        assert_eq!(spot(play, BUTTONS_MIDDLE, &now), Some(Spot::Play));
        assert_eq!(spot(next.unwrap(), BUTTONS_MIDDLE, &now), Some(Spot::Next));
        assert_eq!(spot(WIDTH / 2.0, BAR_MIDDLE, &now), Some(Spot::Bar(0.5)));
        assert_eq!(spot(30.0, 30.0, &now), Some(Spot::Song));
        assert_eq!(spot(3.0, 3.0, &now), None);
        // There's no bar to press then.
        assert_eq!(spot(WIDTH / 2.0, BAR_MIDDLE, &Now::Nothing), None);
        assert_eq!(spot(PADDING + BUTTON, BUTTONS_MIDDLE, &Now::Nothing), Some(Spot::Play));
    }

    #[test]
    fn the_panel_is_drawn() {
        let (width, height) = (WIDTH as i32, HEIGHT as i32);
        let mut surfaces = Surfaces::new(width, height, 1.0).unwrap();
        let cover = RgbImage::from_pixel(132, 132, image::Rgb([200, 0, 0]));
        let content = Content {
            title: "A title that is much too long for the panel".into(),
            about: "Someone".into(),
            cover: Some(Arc::new(cover)),
            lit: 1.0,
            note: None,
            now: playing(),
        };
        surfaces.paint(1.0, &content, None);
        let pixels = surfaces.card.pixels().to_vec();
        let at = |x: f32, y: f32| pixels[(y as i32 * width + x as i32) as usize];
        assert_eq!(at(0.0, 0.0), 0, "the corner is round");
        assert_eq!(at(WIDTH / 2.0, HEIGHT - 5.0) >> 24, (CARD_ALPHA * 255.0).round() as u32);
        assert_eq!(at(PADDING + COVER / 2.0, PADDING + COVER / 2.0), 0xFFC8_0000);
        // The first half of the bar is full, and the rest isn't.
        assert_eq!(at(PADDING + 20.0, BAR_MIDDLE), 0xFF7C_DCF7);
        assert_ne!(at(WIDTH - PADDING - 10.0, BAR_MIDDLE), 0xFF7C_DCF7);
        // The ring is hollow.
        assert_eq!(at(PADDING + (WIDTH - 2.0 * PADDING) * 0.75, BAR_MIDDLE), 0xFF0B_0D1A);
        let padding = (width - PADDING as i32) as usize;
        let right = pixels.chunks(width as usize).skip(16).take(20).flat_map(|row| &row[padding..]);
        assert!(right.clone().all(|p| p >> 24 < 200), "the title stays inside");

        // A button lights up when it's pointed at.
        let next = Buttons::new(&content.now).next.unwrap();
        let edge = (BUTTONS_MIDDLE as i32 * width + (next - BUTTON + 3.0) as i32) as usize;
        let before = pixels[edge];
        surfaces.paint(1.0, &content, Some(Spot::Next));
        assert!(surfaces.card.pixels()[edge] & 0xFF > before & 0xFF);

        // A dark cover of an uncharted track.
        surfaces.paint(1.0, &Content { lit: 0.0, ..content }, None);
        let dark = surfaces.card.pixels()[(30 * width + 30) as usize];
        assert!(dark >> 16 & 0xFF < 100 && dark & 0xFF > 0, "{dark:x}");
    }

    #[test]
    fn shapes_have_an_inside() {
        let square = [(0.0, 0.0), (10.0, 0.0), (10.0, 10.0), (0.0, 10.0)];
        assert!(is_inside((5.0, 5.0), &square));
        assert!(!is_inside((15.0, 5.0), &square) && !is_inside((5.0, -1.0), &square));
        assert!(is_inside((0.0, 0.0), &SPARK) && !is_inside((5.0, 5.0), &SPARK));
    }

    #[test]
    fn round_corners() {
        let area = [0.0, 0.0, 100.0, 40.0];
        assert_eq!(cover([50.0, 20.0], area, 10.0), 1.0);
        assert_eq!(cover([0.5, 0.5], area, 10.0), 0.0);
        assert_eq!(cover([0.5, 20.0], area, 10.0), 1.0);
    }

    #[test]
    fn colors_on_top_of_each_other() {
        let white = [255.0; 3];
        assert_eq!(over(0, white, 1.0), 0xFFFF_FFFF);
        // Colors never go over the alpha, or Windows would show them too bright.
        assert_eq!(over(0, white, 0.5), 0x8080_8080);
        assert_eq!(over(0xFF00_0000, [255.0, 0.0, 0.0], 0.5), 0xFF80_0000);
    }
}
