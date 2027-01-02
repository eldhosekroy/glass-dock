//! The settings window: an ordinary window that can be moved, minimised and found
//! on the dock, drawn like one of a Mac. The wallpaper shines through it, as the
//! blurred picture of its own.

use crate::gfx::*;
use crate::motion::*;
use crate::prefs::{self, Facts, Motions, Section, State, HEAD, INSET, SIDE};
use crate::settings::Number;
use crate::taskbar;
use crate::ui::*;
use crate::version;
use crate::wallpaper::{Area, Strip};
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

const SIZE: (f32, f32) = (752.0, 560.0);
/// Left and right of the pages.
const EDGE: f32 = 22.0;
/// How round the window is on Windows 10. Windows 11 does that itself.
const CORNER: f32 = 8.0;

/// What a click or a key asks for.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Wish {
    Do(Action),
    /// A slider was moved to this value.
    Set(Number, u32),
    /// And let go of.
    Done(Number),
}

pub struct AppWindow {
    window: HWND,
    surface: Option<Surface>,
    unit: f32,
    monitor: Area,
    /// The highest place for it.
    top: i32,
    area: Area,
    open: bool,
    pub state: State,
    pub icon: Option<Picture>,
    /// The whole wallpaper, blurred.
    back: Option<Picture>,
    texts: Texts,
    motions: Motions,
    side: Page,
    main: Page,
    scroll: Spring,
    /// A new page comes in: 0 to 1.
    turn: Spring,
    cursor: Option<(i32, i32)>,
    /// What the cursor is on, and what was chosen with the Tab key: a number in
    /// the list at the left, or in the page after that.
    hot: Option<usize>,
    focus: Option<usize>,
    pressed: Option<Action>,
    held: Option<(Number, Rect)>,
    /// From the window's corner to the cursor, while the window is moved.
    drag: Option<(i32, i32)>,
    drawn: bool,
    fresh: bool,
}

impl AppWindow {
    pub fn new(window: HWND) -> AppWindow {
        AppWindow {
            window,
            surface: None,
            unit: 1.0,
            monitor: Area::default(),
            top: 0,
            area: Area::default(),
            open: false,
            state: State::default(),
            icon: None,
            back: None,
            texts: Texts::default(),
            motions: Motions::default(),
            side: Page::default(),
            main: Page::default(),
            scroll: Spring::new(0.0, SNAPPY),
            turn: Spring::new(1.0, Feel { speed: 20.0, damping: 1.0 }),
            cursor: None,
            hot: None,
            focus: None,
            pressed: None,
            held: None,
            drag: None,
            drawn: true,
            fresh: false,
        }
    }

    pub fn handle(&self) -> isize {
        self.window.0 as isize
    }

    pub fn is_open(&self) -> bool {
        self.open
    }

    /// It is open and has the keyboard.
    pub fn is_active(&self) -> bool {
        self.open && self.state.active
    }

    /// A slider is held.
    pub fn holds(&self) -> bool {
        self.held.is_some()
    }

    /// Something that it shows has changed.
    pub fn touch(&mut self) {
        self.drawn = false;
    }

    /// Fits it to the screen, in the middle between `top` and `bottom` if it does
    /// not have a place yet.
    pub fn fit(&mut self, unit: f32, monitor: Area, (top, bottom): (i32, i32)) {
        self.top = top;
        if (unit, monitor) == (self.unit, self.monitor) && self.area.w > 0 {
            return;
        }
        (self.unit, self.monitor) = (unit, monitor);
        self.texts = Texts::default();
        let edge = (12.0 * unit) as i32;
        let w = ((SIZE.0 * unit).round() as i32).min(monitor.w - 2 * edge).max(1);
        let h = ((SIZE.1 * unit).round() as i32).min(bottom - top - 2 * edge).max(1);
        self.area = Area { x: monitor.x + (monitor.w - w) / 2, y: top + (bottom - top - h) / 2, w, h };
        self.surface = None;
        self.fresh = self.open;
        self.drawn = false;
    }

