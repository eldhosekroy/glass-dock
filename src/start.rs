//! The Start menu: a sheet of glass above the dock, laid out like the one of
//! Windows. A search field at the top, then pinned apps and recent files, or all
//! apps from A to Z, or what was found. At the bottom are the user and the power
//! button.

use crate::apps::{self, Pin};
use crate::calendar;
use crate::gfx::*;
use crate::icons::Icon;
use crate::motion::*;
use crate::taskbar;
use crate::ui::*;
use crate::user::Recent;
use crate::wallpaper::{Area, Strip};
use crate::work::Button;
use std::time::Instant;
use windows::core::Result;
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

const OPEN: Feel = Feel { speed: 21.0, damping: 1.0 };

// All in units.
/// A pinned app.
const CELL: (f32, f32) = (94.0, 84.0);
/// Beside everything.
const SIDE: f32 = 26.0;
/// The search field, and the user with the power button. Both stay in place.
const HEAD: f32 = 72.0;
const FOOT: f32 = 54.0;
const HIGH: f32 = 626.0;
/// The same without recent files.
const LOW: f32 = 478.0;
/// Around the glass, for its shadow.
const MARGIN: f32 = 30.0;
/// Between the glass and the dock.
const GAP: f32 = 4.0;
/// How far it rises while it opens.
const RISE: f32 = 40.0;

/// How many recent files it shows.
pub const RECENT: usize = 6;
/// How many apps are pinned at first.
const USUAL: usize = 18;

/// What most people use, by the beginning of Windows' name for the app.
const POPULAR: [&str; 18] = [
    "msedge",
    "microsoft.windows.explorer",
    "windows.immersivecontrolpanel",
    "microsoft.windowsstore",
    "microsoft.office.outlook",
    "microsoft.outlookforwindows",
    "msteams",
    "microsoft.office.winword",
    "microsoft.office.excel",
    "microsoft.office.powerpnt",
    "microsoft.windows.photos",
    "microsoft.windowscalculator",
    "microsoft.windowsnotepad",
    "microsoft.screensketch",
    "microsoft.paint",
    "microsoft.windowscamera",
    "microsoft.windowsalarms",
    "microsoft.windowsterminal",
];

#[derive(Clone)]
pub struct Entry {
    pub pin: Pin,
    /// The name in small letters, for searching.
    low: String,
    pub icon: Option<Picture>,
}

/// A file that was opened lately, and its icon.
#[derive(Clone)]
pub struct File {
    pub recent: Recent,
    pub icon: Option<Picture>,
}

/// What a click or a key asks for.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Wish {
    Do(Action),
    /// The menu of an app, at the cursor.
    Menu(usize),
    Close,
}

/// Something to click on: on the part that scrolls, or at the bottom.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Place {
    Body(usize),
    Foot(usize),
}

pub struct StartMenu {
    window: HWND,
    surface: Option<Surface>,
    unit: f32,
    monitor: Area,
    /// The lowest place of the menu bar, and the highest of the dock.
    room: (i32, i32),
    /// The window. The glass is smaller by `MARGIN`.
    area: Area,
    /// Apps side by side, and whether there is room for recent files.
    columns: usize,
    recent: bool,
    /// It opens at the left of the screen.
    left: bool,
    /// It begins with all apps.
    whole: bool,
    texts: Texts,
    look: Look,
    photo: Option<(Strip, Backdrop)>,

    pub entries: Vec<Entry>,
    /// Which list the entries are from, so that late icons find the right one.
    pub list: u32,
    /// Counts the changes to the apps, the files and the user.
    version: u32,
    /// The scale of the sharpest screen on which its icons are shown.
    pub sharpest: f32,
    /// The pinned ones, and all of them from A to Z, as places in `entries`.
    pub pinned: Vec<usize>,
    sorted: Vec<usize>,
    pub files: Vec<File>,
    /// The user's name and picture.
    pub user: (String, Option<Picture>),

    pub query: String,
    found: Vec<usize>,
    /// All apps are showing, not only the pinned ones.
    all: bool,
    body: Page,
    foot: Page,
    open: Spring,
    scroll: Spring,
    /// Other contents come in, from the right (1) or from the left (-1).
    turn: Spring,
    way: f32,
    cursor: Option<(f32, f32)>,
    /// What the cursor is on, or what was chosen with the keyboard.
    hot: Option<Place>,
    by_key: bool,
    pressed: Option<Place>,
    /// The click has only closed a menu.
    pub quiet: bool,
    drawn: bool,
    fresh: bool,
    /// When it was shown.
    since: Instant,
}

impl StartMenu {
    pub fn new(window: HWND) -> StartMenu {
        StartMenu {
            window,
            surface: None,
            unit: 1.0,
            monitor: Area::default(),
            room: (0, 0),
            area: Area::default(),
            columns: 6,
            recent: true,
            left: false,
            whole: false,
            texts: Texts::default(),
            look: Look::default(),
            photo: None,
            entries: Vec::new(),
            list: 0,
            version: 0,
            sharpest: 0.0,
            pinned: Vec::new(),
            sorted: Vec::new(),
            files: Vec::new(),
            user: (String::new(), None),
            query: String::new(),
            found: Vec::new(),
            all: false,
            body: Page::default(),
            foot: Page::default(),
            open: Spring::new(0.0, OPEN),
            scroll: Spring::new(0.0, SNAPPY),
            turn: Spring::new(1.0, OPEN),
            way: 1.0,
            cursor: None,
            hot: None,
            by_key: false,
            pressed: None,
            quiet: false,
            drawn: true,
            fresh: false,
            since: Instant::now(),
        }
    }

