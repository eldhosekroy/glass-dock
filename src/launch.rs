//! The Launchpad: all apps on pages over the whole screen, with a search field.

use crate::apps::{self, Pin};
use crate::gfx::*;
use crate::icons::Icon;
use crate::motion::*;
use crate::taskbar;
use crate::ui::Texts;
use crate::wallpaper::{Area, Strip};
use crate::work::Button;
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

const OPEN: Feel = Feel { speed: 15.0, damping: 1.0 };

pub struct Entry {
    pub pin: Pin,
    /// The name in small letters, for searching.
    low: String,
    pub icon: Option<Picture>,
}

/// What a click or a key asks for.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Wish {
    Open(usize),
    /// The menu of an app, at the cursor.
    Menu(usize),
    /// Looks for files with this name instead.
    Files,
    Close,
}

struct Press {
    from: (f32, f32),
    page: f32,
    moved: bool,
    on: Option<usize>,
}

pub struct Launch {
    window: HWND,
    surface: Option<Surface>,
    unit: f32,
    area: Area,
    /// Space that the dock needs at the bottom.
    foot: f32,
    texts: Texts,
    back: Option<Picture>,
    pub entries: Vec<Entry>,
    /// Which list the entries are from, so that late icons find the right one.
    pub list: u32,
    pub query: String,
    /// Apps on a page: how many side by side, and how many rows.
    grid: (usize, usize),
    found: Vec<usize>,
    /// Chosen with the keyboard or by searching: a place in `found`.
    chosen: Option<usize>,
    page: Spring,
    open: Spring,
    cursor: (f32, f32),
    press: Option<Press>,
    /// Turns of the wheel that did not turn a page yet, and a short rest after one.
    turned: f32,
    rest: f32,
    drawn: bool,
    fresh: bool,
}

impl Launch {
    pub fn new(window: HWND) -> Launch {
        Launch {
            window,
            surface: None,
            unit: 1.0,
            area: Area::default(),
            foot: 0.0,
            texts: Texts::default(),
            back: None,
            entries: Vec::new(),
            list: 0,
            query: String::new(),
            grid: (7, 5),
            found: Vec::new(),
            chosen: None,
            page: Spring::new(0.0, SOFT),
            open: Spring::new(0.0, OPEN),
            cursor: (0.0, 0.0),
            press: None,
            turned: 0.0,
            rest: 0.0,
            drawn: true,
            fresh: false,
        }
    }

    pub fn fit(&mut self, unit: f32, monitor: Area, foot: f32) {
        if (unit, monitor, foot) != (self.unit, self.area, self.foot) {
            (self.unit, self.area, self.foot) = (unit, monitor, foot);
            self.texts = Texts::default();
            self.hide();
        }
    }

    pub fn set_grid(&mut self, columns: usize, rows: usize) {
        self.grid = (columns, rows);
        self.drawn = false;
    }

    /// How many apps are on a page.
    fn page_size(&self) -> usize {
        self.grid.0 * self.grid.1
    }

    /// The whole wallpaper, blurred.
    pub fn back(&self) -> Option<&Picture> {
        self.back.as_ref()
    }

    pub fn set_back(&mut self, gfx: &Gfx, strip: Strip) {
        self.back = gfx.picture(strip.soft_size.0, strip.soft_size.1, &strip.soft, false).ok();
        self.drawn = false;
    }

    /// Takes over a new list of apps. Returns `false` if it is the same.
    pub fn set_apps(&mut self, all: Vec<Pin>) -> bool {
        if all.is_empty() || (all.len() == self.entries.len() && all.iter().zip(&self.entries).all(|(a, b)| *a == b.pin)) {
            return false;
        }
        let mut old = std::mem::take(&mut self.entries);
        self.entries = all.into_iter().map(|pin| {
            let icon = old.iter_mut().find(|e| e.pin.id == pin.id).and_then(|e| e.icon.take());
            Entry { low: pin.name.to_lowercase(), pin, icon }
        }).collect();
        self.list += 1;
        self.look_up();
        true
    }

    pub fn forget_icons(&mut self) {
        self.entries.iter_mut().for_each(|e| e.icon = None);
        self.list += 1;
    }

    /// Apps without an icon, and where to find it.
    pub fn missing(&self) -> Vec<(usize, Vec<String>)> {
        self.entries.iter().enumerate().filter(|(_, e)| e.icon.is_none()).map(|(i, e)| (i, e.pin.places())).collect()
    }

