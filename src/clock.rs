//! The clock on the desktop: a piece of glass that lies on the wallpaper, behind
//! all apps. When the minute changes, new digits rise into place. In between it
//! is not drawn at all, and switched off it holds nothing.

use crate::gfx::*;
use crate::motion::*;
use crate::ui::glass_color;
use crate::wallpaper::{Area, Strip};
use windows::core::Result;
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::WindowsAndMessaging::*;

/// Small, medium and large.
const SIZES: [f32; 3] = [0.78, 1.0, 1.3];
// In units of the medium size.
const PANEL: (f32, f32) = (286.0, 134.0);
/// Its height without the date.
const LOW: f32 = 104.0;
const RADIUS: f32 = 36.0;
/// Thin, usual and thick digits, and the date that goes with them.
const WEIGHTS: [(i32, i32); 3] = [(300, 500), (600, 600), (700, 700)];
/// Around the glass, for its shadow.
const MARGIN: f32 = 30.0;
const DIGITS: f32 = 80.0;
const DATE: f32 = 15.5;
/// Between the date and the digits.
const GAP: f32 = 15.0;
/// Space between digits, in parts of their size. Large ones stand closer.
const TIGHT: f32 = -0.02;
/// Seconds until new digits are in place.
const TURN: f32 = 0.65;
/// How far it stays away from the edges of the screen. In units of the screen.
const EDGE: f32 = 20.0;
/// The cursor has to move this far before the clock follows.
const FIRM: f32 = 4.0;
/// A place is stored in parts of the way from the left and the upper edge.
pub const WHOLE: u32 = 10_000;

// The font: how high its line reaches above the foot of the letters, and how high
// capitals and digits are, in parts of its size.
const ASCENT: f32 = 1.079;
const CAPITAL: f32 = 0.70;
/// The colon stands on the foot; this much higher it is level with the digits.
const COLON: f32 = 0.095;

/// What the settings say about it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Form {
    pub on: bool,
    /// One of `SIZES`.
    pub size: usize,
    pub date: bool,
    /// It cannot be dragged.
    pub locked: bool,
    /// Only text, without glass.
    pub bare: bool,
    /// One of `WEIGHTS`.
    pub weight: usize,
    /// The text has the accent colour.
    pub colored: bool,
    /// From the left and from the top, `WHOLE` = at the other edge.
    pub place: (u32, u32),
}

/// The glass and the colours that the user has chosen.
pub struct Tone {
    /// How clear or frosted, 0 to 100.
    pub glass: u32,
    /// As for `ui::glass_color`.
    pub tint: u32,
    pub hue: u32,
    pub accent: Color,
}

/// A digit, and where its foot begins.
struct Glyph {
    sign: char,
    picture: Picture,
    x: f32,
    y: f32,
}

/// The time and date, measured and placed on the glass.
#[derive(Default)]
struct Face {
    digits: Vec<Glyph>,
    date: Option<(Picture, f32, f32)>,
}

struct Behind {
    strip: Strip,
    back: Backdrop,
}

struct Drag {
    /// From the corner of the glass to the cursor.
    grab: (i32, i32),
    from: (i32, i32),
    real: bool,
}

pub struct Clock {
    window: HWND,
    surface: Option<Surface>,
    form: Form,
    /// Pixels per unit, of the screen and of the clock.
    unit: f32,
    scale: f32,
    /// Where it may be.
    room: Area,
    /// The glass on the screen.
    panel: Area,
    words: (String, String),
    face: Face,
    old: Option<Face>,
    /// How far the old digits have turned into the new ones, 0 to 1.
    turn: f32,
    behind: Option<Behind>,
    before: Option<Behind>,
    fade: f32,
    /// 0 = white text, 1 = black.
    ink: Spring,
    shown: Spring,
    /// The light at the cursor.
    glow: Spring,
    cursor: Option<(i32, i32)>,
    drag: Option<Drag>,
    /// The window has to follow.
    moved: bool,
    visible: bool,
    drawn: bool,
}

