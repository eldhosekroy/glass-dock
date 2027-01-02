//! The menu bar at the top of the screen: the app in front and its menus at the
//! left, and sound, battery, network and the clock at the right. It is see-through,
//! unless the settings put some of the blurred wallpaper behind it.

use crate::art::{self, Logo};
use crate::gfx::*;
use crate::motion::*;
use crate::pages::{volume_symbol, wifi_symbol};
use crate::pictures::Own;
use crate::settings::{Number, Settings, Switch};
use crate::status::{Battery, Net, Volume};
use crate::ui::Texts;
use crate::taskbar;
use crate::wallpaper::{Area, Strip};
use windows::core::Result;
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::WindowsAndMessaging::*;

pub const HEIGHT: f32 = 27.0;
pub const MENUS: [&str; 5] = ["File", "Edit", "View", "Window", "Help"];

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Part {
    Logo,
    /// The name of the app in front.
    App,
    /// One of `MENUS`.
    Menu(usize),
    /// Shows the Windows taskbar, for its icons.
    Tray,
    Sound,
    Battery,
    Wifi,
    Search,
    Control,
    Clock,
}

impl Part {
    /// While one of these is open, moving to another opens that one.
    pub fn is_title(self) -> bool {
        matches!(self, Part::Logo | Part::App | Part::Menu(_))
    }
}

#[derive(Clone, Default)]
pub struct Status {
    pub net: Net,
    pub volume: Option<Volume>,
    pub battery: Option<Battery>,
    /// Day of the week, date and time.
    pub time: [String; 3],
}

/// What is left of it at the edge of the screen, in pixels.
const EDGE: i32 = 2;
/// How tall a picture of the user's own may be, and how wide.
const OWN: (f32, f32) = (17.0, 66.0);

/// How much of its window there is.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Seen {
    Whole,
    /// A thin line along the edge of the screen, which notices the cursor.
    Edge,
    /// Nothing, so that games run undisturbed.
    Nothing,
}

struct Cell {
    part: Part,
    l: f32,
    r: f32,
    /// Pictures side by side: where, and how strong.
    art: Vec<(Picture, f32, f32)>,
    /// A picture of the user's own, and whether it keeps its colours.
    own: Option<(Picture, Rect, bool)>,
    /// The light behind it while it is open.
    glow: Spring,
    /// At the right of the screen.
    right: bool,
}

pub struct Bar {
    window: HWND,
    surface: Option<Surface>,
    unit: f32,
    area: Area,
    texts: Texts,
    cells: Vec<Cell>,
    alarm: bool,
    /// The blurred wallpaper, the one from before, and how far one has turned
    /// into the other.
    back: Option<Picture>,
    before: Option<Picture>,
    fade: f32,
    /// The wallpaper once more, to find out how bright it is.
    strip: Option<Strip>,
    /// How much of the blurred wallpaper there is behind it, 0 to 1.
    frost: f32,
    /// How bright it is behind the left and the right part, and the colour of the
    /// text there: 0 = white, 1 = black.
    light: [f32; 2],
    ink: [Spring; 2],
    /// 0 = above the screen, 1 = in place.
    shown: Spring,
    seen: Seen,
    /// What stays of it while it is away.
    left: Seen,
    /// What the user has chosen for its left end.
    pub own: Option<Own>,
    pub hover: Option<Part>,
    /// Where the cursor is.
    cursor: Option<(i32, i32)>,
    /// Its panel is open.
    pub open: Option<Part>,
    /// On another screen than the main one, where the Windows taskbar has no icons.
    pub aside: bool,
    drawn: bool,
}

impl Bar {
    pub fn new(window: HWND) -> Bar {
        Bar {
            window,
            surface: None,
            unit: 1.0,
            area: Area::default(),
            texts: Texts::default(),
            cells: Vec::new(),
            alarm: false,
            back: None,
            before: None,
            fade: 1.0,
            strip: None,
            frost: 0.0,
            light: [0.0; 2],
            ink: [Spring::new(0.0, SOFT); 2],
            shown: Spring::new(1.0, SOFT),
            seen: Seen::Whole,
            left: Seen::Nothing,
            own: None,
            hover: None,
            cursor: None,
            open: None,
            aside: false,
            drawn: false,
        }
    }