    pub fn set_icon(&mut self, gfx: &Gfx, list: u32, i: usize, icon: &Icon) {
        if let (true, Some(entry)) = (list == self.list, self.entries.get_mut(i)) {
            entry.icon = gfx.picture(icon.size, icon.size, &icon.px, true).ok();
            self.drawn = false;
        }
    }

    /// How large icons should be loaded, in pixels.
    pub fn icon_side(&self) -> u32 {
        self.cell().2.ceil() as u32
    }

    /// Finds apps by the beginnings of the words in their names, then by any part
    /// of them.
    pub fn find(&self, query: &str) -> Vec<usize> {
        let query = query.trim().to_lowercase();
        if query.is_empty() {
            return (0..self.entries.len()).collect();
        }
        let rank = |name: &str| match name.find(&query) {
            Some(0) => 0,
            Some(_) if name.split([' ', '-', '.', '(']).any(|w| w.starts_with(&query)) => 1,
            Some(_) => 2,
            None => 3,
        };
        let mut all: Vec<(u32, usize)> = self.entries.iter().enumerate().map(|(i, e)| (rank(&e.low), i)).filter(|r| r.0 < 3).collect();
        all.sort();
        all.into_iter().map(|r| r.1).collect()
    }

    fn look_up(&mut self) {
        self.found = self.find(&self.query);
        self.chosen = (!self.query.is_empty() && !self.found.is_empty()).then_some(0);
        self.page.jump(if self.query.is_empty() { self.page.to.min(self.pages() as f32 - 1.0) } else { 0.0 });
        self.drawn = false;
    }

    // -----------------------------------------------------------------------
    // Opening and closing.

    pub fn is_open(&self) -> bool {
        self.open.to == 1.0
    }

    pub fn open(&mut self) {
        self.query.clear();
        self.page.jump(0.0);
        self.look_up();
        self.press = None;
        self.open.to = 1.0;
        self.fresh = true;
    }

    pub fn close(&mut self) {
        self.open.to = 0.0;
        self.press = None;
    }

    fn hide(&mut self) {
        self.open.jump(0.0);
        if self.surface.take().is_some() {
            unsafe {
                let _ = ShowWindow(self.window, SW_HIDE);
            }
        }
    }

    // -----------------------------------------------------------------------
    // The mouse and the keyboard.

    fn pages(&self) -> usize {
        self.found.len().div_ceil(self.page_size()).max(1)
    }

    fn turn_to(&mut self, page: f32) {
        self.page.to = page.round().clamp(0.0, self.pages() as f32 - 1.0);
        self.drawn = false;
    }

    pub fn point(&mut self, x: i32, y: i32) {
        self.cursor = ((x - self.area.x) as f32, (y - self.area.y) as f32);
        let last = self.pages() as f32 - 1.0;
        let Some(press) = &mut self.press else { return };
        let by = self.cursor.0 - press.from.0;
        press.moved |= by.abs() > 8.0 * self.unit;
        if press.moved {
            let to = press.page - by / self.area.w as f32;
            // Beyond the ends it follows reluctantly.
            let inside = to.clamp(0.0, last);
            self.page.jump(inside + (to - inside) * 0.3);
            self.drawn = false;
        }
    }

    pub fn down(&mut self) {
        self.press = Some(Press { from: self.cursor, page: self.page.at, moved: false, on: self.at_cursor() });
        self.drawn = false;
    }

    pub fn up(&mut self, button: Button) -> Option<Wish> {
        let press = self.press.take()?;
        self.drawn = false;
        if press.moved {
            let by = (self.cursor.0 - press.from.0) / self.area.w as f32;
            let turn = if by.abs() > 0.08 { -by.signum() } else { 0.0 };
            self.turn_to(press.page.round() + turn);
            return None;
        }
        match (self.at_cursor(), button) {
            (Some(i), Button::Left) if press.on == Some(i) => Some(Wish::Open(self.found[i])),
            (Some(i), Button::Right) if press.on == Some(i) => Some(Wish::Menu(self.found[i])),
            (None, Button::Left) if self.field().grow(6.0 * self.unit).has(self.cursor.0, self.cursor.1) => None,
            (None, Button::Left) => match self.dot_at(self.cursor) {
                Some(page) => {
                    self.turn_to(page as f32);
                    None
                }
                None => Some(Wish::Close),
            },
            _ => None,
        }
    }

    pub fn wheel(&mut self, turns: f32) {
        if self.rest > 0.0 {
            return;
        }
        self.turned += turns;
        // Touchpads send many small turns.
        if self.turned.abs() >= 0.5 {
            self.turn_to(self.page.to - self.turned.signum());
            (self.turned, self.rest) = (0.0, 0.22);
        }
    }