    /// Fits it into the space between the menu bar and the dock.
    pub fn fit(&mut self, unit: f32, monitor: Area, room: (i32, i32)) {
        if (unit, monitor, room) != (self.unit, self.monitor, self.room) {
            if unit != self.unit {
                self.texts = Texts::default();
            }
            (self.unit, self.monitor, self.room) = (unit, monitor, room);
            self.settle();
        }
    }

    pub fn set_shape(&mut self, columns: usize, recent: bool, left: bool, whole: bool) {
        self.whole = whole;
        if (columns, recent, left) != (self.columns, self.recent, self.left) {
            (self.columns, self.recent, self.left) = (columns, recent, left);
            self.settle();
        }
    }

    fn settle(&mut self) {
        let u = self.unit;
        let (edge, gap) = ((MARGIN * u).round() as i32, (GAP * u).round() as i32);
        let w = ((self.columns as f32 * CELL.0 + 2.0 * SIDE) * u).round() as i32;
        let h = ((if self.recent { HIGH } else { LOW } * u).round() as i32).min(self.room.1 - self.room.0 - 2 * gap);
        let (w, h) = (w.min(self.monitor.w), h.max((HEAD + FOOT + 60.0) as i32));
        self.area = Area {
            x: self.monitor.x + if self.left { (3 * gap).min((self.monitor.w - w) / 2) } else { (self.monitor.w - w) / 2 } - edge,
            y: self.room.1 - gap - h - edge,
            w: w + 2 * edge,
            h: h + 2 * edge,
        };
        self.hide();
    }