    /// Fits it to the screen. Returns `false` if that failed.
    /// With `anew`, its window is put in its place even if nothing has changed.
    pub fn fit(&mut self, gfx: &Gfx, unit: f32, monitor: Area, anew: bool) -> bool {
        let area = Area { h: (HEIGHT * unit).round() as i32, ..monitor };
        if (unit, area) == (self.unit, self.area) && self.surface.is_some() && !anew {
            return true;
        }
        if unit != self.unit {
            self.texts = Texts::default();
        }
        (self.unit, self.area, self.drawn) = (unit, area, false);
        if self.window.is_invalid() {
            return true;
        }
        let (w, h) = (area.w as u32, area.h as u32);
        let done = gfx.fit(&mut self.surface, self.window, w, h);
        let flags = SWP_NOACTIVATE | if self.seen == Seen::Nothing { SWP_HIDEWINDOW } else { SWP_SHOWWINDOW };
        unsafe {
            let _ = SetWindowPos(self.window, HWND_TOPMOST, area.x, area.y, area.w, area.h, flags);
        }
        self.cut();
        done.is_ok()
    }

    /// Its place on the screen.
    pub fn area(&self) -> Area {
        self.area
    }

    pub fn set_back(&mut self, gfx: &Gfx, strip: Strip) {
        let Ok(picture) = gfx.picture(strip.soft_size.0, strip.soft_size.1, &strip.soft, false) else { return };
        self.before = self.back.replace(picture);
        self.fade = if self.before.is_some() { 0.0 } else { 1.0 };
        self.strip = Some(Strip { clean: Vec::new(), ..strip });
        self.look_behind();
        if self.before.is_none() {
            self.ink.iter_mut().for_each(|i| i.jump(i.to));
        }
        self.drawn = false;
    }

    /// Chooses white or black text for each side.
    fn look_behind(&mut self) {
        let Some(strip) = &self.strip else { return };
        let (x, y) = (self.area.x as f32, self.area.y as f32);
        for (i, right) in [false, true].into_iter().enumerate() {
            let on = self.cells.iter().filter(|c| c.right == right);
            let (l, r) = on.fold((f32::MAX, f32::MIN), |(l, r), c| (l.min(c.l), r.max(c.r)));
            if l < r {
                self.light[i] = strip.light_at(x + l, y, x + r, y + self.area.h as f32);
            }
            // Two limits, so that it does not flicker between both.
            let limit = if self.ink[i].to > 0.5 { 0.56 } else { 0.62 };
            self.ink[i].to = if self.light[i] > limit { 1.0 } else { 0.0 };
        }
    }

    /// Shows these things from now on.
    pub fn set(&mut self, gfx: &Gfx, status: &Status, app: &str, settings: &Settings) {
        self.frost = settings.get(Number::Bar) as f32 / 100.0;
        let Ok(mut cells) = self.make(gfx, status, app, settings) else { return };
        for cell in &mut cells {
            if let Some(old) = self.cells.iter().find(|c| c.part == cell.part) {
                cell.glow = old.glow;
            }
        }
        self.cells = cells;
        self.look_behind();
        self.alarm = status.battery.is_some_and(|b| b.percent <= 15 && !b.charging);
        self.drawn = false;
    }