    pub fn write(&mut self, letter: char) {
        match letter {
            '\u{8}' => {
                self.query.pop();
            }
            '\u{7f}' => self.query.clear(),
            c if c.is_control() || (c == ' ' && self.query.is_empty()) || self.query.chars().count() > 40 => return,
            c => self.query.push(c),
        }
        self.look_up();
    }

    pub fn key(&mut self, key: VIRTUAL_KEY) -> Option<Wish> {
        let now = self.chosen;
        let last = self.found.len().saturating_sub(1);
        let first = self.page.to as usize * self.page_size();
        let columns = self.grid.0 as isize;
        let step = |by: isize| Some(now.map_or(first.min(last), |i| i.saturating_add_signed(by).min(last)));
        match key {
            VK_ESCAPE if self.query.is_empty() => return Some(Wish::Close),
            VK_ESCAPE => {
                self.query.clear();
                self.look_up();
            }
            VK_RETURN => return match now.and_then(|i| self.found.get(i)) {
                Some(i) => Some(Wish::Open(*i)),
                None if self.found.is_empty() => Some(Wish::Files),
                None => None,
            },
            VK_LEFT => self.chosen = step(-1),
            VK_RIGHT => self.chosen = step(1),
            VK_UP => self.chosen = step(-columns),
            VK_DOWN => self.chosen = step(columns),
            VK_PRIOR => self.turn_to(self.page.to - 1.0),
            VK_NEXT => self.turn_to(self.page.to + 1.0),
            VK_HOME => self.turn_to(0.0),
            VK_END => self.turn_to(f32::MAX),
            _ => return None,
        }
        if self.found.is_empty() {
            self.chosen = None;
        } else if self.chosen != now {
            self.turn_to((self.chosen.unwrap_or(0) / self.page_size()) as f32);
        }
        self.drawn = false;
        None
    }

    // -----------------------------------------------------------------------
    // Places.

    fn field(&self) -> Rect {
        let u = self.unit;
        Rect::around(self.area.w as f32 / 2.0, 44.0 * u, 250.0 * u, 29.0 * u).snapped()
    }

    /// Width and height of a place on the grid, and the size of the icons.
    fn cell(&self) -> (f32, f32, f32) {
        let u = self.unit;
        let (w, h) = (self.area.w as f32, self.area.h as f32);
        let (w, h) = (w * 0.84 / self.grid.0 as f32, (h - self.top() - self.foot - 34.0 * u) / self.grid.1 as f32);
        (w, h, (h - 46.0 * u).min(w * 0.52).clamp(24.0 * u, 92.0 * u).round())
    }

    fn top(&self) -> f32 {
        80.0 * self.unit
    }

    /// The place in `found`, on the page that is showing.
    fn icon_place(&self, i: usize) -> Rect {
        let (w, h, icon) = self.cell();
        let side = self.area.w as f32;
        let (page, at) = (i / self.page_size(), i % self.page_size());
        let x = side * 0.08 + ((at % self.grid.0) as f32 + 0.5) * w + (page as f32 - self.page.at) * side;
        let y = self.top() + (at / self.grid.0) as f32 * h + (h - icon - 24.0 * self.unit) / 2.0;
        Rect::new((x - icon / 2.0).round(), y.round(), icon, icon)
    }

    fn at_cursor(&self) -> Option<usize> {
        let first = self.page.to as usize * self.page_size();
        (first..(first + self.page_size()).min(self.found.len())).find(|i| {
            let on = self.icon_place(*i);
            Rect { b: on.b + 24.0 * self.unit, ..on }.grow(6.0 * self.unit).has(self.cursor.0, self.cursor.1)
        })
    }

    fn dot(&self, page: usize) -> (f32, f32) {
        let u = self.unit;
        let x = self.area.w as f32 / 2.0 + (page as f32 - (self.pages() as f32 - 1.0) / 2.0) * 17.0 * u;
        (x, self.area.h as f32 - self.foot - 20.0 * u)
    }

    fn dot_at(&self, (x, y): (f32, f32)) -> Option<usize> {
        let near = 9.0 * self.unit;
        (0..self.pages()).find(|p| {
            let (dx, dy) = self.dot(*p);
            (x - dx).abs() < near && (y - dy).abs() < near
        })
    }

    // -----------------------------------------------------------------------
    // Drawing.

    pub fn moving(&self) -> bool {
        self.open.moving() || (self.open.at > 0.0 && (!self.drawn || self.page.moving() || self.rest > 0.0))
    }

    pub fn step(&mut self, dt: f32) {
        self.open.step(dt, 0.003);
        self.page.step(dt, 0.0005);
        self.rest = (self.rest - dt).max(0.0);
        self.drawn = true;
    }