impl Clock {
    pub fn new(window: HWND) -> Clock {
        Clock {
            window,
            surface: None,
            form: Form::default(),
            unit: 1.0,
            scale: 1.0,
            room: Area::default(),
            panel: Area::default(),
            words: Default::default(),
            face: Face::default(),
            old: None,
            turn: 1.0,
            behind: None,
            before: None,
            fade: 1.0,
            ink: Spring::new(0.0, SOFT),
            shown: Spring::new(0.0, SOFT),
            glow: Spring::new(0.0, SOFT),
            cursor: None,
            drag: None,
            moved: false,
            visible: false,
            drawn: true,
        }
    }

    pub fn is_on(&self) -> bool {
        self.form.on
    }

    /// Fits it to the screen and the settings. Between `top` and `bottom` nothing
    /// else lies on the desktop. Returns `false` if that failed.
    pub fn fit(&mut self, gfx: &Gfx, unit: f32, monitor: Area, (top, bottom): (i32, i32), form: Form) -> bool {
        let edge = (EDGE * unit).round() as i32;
        let room = Area { x: monitor.x + edge, y: top + edge, w: monitor.w - 2 * edge, h: bottom - top - 2 * edge };
        let was = std::mem::replace(&mut self.form, form);
        self.drawn &= was == form;
        self.shown.to = if form.on { 1.0 } else { 0.0 };
        if !form.on {
            self.drag = None;
            if self.visible && (self.behind.is_none() || !self.shown.moving()) {
                self.put_away(); // it could not be seen anyway
            }
            return true;
        }
        let scale = unit * SIZES[form.size.min(SIZES.len() - 1)];
        let high = if form.date { PANEL.1 } else { LOW };
        let panel = place(room, ((PANEL.0 * scale).round() as i32, (high * scale).round() as i32), form.place);
        let same = (scale, form.date, form.weight) == (self.scale, was.date, was.weight) && self.surface.is_some();
        if same && panel == self.panel && room == self.room {
            return true;
        }
        (self.unit, self.scale, self.room, self.panel) = (unit, scale, room, panel);
        self.drag = None;
        if !same {
            self.old = None;
            self.face = self.make(gfx).unwrap_or_default();
        }
        self.look_behind();
        self.drawn = false;
        if self.window.is_invalid() {
            return true;
        }
        let on = self.area();
        let done = gfx.fit(&mut self.surface, self.window, on.w as u32, on.h as u32);
        unsafe {
            let flags = SWP_NOACTIVATE | if self.visible { SWP_NOZORDER } else { SWP_SHOWWINDOW };
            let _ = SetWindowPos(self.window, HWND_BOTTOM, on.x, on.y, on.w, on.h, flags);
        }
        self.visible = true;
        done.is_ok()
    }

    /// Has it drawn once more.
    pub fn touch(&mut self) {
        self.drawn = false;
    }

    /// Pixels per unit of the clock.
    pub fn scale(&self) -> f32 {
        self.scale
    }

    /// Its window on the screen.
    pub fn area(&self) -> Area {
        let edge = (MARGIN * self.scale).ceil() as i32;
        let p = self.panel;
        Area { x: p.x - edge, y: p.y - edge, w: p.w + 2 * edge, h: p.h + 2 * edge }
    }

    /// The part of the wallpaper it needs: a little more than what it lies on.
    pub fn needs(&self) -> Area {
        let p = self.panel;
        Area { x: p.x - 4, y: p.y - 4, w: p.w + 8, h: p.h + 8 }
    }

    /// Shows this time and this date from now on.
    pub fn tell(&mut self, gfx: &Gfx, time: String, date: String) {
        let words = (time, date);
        if words == self.words {
            return;
        }
        self.words = words;
        if !self.form.on {
            return;
        }
        let Ok(face) = self.make(gfx) else { return };
        let old = std::mem::replace(&mut self.face, face);
        if self.shown.at > 0.5 && !old.digits.is_empty() {
            (self.old, self.turn) = (Some(old), 0.0);
        }
        self.drawn = false;
    }