    fn make(&mut self, gfx: &Gfx, status: &Status, app: &str, settings: &Settings) -> Result<Vec<Cell>> {
        let u = self.unit;
        let mut texts = std::mem::take(&mut self.texts);
        texts.limit(120);
        let cell = |part, l: f32, r: f32, art, right| Cell { part, l, r, art, own: None, glow: Spring::new(0.0, SNAPPY), right };
        let mut cells = Vec::new();

        let mut x = 8.0 * u;
        let logo = match art::LOGOS[settings.get(Number::Logo) as usize] {
            Logo::None => None,
            Logo::Windows => Some(art::windows(gfx, (14.0 * u).round())?),
            Logo::Symbol(s) => Some(texts.make(gfx, u, s, 15.5, 400, true, 100.0 * u, 1)?),
            Logo::Own if self.own.is_some() => None,
            // Also if the user's own picture is not there, or not yet.
            Logo::Dock | Logo::Own => Some(art::logo(gfx, (14.0 * u).round())?),
        };
        if let Some(logo) = logo {
            let r = x + logo.w + 20.0 * u;
            cells.push(cell(Part::Logo, x, r, vec![(logo, x + 10.0 * u, 1.0)], false));
            x = r;
        } else if let (Logo::Own, Some(own)) = (art::LOGOS[settings.get(Number::Logo) as usize], &self.own) {
            // Only what can be seen of it counts, so that all are equally large.
            let (w, h) = own.fills;
            let side = (OWN.0 / h.max(0.05)).min(OWN.1 / w.max(0.05)) * u;
            let r = x + w * side + 18.0 * u;
            let on = Rect::around(x + 9.0 * u + w * side / 2.0, self.area.h as f32 / 2.0, side, side);
            let plain = own.plain.clone().filter(|_| settings.is(Switch::LogoPlain));
            let colored = plain.is_none();
            let picture = plain.unwrap_or_else(|| own.picture.clone());
            cells.push(Cell { own: Some((picture, on, colored)), ..cell(Part::Logo, x, r, Vec::new(), false) });
            x = r;
        }
        let mut text = |s: &str, weight: i32| texts.make(gfx, u, s, 13.0, weight, false, 240.0 * u, 1);
        let menus: &[&str] = if settings.is(Switch::Menus) { &MENUS } else { &[] };
        let titles = std::iter::once((Part::App, app, 700)).chain(menus.iter().enumerate().map(|(i, n)| (Part::Menu(i), *n, 450)));
        for (part, name, weight) in titles.filter(|t| !t.1.is_empty()) {
            let name = text(name, weight)?;
            let r = x + name.w + 19.0 * u;
            cells.push(cell(part, x, r, vec![(name, x + 9.5 * u, 1.0)], false));
            x = r;
        }
        let end = x;

        // From the right edge to the left.
        let [weekday, date, time] = &status.time;
        let day = [(weekday, Switch::Weekday), (date, Switch::Date)].into_iter().filter(|d| settings.is(d.1)).map(|d| d.0.as_str());
        let day = day.collect::<Vec<_>>().join(" ");
        let clock = text(&if day.is_empty() { time.clone() } else { format!("{day}  {time}") }, 500)?;
        let percent = status.battery.map(|b| text(&format!("{}%", b.percent), 450)).transpose()?;
        let mut symbol = |s: &str, size: f32| texts.make(gfx, u, s, size, 400, true, 100.0 * u, 1);
        let mut x = self.area.w as f32 - 7.0 * u;
        let mut add = |part: Part, pad: f32, art: Vec<(Picture, f32)>| {
            let gap = 5.0 * u;
            // Pictures with the strength 0 or less lie under the next one.
            let w: f32 = art.iter().filter(|a| a.1 > 0.0).map(|a| a.0.w + gap).sum::<f32>() - gap + 2.0 * pad * u;
            let mut at = x - w + pad * u;
            let art = art.into_iter().map(|(p, strength)| {
                let l = at;
                at += if strength > 0.0 { p.w + gap } else { 0.0 };
                (p, l, strength.abs())
            }).collect();
            cells.push(cell(part, x - w, x, art, true));
            x -= w;
        };
        add(Part::Clock, 9.0, vec![(clock, 1.0)]);
        if settings.is(Switch::Control) {
            add(Part::Control, 8.0, vec![(art::switches(gfx, (13.0 * u).round())?, 1.0)]);
        }
        if settings.is(Switch::Search) {
            add(Part::Search, 8.0, vec![(symbol("\u{E721}", 13.5)?, 1.0)]);
        }
        if settings.is(Switch::Wifi) {
            add(Part::Wifi, 8.0, match status.net {
                Net::Offline => vec![(symbol("\u{F384}", 14.5)?, 1.0)],
                Net::Wired => vec![(symbol("\u{E839}", 14.5)?, 1.0)],
                // All bars, drawn faintly behind the ones that are lit.
                Net::Wifi(bars) => vec![(symbol(wifi_symbol(4), 14.5)?, -0.32), (symbol(wifi_symbol(bars), 14.5)?, 1.0)],
            });
        }
        if let (Some(b), Some(percent), true) = (status.battery, percent, settings.is(Switch::Battery)) {
            let base = if b.charging { 0xEBAB } else { 0xEBA0 };
            let glyph = char::from_u32(base + (b.percent as u32 + 5) / 10).unwrap_or(' ').to_string();
            let mut art = vec![(symbol(&glyph, 18.0)?, 1.0)];
            if settings.is(Switch::Percent) {
                art.insert(0, (percent, 1.0));
            }
            add(Part::Battery, 8.0, art);
        }
        if settings.is(Switch::Sound) {
            add(Part::Sound, 8.0, vec![(symbol(volume_symbol(status.volume), 14.5)?, 1.0)]);
        }
        // Without the Windows taskbar, a way to it.
        if settings.is(Switch::Replace) && settings.is(Switch::Tray) && !self.aside {
            add(Part::Tray, 8.0, vec![(symbol("\u{E70D}", 10.0)?, 1.0)]);
        }
        let begin = x;
        // On a small screen the last menus make room.
        if end > begin {
            cells.retain(|c| !matches!(c.part, Part::Menu(_)) || c.r < begin);
        }
        self.texts = texts;
        Ok(cells)
    }