    // -----------------------------------------------------------------------
    // What it shows.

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
        self.sorted = (0..self.entries.len()).collect();
        self.sorted.sort_by_key(|i| (letter(&self.entries[*i].low), self.entries[*i].low.clone()));
        self.list += 1;
        self.version += 1;
        self.look_up();
        true
    }

    /// Shows the same apps, files and user as the Start menu of the main screen.
    pub fn follow(&mut self, main: &StartMenu) {
        if self.version == main.version {
            return;
        }
        let same = self.list == main.list && self.entries.len() == main.entries.len();
        (self.version, self.list) = (main.version, main.list);
        (self.entries, self.sorted, self.pinned) = (main.entries.clone(), main.sorted.clone(), main.pinned.clone());
        (self.files, self.user) = (main.files.clone(), main.user.clone());
        if !same {
            self.look_up();
        }
        self.touch();
    }

    /// The files or the user have changed.
    pub fn renew(&mut self) {
        self.version += 1;
        self.touch();
    }

    /// Shows these apps as pinned. Without a choice of the user, it is what is on
    /// the dock and what most people use.
    pub fn set_pins(&mut self, chosen: Option<&[Pin]>, dock: &[Pin]) {
        let find = |pin: &Pin| self.entries.iter().position(|e| e.pin.id == pin.id || e.pin.id.owns(&pin.id));
        let mut pinned: Vec<usize> = Vec::new();
        match chosen {
            Some(pins) => pinned.extend(pins.iter().filter_map(find)),
            None => {
                let popular = POPULAR.iter().filter_map(|p| self.entries.iter().position(|e| e.pin.id.model.to_lowercase().starts_with(p)));
                for i in dock.iter().filter_map(find).chain(popular) {
                    if pinned.len() < USUAL && !pinned.contains(&i) {
                        pinned.push(i);
                    }
                }
            }
        }
        self.pinned = pinned;
        self.renew();
    }

    /// The icon of this app has changed.
    pub fn forget_icon(&mut self, id: &crate::apps::AppId) {
        self.entries.iter_mut().filter(|e| e.pin.id.owns(id)).for_each(|e| e.icon = None);
        self.renew();
    }

    pub fn forget_icons(&mut self) {
        self.entries.iter_mut().for_each(|e| e.icon = None);
        self.list += 1;
        self.version += 1;
    }

    /// Apps without an icon, and where to find it.
    pub fn missing(&self) -> Vec<(usize, Vec<String>)> {
        let first = self.pinned.iter().copied(); // they are seen first
        let others = (0..self.entries.len()).filter(|i| !self.pinned.contains(i));
        first.chain(others).filter(|i| self.entries[*i].icon.is_none()).map(|i| (i, self.entries[i].pin.places())).collect()
    }

    pub fn set_icon(&mut self, gfx: &Gfx, list: u32, i: usize, icon: &Icon) {
        if let (true, Some(entry)) = (list == self.list, self.entries.get_mut(i)) {
            entry.icon = gfx.picture(icon.size, icon.size, &icon.px, true).ok();
            self.renew();
        }
    }

    /// How large icons should be loaded, in pixels.
    pub fn icon_side(&self) -> u32 {
        (40.0 * self.unit.max(self.sharpest)).ceil() as u32
    }

    /// Something that it shows has changed.
    pub fn touch(&mut self) {
        self.drawn = false;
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

    fn searches(&self) -> bool {
        !self.query.trim().is_empty()
    }

    fn look_up(&mut self) {
        self.found = if self.searches() { self.find(&self.query) } else { Vec::new() };
        self.scroll.jump(0.0);
        // The best result can be opened at once with Enter.
        (self.hot, self.by_key) = (self.searches().then_some(Place::Body(0)), true);
        self.touch();
    }

    /// To all apps, or back to the pinned ones.
    fn turn_to(&mut self, all: bool) {
        if self.all == all {
            return;
        }
        self.all = all;
        self.way = if all { 1.0 } else { -1.0 };
        self.turn.jump(0.0);
        self.turn.to = 1.0;
        self.scroll.jump(0.0);
        self.hot = None;
        self.touch();
    }

    // -----------------------------------------------------------------------
    // Opening and closing.

    pub fn is_open(&self) -> bool {
        self.open.to == 1.0
    }

    /// It is open and has been on the screen for a moment. Before that, the app from
    /// before can still count as being in front.
    pub fn is_settled(&self) -> bool {
        self.is_open() && self.photo.is_some() && !self.fresh && self.since.elapsed().as_millis() > 250
    }

    /// Opens it, and returns which part of the screen has to be photographed for
    /// `show` first. Nothing, if it was still closing.
    pub fn open(&mut self) -> Option<Area> {
        self.query.clear();
        self.all = self.whole;
        self.turn.jump(1.0);
        self.look_up();
        (self.cursor, self.hot, self.pressed) = (None, None, None);
        self.open.to = 1.0;
        if self.photo.is_some() {
            taskbar::to_front(self.window);
            return None;
        }
        self.fresh = true;
        let (a, m) = (self.area, self.monitor);
        let (l, t) = (a.x.max(m.x), a.y.max(m.y));
        let (r, b) = ((a.x + a.w).min(m.x + m.w), (a.y + a.h).min(m.y + m.h));
        Some(Area { x: l, y: t, w: (r - l).max(2), h: (b - t).max(2) })
    }

    /// Now that there is a photograph, it can appear.
    pub fn show(&mut self, gfx: &Gfx, mut strip: Strip) {
        if self.is_open() && self.photo.is_none() {
            let at = ((strip.area.x - self.area.x) as f32, (strip.area.y - self.area.y) as f32);
            self.photo = gfx.backdrop(&strip, at).ok().map(|back| {
                strip.clean = Vec::new();
                (strip, back)
            });
            self.touch();
        }
    }

    pub fn close(&mut self) {
        self.open.to = 0.0;
        self.pressed = None;
        if self.photo.is_none() {
            self.hide(); // it was never there
        }
    }

    fn hide(&mut self) {
        self.open.jump(0.0);
        self.photo = None;
        (self.body, self.foot) = Default::default();
        if self.surface.take().is_some() {
            unsafe {
                let _ = ShowWindow(self.window, SW_HIDE);
            }
        }
    }

    // -----------------------------------------------------------------------
    // Places. All but the window are counted from the corner of the glass.

    fn size(&self) -> (f32, f32) {
        let edge = 2.0 * (MARGIN * self.unit).round();
        (self.area.w as f32 - edge, self.area.h as f32 - edge)
    }

    /// The part that scrolls.
    fn view(&self) -> Rect {
        let (w, h) = self.size();
        Rect { l: 0.0, t: (HEAD * self.unit).round(), r: w, b: h - (FOOT * self.unit).round() }
    }

    fn spot(&self, place: Place) -> Option<&Spot> {
        match place {
            Place::Body(i) => self.body.spots.get(i),
            Place::Foot(i) => self.foot.spots.get(i),
        }
    }

    fn action(&self, place: Option<Place>) -> Option<Action> {
        Some(self.spot(place?)?.action)
    }

    /// Where something is on the screen, for a menu beside it.
    pub fn place_of(&self, action: Action) -> Option<Rect> {
        let area = self.foot.spots.iter().find(|s| s.action == action)?.area;
        let edge = (MARGIN * self.unit).round();
        Some(area.moved(self.area.x as f32 + edge, self.area.y as f32 + edge))
    }

    fn at_cursor(&self) -> Option<Place> {
        let (x, y) = self.cursor?;
        if let Some(i) = self.foot.spots.iter().rposition(|s| s.area.has(x, y)) {
            return Some(Place::Foot(i));
        }
        let view = self.view();
        let down = y - view.t + self.scroll.at.round();
        self.body.spots.iter().rposition(|s| view.has(x, y) && s.area.has(x, down)).map(Place::Body)
    }

    fn deepest(&self) -> f32 {
        (self.body.size.1 - self.view().h()).max(0.0)
    }

    // -----------------------------------------------------------------------
    // The mouse and the keyboard.

    pub fn point(&mut self, at: Option<(i32, i32)>) {
        let edge = (MARGIN * self.unit).round();
        let at = at.map(|(x, y)| ((x - self.area.x) as f32 - edge, (y - self.area.y) as f32 - edge));
        // Windows also reports the mouse when a window appears below it. Only a
        // real movement takes over from the keyboard.
        if at.is_some() && at == self.cursor {
            return;
        }
        let keeps = (self.cursor.is_none() || at.is_none()) && self.by_key && self.hot.is_some();
        self.cursor = at;
        if !keeps {
            self.by_key = false;
            self.aim();
        }
    }

    fn aim(&mut self) {
        let hot = self.at_cursor();
        if hot != self.hot {
            self.hot = hot;
            self.touch();
        }
    }

    pub fn down(&mut self) {
        self.pressed = self.at_cursor();
        self.touch();
    }

    pub fn up(&mut self, button: Button) -> Option<Wish> {
        let (pressed, now) = (self.pressed.take(), self.at_cursor());
        let quiet = std::mem::take(&mut self.quiet);
        self.touch();
        if quiet {
            return None;
        }
        let (w, h) = self.size();
        if self.cursor.is_some_and(|(x, y)| !Rect::new(0.0, 0.0, w, h).has(x, y)) {
            return Some(Wish::Close);
        }
        let action = self.action(now.filter(|_| now == pressed))?;
        match (action, button) {
            (Action::Launch(i), Button::Right) => Some(Wish::Menu(i)),
            (_, Button::Left) => self.choose(action),
            _ => None,
        }
    }

    fn choose(&mut self, action: Action) -> Option<Wish> {
        if let Action::AllApps(all) = action {
            self.turn_to(all);
            return None;
        }
        Some(Wish::Do(action))
    }

    pub fn wheel(&mut self, turns: f32) {
        self.scroll.to = (self.scroll.to - turns * 105.0 * self.unit).clamp(0.0, self.deepest());
        self.by_key = false;
        self.touch();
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
        self.touch();
        match key {
            VK_ESCAPE if !self.query.is_empty() => {
                self.query.clear();
                self.look_up();
            }
            VK_ESCAPE if self.all => self.turn_to(false),
            VK_ESCAPE => return Some(Wish::Close),
            VK_RETURN => {
                // Also when the mouse has moved away from the best match.
                let best = self.searches().then_some(Place::Body(0));
                let action = self.action(self.hot.or(best))?;
                return self.choose(action);
            }
            VK_TAB => {
                let last = self.foot.spots.len().saturating_sub(1);
                self.hot = match self.hot {
                    Some(Place::Foot(i)) if i < last => Some(Place::Foot(i + 1)),
                    Some(Place::Foot(_)) => (!self.body.spots.is_empty()).then_some(Place::Body(0)),
                    _ => Some(Place::Foot(0)),
                };
            }
            VK_PRIOR | VK_NEXT => {
                let page = self.view().h() * if key == VK_NEXT { 0.9 } else { -0.9 };
                self.scroll.to = (self.scroll.to + page).clamp(0.0, self.deepest());
                return None;
            }
            VK_LEFT | VK_RIGHT | VK_UP | VK_DOWN => {
                self.hot = match self.hot {
                    Some(Place::Foot(i)) => match key {
                        VK_UP => self.body.spots.len().checked_sub(1).map(Place::Body),
                        VK_LEFT => Some(Place::Foot(i.saturating_sub(1))),
                        _ => Some(Place::Foot((i + 1).min(self.foot.spots.len().saturating_sub(1)))),
                    },
                    Some(Place::Body(i)) => Some(self.body.next(Some(i), key, self.unit).map_or(Place::Body(i), Place::Body)),
                    None => self.body.next(None, key, self.unit).map(Place::Body),
                };
            }
            _ => return None,
        }
        self.by_key = true;
        self.reveal();
        None
    }

    /// Scrolls to what was chosen with the keyboard.
    fn reveal(&mut self) {
        let Some(Place::Body(i)) = self.hot else { return };
        let Some(area) = self.body.spots.get(i).map(|s| s.area) else { return };
        // The first ones also bring back the heading above them.
        let (above, below, high) = (42.0 * self.unit, 10.0 * self.unit, self.view().h());
        self.scroll.to = reveal(self.scroll.to, area.t - above, area.b + below, high, self.deepest());
    }

    // -----------------------------------------------------------------------
    // Putting the pages together.

    fn build(&mut self, gfx: &Gfx) {
        let mut texts = std::mem::take(&mut self.texts);
        let (w, u) = (self.size().0, self.unit);
        let seen = (self.scroll.at - 60.0 * u, self.scroll.at + self.view().h() + 60.0 * u);
        let mut maker = Maker { k: Kit::new(gfx, u, self.look, &mut texts), menu: self, w, y: 0.0, seen };
        let made = if self.searches() {
            maker.results()
        } else if self.all {
            maker.all_apps()
        } else {
            maker.home()
        };
        let high = maker.y + 8.0 * u;
        let body = made.map(|_| maker.k.finish(w, high));
        let foot = self.bottom(Kit::new(gfx, u, self.look, &mut texts));
        if let (Ok(body), Ok(foot)) = (body, foot) {
            (self.body, self.foot) = (body, foot);
        }
        self.texts = texts;
    }

    /// The user and the power button.
    fn bottom(&self, mut k: Kit) -> Result<Page> {
        let (u, t) = (self.unit, k.theme);
        let (w, h) = self.size();
        let cy = h - FOOT * u / 2.0;
        let side = 28.0 * u;
        let name = k.text(&self.user.0, 12.5, 500, w * 0.6)?;
        let area = Rect::new(SIDE * u, cy - 19.0 * u, name.w + side + 28.0 * u, 38.0 * u).snapped();
        k.spot(area, 9.0, Action::Account, Lit::Glow);
        let picture = Rect::new(area.l + 8.0 * u, cy - side / 2.0, side, side).snapped();
        match &self.user.1 {
            Some(p) => k.image(picture, p.clone(), 14.0),
            None => {
                k.plain(picture, 14.0, t.cell);
                let symbol = k.symbol("\u{E77B}", 13.0)?;
                k.middle(symbol, picture.cx(), picture.cy(), t.ink);
            }
        }
        k.left(name, picture.r + 10.0 * u, cy, t.ink);
        let power = Rect::around(w - (SIDE + 21.0) * u, cy, 38.0 * u, 38.0 * u).snapped();
        k.spot(power, 9.0, Action::PowerMenu, Lit::Glow);
        let symbol = k.symbol("\u{E7E8}", 16.0)?;
        k.middle(symbol, power.cx(), power.cy(), t.ink);
        Ok(k.finish(w, h))
    }

    // -----------------------------------------------------------------------
    // Drawing.

    pub fn moving(&self) -> bool {
        self.photo.is_some() && (self.open.moving() || !self.drawn || self.scroll.moving() || self.turn.moving())
    }

    /// Moves everything on by `dt` seconds.
    pub fn step(&mut self, gfx: &Gfx, dt: f32, look: Look) {
        self.open.step(dt, 0.003);
        self.scroll.step(dt, 0.4);
        self.turn.step(dt, 0.004);
        self.look = look;
        self.build(gfx);
        self.scroll.to = self.scroll.to.min(self.deepest());
        if !self.by_key {
            self.aim(); // the contents may have moved below the cursor
        }
        self.drawn = true;
    }

    /// Moves it a step further and draws it. Returns whether that worked, and
    /// whether its window has just appeared.
    pub fn frame(&mut self, gfx: &Gfx, dt: f32, look: Look) -> (bool, bool) {
        self.step(gfx, dt, look);
        if self.open.to == 0.0 && !self.open.moving() {
            self.hide();
            return (true, false);
        }
        let a = self.area;
        if self.surface.is_none() {
            self.surface = gfx.surface(self.window, a.w as u32, a.h as u32).ok();
        }
        let mut texts = std::mem::take(&mut self.texts);
        let Some((surface, target)) = self.surface.as_ref().and_then(|s| Some((s, s.target()?))) else {
            self.hide(); // or it would be open without being seen
            return (false, false);
        };
        self.draw(gfx, &mut gfx.frame(target, self.unit), &mut texts);
        let ok = surface.present(false);
        self.texts = texts;
        let new = std::mem::take(&mut self.fresh);
        if new {
            self.since = Instant::now();
            unsafe {
                let _ = SetWindowPos(self.window, HWND_TOPMOST, a.x, a.y, a.w, a.h, SWP_NOACTIVATE | SWP_SHOWWINDOW);
            }
            taskbar::to_front(self.window);
        }
        (ok, new)
    }

    pub fn draw(&self, gfx: &Gfx, f: &mut Frame, texts: &mut Texts) {
        let Some((strip, back)) = &self.photo else { return };
        let (u, (w, h)) = (self.unit, self.size());
        let theme = Theme::new(self.look);
        let open = self.open.at.clamp(0.0, 1.0);
        let edge = (MARGIN * u).round();
        let down = edge + ((1.0 - open) * RISE * u).round();
        (f.fade, f.slide, f.lift) = (open, edge, down);

        let (x, y) = (self.area.x as f32 + edge, self.area.y as f32 + edge);
        let tint = theme.tint(strip.light_at(x, y, x + w, y + h));
        let look = GlassLook { radius: 20.0 * u, opacity: 1.0, tint, rim: 0.85, shadow: 0.34, glow: (0.0, 0.0, 0.0) };
        f.glass(Rect::new(0.0, 0.0, w, h), &look, back);

        // The search field. It always has the keyboard.
        let field = Rect::new(SIDE * u, 20.0 * u, w - 2.0 * SIDE * u, 36.0 * u).snapped();
        f.plain(field, 18.0 * u, alpha(theme.cell, 0.72), 0.12);
        let mut left = |s: &str, x: f32, size: f32, symbols: bool, color: Color| -> f32 {
            let Ok(p) = texts.make(gfx, u, s, size, 400, symbols, field.w() - 66.0 * u, 1) else { return x };
            f.text(x, field.cy() - p.h / 2.0, &p, color);
            x + p.w
        };
        let x = left("\u{E721}", field.l + 15.0 * u, 13.0, true, theme.dim) + 10.0 * u;
        let caret = if self.query.is_empty() {
            left("Search for apps and files", x + 3.0 * u, 13.5, false, theme.dim);
            x
        } else {
            // Spaces at the end count as well.
            left(&self.query.replace(' ', "\u{A0}"), x, 13.5, false, theme.ink)
        };
        f.plain(Rect::around(caret + 0.5 * u, field.cy(), 1.4 * u, 17.0 * u), 0.7 * u, theme.accent, 0.0);

        let view = self.view();
        let turn = self.turn.at.clamp(0.0, 1.0);
        f.only(Some(view.moved(edge, down)));
        f.fade = open * turn;
        f.slide = edge + (self.way * (1.0 - turn) * 26.0 * u).round();
        f.lift = down + view.t - self.scroll.at.round();
        let hot = self.hot.map(|h| match h {
            Place::Body(i) => (Some(i), None),
            Place::Foot(i) => (None, Some(i)),
        }).unwrap_or_default();
        self.body.draw(f, &theme, hot.0, &|_, _| {});
        f.only(None);
        (f.fade, f.slide, f.lift) = (open, edge, down);

        let deep = self.deepest();
        if self.scroll.at > 0.5 {
            let line = alpha(theme.line, (self.scroll.at / (12.0 * u)).min(1.0));
            f.plain(Rect::new(SIDE * u, view.t, w - 2.0 * SIDE * u, 1.0), 0.0, line, 0.0);
        }
        if deep > 1.0 {
            let all = view.h() - 12.0 * u;
            let high = (all * view.h() / (view.h() + deep)).max(30.0 * u);
            let y = view.t + 6.0 * u + (all - high) * (self.scroll.at / deep).clamp(0.0, 1.0);
            f.plain(Rect::new(w - 11.0 * u, y, 4.0 * u, high), 2.0 * u, alpha(theme.ink, 0.26), 0.0);
        }
        f.plain(Rect::new(1.0 * u, view.b, w - 2.0 * u, 1.0), 0.0, theme.line, 0.0);
        self.foot.draw(f, &theme, hot.1, &|_, _| {});
        (f.fade, f.slide, f.lift) = (1.0, 0.0, 0.0);
    }

    /// Open at once, for the preview picture. `chosen` is under the cursor.
    pub fn pretend(&mut self, gfx: &Gfx, strip: Strip, look: Look, query: &str, all: bool, chosen: Option<usize>) {
        self.open();
        self.fresh = false;
        self.show(gfx, strip);
        self.query = query.into();
        self.look_up();
        self.all = all;
        if let Some(i) = chosen {
            (self.hot, self.by_key) = (Some(Place::Body(i)), true);
        }
        self.open.jump(1.0);
        self.step(gfx, 0.0, look);
    }

    pub fn area(&self) -> Area {
        self.area
    }
}