    fn make(&self, gfx: &Gfx) -> Result<Face> {
        let s = self.scale;
        let (w, h) = (self.panel.w as f32, self.panel.h as f32);
        let size = DIGITS * s;
        let weights = WEIGHTS[self.form.weight.min(WEIGHTS.len() - 1)];
        let font = |size, large| Font { size, weight: if large { weights.0 } else { weights.1 }, symbols: false, large };
        let mut face = Face::default();
        let high = CAPITAL * size;
        let mut foot = (h + high) / 2.0;
        if self.form.date {
            // Long names of days and months become smaller until they fit.
            let most = w * 0.86;
            let mut small = DATE * s;
            let mut date = gfx.text(&self.words.1, font(small, false), 4.0 * w)?;
            if date.w > most {
                small *= most / date.w;
                date = gfx.text(&self.words.1, font(small, false), 4.0 * w)?;
            }
            let all = CAPITAL * small + GAP * s + high;
            let first = (h - all) / 2.0 + CAPITAL * small;
            foot = first + GAP * s + high;
            let x = (w - date.w) / 2.0;
            face.date = Some((date, x, first - ASCENT * small));
        }
        let mut x = 0.0;
        for sign in self.words.0.chars() {
            let picture = gfx.text(&sign.to_string(), font(size, true), w)?;
            let up = if sign == ':' { COLON * size } else { 0.0 };
            let wide = picture.w - 2.0; // it has a pixel to spare on each side
            face.digits.push(Glyph { sign, picture, x: x - 1.0, y: foot - ASCENT * size - up });
            x += wide + TIGHT * size;
        }
        let left = (w - (x - TIGHT * size)) / 2.0;
        face.digits.iter_mut().for_each(|g| g.x += left);
        Ok(face)
    }

    // -----------------------------------------------------------------------
    // The wallpaper behind it.

    /// Shows this through the glass. Returns `false` if it lies somewhere else by now.
    pub fn set_back(&mut self, gfx: &Gfx, mut strip: Strip) -> bool {
        let (on, p) = (strip.area, self.panel);
        if on.x > p.x || on.y > p.y || on.x + on.w < p.x + p.w || on.y + on.h < p.y + p.h {
            return false;
        }
        let Ok(back) = gfx.backdrop(&strip, (0.0, 0.0)) else { return true };
        strip.clean = Vec::new(); // only the blurred copy is still needed, for its brightness
        let old = self.behind.replace(Behind { strip, back });
        // A larger part of the same wallpaper looks the same, so nothing changes.
        self.before = old.filter(|_| self.visible && self.shown.at > 0.0);
        self.fade = if self.before.is_some() { 0.0 } else { 1.0 };
        self.look_behind();
        if self.before.is_none() {
            self.ink.jump(self.ink.to);
        }
        self.drawn = false;
        true
    }

    /// Chooses white or black text.
    fn look_behind(&mut self) {
        let (Some(behind), p) = (&self.behind, self.panel) else { return };
        let light = behind.strip.light_at(p.x as f32, p.y as f32, (p.x + p.w) as f32, (p.y + p.h) as f32);
        // Two limits, so that it does not flicker between both.
        let limit = if self.ink.to > 0.5 { 0.56 } else { 0.62 };
        self.ink.to = if light > limit { 1.0 } else { 0.0 };
    }

    // -----------------------------------------------------------------------
    // The mouse.

    fn on_glass(&self) -> bool {
        let p = self.panel;
        self.cursor.is_some_and(|(x, y)| x >= p.x && y >= p.y && x < p.x + p.w && y < p.y + p.h)
    }