    /// Where a part is: its left and right edge on the screen.
    pub fn place(&self, part: Part) -> (f32, f32) {
        let x = self.area.x as f32;
        self.cells.iter().find(|c| c.part == part).map_or((x, x), |c| (x + c.l, x + c.r))
    }

    /// The cursor is here on the screen, or not on the bar. Returns `false` if it
    /// has not moved: Windows also reports that when a window opens near it.
    pub fn point(&mut self, at: Option<(i32, i32)>) -> bool {
        let moved = at != self.cursor;
        self.cursor = at;
        self.hover = at.and_then(|(x, _)| {
            let x = (x - self.area.x) as f32;
            self.cells.iter().find(|c| x >= c.l && x < c.r).map(|c| c.part)
        });
        moved
    }

    /// Slides it in or out. With `edge`, it then still notices the cursor at the edge
    /// of the screen.
    pub fn set_away(&mut self, away: bool, edge: bool) {
        self.shown.to = if away { 0.0 } else { 1.0 };
        self.left = if edge { Seen::Edge } else { Seen::Nothing };
        if !away {
            self.see(Seen::Whole);
        } else if !self.shown.moving() {
            self.see(self.left);
        }
    }

    /// Not there from the beginning.
    pub fn start_away(&mut self) {
        self.shown.jump(0.0);
        self.see(Seen::Nothing);
    }

    pub fn is_away(&self) -> bool {
        self.shown.to == 0.0
    }

    /// The cursor is somewhere on it, or it is in use.
    pub fn is_used(&self) -> bool {
        self.cursor.is_some() || self.open.is_some()
    }

    fn see(&mut self, seen: Seen) {
        let before = std::mem::replace(&mut self.seen, seen);
        if before == seen || self.window.is_invalid() {
            return;
        }
        if (before == Seen::Nothing) != (seen == Seen::Nothing) {
            unsafe {
                let flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | if seen == Seen::Nothing { SWP_HIDEWINDOW } else { SWP_SHOWWINDOW };
                let _ = SetWindowPos(self.window, HWND_TOPMOST, 0, 0, 0, 0, flags);
            }
        }
        self.cut();
    }

    /// Leaves as much of its window as should be there.
    fn cut(&self) {
        match self.seen {
            Seen::Edge => taskbar::cut(self.window, &[Area { x: 0, y: 0, w: self.area.w, h: EDGE }]),
            _ => taskbar::uncut(self.window),
        }
    }

    pub fn moving(&self) -> bool {
        !self.drawn || self.fade < 1.0 || self.ink.iter().any(Spring::moving) || self.shown.moving() || self.cells.iter().any(|c| c.glow.moving() || c.glow.at != self.lit(c.part))
    }