/// The letter that an app is listed under, from its name in small letters.
/// Everything that is not a letter comes first.
fn letter(low: &str) -> char {
    match low.chars().next() {
        Some(c) if c.is_alphabetic() => c.to_uppercase().next().unwrap_or(c),
        _ => '#',
    }
}

/// Puts the part together that scrolls.
struct Maker<'a, 'b> {
    k: Kit<'a>,
    menu: &'b StartMenu,
    w: f32,
    y: f32,
    /// What is above or below this cannot be seen, and gets no text.
    seen: (f32, f32),
}

impl Maker<'_, '_> {
    fn sees(&self, area: Rect) -> bool {
        area.b > self.seen.0 && area.t < self.seen.1
    }

    /// A heading, with a button at the right.
    fn heading(&mut self, y: f32, text: &str, button: Option<(&str, Action)>) -> Result<()> {
        let (u, t) = (self.k.u, self.k.theme);
        let cy = y + 17.0 * u;
        let text = self.k.text(text, 13.5, 650, self.w * 0.6)?;
        self.k.left(text, (SIDE + 8.0) * u, cy, t.ink);
        if let Some((name, action)) = button {
            let name = self.k.text(name, 11.5, 500, 120.0 * u)?;
            let r = self.w - (SIDE + 6.0) * u;
            let area = Rect { l: r - name.w - 20.0 * u, t: cy - 12.0 * u, r, b: cy + 12.0 * u }.snapped();
            self.k.plain(area, 7.0, alpha(t.cell, 0.72));
            self.k.spot(area, 7.0, action, Lit::Glow);
            self.k.middle(name, area.cx(), area.cy(), t.ink);
        }
        Ok(())
    }