    /// Moves it a step further and draws it. Returns whether that worked, and
    /// whether its window has just appeared.
    pub fn frame(&mut self, gfx: &Gfx, dt: f32) -> (bool, bool) {
        self.step(dt);
        if self.open.to == 0.0 && !self.open.moving() {
            self.hide();
            return (true, false);
        }
        let a = self.area;
        if self.surface.is_none() {
            self.surface = gfx.surface(self.window, a.w as u32, a.h as u32).ok();
        }
        let mut texts = std::mem::take(&mut self.texts);
        let Some(surface) = &self.surface else { return (false, false) };
        self.draw(gfx, &mut gfx.frame(surface.target(), self.unit), &mut texts);
        let ok = surface.present_after(0);
        self.texts = texts;
        let new = std::mem::take(&mut self.fresh);
        if new {
            unsafe {
                let _ = SetWindowPos(self.window, HWND_TOPMOST, a.x, a.y, a.w, a.h, SWP_NOACTIVATE | SWP_SHOWWINDOW);
            }
            taskbar::to_front(self.window);
        }
        (ok, new)
    }

    pub fn draw(&self, gfx: &Gfx, f: &mut Frame, texts: &mut Texts) {
        let u = self.unit;
        let (w, h) = (self.area.w as f32, self.area.h as f32);
        let whole = Rect::new(0.0, 0.0, w, h);
        let open = self.open.at.clamp(0.0, 1.0);
        texts.limit(500);
        f.fade = open;
        if let Some(back) = &self.back {
            f.sprite(whole, back, &SpriteLook::default());
        }
        f.plain(whole, 0.0, [0.02, 0.03, 0.06, 0.34], 0.0);

        let field = self.field();
        f.plain(field, 8.0 * u, [1.0, 1.0, 1.0, 0.16], 0.22);
        let mut left = |s: &str, x: f32, size: f32, symbols: bool, a: f32| -> f32 {
            let Ok(p) = texts.make(gfx, u, s, size, 400, symbols, field.w() - 44.0 * u, 1) else { return x };
            f.text(x, field.cy() - p.h / 2.0, &p, [1.0, 1.0, 1.0, a]);
            x + p.w
        };
        let x = left("\u{E721}", field.l + 10.0 * u, 12.0, true, 0.72) + 7.0 * u;
        let caret = if self.query.is_empty() {
            left("Search", x + 3.0 * u, 13.0, false, 0.55);
            x
        } else {
            left(&self.query.replace(' ', "\u{A0}"), x, 13.0, false, 1.0)
        };
        f.plain(Rect::around(caret, field.cy(), 1.3 * u, 16.0 * u), 0.6 * u, [1.0, 1.0, 1.0, 0.9], 0.0);

        // The apps come forward out of the background.
        f.about = (w / 2.0, h / 2.0);
        f.zoom = if self.open.moving() { 1.14 - 0.14 * open } else { 1.0 };
        let (cell, ..) = self.cell();
        let pages = self.page.at.floor().max(0.0) as usize..=self.page.at.ceil().max(0.0) as usize;
        let many = self.page_size();
        for i in pages.flat_map(|p| p * many..((p + 1) * many).min(self.found.len())) {
            let entry = &self.entries[self.found[i]];
            let on = self.icon_place(i);
            if self.chosen == Some(i) {
                let around = Rect { b: on.b + 28.0 * u, ..on }.grow(9.0 * u);
                f.plain(around, 18.0 * u, [1.0, 1.0, 1.0, 0.17], 0.0);
            }
            let held = self.press.as_ref().is_some_and(|p| p.on == Some(i) && !p.moved);
            match &entry.icon {
                Some(icon) => f.sprite(on, icon, &SpriteLook { bright: if held { 0.66 } else { 1.0 }, shadow: 0.26, ..Default::default() }),
                None => f.plain(on.grow(-2.0 * u), on.w() * 0.22, [1.0, 1.0, 1.0, 0.10], 0.0),
            }
            if let Ok(name) = texts.make(gfx, u, &entry.pin.name, 12.5, 500, false, cell - 12.0 * u, 1) {
                let (x, y) = (on.cx() - name.w / 2.0, on.b + 7.0 * u);
                f.text(x, y + 1.0, &name, [0.0, 0.0, 0.0, 0.38]);
                f.text(x, y, &name, [1.0, 1.0, 1.0, 0.97]);
            }
        }
        f.zoom = 1.0;
        if self.found.is_empty() {
            let text = if self.entries.is_empty() { "Looking for your apps…" } else { "No apps found. Press Enter to search your files." };
            if let Ok(p) = texts.make(gfx, u, text, 17.0, 400, false, w, 1) {
                f.text(w / 2.0 - p.w / 2.0, h * 0.42, &p, [1.0, 1.0, 1.0, 0.75]);
            }
        }
        if self.pages() > 1 {
            for page in 0..self.pages() {
                let near = (1.0 - (self.page.at - page as f32).abs()).clamp(0.0, 1.0);
                let (x, y) = self.dot(page);
                f.plain(Rect::around(x, y, 6.5 * u, 6.5 * u), 3.3 * u, [1.0, 1.0, 1.0, 0.34 + 0.62 * near], 0.0);
            }
        }
        f.fade = 1.0;
    }