    fn lit(&self, part: Part) -> f32 {
        if self.open == Some(part) { 1.0 } else { 0.0 }
    }

    pub fn step(&mut self, dt: f32) {
        self.shown.step(dt, 0.002);
        self.ink.iter_mut().for_each(|i| i.step(dt, 0.004));
        self.fade = (self.fade + dt / 0.45).min(1.0);
        if self.fade == 1.0 {
            self.before = None;
        }
        for i in 0..self.cells.len() {
            let to = self.lit(self.cells[i].part);
            self.cells[i].glow.to = to;
            self.cells[i].glow.step(dt, 0.004);
        }
        self.drawn = true;
    }

    /// Moves it a step further and draws it. Returns `false` if the graphics
    /// device is gone.
    pub fn frame(&mut self, gfx: &Gfx, dt: f32) -> bool {
        self.step(dt);
        let Some(surface) = &self.surface else { return true };
        let Some(target) = surface.target() else { return false };
        self.draw(&mut gfx.frame(target, self.unit));
        let ok = surface.present(false);
        if self.is_away() && !self.shown.moving() {
            self.see(self.left);
        }
        ok
    }

    pub fn draw(&self, f: &mut Frame) {
        let u = self.unit;
        let (w, h) = (self.area.w as f32, self.area.h as f32);
        f.lift = -(1.0 - self.shown.at) * h;
        let ink_at = |light: f32| {
            let v = 1.0 - 0.93 * light.clamp(0.0, 1.0);
            [v, v, v, 0.96]
        };
        if self.frost > 0.0 {
            let whole = Rect::new(0.0, 0.0, w, h);
            for (picture, opacity) in [(&self.before, 1.0), (&self.back, smooth(self.fade))] {
                if let Some(picture) = picture {
                    f.sprite(whole, picture, &SpriteLook { opacity: opacity * self.frost, ..Default::default() });
                }
            }
            // Darker or brighter than the wallpaper, so that text stays readable.
            let light = (self.ink[0].at + self.ink[1].at) / 2.0;
            f.plain(whole, 0.0, [light, light, light, (0.24 + 0.06 * light) * self.frost], 0.0);
        }
        for cell in &self.cells {
            let side = cell.right as usize;
            let ink = ink_at(self.ink[side].at);
            if cell.glow.at > 0.004 {
                let on = Rect { l: cell.l, t: 2.0 * u, r: cell.r, b: h - 2.0 * u };
                f.plain(on, 7.0 * u, alpha(ink, 0.20 * cell.glow.at), 0.0);
            }
            if let Some((picture, on, colored)) = &cell.own {
                let color = if *colored { WHITE } else { ink };
                if !colored {
                    self.shade(f, side, *on, picture);
                }
                f.sprite(*on, picture, &SpriteLook { color, ..Default::default() });
            }
            for (i, (picture, x, strength)) in cell.art.iter().enumerate() {
                let red = self.alarm && cell.part == Part::Battery && i + 1 == cell.art.len();
                let y = h / 2.0 - picture.h / 2.0;
                if *strength >= 1.0 {
                    self.shade(f, side, Rect::new(x.round(), y.round(), picture.w, picture.h), picture);
                }
                let color = if red { [1.0, 0.33, 0.30, 1.0] } else { alpha(ink, *strength) };
                f.text(*x, y, picture, color);
            }
        }
        f.lift = 0.0;
    }

