//! What panels are made of: glass cards, texts, switches and sliders, placed on a
//! page. A page is only a description; panel.rs draws it and finds what the
//! cursor is on.

use crate::gfx::*;
use crate::system::{Kind, MediaKey, Power};
use std::collections::HashMap;
use windows::core::Result;
use windows::Win32::UI::Input::KeyboardAndMouse::VIRTUAL_KEY;

/// What a click does.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Action {
    Nothing,
    // An app and its windows.
    Show(isize),
    Close(isize),
    CloseAll(u32),
    Open(u32),
    Pin(u32),
    Unpin(u32),
    // Settings.
    Size(usize),
    Magnify(usize),
    Hide(usize),
    Tiles,
    Replace,
    Genie,
    Startup,
    WinKey,
    Trash,
    Settings,
    Quit,
    // The menu bar. The first one presses keys in the app in front.
    Press(&'static [VIRTUAL_KEY]),
    Minimize(isize),
    Zoom(isize),
    HideApp(u32),
    HideOthers(u32),
    Sleep,
    /// Asks whether that is really wanted.
    Ask(Power),
    Do(Power),
    Dismiss,
    // The Launchpad and the search: an app by its number in the list.
    Launch(usize),
    Keep(usize),
    FindFiles,
    OpenTrash,
    EmptyTrash,
    // Control Centre.
    Radio(Kind),
    Networks,
    Back,
    /// The network with this number in the list.
    Join(usize),
    DarkMode,
    Screenshot,
    Lock,
    Slide(Slider),
    Media(MediaKey),
    /// Opens one of Windows' own settings pages or flyouts.
    Uri(&'static str),
    QuickSettings,
    // Notifications and the calendar.
    OpenNote(usize),
    RemoveNote(usize),
    RemoveNotes,
    Month(i32),
    NotificationCenter,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Slider {
    Brightness,
    Volume,
}

#[derive(Clone, Copy)]
pub struct Theme {
    pub dark: bool,
    pub ink: Color,
    pub dim: Color,
    /// Behind what the cursor is on.
    pub glow: Color,
    /// Buttons and tracks on the glass.
    pub cell: Color,
    pub line: Color,
    pub accent: Color,
}

pub const RED: Color = [1.0, 0.27, 0.23, 1.0];

impl Theme {
    pub fn new(dark: bool) -> Theme {
        let v = if dark { 1.0 } else { 0.0 };
        let c = |a: f32| [v, v, v, a];
        if dark {
            Theme { dark, ink: c(0.96), dim: c(0.62), glow: c(0.12), cell: c(0.16), line: c(0.14), accent: [0.04, 0.52, 1.0, 1.0] }
        } else {
            Theme { dark, ink: c(0.88), dim: c(0.56), glow: c(0.08), cell: c(0.12), line: c(0.12), accent: [0.0, 0.48, 1.0, 1.0] }
        }
    }

    /// Colour and strength of glass, depending on how bright it is behind it.
    /// Text has to stay readable on everything.
    pub fn tint(&self, light: f32) -> Color {
        let light = light.clamp(0.0, 1.0);
        if self.dark {
            [0.10, 0.10, 0.12, 0.46 + 0.34 * light]
        } else {
            [0.97, 0.97, 0.98, 0.84 - 0.34 * light]
        }
    }
}

pub enum Piece {
    Glass(Rect, f32),
    Plain(Rect, f32, Color),
    /// The light behind this spot while the cursor is on it.
    Light(usize),
    /// With a number, it turns white while that spot is lit in the accent colour.
    Text(Picture, f32, f32, Color, Option<usize>),
    Image(Rect, Picture, f32),
    /// Only there while the cursor is on one of these two spots.
    When([usize; 2], Vec<Piece>),
}

/// How a spot answers to the cursor.
#[derive(Clone, Copy, PartialEq)]
pub enum Lit {
    Glow,
    Accent,
    No,
}

pub struct Spot {
    pub area: Rect,
    pub radius: f32,
    pub action: Action,
    pub lit: Lit,
}

/// A live picture of a window.
#[derive(Clone, Copy)]
pub struct Thumb {
    pub source: isize,
    pub area: Rect,
}

#[derive(Default)]
pub struct Page {
    pub size: (f32, f32),
    pub pieces: Vec<Piece>,
    pub spots: Vec<Spot>,
    pub thumbs: Vec<Thumb>,
}

type Key = (String, u32, i32, bool, u32, u32);

/// Texts that were drawn before, so that a page can be made again quickly.
#[derive(Default)]
pub struct Texts(HashMap<Key, Picture>);

impl Texts {
    /// `size` is in units of `u` pixels, `max` in pixels.
    #[allow(clippy::too_many_arguments)]
    pub fn make(&mut self, gfx: &Gfx, u: f32, text: &str, size: f32, weight: i32, symbols: bool, max: f32, lines: u32) -> Result<Picture> {
        let key = (text.to_string(), (size * 100.0) as u32, weight, symbols, max as u32, lines);
        if let Some(p) = self.0.get(&key) {
            return Ok(p.clone());
        }
        let picture = gfx.lines(text, Font { size: size * u, weight, symbols }, max, lines)?;
        self.0.insert(key, picture.clone());
        Ok(picture)
    }

    /// Forgets everything if it has become a lot.
    pub fn limit(&mut self, most: usize) {
        if self.0.len() > most {
            self.0.clear();
        }
    }
}

/// Puts a page together.
pub struct Kit<'a> {
    pub gfx: &'a Gfx,
    /// Pixels per unit of length.
    pub u: f32,
    pub theme: Theme,
    pub page: Page,
    texts: &'a mut Texts,
}

impl<'a> Kit<'a> {
    pub fn new(gfx: &'a Gfx, u: f32, dark: bool, texts: &'a mut Texts) -> Kit<'a> {
        texts.limit(400);
        Kit { gfx, u, theme: Theme::new(dark), page: Page::default(), texts }
    }

    fn make(&mut self, text: &str, size: f32, weight: i32, symbols: bool, max: f32, lines: u32) -> Result<Picture> {
        self.texts.make(self.gfx, self.u, text, size, weight, symbols, max, lines)
    }

    /// `size` is in units, `max` in pixels.
    pub fn text(&mut self, text: &str, size: f32, weight: i32, max: f32) -> Result<Picture> {
        self.make(text, size, weight, false, max, 1)
    }

    pub fn lines(&mut self, text: &str, size: f32, weight: i32, max: f32, lines: u32) -> Result<Picture> {
        self.make(text, size, weight, false, max, lines)
    }

    pub fn symbol(&mut self, text: &str, size: f32) -> Result<Picture> {
        self.make(text, size, 400, true, 200.0 * self.u, 1)
    }

    pub fn glass(&mut self, area: Rect, radius: f32) {
        self.page.pieces.push(Piece::Glass(area, radius * self.u));
    }

    pub fn plain(&mut self, area: Rect, radius: f32, color: Color) {
        self.page.pieces.push(Piece::Plain(area, radius * self.u, color));
    }

    pub fn image(&mut self, area: Rect, picture: Picture, radius: f32) {
        self.page.pieces.push(Piece::Image(area, picture, radius * self.u));
    }

    /// Something to click on. Returns its number.
    pub fn spot(&mut self, area: Rect, radius: f32, action: Action, lit: Lit) -> usize {
        self.page.spots.push(Spot { area, radius: radius * self.u, action, lit });
        let number = self.page.spots.len() - 1;
        self.page.pieces.push(Piece::Light(number));
        number
    }

    /// Text at a place, its middle at the height `cy`.
    pub fn left(&mut self, p: Picture, x: f32, cy: f32, color: Color) {
        let y = cy - p.h / 2.0;
        self.page.pieces.push(Piece::Text(p, x, y, color, None));
    }

    pub fn middle(&mut self, p: Picture, cx: f32, cy: f32, color: Color) {
        let x = cx - p.w / 2.0;
        self.left(p, x, cy, color);
    }

    pub fn right(&mut self, p: Picture, r: f32, cy: f32, color: Color) {
        let x = r - p.w;
        self.left(p, x, cy, color);
    }

    /// A text that belongs to a spot lit in the accent colour.
    pub fn row_text(&mut self, p: Picture, x: f32, cy: f32, color: Color, spot: usize) {
        let y = cy - p.h / 2.0;
        self.page.pieces.push(Piece::Text(p, x, y, color, Some(spot)));
    }

    /// The pieces added by `add` are only there while the cursor is on `spots`.
    pub fn when(&mut self, spots: [usize; 2], add: impl FnOnce(&mut Self) -> Result<()>) -> Result<()> {
        let before = self.page.pieces.len();
        add(self)?;
        let pieces = self.page.pieces.split_off(before);
        self.page.pieces.push(Piece::When(spots, pieces));
        Ok(())
    }

    pub fn switch(&mut self, r: f32, cy: f32, on: bool) {
        let u = self.u;
        let track = Rect::new(r - 34.0 * u, cy - 10.0 * u, 34.0 * u, 20.0 * u);
        let color = if on { [0.20, 0.78, 0.35, 1.0] } else { self.theme.cell };
        self.plain(track, 10.0, color);
        let x = if on { track.r - 10.0 * u } else { track.l + 10.0 * u };
        self.plain(Rect::around(x, cy, 16.0 * u, 16.0 * u), 8.0, WHITE);
    }

    /// A thick slider like in the Control Centre of a Mac.
    pub fn slider(&mut self, area: Rect, value: f32, symbol: &str, which: Slider) -> Result<()> {
        let h = area.h();
        let round = h / 2.0 / self.u;
        self.spot(area, round, Action::Slide(which), Lit::No);
        let track = if self.theme.dark { [1.0, 1.0, 1.0, 0.18] } else { [0.0, 0.0, 0.0, 0.14] };
        self.plain(area, round, track);
        let x = area.l + h / 2.0 + value.clamp(0.0, 1.0) * (area.w() - h);
        self.plain(Rect { r: x + h / 2.0, ..area }, round, [1.0, 1.0, 1.0, 0.93]);
        // The knob stands out by a fine dark edge.
        let knob = Rect::around(x, area.cy(), h, h);
        self.plain(knob, round, [0.0, 0.0, 0.0, 0.20]);
        self.plain(knob.grow(-0.8 * self.u), round, WHITE);
        let picture = self.symbol(symbol, 13.0)?;
        self.middle(picture, area.l + h / 2.0, area.cy(), [0.30, 0.30, 0.33, 1.0]);
        Ok(())
    }

    /// Where a slider stands if the cursor is at `x`.
    pub fn slider_value(area: Rect, x: f32) -> f32 {
        ((x - area.l - area.h() / 2.0) / (area.w() - area.h()).max(1.0)).clamp(0.0, 1.0)
    }

    pub fn finish(mut self, w: f32, h: f32) -> Page {
        self.page.size = (w, h);
        self.page
    }
}