    pub fn show(&mut self, section: Option<Section>) {
        if let Some(section) = section {
            self.turn_to(section);
        }
        if self.open {
            crate::apps::show(self.handle());
            taskbar::to_front(self.window);
        } else {
            (self.open, self.fresh) = (true, true);
            self.state.active = true;
            self.turn.jump(1.0);
            self.scroll.jump(0.0);
        }
        self.drawn = false;
    }

    pub fn hide(&mut self) {
        self.open = false;
        self.state = State { section: self.state.section, ..Default::default() };
        (self.held, self.drag, self.focus, self.hot) = (None, None, None, None);
        unsafe {
            let _ = ShowWindow(self.window, SW_HIDE);
        }
    }

    pub fn set_back(&mut self, gfx: &Gfx, strip: Strip) {
        self.back = gfx.picture(strip.soft_size.0, strip.soft_size.1, &strip.soft, false).ok();
        self.touch();
    }

    /// Gives back its memory, if it is not open. Not at once when it closes, as
    /// Windows still lets it fade out then.
    pub fn let_go(&mut self) {
        if !self.open {
            self.surface = None;
            self.texts = Texts::default();
            (self.side, self.main, self.motions) = Default::default();
        }
    }

    pub fn turn_to(&mut self, section: Section) {
        if self.state.section != section {
            self.state.section = section;
            (self.state.sure, self.state.bad) = (false, None);
            self.scroll.jump(0.0);
            self.turn.jump(0.0);
            self.turn.to = 1.0;
            self.focus = self.focus.filter(|f| *f < self.side.spots.len());
        }
        self.drawn = false;
    }

    // -----------------------------------------------------------------------
    // The mouse and the keyboard.

    /// The part of the window where the page is.
    fn view(&self) -> Rect {
        let u = self.unit;
        Rect { l: (2.0 * INSET + SIDE) * u, t: (HEAD * u).round(), r: self.area.w as f32, b: self.area.h as f32 }
    }

    fn spot(&self, i: usize) -> Option<&Spot> {
        let first = self.side.spots.len();
        self.side.spots.get(i).or_else(|| self.main.spots.get(i.checked_sub(first)?))
    }

    fn action(&self, i: Option<usize>) -> Option<Action> {
        Some(self.spot(i?)?.action)
    }

    /// Finds what the cursor is on. The page may have moved below it.
    fn aim(&mut self) {
        let hot = self.cursor.filter(|_| self.drag.is_none()).and_then(|(x, y)| {
            let (x, y) = ((x - self.area.x) as f32, (y - self.area.y) as f32);
            let in_side = self.side.spots.iter().rposition(|s| s.area.has(x, y));
            let view = self.view();
            let y = y - view.t + self.scroll.at.round();
            let in_main = || self.main.spots.iter().rposition(|s| s.area.has(x, y)).filter(|_| view.has(x, y + view.t - self.scroll.at.round()));
            in_side.or_else(|| in_main().map(|i| i + self.side.spots.len()))
        });
        if hot != self.hot {
            self.hot = hot;
            self.drawn = false;
        }
    }