    /// A soft shadow around text and symbols. With nothing behind them, it keeps
    /// them readable on any wallpaper. The brighter that is, the stronger.
    fn shade(&self, f: &Frame, side: usize, on: Rect, picture: &Picture) {
        let dark = 1.0 - self.ink[side].at.clamp(0.0, 1.0);
        let strong = (1.0 - 0.6 * self.frost) * if dark > 0.5 { 0.4 + 0.9 * self.light[side] } else { 0.5 } * (2.0 * dark - 1.0).abs();
        let v = if dark > 0.5 { 0.0 } else { 1.0 };
        for (far, strength) in [(1.0, 0.085), (2.1, 0.050), (3.4, 0.026)] {
            for i in 0..8 {
                let (sin, cos) = (i as f32 * std::f32::consts::FRAC_PI_4).sin_cos();
                let by = (cos * far * self.unit, (sin * far + 0.5) * self.unit);
                let look = SpriteLook { color: [v, v, v, strength * strong], ..Default::default() };
                f.sprite(on.moved(by.0, by.1), picture, &look);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::icons::Icon;

    fn bar(gfx: &Gfx) -> Bar {
        let mut bar = Bar::new(HWND::default());
        assert!(bar.fit(gfx, 1.0, Area { x: 0, y: 0, w: 1280, h: 800 }, false));
        bar
    }

    /// The first thing in the menu bar, and where the name of the app begins.
    fn first(bar: &mut Bar, gfx: &Gfx, settings: &Settings) -> (Option<(f32, bool)>, f32) {
        bar.set(gfx, &Status::default(), "An App", settings);
        let logo = bar.cells.iter().find(|c| c.part == Part::Logo).map(|c| (c.r - c.l, c.own.is_some()));
        (logo, bar.cells.iter().find(|c| c.part == Part::App).unwrap().l)
    }

    #[test]
    fn the_first_icon_can_be_changed() {
        let gfx = Gfx::new().unwrap();
        let (mut bar, mut settings) = (bar(&gfx), Settings::default());
        for (i, logo) in art::LOGOS.iter().enumerate() {
            settings.set(Number::Logo, i as u32);
            let (icon, next) = first(&mut bar, &gfx, &settings);
            match (logo, icon) {
                (Logo::None, None) => assert_eq!(next, 8.0),
                (Logo::None, _) | (_, None) => panic!("{logo:?}: {icon:?}"),
                (_, Some((wide, own))) => assert!(!own && (30.0..44.0).contains(&wide) && next == 8.0 + wide, "{logo:?}: {wide}"),
            }
        }
    }

    #[test]
    fn a_picture_of_the_user_fits_whatever_its_shape() {
        let gfx = Gfx::new().unwrap();
        let (mut bar, mut settings) = (bar(&gfx), Settings::default());
        settings.set(Number::Logo, art::LOGOS.iter().position(|l| *l == Logo::Own).unwrap() as u32);
        let shape = |w: usize, h: usize| Icon { size: 64, px: (0..64 * 64).flat_map(|i| [if i % 64 < w && i / 64 < h { 255 } else { 0 }; 4]).collect() };
        for (w, h, wide) in [(64, 64, 17.0), (64, 32, 34.0), (64, 4, 66.0), (4, 64, 1.0625)] {
            bar.own = Some(Own::new(&gfx, &shape(w, h)).unwrap());
            let (icon, _) = first(&mut bar, &gfx, &settings);
            let (now, own) = icon.unwrap();
            assert!(own && (now - 18.0 - wide).abs() < 0.01, "{w} x {h}: {now}");
        }
        // It keeps its colours, unless the user wants it otherwise.
        let colored = |bar: &Bar| bar.cells[0].own.as_ref().unwrap().2;
        bar.own = Some(Own { plain: bar.own.as_ref().unwrap().picture.clone().into(), ..bar.own.clone().unwrap() });
        first(&mut bar, &gfx, &settings);
        assert!(colored(&bar));
        settings.flip(Switch::LogoPlain);
        first(&mut bar, &gfx, &settings);
        assert!(!colored(&bar));
    }

    #[test]
    fn away_it_leaves_a_line_at_the_edge_or_nothing() {
        let gfx = Gfx::new().unwrap();
        let mut bar = bar(&gfx);
        for (edge, left) in [(true, Seen::Edge), (false, Seen::Nothing)] {
            bar.set_away(true, edge);
            assert!(bar.is_away() && bar.seen == Seen::Whole, "it slides away first");
            (0..300).for_each(|_| bar.step(1.0 / 60.0));
            bar.set_away(true, edge);
            assert_eq!(bar.seen, left);
            bar.set_away(false, edge);
            assert!(!bar.is_away() && bar.seen == Seen::Whole);
            (0..300).for_each(|_| bar.step(1.0 / 60.0));
        }
        bar.start_away();
        assert!(bar.is_away() && bar.seen == Seen::Nothing);
    }
}
