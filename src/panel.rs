//! The two things that open above the dock: menus and window previews. Both are
//! small windows with Windows' own blur behind them, because apps lie below them,
//! not the wallpaper.

use crate::apps;
use crate::gfx::*;
use crate::motion::{Spring, SNAPPY};
use std::ffi::c_void;
use windows::core::Result;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::UI::Controls::MARGINS;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Action {
    Nothing,
    Show(isize),
    Close(isize),
    CloseAll(u32),
    Open(u32),
    Pin(u32),
    Unpin(u32),
    Size(usize),
    Magnify(usize),
    AutoHide,
    Replace,
    Genie,
    Startup,
    Quit,
}

pub enum Row {
    Item(String, Action),
    Switch(String, bool, Action),
    /// A name, and what can be chosen. The chosen one is marked.
    Choice(String, Vec<(&'static str, Action)>, usize),
    Line,
}

struct Drawn {
    area: Rect,
    /// Text and where it goes, relative to the panel.
    texts: Vec<(Picture, f32, f32, bool)>,
    /// Parts that can be pointed at.
    spots: Vec<(Rect, Action)>,
    mark: Mark,
}

enum Mark {
    None,
    Line,
    Switch(bool),
    Chosen(usize),
}

struct Preview {
    thumbnail: isize,
    card: Rect,
    close: Rect,
    window: isize,
    title: Picture,
}

enum Content {
    Menu(Vec<Drawn>),
    Previews(Vec<Preview>, Picture),
}

pub struct Panel {
    pub window: HWND,
    surface: Surface,
    content: Content,
    /// The item it belongs to.
    pub owner: u32,
    pub menu: bool,
    unit: f32,
    size: (f32, f32),
    /// Where it lies on the screen when it is fully open.
    at: (i32, i32),
    open: Spring,
    hot: Option<Hot>,
    drawn: bool,
}

#[derive(Clone, Copy, PartialEq)]
enum Hot {
    Spot(usize, usize),
    Card(usize),
    CloseCard(usize),
}

const INK: Color = [1.0, 1.0, 1.0, 0.95];
const DIM: Color = [1.0, 1.0, 1.0, 0.62];
const HOVER: Color = [1.0, 1.0, 1.0, 0.13];
const ACCENT: Color = [0.04, 0.52, 1.0, 1.0];

/// Room on the screen: left, right, and the line the panel stands on.
#[derive(Clone, Copy)]
pub struct Room {
    pub left: f32,
    pub right: f32,
    pub bottom: f32,
    pub center: f32,
}

/// Turns the plain window into a dark, blurred, round one. Done once.
pub fn dress(window: HWND) {
    unsafe {
        let set = |what: DWMWINDOWATTRIBUTE, value: i32| {
            let _ = DwmSetWindowAttribute(window, what, &value as *const _ as *const c_void, 4);
        };
        set(DWMWA_USE_IMMERSIVE_DARK_MODE, 1);
        set(DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND.0);
        set(DWMWA_SYSTEMBACKDROP_TYPE, DWMSBT_TRANSIENTWINDOW.0);
        let all = MARGINS { cxLeftWidth: -1, cxRightWidth: -1, cyTopHeight: -1, cyBottomHeight: -1 };
        let _ = DwmExtendFrameIntoClientArea(window, &all);
    }
}

impl Panel {
    pub fn menu(gfx: &Gfx, window: HWND, owner: u32, rows: &[Row], unit: f32, room: Room) -> Result<Panel> {
        let u = unit;
        let font = Font { size: 13.0 * u, weight: 400, symbols: false };
        let texts = rows.iter().map(|row| match row {
            Row::Item(text, _) | Row::Switch(text, ..) | Row::Choice(text, ..) => gfx.text(text, font, 300.0 * u).map(Some),
            Row::Line => Ok(None),
        }).collect::<Result<Vec<_>>>()?;
        let mut parts: Vec<Vec<Picture>> = Vec::new();
        for row in rows {
            parts.push(match row {
                Row::Choice(_, all, _) => all.iter().map(|(name, _)| gfx.text(name, font, 100.0 * u)).collect::<Result<_>>()?,
                _ => Vec::new(),
            });
        }
        let segment = |p: &Picture| p.w + 20.0 * u;
        let widest = texts.iter().zip(&parts).map(|(t, p)| {
            let extra: f32 = p.iter().map(segment).sum();
            t.as_ref().map_or(0.0, |t| t.w) + if extra > 0.0 { extra + 24.0 * u } else { 44.0 * u }
        }).fold(170.0 * u, f32::max);
        let (inset, width) = (5.0 * u, widest + 34.0 * u);
        let mut y = inset;
        let mut drawn = Vec::new();
        for ((row, text), parts) in rows.iter().zip(texts).zip(parts) {
            let h = match row {
                Row::Line => 9.0 * u,
                _ => 32.0 * u,
            };
            let area = Rect::new(inset, y, width - 2.0 * inset, h);
            y += h;
            let mut d = Drawn { area, texts: Vec::new(), spots: Vec::new(), mark: Mark::None };
            if let Some(text) = text {
                let dim = matches!(row, Row::Choice(..));
                let at = area.cy() - text.h / 2.0;
                d.texts.push((text, area.l + 12.0 * u, at, dim));
            }
            match row {
                Row::Line => d.mark = Mark::Line,
                Row::Item(_, action) => d.spots.push((area, *action)),
                Row::Switch(_, on, action) => {
                    d.mark = Mark::Switch(*on);
                    d.spots.push((area, *action));
                }
                Row::Choice(_, all, chosen) => {
                    d.mark = Mark::Chosen(*chosen);
                    let mut x = area.r - 4.0 * u - parts.iter().map(segment).sum::<f32>();
                    for (part, (_, action)) in parts.into_iter().zip(all) {
                        let w = segment(&part);
                        d.spots.push((Rect::new(x, area.t + 3.0 * u, w, h - 6.0 * u), *action));
                        let at = area.cy() - part.h / 2.0;
                        d.texts.push((part, x + 10.0 * u, at, false));
                        x += w;
                    }
                }
            }
            drawn.push(d);
        }
        Panel::open(gfx, window, owner, Content::Menu(drawn), (width, y + inset), unit, room)
    }

    /// Live pictures of an app's windows.
    pub fn previews(gfx: &Gfx, window: HWND, owner: u32, windows: &[isize], unit: f32, room: Room) -> Result<Panel> {
        let (pad, head) = (9.0 * unit, 26.0 * unit);
        let gap = 4.0 * unit;
        // Many windows get smaller pictures, so that all of them fit.
        let n = windows.len().max(1) as f32;
        let space = (room.right - room.left - 2.0 * pad - gap * (n - 1.0)) / n;
        let max = ((208.0 * unit).min(space - 2.0 * pad).max(40.0 * unit), 132.0 * unit);
        let font = Font { size: 12.0 * unit, weight: 400, symbols: false };
        let (mut cards, mut x) = (Vec::new(), pad / 2.0);
        for &source in windows {
            let Ok(thumbnail) = (unsafe { DwmRegisterThumbnail(window, apps::hwnd(source)) }) else { continue };
            let size = unsafe { DwmQueryThumbnailSourceSize(thumbnail) }.unwrap_or(SIZE { cx: 160, cy: 100 });
            let (sw, sh) = (size.cx.max(1) as f32, size.cy.max(1) as f32);
            let scale = (max.0 / sw).min(max.1 / sh).min(1.0);
            let (w, h) = (sw * scale, sh * scale);
            let card_w = w.max((110.0 * unit).min(max.0)) + 2.0 * pad;
            let card = Rect::new(x, pad / 2.0, card_w, head + max.1 + pad);
            let place = Rect::around(card.cx(), card.t + head + max.1 / 2.0, w, h).snapped();
            let to = RECT { left: place.l as i32, top: place.t as i32, right: place.r as i32, bottom: place.b as i32 };
            let show = DWM_THUMBNAIL_PROPERTIES {
                dwFlags: DWM_TNP_RECTDESTINATION | DWM_TNP_VISIBLE | DWM_TNP_OPACITY,
                rcDestination: to,
                opacity: 255,
                fVisible: true.into(),
                ..Default::default()
            };
            let _ = unsafe { DwmUpdateThumbnailProperties(thumbnail, &show) };
            let close = Rect::new(card.r - head, card.t, head, head).grow(-3.0 * unit);
            let title = gfx.text(&apps::title(source), font, card_w - head - pad)?;
            cards.push(Preview { thumbnail, card, close, window: source, title });
            x += card_w + gap;
        }
        let size = (x - gap + pad / 2.0, head + max.1 + 2.0 * pad);
        let cross = gfx.text("\u{E8BB}", Font { size: 9.0 * unit, weight: 400, symbols: true }, 50.0 * unit)?;
        Panel::open(gfx, window, owner, Content::Previews(cards, cross), size, unit, room)
    }

    fn open(gfx: &Gfx, window: HWND, owner: u32, content: Content, size: (f32, f32), unit: f32, room: Room) -> Result<Panel> {
        let size = (size.0.ceil(), size.1.ceil());
        let x = (room.center - size.0 / 2.0).min(room.right - size.0).max(room.left);
        let at = (x.round() as i32, (room.bottom - size.1).round() as i32);
        let surface = gfx.surface(window, size.0 as u32, size.1 as u32)?;
        let mut open = Spring::new(0.0, SNAPPY);
        open.to = 1.0;
        let menu = matches!(content, Content::Menu(_));
        Ok(Panel { window, surface, content, owner, menu, unit, size, at, open, hot: None, drawn: false })
    }

    pub fn area(&self) -> Rect {
        Rect::new(self.at.0 as f32, self.at.1 as f32, self.size.0, self.size.1)
    }

    /// It has only just opened. Windows may still send it messages about the
    /// menu before it.
    pub fn area_is_new(&self) -> bool {
        self.open.at < 0.02
    }

    pub fn moving(&self) -> bool {
        self.open.moving() || !self.drawn
    }

    fn find(&self, x: f32, y: f32) -> Option<Hot> {
        match &self.content {
            Content::Menu(rows) => rows.iter().enumerate().find_map(|(i, row)| {
                row.spots.iter().position(|(r, _)| r.has(x, y)).map(|j| Hot::Spot(i, j))
            }),
            Content::Previews(cards, _) => cards.iter().position(|c| c.card.has(x, y)).map(|i| {
                if cards[i].close.has(x, y) { Hot::CloseCard(i) } else { Hot::Card(i) }
            }),
        }
    }

    /// The cursor moved to this place on the screen, or left.
    pub fn point(&mut self, at: Option<(i32, i32)>) {
        let hot = at.and_then(|(x, y)| self.find((x - self.at.0) as f32, (y - self.at.1) as f32));
        if hot != self.hot {
            self.hot = hot;
            self.drawn = false;
        }
    }

    /// What a click does now.
    pub fn action(&self) -> Action {
        match (self.hot, &self.content) {
            (Some(Hot::Spot(i, j)), Content::Menu(rows)) => rows[i].spots[j].1,
            (Some(Hot::Card(i)), Content::Previews(cards, _)) => Action::Show(cards[i].window),
            (Some(Hot::CloseCard(i)), Content::Previews(cards, _)) => Action::Close(cards[i].window),
            _ => Action::Nothing,
        }
    }

    /// The window whose preview the cursor is on.
    pub fn pointed_window(&self) -> Option<isize> {
        match (self.hot, &self.content) {
            (Some(Hot::Card(i) | Hot::CloseCard(i)), Content::Previews(cards, _)) => Some(cards[i].window),
            _ => None,
        }
    }

    /// Arrow keys walk through the menu.
    pub fn key(&mut self, key: u16) {
        let Content::Menu(rows) = &self.content else { return };
        let all: Vec<(usize, usize)> = rows.iter().enumerate().flat_map(|(i, r)| (0..r.spots.len()).map(move |j| (i, j))).collect();
        if all.is_empty() {
            return;
        }
        let now = match self.hot {
            Some(Hot::Spot(i, j)) => all.iter().position(|p| *p == (i, j)),
            _ => None,
        };
        let row = |p: usize| all[p].0;
        let next = match (VIRTUAL_KEY(key), now) {
            (VK_DOWN, None) => 0,
            (VK_UP, None) => all.len() - 1,
            (VK_DOWN, Some(n)) => (n..all.len()).find(|p| row(*p) != row(n)).unwrap_or(0),
            (VK_UP, Some(n)) => (0..n).rev().find(|p| row(*p) != row(n)).unwrap_or(all.len() - 1),
            (VK_RIGHT, Some(n)) if n + 1 < all.len() && row(n + 1) == row(n) => n + 1,
            (VK_LEFT, Some(n)) if n > 0 && row(n - 1) == row(n) => n - 1,
            _ => return,
        };
        self.hot = Some(Hot::Spot(all[next].0, all[next].1));
        self.drawn = false;
    }

    /// Draws it and moves it a step further. Returns false if the graphics
    /// device is gone.
    pub fn frame(&mut self, gfx: &Gfx, dt: f32) -> bool {
        let first = self.open.at == 0.0 && !self.drawn;
        self.open.step(dt, 0.002);
        let ok = if self.drawn { true } else { self.draw(gfx) };
        self.drawn = true;
        // It rises into place.
        let drop = ((1.0 - self.open.at) * 12.0 * self.unit).round() as i32;
        let flags = if first { SWP_SHOWWINDOW } else { SET_WINDOW_POS_FLAGS(0) } | SWP_NOACTIVATE;
        unsafe {
            let _ = SetWindowPos(self.window, HWND_TOPMOST, self.at.0, self.at.1 + drop, self.size.0 as i32, self.size.1 as i32, flags);
            if first {
                if self.menu {
                    let _ = SetForegroundWindow(self.window);
                } else {
                    // Without this, Windows shows plain grey instead of the blur
                    // behind a window that is not active.
                    SendMessageW(self.window, WM_NCACTIVATE, WPARAM(1), LPARAM(0));
                }
            }
        }
        ok
    }

    fn draw(&self, gfx: &Gfx) -> bool {
        let u = self.unit;
        let f = gfx.frame(self.surface.target(), u);
        // A light veil over Windows' blur, so that text is always readable.
        f.plain(Rect::new(-2.0, -2.0, self.size.0 + 4.0, self.size.1 + 4.0), 0.0, [0.09, 0.09, 0.11, 0.42], 0.0);
        match &self.content {
            Content::Menu(rows) => {
                for (i, row) in rows.iter().enumerate() {
                    match row.mark {
                        Mark::Line => {
                            let y = row.area.cy().round();
                            f.plain(Rect { l: row.area.l + 8.0 * u, t: y, r: row.area.r - 8.0 * u, b: y + 1.0 }, 0.0, [1.0, 1.0, 1.0, 0.14], 0.0);
                        }
                        Mark::Chosen(n) => {
                            let (first, last) = (row.spots[0].0, row.spots[row.spots.len() - 1].0);
                            f.plain(Rect { l: first.l, r: last.r, ..first }, 7.0 * u, [1.0, 1.0, 1.0, 0.08], 0.0);
                            f.plain(row.spots[n].0.grow(-1.0 * u), 6.0 * u, [1.0, 1.0, 1.0, 0.22], 0.0);
                        }
                        _ => {}
                    }
                    if let Some(Hot::Spot(r, s)) = self.hot {
                        if r == i {
                            f.plain(row.spots[s].0, 6.0 * u, HOVER, 0.0);
                        }
                    }
                    if let Mark::Switch(on) = row.mark {
                        let track = Rect::around(row.area.r - 26.0 * u, row.area.cy(), 32.0 * u, 18.0 * u);
                        f.plain(track, 9.0 * u, if on { ACCENT } else { [1.0, 1.0, 1.0, 0.22] }, 0.0);
                        let x = if on { track.r - 9.0 * u } else { track.l + 9.0 * u };
                        f.plain(Rect::around(x, track.cy(), 14.0 * u, 14.0 * u), 7.0 * u, WHITE, 0.0);
                    }
                    for (text, x, y, dim) in &row.texts {
                        f.text(*x, *y, text, if *dim { DIM } else { INK });
                    }
                }
            }
            Content::Previews(cards, cross) => {
                for (i, c) in cards.iter().enumerate() {
                    let hot = matches!(self.hot, Some(Hot::Card(n) | Hot::CloseCard(n)) if n == i);
                    if hot {
                        f.plain(c.card, 8.0 * u, HOVER, 0.0);
                        if self.hot == Some(Hot::CloseCard(i)) {
                            f.plain(c.close, 5.0 * u, [0.90, 0.22, 0.20, 1.0], 0.0);
                        }
                        f.text(c.close.cx() - cross.w / 2.0, c.close.cy() - cross.h / 2.0, cross, INK);
                    }
                    f.text(c.card.l + 9.0 * u, c.close.cy() - c.title.h / 2.0, &c.title, INK);
                }
            }
        }
        self.surface.present()
    }
}

impl Drop for Panel {
    fn drop(&mut self) {
        unsafe {
            let _ = ShowWindow(self.window, SW_HIDE);
            if let Content::Previews(cards, _) = &self.content {
                for c in cards {
                    let _ = DwmUnregisterThumbnail(c.thumbnail);
                }
            }
        }
    }
}