    pub fn point(&mut self, at: Option<(i32, i32)>) -> Option<Wish> {
        self.cursor = at;
        if let (Some((dx, dy)), Some((x, y))) = (self.drag, at) {
            // It stays below the menu bar and never leaves the screen completely.
            let (m, keep) = (self.monitor, (90.0 * self.unit) as i32);
            self.area.x = (x - dx).clamp(m.x + keep - self.area.w, m.x + m.w - keep);
            self.area.y = (y - dy).clamp(self.top, m.y + m.h - keep / 2);
            unsafe {
                let _ = SetWindowPos(self.window, None, self.area.x, self.area.y, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
            }
            self.drawn = false;
            return None;
        }
        if self.held.is_some() {
            return self.slide();
        }
        self.aim();
        None
    }

    /// Where the held slider should be.
    fn slide(&mut self) -> Option<Wish> {
        let ((which, area), (x, _)) = (self.held?, self.cursor?);
        let (least, most) = which.range();
        let value = Kit::slider_value(area, (x - self.area.x) as f32);
        self.drawn = false;
        Some(Wish::Set(which, least + (value * (most - least) as f32).round() as u32))
    }

    pub fn down(&mut self) -> Option<Wish> {
        self.aim();
        self.focus = None;
        self.pressed = self.action(self.hot);
        self.drawn = false;
        match (self.pressed, self.hot.and_then(|i| self.spot(i))) {
            (Some(Action::Slide(Slider::Setting(which))), Some(spot)) => {
                self.held = Some((which, spot.area));
                self.slide()
            }
            // Beside everything that can be clicked, the window can be moved.
            (None, _) => {
                self.drag = self.cursor.map(|(x, y)| (x - self.area.x, y - self.area.y));
                None
            }
            _ => None,
        }
    }

    pub fn up(&mut self) -> Option<Wish> {
        self.drag = None;
        let pressed = self.pressed.take();
        if let Some((which, _)) = self.held.take() {
            self.aim();
            return Some(Wish::Done(which));
        }
        self.aim();
        let action = self.action(self.hot).filter(|a| Some(*a) == pressed)?;
        Some(Wish::Do(action))
    }

    fn deepest(&self) -> f32 {
        (self.main.size.1 - (self.view().h() - 8.0 * self.unit)).max(0.0)
    }

    pub fn wheel(&mut self, turns: f32) {
        self.scroll.to = (self.scroll.to - turns * 96.0 * self.unit).clamp(0.0, self.deepest());
        self.drawn = false;
    }

    pub fn write(&mut self, letter: char) {
        if self.state.section != Section::Apps {
            return;
        }
        match letter {
            '\u{8}' => {
                self.state.query.pop();
            }
            '\u{7f}' => self.state.query.clear(),
            c if c.is_control() || (c == ' ' && (self.state.query.is_empty() || self.focus.is_some())) || self.state.query.chars().count() > 40 => return,
            c => self.state.query.push(c),
        }
        self.focus = None;
        self.scroll.to = self.scroll.to.min(self.deepest());
        self.drawn = false;
    }

    /// Tab goes on to the next thing to click on, and Enter clicks on it.
    pub fn key(&mut self, key: VIRTUAL_KEY) -> Option<Wish> {
        let held = |k: VIRTUAL_KEY| unsafe { GetKeyState(k.0 as i32) } < 0;
        self.drawn = false;
        match key {
            VK_W if held(VK_CONTROL) => return Some(Wish::Do(Action::CloseSettings)),
            VK_ESCAPE if self.focus.is_some() => self.focus = None,
            VK_ESCAPE => self.state.query.clear(),
            VK_TAB => {
                let all = self.side.spots.len() + self.main.spots.len();
                if all == 0 {
                    return None; // nothing is drawn yet
                }
                let back = held(VK_SHIFT);
                self.focus = Some(match self.focus {
                    None if back => all - 1,
                    // The page is more interesting than closing the window.
                    None => self.side.spots.len().min(all - 1),
                    Some(i) => (i + if back { all - 1 } else { 1 }) % all,
                });
                self.reveal();
            }
            VK_RETURN | VK_SPACE => {
                return self.action(self.focus).filter(|a| !matches!(a, Action::Slide(_))).map(Wish::Do);
            }
            VK_UP | VK_DOWN => return Some(Wish::Do(Action::Settings(self.state.section.next(key == VK_DOWN)))),
            VK_PRIOR => self.wheel(4.0),
            VK_NEXT => self.wheel(-4.0),
            _ => {}
        }
        None
    }

    /// The slider that the Left and Right keys move.
    pub fn slider(&self) -> Option<Number> {
        match self.action(self.focus) {
            Some(Action::Slide(Slider::Setting(which))) => Some(which),
            _ => None,
        }
    }

    /// Scrolls to what was chosen with the Tab key.
    fn reveal(&mut self) {
        let Some(i) = self.focus.and_then(|i| i.checked_sub(self.side.spots.len())) else { return };
        let Some(area) = self.main.spots.get(i).map(|s| s.area) else { return };
        let (space, high) = (24.0 * self.unit, self.view().h());
        self.scroll.to = reveal(self.scroll.to, area.t - space, area.b + space, high, self.deepest());
    }

    // -----------------------------------------------------------------------
    // Drawing.

    pub fn moving(&self) -> bool {
        self.open && (!self.drawn || self.motions.moving() || self.scroll.moving() || self.turn.moving())
    }

    /// Puts its pages together, after moving everything on by `dt` seconds.
    pub fn step(&mut self, gfx: &Gfx, dt: f32, facts: &Facts) {
        self.motions.step(dt);
        self.scroll.step(dt, 0.4);
        self.turn.step(dt, 0.004);
        self.drawn = true;
        let u = self.unit;
        let look = Look::of(facts.dark, &facts.settings);
        let view = self.view();
        let kit = Kit::new(gfx, u, look, &mut self.texts);
        if let Ok(page) = prefs::side(kit, &mut self.motions, &self.state, self.icon.as_ref(), self.area.h as f32) {
            self.side = page;
        }
        let kit = Kit::new(gfx, u, look, &mut self.texts);
        let seen = (self.scroll.at, self.scroll.at + view.h());
        let across = (view.l + (EDGE - INSET) * u, view.r - EDGE * u);
        if let Ok(page) = prefs::main(kit, &mut self.motions, &self.state, facts, across, seen) {
            self.main = page;
        }
        let deepest = self.deepest();
        if self.scroll.to > deepest {
            self.scroll.to = deepest;
        }
        self.aim();
        // What it is on may have come or gone; that is drawn right away.
        self.drawn = true;
    }

    /// Moves it a step further and draws it. Returns `false` if the graphics
    /// device is gone.
    pub fn frame(&mut self, gfx: &Gfx, dt: f32, facts: &Facts) -> bool {
        self.step(gfx, dt, facts);
        let a = self.area;
        if self.surface.is_none() {
            self.surface = gfx.surface(self.window, a.w as u32, a.h as u32).ok();
            if let Some(surface) = self.surface.as_ref().filter(|_| version::is_ten()) {
                let _ = gfx.round(surface, CORNER * self.unit);
            }
        }
        let mut texts = std::mem::take(&mut self.texts);
        let Some(surface) = &self.surface else { return false };
        let Some(target) = surface.target() else { return false };
        self.draw(gfx, &mut gfx.frame(target, self.unit), &mut texts, facts);
        let ok = surface.present(false);
        self.texts = texts;
        if std::mem::take(&mut self.fresh) {
            taskbar::dress(self.window, facts.dark);
            unsafe {
                let _ = SetWindowPos(self.window, HWND_TOP, a.x, a.y, a.w, a.h, SWP_SHOWWINDOW | SWP_FRAMECHANGED);
            }
            taskbar::to_front(self.window);
        }
        ok
    }

    pub fn draw(&self, gfx: &Gfx, f: &mut Frame, texts: &mut Texts, facts: &Facts) {
        let back = self.back.as_ref();
        let u = self.unit;
        let (a, m, dark) = (self.area, self.monitor, facts.dark);
        let theme = Theme::new(Look::of(dark, &facts.settings));
        let whole = Rect::new(0.0, 0.0, a.w as f32, a.h as f32);
        // The wallpaper stays in its place on the screen when the window moves.
        let desk = Rect::new((m.x - a.x) as f32, (m.y - a.y) as f32, m.w as f32, m.h as f32);
        f.plain(whole, 0.0, if dark { [0.13, 0.13, 0.15, 1.0] } else { [0.93, 0.93, 0.95, 1.0] }, 0.0);
        if let Some(back) = back {
            f.sprite(desk, back, &SpriteLook::default());
        }
        f.plain(whole, 0.0, if dark { [0.095, 0.095, 0.110, 0.86] } else { [0.945, 0.945, 0.955, 0.88] }, 0.0);

        self.side.draw(f, &theme, self.hot, &|area, radius| {
            let tint = if dark { [0.13, 0.13, 0.15, 0.60] } else { [0.98, 0.98, 0.99, 0.66] };
            if let Some(back) = back {
                let behind = Backdrop { clean: back.clone(), soft: back.clone(), at: (desk.l, desk.t), step: desk.w() / back.w };
                f.glass(area, &GlassLook { radius, opacity: 1.0, tint, rim: 0.42, shadow: 0.16, glow: (0.0, 0.0, 0.0) }, &behind);
            } else {
                f.plain(area, radius, tint, 0.1);
            }
        });

        let view = self.view();
        let first = self.side.spots.len();
        let across = (view.l + (EDGE - INSET) * u, view.r - EDGE * u);
        let turn = self.turn.at.clamp(0.0, 1.0);
        f.fade = turn;
        if let Ok(title) = texts.make(gfx, u, self.state.section.name(), 18.0, 700, false, across.1 - across.0, 1) {
            f.text(across.0 + 2.0 * u, 31.0 * u - title.h / 2.0, &title, theme.ink);
        }
        f.only(Some(view));
        f.lift = view.t - self.scroll.at.round() + ((1.0 - turn) * 12.0 * u).round();
        self.main.draw(f, &theme, self.hot.and_then(|i| i.checked_sub(first)), &|_, _| {});
        f.lift = 0.0;
        f.fade = 1.0;
        let deep = self.deepest();
        if self.scroll.at > 0.5 {
            let line = alpha(theme.line, (self.scroll.at / (12.0 * u)).min(1.0));
            f.plain(Rect::new(view.l, view.t, view.w(), 1.0), 0.0, line, 0.0);
        }
        if deep > 1.0 {
            let all = view.h() - 12.0 * u;
            let high = (all * view.h() / (view.h() + deep)).max(30.0 * u);
            let y = view.t + 2.0 * u + (all - high) * (self.scroll.at / deep).clamp(0.0, 1.0);
            f.plain(Rect::new(view.r - 9.0 * u, y, 5.0 * u, high), 2.5 * u, alpha(theme.ink, 0.22), 0.0);
        }
        f.only(None);

        if let Some(spot) = self.focus.and_then(|i| self.spot(i)) {
            let in_page = self.focus.is_some_and(|i| i >= first);
            if in_page {
                f.only(Some(view));
                f.lift = view.t - self.scroll.at.round();
            }
            let ring = alpha(theme.accent, 0.85);
            f.outline(spot.area.grow(3.0 * u), spot.radius + 3.0 * u, ring, 0.0, 2.6 * u);
            f.lift = 0.0;
            f.only(None);
        }
        if version::is_ten() {
            // Windows draws no edge there either, and a dark window needs one.
            f.outline(whole, CORNER * u, theme.line, 0.0, 1.0);
        }
    }

    /// Open at once, for the preview picture.
    pub fn pretend(&mut self, section: Section, query: &str, down: f32) {
        (self.open, self.state.active) = (true, true);
        (self.state.section, self.state.query) = (section, query.into());
        self.scroll.jump(down * self.unit);
    }

    pub fn area(&self) -> Area {
        self.area
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn window() -> AppWindow {
        let mut w = AppWindow::new(HWND::default());
        w.fit(1.0, Area { x: 0, y: 0, w: 1280, h: 800 }, (27, 740));
        w.open = true;
        let spot = |x: f32, y: f32, action| Spot { area: Rect::new(x, y, 100.0, 20.0), radius: 0.0, action, lit: Lit::No };
        w.side.spots = vec![spot(20.0, 100.0, Action::Settings(Section::Dock))];
        w.main.spots = vec![
            spot(300.0, 10.0, Action::Slide(Slider::Setting(Number::Glass))),
            spot(300.0, 900.0, Action::Reset),
        ];
        w.main.size = (752.0, 1000.0);
        w
    }

    fn at(w: &mut AppWindow, x: i32, y: i32) -> Option<Wish> {
        let a = w.area;
        w.point(Some((a.x + x, a.y + y)))
    }

    #[test]
    fn it_fits_between_the_bar_and_the_dock() {
        let w = window();
        assert_eq!((w.area.w, w.area.h), (752, 560));
        assert!(w.area.y > 27 && w.area.y + w.area.h < 740);
        let mut small = AppWindow::new(HWND::default());
        small.fit(1.5, Area { x: 0, y: 0, w: 1000, h: 700 }, (40, 620));
        assert!(small.area.w < 1000 && small.area.y > 40 && small.area.y + small.area.h < 620);
    }

    #[test]
    fn a_slider_reaches_both_ends() {
        let mut w = window();
        at(&mut w, 350, HEAD as i32 + 20);
        assert_eq!(w.down(), Some(Wish::Set(Number::Glass, 50)));
        assert_eq!(at(&mut w, 0, 0), Some(Wish::Set(Number::Glass, 0)));
        assert_eq!(at(&mut w, 700, 0), Some(Wish::Set(Number::Glass, 100)));
        assert_eq!(w.up(), Some(Wish::Done(Number::Glass)));
    }

    #[test]
    fn a_click_counts_only_where_it_began() {
        let mut w = window();
        at(&mut w, 30, 110);
        assert_eq!(w.down(), None);
        assert_eq!(w.up(), Some(Wish::Do(Action::Settings(Section::Dock))));
        w.down();
        at(&mut w, 30, 300);
        assert_eq!(w.up(), None);
    }

    #[test]
    fn it_moves_when_held_beside_everything_but_stays_reachable() {
        let mut w = window();
        let before = w.area;
        at(&mut w, 400, 20);
        w.down();
        w.point(Some((before.x + 450, before.y + 50)));
        assert_eq!((w.area.x, w.area.y), (before.x + 50, before.y + 30));
        w.point(Some((-5000, -5000)));
        assert!(w.area.x + w.area.w >= 90 && w.area.y >= 27);
        assert_eq!(w.up(), None);
    }

    #[test]
    fn what_scrolled_away_cannot_be_clicked() {
        let mut w = window();
        w.wheel(-100.0);
        w.scroll.jump(w.scroll.to);
        // The slider is above the page now, below the title.
        at(&mut w, 350, 30);
        assert_eq!(w.hot, None);
        let y = 910.0 - w.scroll.at + HEAD;
        at(&mut w, 350, y as i32);
        assert_eq!(w.action(w.hot), Some(Action::Reset));
    }

    #[test]
    fn typing_only_searches_on_the_page_with_apps() {
        let mut w = window();
        w.write('a');
        assert_eq!(w.state.query, "");
        w.turn_to(Section::Apps);
        " no\u{8}te".chars().for_each(|c| w.write(c));
        assert_eq!(w.state.query, "nte");
        w.key(VK_ESCAPE);
        assert_eq!(w.state.query, "");
    }

    #[test]
    fn keys_work_before_anything_is_drawn_and_on_a_tiny_screen() {
        let keys = [VK_TAB, VK_RETURN, VK_TAB, VK_TAB, VK_TAB, VK_PRIOR, VK_NEXT, VK_TAB];
        let mut empty = AppWindow::new(HWND::default());
        empty.fit(1.0, Area { x: 0, y: 0, w: 1280, h: 800 }, (27, 740));
        keys.iter().for_each(|k| _ = empty.key(*k));
        for (unit, h) in [(3.0, 480), (2.5, 200), (4.0, 1)] {
            let mut w = window();
            w.fit(unit, Area { x: 0, y: 0, w: 640, h }, (27, h - 20));
            assert!(w.area().w > 0 && w.area().h > 0);
            keys.iter().for_each(|k| _ = w.key(*k));
            assert!(w.scroll.to.is_finite());
        }
    }
}