    /// The cursor is here on the screen, or not on the clock. Returns `true` when
    /// it begins to move the clock.
    pub fn point(&mut self, at: Option<(i32, i32)>) -> bool {
        self.cursor = at;
        self.glow.to = if self.on_glass() || self.drag.is_some() { 1.0 } else { 0.0 };
        self.drawn &= self.glow.to == 0.0;
        let (Some(drag), Some((x, y))) = (&mut self.drag, at) else { return false };
        let far = (x - drag.from.0).abs().max((y - drag.from.1).abs());
        let begins = !drag.real && far as f32 > FIRM * self.unit;
        drag.real |= begins;
        if drag.real {
            let (r, p) = (self.room, self.panel);
            let to = Area {
                x: (x - drag.grab.0).min(r.x + r.w - p.w).max(r.x),
                y: (y - drag.grab.1).min(r.y + r.h - p.h).max(r.y),
                ..p
            };
            if to != p {
                (self.panel, self.moved, self.drawn) = (to, true, false);
                self.look_behind();
            }
        }
        begins
    }

    pub fn down(&mut self) {
        if let (true, false, Some((x, y))) = (self.on_glass(), self.form.locked, self.cursor) {
            self.drag = Some(Drag { grab: (x - self.panel.x, y - self.panel.y), from: (x, y), real: false });
        }
    }

    pub fn is_held(&self) -> bool {
        self.drag.is_some()
    }

    /// It is being moved, so it can soon lie anywhere.
    pub fn is_moved(&self) -> bool {
        self.drag.as_ref().is_some_and(|d| d.real)
    }

    /// Lets go of it. If it was moved, this is its new place.
    pub fn up(&mut self) -> Option<(u32, u32)> {
        let real = self.drag.take().is_some_and(|d| d.real);
        self.glow.to = if self.on_glass() { 1.0 } else { 0.0 };
        if real {
            self.form.place = whole(self.room, self.panel);
        }
        real.then_some(self.form.place)
    }

    /// Where the cursor is, if it is on the glass.
    pub fn at(&self) -> Option<(i32, i32)> {
        self.cursor.filter(|_| self.on_glass())
    }

    // -----------------------------------------------------------------------
    // Movement and drawing.

    pub fn moving(&self) -> bool {
        // Before the first wallpaper is there, there is nothing to show.
        self.visible && self.behind.is_some()
            && (!self.drawn || self.turn < 1.0 || self.fade < 1.0 || [&self.ink, &self.shown, &self.glow].iter().any(|s| s.moving()))
    }

    pub fn step(&mut self, dt: f32) {
        self.drawn = true;
        self.ink.step(dt, 0.004);
        self.shown.step(dt, 0.002);
        self.glow.step(dt, 0.004);
        self.turn = (self.turn + dt / TURN).min(1.0);
        if self.turn == 1.0 {
            self.old = None;
        }
        self.fade = (self.fade + dt / 0.45).min(1.0);
        if self.fade == 1.0 {
            self.before = None;
        }
    }

