//! The menu bar at the top of the screen: the app in front and its menus at the
//! left, and sound, battery, network and the clock at the right.

use crate::art;
use crate::gfx::*;
use crate::motion::*;
use crate::pages::{volume_symbol, wifi_symbol};
use crate::status::{Battery, Net, Volume};
use crate::ui::Texts;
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
    /// Time and date.
    pub time: (String, String),
}

struct Cell {
    part: Part,
    l: f32,
    r: f32,
    /// Pictures side by side: where, and how strong.
    art: Vec<(Picture, f32, f32)>,
    /// The light behind it while it is open.
    glow: Spring,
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
    light: f32,
    ink: Spring,
    /// 0 = above the screen, 1 = in place.
    shown: Spring,
    hidden: bool,
    pub hover: Option<Part>,
    /// Where the cursor is.
    cursor: Option<(i32, i32)>,
    /// Its panel is open.
    pub open: Option<Part>,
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
            light: 0.0,
            ink: Spring::new(0.0, SOFT),
            shown: Spring::new(1.0, SOFT),
            hidden: false,
            hover: None,
            cursor: None,
            open: None,
            drawn: false,
        }
    }

    /// Fits it to the screen. Returns `false` if that failed.
    pub fn fit(&mut self, gfx: &Gfx, unit: f32, monitor: Area) -> bool {
        let area = Area { h: (HEIGHT * unit).round() as i32, ..monitor };
        if (unit, area) == (self.unit, self.area) && self.surface.is_some() {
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
        let done = match &mut self.surface {
            Some(surface) => gfx.resize(surface, w, h),
            None => gfx.surface(self.window, w, h).map(|s| self.surface = Some(s)),
        };
        let flags = SWP_NOACTIVATE | if self.hidden { SWP_HIDEWINDOW } else { SWP_SHOWWINDOW };
        unsafe {
            let _ = SetWindowPos(self.window, HWND_TOPMOST, area.x, area.y, area.w, area.h, flags);
        }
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
        self.light = strip.light;
        self.aim_ink();
        if self.before.is_none() {
            self.ink.jump(self.ink.to);
        }
        self.drawn = false;
    }

    fn aim_ink(&mut self) {
        let limit = if self.ink.to > 0.5 { 0.56 } else { 0.62 };
        self.ink.to = if self.light > limit { 1.0 } else { 0.0 };
    }

    /// Shows these things from now on. `tray` = with the way to the Windows taskbar.
    pub fn set(&mut self, gfx: &Gfx, status: &Status, app: &str, tray: bool) {
        let Ok(mut cells) = self.make(gfx, status, app, tray) else { return };
        for cell in &mut cells {
            if let Some(old) = self.cells.iter().find(|c| c.part == cell.part) {
                cell.glow = old.glow;
            }
        }
        self.cells = cells;
        self.alarm = status.battery.is_some_and(|b| b.percent <= 15 && !b.charging);
        self.drawn = false;
    }

    fn make(&mut self, gfx: &Gfx, status: &Status, app: &str, tray: bool) -> Result<Vec<Cell>> {
        let u = self.unit;
        let mut texts = std::mem::take(&mut self.texts);
        texts.limit(120);
        let mut text = |s: &str, weight: i32| texts.make(gfx, u, s, 13.0, weight, false, 240.0 * u, 1);
        let cell = |part, l: f32, r: f32, art| Cell { part, l, r, art, glow: Spring::new(0.0, SNAPPY) };
        let mut cells = Vec::new();

        let logo = art::logo(gfx, (14.0 * u).round())?;
        let mut x = 8.0 * u;
        let r = x + logo.w + 20.0 * u;
        cells.push(cell(Part::Logo, x, r, vec![(logo, x + 10.0 * u, 1.0)]));
        x = r;
        let titles = std::iter::once((Part::App, app, 700)).chain(MENUS.iter().enumerate().map(|(i, n)| (Part::Menu(i), *n, 450)));
        for (part, name, weight) in titles.filter(|t| !t.1.is_empty()) {
            let name = text(name, weight)?;
            let r = x + name.w + 19.0 * u;
            cells.push(cell(part, x, r, vec![(name, x + 9.5 * u, 1.0)]));
            x = r;
        }
        let end = x;

        // From the right edge to the left.
        let clock = text(&format!("{}  {}", status.time.1, status.time.0), 500)?;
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
            cells.push(cell(part, x - w, x, art));
            x -= w;
        };
        add(Part::Clock, 9.0, vec![(clock, 1.0)]);
        add(Part::Control, 8.0, vec![(art::switches(gfx, (13.0 * u).round())?, 1.0)]);
        add(Part::Search, 8.0, vec![(symbol("\u{E721}", 13.5)?, 1.0)]);
        add(Part::Wifi, 8.0, match status.net {
            Net::Offline => vec![(symbol("\u{F384}", 14.5)?, 1.0)],
            Net::Wired => vec![(symbol("\u{E839}", 14.5)?, 1.0)],
            // All bars, drawn faintly behind the ones that are lit.
            Net::Wifi(bars) => vec![(symbol(wifi_symbol(4), 14.5)?, -0.32), (symbol(wifi_symbol(bars), 14.5)?, 1.0)],
        });
        if let (Some(b), Some(percent)) = (status.battery, percent) {
            let base = if b.charging { 0xEBAB } else { 0xEBA0 };
            let glyph = char::from_u32(base + (b.percent as u32 + 5) / 10).unwrap_or(' ').to_string();
            add(Part::Battery, 8.0, vec![(percent, 1.0), (symbol(&glyph, 18.0)?, 1.0)]);
        }
        add(Part::Sound, 8.0, vec![(symbol(volume_symbol(status.volume), 14.5)?, 1.0)]);
        if tray {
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

    /// Slides it in or out, for full-screen apps.
    pub fn set_away(&mut self, away: bool) {
        self.shown.to = if away { 0.0 } else { 1.0 };
        if !away {
            self.conceal(false);
        }
    }

    pub fn is_away(&self) -> bool {
        self.shown.to == 0.0
    }

    /// Takes its window off the screen completely, so that games run undisturbed.
    fn conceal(&mut self, on: bool) {
        if self.hidden != on {
            self.hidden = on;
            unsafe {
                let flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | if on { SWP_HIDEWINDOW } else { SWP_SHOWWINDOW };
                let _ = SetWindowPos(self.window, HWND_TOPMOST, 0, 0, 0, 0, flags);
            }
        }
    }

    pub fn moving(&self) -> bool {
        !self.drawn || self.fade < 1.0 || self.ink.moving() || self.shown.moving() || self.cells.iter().any(|c| c.glow.moving() || c.glow.at != self.lit(c.part))
    }

    fn lit(&self, part: Part) -> f32 {
        if self.open == Some(part) { 1.0 } else { 0.0 }
    }

    pub fn step(&mut self, dt: f32) {
        self.shown.step(dt, 0.002);
        self.aim_ink();
        self.ink.step(dt, 0.004);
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
        self.draw(&mut gfx.frame(surface.target(), self.unit));
        let ok = surface.present_after(0);
        if self.is_away() && !self.shown.moving() {
            self.conceal(true);
        }
        ok
    }

    pub fn draw(&self, f: &mut Frame) {
        let u = self.unit;
        let (w, h) = (self.area.w as f32, self.area.h as f32);
        f.lift = -(1.0 - self.shown.at) * h;
        let whole = Rect::new(0.0, 0.0, w, h);
        for (picture, opacity) in [(&self.before, 1.0), (&self.back, smooth(self.fade))] {
            if let Some(picture) = picture {
                f.sprite(whole, picture, &SpriteLook { opacity, ..Default::default() });
            }
        }
        let light = self.ink.at.clamp(0.0, 1.0);
        let v = 1.0 - 0.93 * light;
        let ink = [v, v, v, 0.96];
        // Darker or brighter than the wallpaper, so that text stays readable.
        f.plain(whole, 0.0, [light, light, light, 0.24 + 0.06 * light], 0.0);
        for cell in &self.cells {
            if cell.glow.at > 0.004 {
                let on = Rect { l: cell.l, t: 2.0 * u, r: cell.r, b: h - 2.0 * u };
                f.plain(on, 7.0 * u, alpha(ink, 0.20 * cell.glow.at), 0.0);
            }
            for (i, (picture, x, strength)) in cell.art.iter().enumerate() {
                let red = self.alarm && cell.part == Part::Battery && i == 1;
                let color = if red { [1.0, 0.33, 0.30, 1.0] } else { alpha(ink, *strength) };
                f.text(*x, h / 2.0 - picture.h / 2.0, picture, color);
            }
        }
        f.lift = 0.0;
    }
}