    fn icon(&mut self, on: Rect, icon: Option<&Picture>) {
        match icon {
            Some(icon) => self.k.image(on.snapped(), icon.clone(), 0.0),
            None => self.k.plain(on.grow(-1.0 * self.k.u), 7.0, alpha(self.k.theme.cell, 0.6)),
        }
    }

    fn home(&mut self) -> Result<()> {
        let (u, t, menu) = (self.k.u, self.k.theme, self.menu);
        let top = self.y;
        self.y += 38.0 * u;
        let (cw, ch) = (CELL.0 * u, CELL.1 * u);
        for (at, i) in menu.pinned.iter().enumerate() {
            let (column, row) = (at % menu.columns, at / menu.columns);
            let cell = Rect::new(SIDE * u + column as f32 * cw, self.y + row as f32 * ch, cw, ch).snapped();
            self.k.spot(cell.grow(-2.0 * u), 9.0, Action::Launch(*i), Lit::Glow);
            if !self.sees(cell) {
                continue;
            }
            let entry = &menu.entries[*i];
            self.icon(Rect::new(cell.cx() - 18.0 * u, cell.t + 11.0 * u, 36.0 * u, 36.0 * u), entry.icon.as_ref());
            let name = self.k.text(&entry.pin.name, 11.0, 500, cw - 5.0 * u)?;
            self.k.middle(name, cell.cx(), cell.t + 62.0 * u, t.ink);
        }
        self.y += menu.pinned.len().div_ceil(menu.columns) as f32 * ch;
        if menu.pinned.is_empty() {
            let text = if menu.entries.is_empty() { "Looking for your apps…" } else { "Right-click an app under “All” to pin it here." };
            let text = self.k.text(text, 12.5, 400, self.w - 2.0 * SIDE * u)?;
            self.k.left(text, (SIDE + 8.0) * u, self.y + 14.0 * u, t.dim);
            self.y += 40.0 * u;
        }
        // After the apps, so that the arrow keys begin with them.
        self.heading(top, "Pinned", Some(("All  ›", Action::AllApps(true))))?;
        if menu.files.is_empty() {
            return Ok(());
        }
        self.y += 6.0 * u;
        self.heading(self.y, "Recommended", None)?;
        self.y += 38.0 * u;
        let (cw, ch) = ((self.w - 2.0 * SIDE * u) / 2.0, 50.0 * u);
        for (at, file) in menu.files.iter().enumerate() {
            let cell = Rect::new(SIDE * u + (at % 2) as f32 * cw, self.y + (at / 2) as f32 * ch, cw, ch).snapped();
            self.k.spot(cell.grow(-2.0 * u), 9.0, Action::OpenRecent(at), Lit::Glow);
            if !self.sees(cell) {
                continue;
            }
            self.icon(Rect::new(cell.l + 11.0 * u, cell.cy() - 15.0 * u, 30.0 * u, 30.0 * u), file.icon.as_ref());
            let x = cell.l + 53.0 * u;
            let name = self.k.text(&file.recent.name, 12.0, 500, cw - 66.0 * u)?;
            self.k.left(name, x, cell.cy() - 8.0 * u, t.ink);
            let time = self.k.text(&calendar::ago(file.recent.age), 11.0, 400, cw - 66.0 * u)?;
            self.k.left(time, x, cell.cy() + 8.5 * u, t.dim);
        }
        self.y += menu.files.len().div_ceil(2) as f32 * ch;
        Ok(())
    }