    /// Moves it a step further and draws it. Returns `false` if the graphics device is
    /// gone.
    pub fn frame(&mut self, gfx: &Gfx, dt: f32, tone: &Tone) -> bool {
        self.step(dt);
        let on = self.area();
        let Some(surface) = &self.surface else { return true };
        let Some(target) = surface.target() else { return false };
        self.draw(&mut gfx.frame(target, self.scale), tone);
        if std::mem::take(&mut self.moved) {
            unsafe {
                let _ = SetWindowPos(self.window, HWND::default(), on.x, on.y, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
            }
        }
        let ok = surface.present(false);
        if !self.form.on && !self.shown.moving() {
            self.put_away();
        }
        ok
    }

    /// Switched off, it gives everything back.
    fn put_away(&mut self) {
        unsafe {
            let _ = ShowWindow(self.window, SW_HIDE);
        }
        *self = Clock { words: std::mem::take(&mut self.words), form: self.form, ..Clock::new(self.window) };
    }

    pub fn draw(&self, f: &mut Frame, tone: &Tone) {
        let Some(behind) = &self.behind else { return };
        let (s, on) = (self.scale, self.area());
        let edge = (self.panel.x - on.x) as f32;
        let sheet = Rect::new(edge, edge, self.panel.w as f32, self.panel.h as f32);
        f.fade = smooth(self.shown.at.clamp(0.0, 1.0));
        f.zoom = if self.shown.moving() { 0.94 + 0.06 * self.shown.at } else { 1.0 };
        f.about = (sheet.cx(), sheet.cy());

        let light = self.ink.at.clamp(0.0, 1.0);
        let mix = |a: f32, b: f32| a + (b - a) * light;
        let glow = self.cursor.map_or((0.0, 0.0, 0.0), |(x, y)| ((x - on.x) as f32, (y - on.y) as f32, 0.7 * self.glow.at.max(0.0)));
        let look = GlassLook {
            radius: RADIUS * s,
            opacity: 1.0,
            // Never quite clear, as it carries text.
            tint: glass_color(tone.tint, tone.hue, light, frosted(tone.glass, 0.12, mix(0.24, 0.30))),
            rim: 1.0,
            shadow: 0.24,
            glow,
        };
        let sheets = if self.form.bare { 2 } else { 0 };
        for (behind, opacity) in [(self.before.as_ref(), 1.0), (Some(behind), smooth(self.fade))].into_iter().skip(sheets) {
            let Some(Behind { strip, back }) = behind else { continue };
            let back = Backdrop { at: ((strip.area.x - on.x) as f32, (strip.area.y - on.y) as f32), ..back.clone() };
            let shadow = if opacity < 1.0 { 0.0 } else { look.shadow };
            f.glass(sheet, &GlassLook { opacity, shadow, ..look }, &back);
        }

        let v = 1.0 - 0.93 * light;
        let ink = |strength: f32| if self.form.colored { alpha(tone.accent, strength) } else { [v, v, v, strength] };
        let t = 1.0 - (1.0 - self.turn).powi(3);
        let drift = 0.16 * DIGITS * s;
        let put = |g: &Glyph, x: f32, y: f32, strength: f32| {
            let (x, y) = (sheet.l + x, sheet.t + y);
            let (x, y) = if self.turn < 1.0 { (x, y) } else { (x.round(), y.round()) };
            self.cast(f, &g.picture, (x, y), 0.96 * strength, ink);
        };
        let old = self.old.as_ref().map(|o| &o.digits);
        for (i, g) in self.face.digits.iter().enumerate() {
            match old.map(|o| (o, stays(o, &self.face.digits, i))) {
                None => put(g, g.x, g.y, 1.0),
                // The same digit slides over, if the others need less or more room.
                Some((o, true)) => put(g, g.x + (o[i].x - g.x) * (1.0 - t), g.y, 1.0),
                Some((_, false)) => put(g, g.x, g.y + (1.0 - t) * drift, t),
            }
        }
        for (old, i) in old.iter().flat_map(|old| (0..old.len()).map(move |i| (old, i))) {
            if !stays(old, &self.face.digits, i) {
                let g = &old[i];
                put(g, g.x, g.y - t * drift, 1.0 - t);
            }
        }
        if let Some((picture, x, y)) = &self.face.date {
            self.cast(f, picture, ((sheet.l + x).round(), (sheet.t + y).round()), 0.92, ink);
        }
        (f.fade, f.zoom) = (1.0, 1.0);
    }

    /// Text with a soft shadow, which keeps it readable on clear glass.
    fn cast(&self, f: &Frame, picture: &Picture, (x, y): (f32, f32), strength: f32, ink: impl Fn(f32) -> Color) {
        let on = Rect::new(x, y, picture.w, picture.h);
        let dark = (1.0 - 2.0 * self.ink.at.clamp(0.0, 1.0)).max(0.0);
        // Without glass below it, the text has to stand out by itself.
        let dark = dark * if self.form.bare { 2.4 } else { 1.0 };
        if dark > 0.0 {
            for far in [1.0, 2.2] {
                for i in 0..8 {
                    let (sin, cos) = (i as f32 * std::f32::consts::FRAC_PI_4).sin_cos();
                    let by = far * self.unit;
                    let look = SpriteLook { color: [0.0, 0.0, 0.0, 0.028 * dark * strength], ..Default::default() };
                    f.sprite(on.moved(cos * by, (sin + 0.4) * by), picture, &look);
                }
            }
        }
        f.sprite(on, picture, &SpriteLook { color: ink(strength), ..Default::default() });
    }

    /// As if it had been there for a while, for the preview picture.
    pub fn pretend(&mut self) {
        self.visible = true;
        self.shown.jump(1.0);
        (self.turn, self.fade, self.before, self.old) = (1.0, 1.0, None, None);
        self.ink.jump(self.ink.to);
    }

    /// Partly turned from one time to the next, for the preview picture.
    pub fn pretend_turn(&mut self, gfx: &Gfx, from: &str, turn: f32) {
        let now = std::mem::replace(&mut self.words.0, from.into());
        self.old = self.make(gfx).ok();
        self.words.0 = now;
        self.turn = turn;
    }
}

/// Whether a digit is the same as before.
fn stays(old: &[Glyph], new: &[Glyph], i: usize) -> bool {
    old.len() == new.len() && old[i].sign == new[i].sign
}

/// The glass at this place in the room.
fn place(room: Area, (w, h): (i32, i32), at: (u32, u32)) -> Area {
    let part = |free: i32, at: u32| (free.max(0) as f32 * at.min(WHOLE) as f32 / WHOLE as f32).round() as i32;
    Area { x: room.x + part(room.w - w, at.0), y: room.y + part(room.h - h, at.1), w, h }
}

/// The other way round.
fn whole(room: Area, panel: Area) -> (u32, u32) {
    let part = |at: i32, free: i32| if free > 0 { ((at as f32 / free as f32).clamp(0.0, 1.0) * WHOLE as f32).round() as u32 } else { 0 };
    (part(panel.x - room.x, room.w - panel.w), part(panel.y - room.y, room.h - panel.h))
}

#[cfg(test)]
mod tests {
    use super::*;

