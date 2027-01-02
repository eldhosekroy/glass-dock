//! What panels are made of: glass cards, texts, switches and sliders, placed on a
//! page. A page is only a description; panel.rs draws it and finds what the
//! cursor is on.

use crate::gfx::*;
use crate::prefs::Section;
use crate::pictures::Place;
use crate::settings::{Number, Settings, Switch};
use crate::system::{Kind, MediaKey, Power};
use std::collections::HashMap;
use windows::core::Result;
use windows::Win32::UI::Input::KeyboardAndMouse::{VIRTUAL_KEY, VK_DOWN, VK_LEFT, VK_RIGHT, VK_UP};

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
    // The settings window.
    Settings(Section),
    Flip(Switch),
    Choose(Number, u32),
    /// Makes everything look like one of `settings::STYLES`.
    Style(usize),
    /// Asks for a picture of the user's own, or takes it away again.
    Picture(Place),
    NoPicture(Place),
    /// Light or dark, for all of Windows.
    Dark(bool),
    Startup,
    /// Moves a pinned app one place to the left (-1) or to the right (1).
    Shift(u32, i32),
    Reset,
    CloseSettings,
    MinimizeSettings,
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
    // The Start menu and the search: an app by its number in the list.
    Launch(usize),
    Keep(usize),
    FindFiles,
    /// Pins it to the Start menu, or takes it away there.
    PinStart(usize),
    /// Moves it to the front of the pinned ones.
    First(usize),
    /// To all apps, or back.
    AllApps(bool),
    OpenRecent(usize),
    Account,
    PowerMenu,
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
    Setting(Number),
}

/// What the user chose for everything that opens.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Look {
    pub dark: bool,
    /// One of `ACCENTS`, or after them the user's own.
    pub accent: usize,
    /// The hue of their own, in degrees.
    pub hue: u32,
}

impl Look {
    pub fn of(dark: bool, settings: &Settings) -> Look {
        Look { dark, accent: settings.get(Number::Accent) as usize, hue: settings.get(Number::Hue) }
    }
}

pub const fn rgb(r: u8, g: u8, b: u8) -> Color {
    [r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0, 1.0]
}

/// Colours for what is chosen or switched on: the name, in dark and in light mode.
/// White text has to be readable on all of them.
pub const ACCENTS: [(&str, Color, Color); 8] = [
    ("Blue", rgb(10, 132, 255), rgb(0, 122, 255)),
    ("Purple", rgb(175, 82, 222), rgb(165, 70, 215)),
    ("Pink", rgb(255, 55, 120), rgb(245, 45, 110)),
    ("Red", rgb(255, 69, 58), rgb(240, 55, 45)),
    ("Orange", rgb(245, 130, 20), rgb(240, 120, 0)),
    ("Yellow", rgb(222, 164, 0), rgb(220, 160, 0)),
    ("Green", rgb(48, 180, 80), rgb(40, 170, 72)),
    ("Graphite", rgb(128, 128, 136), rgb(118, 118, 126)),
];

/// One of `ACCENTS`, or after them the one with this hue.
pub fn accent(which: usize, hue: u32, dark: bool) -> Color {
    match ACCENTS.get(which) {
        Some((_, on_dark, on_light)) => if dark { *on_dark } else { *on_light },
        None => own_color(hue, dark),
    }
}

/// A strong colour of this hue. Yellow and green look brighter than blue, so they
/// are made darker until white text stands out as well as on the others.
fn own_color(hue: u32, dark: bool) -> Color {
    let pure = |shift: f32| {
        let k = (shift + hue as f32 / 60.0) % 6.0;
        1.0 - 0.88 * (k.min(4.0 - k)).clamp(0.0, 1.0)
    };
    let c = [pure(5.0), pure(3.0), pure(1.0)];
    let light = |by: f32| -> f32 { c.iter().zip([0.2126, 0.7152, 0.0722]).map(|(v, k)| (v * by).powf(2.2) * k).sum() };
    let most = if dark { 0.36 } else { 0.32 };
    let by = (most / light(1.0)).powf(1.0 / 2.2).min(1.0);
    [c[0] * by, c[1] * by, c[2] * by, 1.0]
}