    /// An app on a line of its own.
    fn line(&mut self, i: usize, high: f32, side: f32, size: f32, about: Option<&str>) -> Result<()> {
        let (u, t, entry) = (self.k.u, self.k.theme, &self.menu.entries[i]);
        let area = Rect::new(SIDE * u, self.y, self.w - 2.0 * SIDE * u, high * u).snapped();
        self.y += high * u;
        self.k.spot(area.grow(-1.0 * u), 9.0, Action::Launch(i), Lit::Glow);
        if !self.sees(area) {
            return Ok(());
        }
        self.icon(Rect::new(area.l + 10.0 * u, area.cy() - side * u / 2.0, side * u, side * u), entry.icon.as_ref());
        let x = area.l + (22.0 + side) * u;
        let up = if about.is_some() { 9.0 * u } else { 0.0 };
        let name = self.k.text(&entry.pin.name, size, 500, area.r - x - 12.0 * u)?;
        self.k.left(name, x, area.cy() - up, t.ink);
        if let Some(about) = about {
            let about = self.k.text(about, 11.5, 400, area.r - x)?;
            self.k.left(about, x, area.cy() + 10.0 * u, t.dim);
        }
        Ok(())
    }

    fn all_apps(&mut self) -> Result<()> {
        let (u, t) = (self.k.u, self.k.theme);
        let top = self.y;
        self.y += 36.0 * u;
        let mut last = None;
        for i in &self.menu.sorted {
            let now = letter(&self.menu.entries[*i].low);
            if last.replace(now) != Some(now) {
                let on = Rect::new(0.0, self.y, self.w, 32.0 * u);
                if self.sees(on) {
                    let text = self.k.text(&now.to_string(), 12.5, 650, 60.0 * u)?;
                    self.k.left(text, (SIDE + 18.0) * u, on.cy() + 2.0 * u, t.dim);
                }
                self.y = on.b;
            }
            self.line(*i, 40.0, 26.0, 12.5, None)?;
        }
        self.heading(top, "All", Some(("‹  Back", Action::AllApps(false))))
    }