    const ROOM: Area = Area { x: -100, y: 60, w: 1860, h: 1000 };

    #[test]
    fn a_place_stays_the_same_when_it_is_stored() {
        for (x, y) in [(-100, 60), (0, 61), (777, 345), (1760 - 334, 1060 - 157)] {
            let panel = Area { x, y, w: 334, h: 157 };
            assert_eq!(place(ROOM, (334, 157), whole(ROOM, panel)), panel);
        }
    }

    #[test]
    fn it_never_leaves_the_room() {
        for at in [(0, 0), (WHOLE, WHOLE), (99_999, 5), (WHOLE / 2, WHOLE)] {
            let p = place(ROOM, (334, 157), at);
            assert!(p.x >= ROOM.x && p.y >= ROOM.y && p.x + p.w <= ROOM.x + ROOM.w && p.y + p.h <= ROOM.y + ROOM.h);
        }
        // Even on a screen that is too small, its corner can be seen.
        let tiny = Area { x: 5, y: 5, w: 200, h: 100 };
        assert_eq!(place(tiny, (334, 157), (WHOLE, WHOLE)), Area { x: 5, y: 5, w: 334, h: 157 });
    }

    /// One that lies on a screen of one colour, without a window.
    fn on_screen(gfx: &Gfx, grey: u8, form: Form) -> Clock {
        let screen = Area { x: 0, y: 0, w: 1920, h: 1200 };
        let mut clock = Clock::new(HWND::default());
        assert!(clock.fit(gfx, 1.5, screen, (40, 1130), form));
        clock.tell(gfx, "9:41".into(), "Wednesday, 30 September".into());
        let strip = crate::wallpaper::soften([grey, grey, grey, 255].repeat((screen.w * screen.h) as usize), screen, 4.0, 1);
        assert!(clock.set_back(gfx, strip));
        clock.pretend();
        clock
    }

    const FORM: Form = Form { on: true, size: 1, date: true, locked: false, bare: false, weight: 1, colored: false, place: (WHOLE, 0) };