    /// Open at once, for the preview picture.
    pub fn pretend(&mut self, query: &str) {
        self.open();
        self.fresh = false;
        self.query = query.into();
        self.look_up();
        self.open.jump(1.0);
    }
}

/// Opens an app from the list.
pub fn start(pin: &Pin) {
    let places = pin.places();
    crate::work::beside(move || {
        let _ = places.iter().any(|p| apps::open(p));
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::apps::AppId;

    fn launch(names: &[&str]) -> Launch {
        let mut launch = Launch::new(HWND::default());
        launch.fit(1.0, Area { x: 0, y: 0, w: 1280, h: 800 }, 60.0);
        let pin = |n: &&str| Pin { name: n.to_string(), id: AppId { model: n.to_string(), exe: String::new() }, link: String::new() };
        launch.set_apps(names.iter().map(pin).collect());
        launch
    }

    #[test]
    fn the_best_match_comes_first() {
        let l = launch(&["Google Chrome", "Character Map", "Notepad", "Microsoft Edge", "Sound Recorder"]);
        let names = |q: &str| l.find(q).into_iter().map(|i| l.entries[i].pin.name.as_str()).collect::<Vec<_>>();
        assert_eq!(names("ch"), ["Character Map", "Google Chrome"]);
        assert_eq!(names(" EDGE "), ["Microsoft Edge"]);
        assert_eq!(names("ote"), ["Notepad"]);
        assert!(names("zzz").is_empty());
        assert_eq!(names("").len(), 5);
    }

    #[test]
    fn pages_and_keys_stay_in_range() {
        let names: Vec<String> = (0..80).map(|i| format!("App {i:02}")).collect();
        let mut l = launch(&names.iter().map(String::as_str).collect::<Vec<_>>());
        l.open();
        assert_eq!(l.pages(), 3);
        l.key(VK_END);
        assert_eq!(l.page.to, 2.0);
        l.key(VK_NEXT);
        assert_eq!(l.page.to, 2.0);
        for _ in 0..30 {
            l.key(VK_DOWN);
        }
        assert_eq!(l.chosen, Some(79));
        assert_eq!(l.key(VK_RETURN), Some(Wish::Open(79)));
        for _ in 0..30 {
            l.key(VK_UP);
        }
        assert_eq!((l.chosen, l.page.to), (Some(0), 0.0));
    }

    #[test]
    fn typing_narrows_down_and_escape_steps_back() {
        let mut l = launch(&["Calculator", "Calendar", "Notepad"]);
        l.open();
        "cale".chars().for_each(|c| l.write(c));
        assert_eq!((l.found.clone(), l.chosen), (vec![1], Some(0)));
        "x".chars().for_each(|c| l.write(c));
        assert_eq!(l.key(VK_RETURN), Some(Wish::Files));
        assert_eq!(l.key(VK_ESCAPE), None);
        assert_eq!((l.found.len(), l.query.as_str()), (3, ""));
        assert_eq!(l.key(VK_ESCAPE), Some(Wish::Close));
    }

    #[test]
    fn a_click_finds_the_icon_and_dragging_turns_the_page() {
        let names: Vec<String> = (0..40).map(|i| format!("App {i:02}")).collect();
        let mut l = launch(&names.iter().map(String::as_str).collect::<Vec<_>>());
        l.open();
        let at = l.icon_place(8);
        l.point(at.cx() as i32, at.cy() as i32);
        l.down();
        assert_eq!(l.up(Button::Left), Some(Wish::Open(8)));
        l.down();
        assert_eq!(l.up(Button::Right), Some(Wish::Menu(8)));
        l.down();
        l.point(at.cx() as i32 - 300, at.cy() as i32);
        assert_eq!((l.up(Button::Left), l.page.to), (None, 1.0));
        l.point(20, 400);
        l.down();
        assert_eq!(l.up(Button::Left), Some(Wish::Close));
    }
}