/// Colour and strength of glass that lies on the wallpaper. `tint` is what the user
/// chose: 0 = no colour, then `ACCENTS`, then their own. `light` is 0 for dark glass
/// and 1 for bright glass, and `strength` is how strong it is without a colour.
pub fn glass_color(tint: u32, hue: u32, light: f32, strength: f32) -> Color {
    let mix = |a: f32, b: f32| a + (b - a) * light;
    let plain = [mix(0.05, 1.0), mix(0.06, 1.0), mix(0.08, 1.0)];
    let Some(which) = tint.checked_sub(1) else { return [plain[0], plain[1], plain[2], strength] };
    let (c, part) = (accent(which as usize, hue, true), 0.80);
    let c: [f32; 3] = std::array::from_fn(|i| plain[i] * (1.0 - part) + c[i] * part);
    [c[0], c[1], c[2], 0.26 + 0.70 * strength]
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
    pub fn new(Look { dark, accent, hue }: Look) -> Theme {
        let v = if dark { 1.0 } else { 0.0 };
        let c = |a: f32| [v, v, v, a];
        let accent = self::accent(accent, hue, dark);
        if dark {
            Theme { dark, ink: c(0.96), dim: c(0.62), glow: c(0.12), cell: c(0.16), line: c(0.14), accent }
        } else {
            Theme { dark, ink: c(0.88), dim: c(0.56), glow: c(0.08), cell: c(0.12), line: c(0.12), accent }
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
    /// A white picture in another colour.
    Tinted(Rect, Picture, Color),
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

impl Page {
    /// Draws it with the cursor on the spot `hot`. How glass is drawn depends on
    /// what lies behind the page, so that is left to `glass`.
    pub fn draw(&self, f: &Frame, theme: &Theme, hot: Option<usize>, glass: &dyn Fn(Rect, f32)) {
        self.draw_these(&self.pieces, f, theme, hot, glass);
    }

    /// The spot that an arrow key leads to: the nearest one on that side.
    pub fn next(&self, from: Option<usize>, key: VIRTUAL_KEY, u: f32) -> Option<usize> {
        let Some(a) = from.and_then(|i| self.spots.get(i)).map(|s| s.area) else {
            return (!self.spots.is_empty()).then_some(0);
        };
        let beside = |l: f32, r: f32, from: f32, to: f32| (l - to).max(from - r).max(0.0);
        let far = |b: &Rect| {
            let (along, gap, off) = match key {
                VK_LEFT => (a.l - b.r, beside(b.t, b.b, a.t, a.b), 0.0),
                VK_RIGHT => (b.l - a.r, beside(b.t, b.b, a.t, a.b), 0.0),
                VK_UP => (a.t - b.b, beside(b.l, b.r, a.l, a.r), (b.cx() - a.cx()).abs()),
                _ => (b.t - a.b, beside(b.l, b.r, a.l, a.r), (b.cx() - a.cx()).abs()),
            };
            // Left and right stay in the same row.
            let fits = along > -2.0 * u && (gap == 0.0 || matches!(key, VK_UP | VK_DOWN));
            fits.then_some(along.max(0.0) + 2.0 * gap + 0.1 * off)
        };
        let all = self.spots.iter().enumerate().filter(|(i, _)| Some(*i) != from);
        all.filter_map(|(i, s)| Some((i, far(&s.area)?))).min_by(|a, b| a.1.total_cmp(&b.1)).map(|b| b.0)
    }

    fn draw_these(&self, pieces: &[Piece], f: &Frame, theme: &Theme, hot: Option<usize>, glass: &dyn Fn(Rect, f32)) {
        for piece in pieces {
            match piece {
                Piece::Glass(area, radius) => glass(*area, *radius),
                Piece::Plain(area, radius, color) => f.plain(*area, *radius, *color, 0.0),
                Piece::Light(i) if hot == Some(*i) => {
                    let spot = &self.spots[*i];
                    match spot.lit {
                        Lit::Glow => f.plain(spot.area, spot.radius, theme.glow, 0.0),
                        Lit::Accent => f.plain(spot.area, spot.radius, theme.accent, 0.0),
                        Lit::No => {}
                    }
                }
                Piece::Light(_) => {}
                Piece::Text(picture, x, y, color, spot) => {
                    let lit = spot.is_some() && *spot == hot;
                    f.text(*x, *y, picture, if lit { WHITE } else { *color });
                }
                Piece::Image(area, picture, radius) => f.sprite(*area, picture, &SpriteLook { radius: *radius, ..Default::default() }),
                Piece::Tinted(area, picture, color) => f.sprite(*area, picture, &SpriteLook { color: *color, ..Default::default() }),
                Piece::When(spots, inner) => {
                    if hot.is_some_and(|h| spots.contains(&h)) {
                        self.draw_these(inner, f, theme, hot, glass);
                    }
                }
            }
        }
    }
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
        let picture = gfx.lines(text, Font { size: size * u, weight, symbols, large: false }, max, lines)?;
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

/// Where something has to be scrolled to, so that all from `top` to `bottom` can be
/// seen. If that is more than fits, its beginning counts.
pub fn reveal(now: f32, top: f32, bottom: f32, view: f32, deepest: f32) -> f32 {
    now.max(bottom - view).min(top).clamp(0.0, deepest.max(0.0))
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
    pub fn new(gfx: &'a Gfx, u: f32, look: Look, texts: &'a mut Texts) -> Kit<'a> {
        texts.limit(400);
        Kit { gfx, u, theme: Theme::new(look), page: Page::default(), texts }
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

    pub fn tinted(&mut self, area: Rect, picture: Picture, color: Color) {
        self.page.pieces.push(Piece::Tinted(area, picture, color));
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

    /// `on` goes from 0 to 1, so that it can glide.
    pub fn switch(&mut self, r: f32, cy: f32, on: f32) {
        let u = self.u;
        let track = Rect::new(r - 34.0 * u, cy - 10.0 * u, 34.0 * u, 20.0 * u);
        self.plain(track, 10.0, self.theme.cell);
        self.plain(track, 10.0, alpha(self.theme.accent, on.clamp(0.0, 1.0)));
        let x = track.l + 10.0 * u + on * (track.w() - 20.0 * u);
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn white_text_can_be_read_on_every_colour() {
        let light = |c: Color| 0.2126 * c[0].powf(2.2) + 0.7152 * c[1].powf(2.2) + 0.0722 * c[2].powf(2.2);
        let worst = ACCENTS.iter().map(|a| light(a.1)).fold(0.0, f32::max);
        for hue in 0..360 {
            for dark in [true, false] {
                let c = own_color(hue, dark);
                assert!(light(c) <= worst && c.iter().all(|v| (0.0..=1.0).contains(v)), "{hue}: {c:?}");
                assert!(c[..3].iter().fold(0.0f32, |m, v| m.max(*v)) > 0.5, "{hue} is too dark: {c:?}");
            }
        }
        // Red, green and blue are where one expects them.
        let strongest = |hue| { let c = own_color(hue, true); (0..3).max_by(|a, b| c[*a].total_cmp(&c[*b])).unwrap() };
        assert_eq!([0, 120, 240].map(strongest), [0, 1, 2]);
    }

    #[test]
    fn glass_without_a_colour_stays_as_it_was() {
        assert_eq!(glass_color(0, 200, 0.0, 0.24), [0.05, 0.06, 0.08, 0.24]);
        assert_eq!(glass_color(0, 200, 1.0, 0.30), [1.0, 1.0, 1.0, 0.30]);
        let red = glass_color(4, 200, 0.0, 0.24);
        assert!(red[0] > 2.0 * red[2] && red[3] > 0.24);
    }

    #[test]
    fn what_is_looked_for_comes_into_view() {
        assert_eq!(reveal(0.0, 300.0, 340.0, 200.0, 800.0), 140.0); // below
        assert_eq!(reveal(500.0, 300.0, 340.0, 200.0, 800.0), 300.0); // above
        assert_eq!(reveal(200.0, 300.0, 340.0, 200.0, 800.0), 200.0); // seen already
        assert_eq!(reveal(0.0, 780.0, 990.0, 200.0, 700.0), 700.0); // no deeper than it goes
    }

    /// On a small screen with large text, a line can be higher than the window. This
    /// once ended the whole program.
    #[test]
    fn something_larger_than_the_view_shows_its_beginning() {
        assert_eq!(reveal(0.0, 300.0, 340.0, 20.0, 800.0), 300.0);
        assert_eq!(reveal(0.0, 300.0, 340.0, -5.0, 800.0), 300.0);
        assert_eq!(reveal(50.0, 10.0, 40.0, 5.0, 0.0), 0.0);
        assert_eq!(reveal(50.0, 10.0, 40.0, 5.0, -3.0), 0.0);
    }
}