    #[test]
    fn all_text_fits_on_the_glass() {
        let gfx = Gfx::new().unwrap();
        for size in 0..SIZES.len() {
            let mut clock = on_screen(&gfx, 40, Form { size, ..FORM });
            clock.tell(&gfx, "20:08".into(), "Donnerstag, 30. September des Jahres 2026".into());
            let (w, h) = (clock.panel.w as f32, clock.panel.h as f32);
            let (date, x, y) = clock.face.date.as_ref().unwrap();
            assert!(*x > 0.05 * w && x + date.w < 0.95 * w && *y > 0.05 * h);
            let (first, last) = (&clock.face.digits[0], &clock.face.digits[4]);
            assert!(first.x > 0.05 * w && last.x + last.picture.w < 0.95 * w);
            assert!(first.y + (ASCENT * DIGITS * clock.scale) < 0.9 * h);
        }
    }

    #[test]
    fn text_is_dark_on_a_bright_wallpaper() {
        let gfx = Gfx::new().unwrap();
        assert_eq!(on_screen(&gfx, 40, FORM).ink.at, 0.0);
        assert_eq!(on_screen(&gfx, 230, FORM).ink.at, 1.0);
    }

    #[test]
    fn it_follows_the_mouse_only_when_it_may() {
        let gfx = Gfx::new().unwrap();
        for locked in [false, true] {
            let mut clock = on_screen(&gfx, 40, Form { locked, ..FORM });
            let home = clock.panel;
            let (x, y) = (home.x + 50, home.y + 50);
            assert!(!clock.point(Some((x, y))));
            clock.down();
            assert!(!clock.point(Some((x - 3, y))), "a click is not a move");
            assert_eq!(clock.panel, home);
            assert_eq!(clock.point(Some((x - 300, y + 200))), !locked);
            clock.point(Some((x - 400, y + 300)));
            let moved = clock.up();
            assert_eq!(moved.is_some(), !locked);
            assert_eq!(clock.panel, if locked { home } else { Area { x: home.x - 400, y: home.y + 300, ..home } });
            if let Some(place) = moved {
                // Fitted again, for example after a restart, it is where it was left.
                let there = clock.panel;
                let again = on_screen(&gfx, 40, Form { place, ..FORM }).panel;
                assert!((again.x - there.x).abs() <= 1 && (again.y - there.y).abs() <= 1);
            }
        }
    }

    #[test]
    fn it_stays_on_the_screen_while_it_is_moved() {
        let gfx = Gfx::new().unwrap();
        let mut clock = on_screen(&gfx, 40, FORM);
        let at = (clock.panel.x + 5, clock.panel.y + 5);
        clock.point(Some(at));
        clock.down();
        clock.point(Some((9000, -500)));
        clock.point(Some((9000, 9000)));
        assert_eq!(clock.up(), Some((WHOLE, WHOLE)));
    }

    #[test]
    fn it_sleeps_between_minutes() {
        let gfx = Gfx::new().unwrap();
        let mut clock = on_screen(&gfx, 40, FORM);
        let rest = |clock: &mut Clock| (0..600).filter(|_| { let m = clock.moving(); clock.step(1.0 / 60.0); m }).count();
        rest(&mut clock);
        assert!(!clock.moving());
        clock.tell(&gfx, "9:41".into(), "Wednesday, 30 September".into());
        assert!(!clock.moving(), "the same time again changes nothing");
        clock.tell(&gfx, "9:42".into(), "Wednesday, 30 September".into());
        let frames = rest(&mut clock);
        assert!((30..60).contains(&frames), "{frames} images for one minute");
    }

    #[test]
    fn only_a_wallpaper_from_below_it_is_taken() {
        let gfx = Gfx::new().unwrap();
        let mut clock = on_screen(&gfx, 40, FORM);
        let part = |area: Area| crate::wallpaper::soften([9, 9, 9, 255].repeat((area.w * area.h) as usize), area, 4.0, 1);
        assert!(clock.set_back(&gfx, part(clock.needs())));
        assert!(!clock.set_back(&gfx, part(Area { x: 0, ..clock.needs() })));
    }
}