    fn results(&mut self) -> Result<()> {
        let (u, t) = (self.k.u, self.k.theme);
        for (at, i) in self.menu.found.iter().enumerate() {
            if at < 2 {
                self.heading(self.y, if at == 0 { "Best match" } else { "Apps" }, None)?;
                self.y += 36.0 * u;
            }
            match at {
                0 => self.line(*i, 62.0, 40.0, 15.0, Some("App"))?,
                _ => self.line(*i, 42.0, 26.0, 13.0, None)?,
            }
            if at == 0 {
                self.y += 6.0 * u;
            }
        }
        self.heading(self.y, "Files", None)?;
        self.y += 36.0 * u;
        let area = Rect::new(SIDE * u, self.y, self.w - 2.0 * SIDE * u, 42.0 * u).snapped();
        self.y = area.b;
        self.k.spot(area.grow(-1.0 * u), 9.0, Action::FindFiles, Lit::Glow);
        let symbol = self.k.symbol("\u{E8B7}", 17.0)?;
        self.k.middle(symbol, area.l + 23.0 * u, area.cy(), t.dim);
        let text = self.k.text(&format!("Search files for “{}”", self.menu.query.trim()), 13.0, 500, area.w() - 60.0 * u)?;
        self.k.left(text, area.l + 48.0 * u, area.cy(), t.ink);
        Ok(())
    }
}

/// Opens an app from the list.
pub fn open(pin: &Pin) {
    let places = pin.places();
    crate::work::beside(move || {
        let _ = places.iter().any(|p| apps::open(p));
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::apps::AppId;

    fn pin(name: &str) -> Pin {
        Pin { name: name.into(), id: AppId { model: name.to_lowercase(), exe: String::new() }, link: String::new() }
    }

    fn menu(names: &[&str]) -> StartMenu {
        let mut menu = StartMenu::new(HWND::default());
        menu.fit(1.0, Area { x: 0, y: 0, w: 1280, h: 800 }, (27, 740));
        menu.set_apps(names.iter().map(|n| pin(n)).collect());
        menu
    }

    fn names(menu: &StartMenu, of: &[usize]) -> Vec<String> {
        of.iter().map(|i| menu.entries[*i].pin.name.clone()).collect()
    }

    /// Clickable places without graphics: a row of three apps, and one far below.
    fn with_spots() -> StartMenu {
        let mut m = menu(&["A", "B", "C", "D"]);
        m.open();
        let spot = |x: f32, y: f32, action| Spot { area: Rect::new(x, y, 90.0, 80.0), radius: 0.0, action, lit: Lit::Glow };
        m.body.spots = (0..3).map(|i| spot(30.0 + 94.0 * i as f32, 40.0, Action::Launch(i))).collect();
        m.body.spots.push(spot(30.0, 900.0, Action::Launch(3)));
        m.body.size = (616.0, 1000.0);
        m.foot.spots = vec![spot(30.0, 580.0, Action::Account), spot(500.0, 580.0, Action::PowerMenu)];
        m
    }

    fn at(m: &mut StartMenu, x: i32, y: i32) {
        let edge = MARGIN as i32;
        m.point(Some((m.area.x + edge + x, m.area.y + edge + y)));
    }

    #[test]
    fn the_best_match_comes_first() {
        let m = menu(&["Google Chrome", "Character Map", "Notepad", "Microsoft Edge", "Sound Recorder"]);
        let found = |q: &str| names(&m, &m.find(q));
        assert_eq!(found("ch"), ["Character Map", "Google Chrome"]);
        assert_eq!(found(" EDGE "), ["Microsoft Edge"]);
        assert_eq!(found("ote"), ["Notepad"]);
        assert!(found("zzz").is_empty());
        assert_eq!(found("").len(), 5);
    }

    #[test]
    fn all_apps_go_from_a_to_z() {
        let m = menu(&["Zoom", "7-Zip", "calculator", "Access", "Übersicht"]);
        assert_eq!(names(&m, &m.sorted), ["7-Zip", "Access", "calculator", "Zoom", "Übersicht"]);
        assert_eq!((letter("7-zip"), letter("access"), letter("")), ('#', 'A', '#'));
    }

    #[test]
    fn it_begins_with_the_dock_and_keeps_what_was_chosen() {
        let mut m = menu(&["Access", "MSEdge", "Paint", "Microsoft.Paint", "Zoom"]);
        m.set_pins(None, &[pin("Zoom"), pin("Gone"), pin("MSEdge")]);
        assert_eq!(names(&m, &m.pinned), ["Zoom", "MSEdge", "Microsoft.Paint"]);
        m.set_pins(Some(&[pin("Paint"), pin("Gone"), pin("Access")]), &[pin("Zoom")]);
        assert_eq!(names(&m, &m.pinned), ["Paint", "Access"]);
        m.set_pins(Some(&[]), &[pin("Zoom")]);
        assert!(m.pinned.is_empty());
    }

    #[test]
    fn it_fits_between_the_bar_and_the_dock() {
        let mut m = menu(&["A"]);
        let inside = |m: &StartMenu, top: i32, bottom: i32| {
            let edge = (MARGIN * m.unit) as i32;
            m.area.y + edge >= top && m.area.y + m.area.h - edge <= bottom
        };
        assert!(inside(&m, 27, 740));
        assert_eq!(m.area.x + m.area.w / 2, 640);
        m.fit(1.5, Area { x: 0, y: 0, w: 1366, h: 768 }, (40, 680));
        assert!(inside(&m, 40, 680));
    }

    #[test]
    fn typing_searches_and_escape_steps_back() {
        let mut m = menu(&["Calculator", "Calendar", "Notepad"]);
        m.open();
        "cale".chars().for_each(|c| m.write(c));
        assert_eq!((m.found.clone(), m.hot), (vec![1], Some(Place::Body(0))));
        assert_eq!(m.key(VK_ESCAPE), None);
        assert_eq!((m.query.as_str(), m.hot), ("", None));
        m.choose(Action::AllApps(true));
        assert!(m.all);
        assert_eq!(m.key(VK_ESCAPE), None);
        assert!(!m.all);
        assert_eq!(m.key(VK_ESCAPE), Some(Wish::Close));
        m.write(' ');
        assert_eq!(m.query, "");
    }

    #[test]
    fn a_click_counts_only_where_it_began() {
        let mut m = with_spots();
        let y = (HEAD + 60.0) as i32;
        at(&mut m, 140, y);
        m.down();
        assert_eq!(m.up(Button::Left), Some(Wish::Do(Action::Launch(1))));
        m.down();
        assert_eq!(m.up(Button::Right), Some(Wish::Menu(1)));
        m.down();
        at(&mut m, 40, y);
        assert_eq!(m.up(Button::Left), None);
        // Beside the glass, where only its shadow is.
        at(&mut m, -12, 200);
        m.down();
        assert_eq!(m.up(Button::Left), Some(Wish::Close));
    }

    #[test]
    fn a_click_that_closed_a_menu_does_not_open_it_again() {
        let mut m = with_spots();
        at(&mut m, 510, 600);
        m.quiet = true;
        m.down();
        assert_eq!(m.up(Button::Left), None);
        m.down();
        assert_eq!(m.up(Button::Left), Some(Wish::Do(Action::PowerMenu)));
    }

    #[test]
    fn keys_reach_everything_and_scroll_to_it() {
        let mut m = with_spots();
        m.key(VK_DOWN);
        m.key(VK_RIGHT);
        assert_eq!(m.key(VK_RETURN), Some(Wish::Do(Action::Launch(1))));
        m.key(VK_DOWN);
        assert_eq!(m.hot, Some(Place::Body(3)));
        assert!(m.scroll.to > 300.0 && m.scroll.to <= m.deepest());
        m.key(VK_TAB);
        m.key(VK_TAB);
        assert_eq!(m.key(VK_RETURN), Some(Wish::Do(Action::PowerMenu)));
        m.key(VK_TAB);
        assert_eq!((m.hot, m.scroll.to), (Some(Place::Body(0)), 0.0));
    }

    #[test]
    fn enter_opens_the_best_match_wherever_the_mouse_is() {
        let mut m = with_spots();
        at(&mut m, 40, (HEAD + 60.0) as i32);
        m.query = "a".into();
        m.point(None);
        assert_eq!(m.hot, None);
        assert_eq!(m.key(VK_RETURN), Some(Wish::Do(Action::Launch(0))));
        // The mouse leaves what was chosen with the keyboard alone.
        m.key(VK_DOWN);
        m.key(VK_RIGHT);
        m.point(None);
        assert_eq!(m.hot, Some(Place::Body(1)));
    }

    #[test]
    fn what_scrolled_away_cannot_be_clicked() {
        let mut m = with_spots();
        m.wheel(-100.0);
        m.scroll.jump(m.scroll.to);
        let y = (HEAD + 60.0) as i32;
        at(&mut m, 40, y);
        assert_eq!(m.hot, None);
        // It would be below the search field.
        m.scroll.jump(80.0);
        at(&mut m, 41, HEAD as i32 - 20);
        assert_eq!(m.hot, None);
    }

    const KEYS: [VIRTUAL_KEY; 10] = [VK_TAB, VK_LEFT, VK_RIGHT, VK_UP, VK_DOWN, VK_PRIOR, VK_NEXT, VK_RETURN, VK_TAB, VK_UP];

    #[test]
    fn keys_work_before_anything_is_drawn() {
        let mut m = menu(&[]);
        m.open();
        for key in KEYS.iter().chain(&KEYS) {
            m.key(*key);
        }
    }

    /// A small screen with large text: an app is higher than the part that is seen.
    #[test]
    fn keys_work_on_a_tiny_screen() {
        for (unit, h) in [(3.0, 480), (2.5, 300), (1.0, 40), (4.0, 1)] {
            let mut m = with_spots();
            m.fit(unit, Area { x: 0, y: 0, w: 640, h }, (27, h - 20));
            m.open();
            for key in KEYS.iter().chain(&KEYS) {
                m.key(*key);
            }
            m.wheel(-3.0);
            assert!(m.scroll.to.is_finite());
        }
    }
}
