//! The window that shows a page above the dock or below the menu bar. It opens
//! and closes softly, and its glass bends a photograph of what lies behind it.

use crate::apps;
use crate::gfx::*;
use crate::motion::{Spring, FLUID, SNAPPY};
use crate::taskbar;
use crate::ui::*;
use crate::wallpaper::{Area, Strip};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PanelKind {
    Menu,
    Previews,
    Control,
    Wifi,
    /// Calendar and notifications, at the right edge of the screen.
    Column,
    Sound,
    Search,
    /// "Are you sure?"
    Ask,
}

impl PanelKind {
    /// Shows things that change while it is open.
    pub fn is_live(self) -> bool {
        matches!(self, PanelKind::Control | PanelKind::Wifi | PanelKind::Column | PanelKind::Sound | PanelKind::Search)
    }
}

/// Room on the screen. Panels stand on `bottom` or hang down from `top`.
#[derive(Clone, Copy)]
pub struct Room {
    pub left: f32,
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
    /// The panel is at this place with its left edge (`lean` 0), its middle (0.5)
    /// or its right edge (1).
    pub at: f32,
    pub lean: f32,
    /// It hangs down from `top`, and its window begins no higher than here.
    pub hangs: Option<f32>,
}

/// Around the page, for shadows. In units.
const MARGIN: f32 = 30.0;
/// The Control Centre and the search can grow up to this height while open.
const TALL: f32 = 520.0;

pub struct Panel {
    pub kind: PanelKind,
    /// The item it belongs to.
    pub owner: u32,
    window: HWND,
    page: Page,
    unit: f32,
    theme: Theme,
    /// The window on the screen, and where the page lies in it.
    area: Area,
    origin: (f32, f32),
    hangs: bool,
    /// It takes the place of a menu beside it, so it is there at once.
    pub instant: bool,
    photo: Option<(Strip, Backdrop)>,
    surface: Option<Surface>,
    open: Spring,
    scroll: Spring,
    hot: Option<usize>,
    cursor: Option<(i32, i32)>,
    held: Option<(Slider, Rect)>,
    links: Vec<(isize, Thumb)>,
    drawn: bool,
    fresh: bool,
    /// The window goes on to the next panel, so it stays.
    pub hand_over: bool,
}

impl Panel {
    pub fn new(window: HWND, kind: PanelKind, owner: u32, page: Page, unit: f32, dark: bool, room: Room) -> Panel {
        let edge = (MARGIN * unit).ceil();
        let (w, h) = page.size;
        let (area, origin) = if kind == PanelKind::Column {
            let area = Area { x: (room.right - w - edge) as i32, y: room.top as i32, w: 0, h: (room.bottom - room.top) as i32 };
            // Up to the edge of the screen, where it comes from.
            (Area { w: (room.right + 12.0 * unit) as i32 - area.x, ..area }, (edge, (9.0 * unit).round()))
        } else {
            let grows = matches!(kind, PanelKind::Control | PanelKind::Wifi | PanelKind::Search);
            let tall = if grows { h.max(TALL * unit) } else { h }.min(room.bottom - room.top);
            let x = (room.at - w * room.lean).min(room.right - w).max(room.left).round();
            let (y, high) = match room.hangs {
                Some(wall) => ((room.top - edge).max(wall).round(), room.top - (room.top - edge).max(wall) + tall + edge),
                None => ((room.bottom - tall - edge).round(), tall + 2.0 * edge),
            };
            let area = Area { x: (x - edge) as i32, y: y as i32, w: (w + 2.0 * edge).ceil() as i32, h: high.ceil() as i32 };
            let top = if room.hangs.is_some() { room.top - y } else { area.h as f32 - edge - h };
            (area, (edge, top.round()))
        };
        let mut open = Spring::new(0.0, if kind == PanelKind::Column { FLUID } else { SNAPPY });
        open.to = 1.0;
        Panel {
            kind,
            owner,
            window,
            page,
            unit,
            theme: Theme::new(dark),
            area,
            origin,
            hangs: room.hangs.is_some(),
            instant: false,
            photo: None,
            surface: None,
            open,
            scroll: Spring::new(0.0, SNAPPY),
            hot: None,
            cursor: None,
            held: None,
            links: Vec::new(),
            drawn: false,
            fresh: true,
            hand_over: false,
        }
    }

    pub fn is_menu(&self) -> bool {
        self.kind == PanelKind::Menu
    }

    /// The part of the screen to photograph for `show`.
    pub fn area(&self) -> Area {
        self.area
    }

    /// Now that there is a photograph, it can appear. `false` if that failed.
    pub fn show(&mut self, gfx: &Gfx, mut strip: Strip) -> bool {
        let at = ((strip.area.x - self.area.x) as f32, (strip.area.y - self.area.y) as f32);
        let Ok(back) = gfx.backdrop(&strip, at) else { return false };
        strip.clean = Vec::new();
        self.photo = Some((strip, back));
        self.surface = gfx.surface(self.window, self.area.w as u32, self.area.h as u32).ok();
        if self.instant {
            self.open.jump(1.0);
        }
        for thumb in &self.page.thumbs {
            if let Ok(link) = unsafe { DwmRegisterThumbnail(self.window, apps::hwnd(thumb.source)) } {
                self.links.push((link, *thumb));
            }
        }
        self.surface.is_some()
    }

    pub fn shown(&self) -> bool {
        self.surface.is_some()
    }

    /// It has only just opened. Windows may still send it messages about the
    /// panel before it.
    pub fn is_new(&self) -> bool {
        self.fresh || self.open.at < 0.05
    }

    /// Starts to disappear.
    pub fn close(&mut self) {
        self.open.to = 0.0;
        self.held = None;
    }

    pub fn gone(&self) -> bool {
        !self.shown() || (self.open.to == 0.0 && self.open.at < 0.03)
    }

    pub fn moving(&self) -> bool {
        self.shown() && (!self.drawn || self.open.moving() || self.scroll.moving())
    }

    /// Shows a changed page in the same place.
    pub fn set_page(&mut self, page: Page) {
        if self.kind != PanelKind::Column && !self.hangs {
            self.origin.1 = (self.area.h as f32 - (MARGIN * self.unit).ceil() - page.size.1).round();
        }
        self.page = page;
        self.drawn = false;
        self.limit_scroll();
        self.point(self.cursor);
        self.choose_first();
    }

    /// While searching, the best result is always chosen.
    fn choose_first(&mut self) {
        if self.kind == PanelKind::Search && self.hot.is_none() && !self.page.spots.is_empty() {
            self.hot = Some(0);
        }
    }

    pub fn set_theme(&mut self, dark: bool) {
        self.theme = Theme::new(dark);
        self.drawn = false;
    }

    fn limit_scroll(&mut self) {
        let most = (self.page.size.1 + 2.0 * self.origin.1 - self.area.h as f32).max(0.0);
        self.scroll.to = if self.kind == PanelKind::Column { self.scroll.to.clamp(0.0, most) } else { 0.0 };
    }

    pub fn wheel(&mut self, turns: f32) {
        self.scroll.to -= turns * 90.0 * self.unit;
        self.limit_scroll();
        self.drawn = false;
    }

    /// The cursor moved to this place on the screen, or left.
    pub fn point(&mut self, at: Option<(i32, i32)>) {
        self.cursor = at;
        let hot = at.filter(|_| self.shown() && self.open.to > 0.0).and_then(|(x, y)| {
            let x = (x - self.area.x) as f32 - self.origin.0;
            let y = (y - self.area.y) as f32 - self.origin.1 + self.scroll.at.round();
            self.page.spots.iter().rposition(|s| s.area.has(x, y))
        });
        if hot != self.hot {
            self.hot = hot;
            self.drawn = false;
        }
    }

    /// What a click does now.
    pub fn action(&self) -> Option<Action> {
        self.hot.map(|i| self.page.spots[i].action)
    }

    /// Takes hold of the slider under the cursor.
    pub fn grab(&mut self) {
        self.held = self.hot.and_then(|i| match &self.page.spots[i] {
            Spot { action: Action::Slide(which), area, .. } => Some((*which, *area)),
            _ => None,
        });
    }

    pub fn release(&mut self) -> bool {
        self.held.take().is_some()
    }

    /// Where the held slider should be.
    pub fn slide(&self) -> Option<(Slider, f32)> {
        let ((which, area), (x, _)) = (self.held?, self.cursor?);
        Some((which, Kit::slider_value(area, (x - self.area.x) as f32 - self.origin.0)))
    }

    /// Arrow keys go to the next spot in their direction.
    pub fn key(&mut self, key: u16) {
        let spots = &self.page.spots;
        if spots.is_empty() {
            return;
        }
        let (dx, dy) = match VIRTUAL_KEY(key) {
            VK_DOWN => (0.0, 1.0),
            VK_UP => (0.0, -1.0),
            VK_RIGHT => (1.0, 0.0),
            VK_LEFT => (-1.0, 0.0),
            _ => return,
        };
        let next = match self.hot {
            None if dy < 0.0 => Some(spots.len() - 1),
            None => Some(0),
            Some(now) => {
                let from = spots[now].area;
                let far = |s: &Spot| {
                    let (x, y) = (s.area.cx() - from.cx(), s.area.cy() - from.cy());
                    let (along, aside) = (x * dx + y * dy, (x * dy).abs() + (y * dx).abs());
                    // Left and right stay in the same row.
                    let row = dx == 0.0 || (s.area.t < from.cy() && s.area.b > from.cy());
                    (row && along > 2.0 * self.unit).then_some(along + 2.0 * aside)
                };
                let near = spots.iter().enumerate().filter_map(|(i, s)| Some((i, far(s)?)));
                near.min_by(|a, b| a.1.total_cmp(&b.1)).map(|n| n.0)
            }
        };
        if next.is_some() && next != self.hot {
            self.hot = next;
            self.drawn = false;
        }
    }

    /// Moves it a step further and draws it. Returns `false` if the graphics
    /// device is gone.
    pub fn frame(&mut self, gfx: &Gfx, dt: f32) -> bool {
        self.open.step(dt, 0.002);
        self.scroll.step(dt, 0.4);
        self.drawn = true;
        let Some(surface) = &self.surface else { return true };
        let mut f = gfx.frame(surface.target(), self.unit);
        self.draw(&mut f, (0.0, 0.0));
        let ok = surface.present_after(0);
        self.update_links();
        if std::mem::take(&mut self.fresh) {
            let a = self.area;
            unsafe {
                let _ = SetWindowPos(self.window, HWND_TOPMOST, a.x, a.y, a.w, a.h, SWP_NOACTIVATE | SWP_SHOWWINDOW);
            }
            if self.kind != PanelKind::Previews {
                taskbar::to_front(self.window);
            }
        }
        ok
    }

    /// Where things are while it opens: how visible, how large, how far aside.
    fn state(&self) -> (f32, f32, f32) {
        let open = self.open.at;
        match self.kind {
            PanelKind::Column => (1.0, 1.0, (1.0 - open) * (self.area.w as f32)),
            // Menus of the menu bar only fade, like on a Mac.
            PanelKind::Menu if self.hangs => (open.clamp(0.0, 1.0), 1.0, 0.0),
            _ if self.open.moving() => (open.clamp(0.0, 1.0), 0.93 + 0.07 * open, 0.0),
            _ => (open, 1.0, 0.0),
        }
    }

    /// Draws it with its window's corner at `at`.
    pub fn draw(&self, f: &mut Frame, at: (f32, f32)) {
        let Some((strip, back)) = &self.photo else { return };
        let (fade, zoom, slide) = self.state();
        f.fade = fade;
        f.zoom = zoom;
        f.about = (self.page.size.0 / 2.0, if self.hangs { 0.0 } else { self.page.size.1 });
        f.slide = at.0 + self.origin.0 + slide.round();
        f.lift = at.1 + self.origin.1 - self.scroll.at.round();
        self.pieces(f, &self.page.pieces, strip, back, at);
        (f.fade, f.zoom, f.slide, f.lift) = (1.0, 1.0, 0.0, 0.0);
    }

    fn pieces(&self, f: &Frame, pieces: &[Piece], strip: &Strip, back: &Backdrop, at: (f32, f32)) {
        for piece in pieces {
            match piece {
                Piece::Glass(area, radius) => {
                    let on = area.moved(f.slide - at.0 + self.area.x as f32, f.lift - at.1 + self.area.y as f32);
                    if on.b < self.area.y as f32 - 40.0 || on.t > (self.area.y + self.area.h) as f32 + 40.0 {
                        continue;
                    }
                    let tint = self.theme.tint(strip.light_at(on.l, on.t, on.r, on.b));
                    f.glass(*area, &GlassLook { radius: *radius, opacity: 1.0, tint, rim: 0.85, shadow: 0.34, glow: (0.0, 0.0, 0.0) }, back);
                }
                Piece::Plain(area, radius, color) => f.plain(*area, *radius, *color, 0.0),
                Piece::Light(i) if self.hot == Some(*i) => {
                    let spot = &self.page.spots[*i];
                    match spot.lit {
                        Lit::Glow => f.plain(spot.area, spot.radius, self.theme.glow, 0.0),
                        Lit::Accent => f.plain(spot.area, spot.radius, self.theme.accent, 0.0),
                        Lit::No => {}
                    }
                }
                Piece::Light(_) => {}
                Piece::Text(picture, x, y, color, spot) => {
                    let lit = spot.is_some() && *spot == self.hot;
                    f.text(*x, *y, picture, if lit { WHITE } else { *color });
                }
                Piece::Image(area, picture, radius) => f.sprite(*area, picture, &SpriteLook { radius: *radius, ..Default::default() }),
                Piece::When(spots, inner) => {
                    if self.hot.is_some_and(|h| spots.contains(&h)) {
                        self.pieces(f, inner, strip, back, at);
                    }
                }
            }
        }
    }

    /// Windows draws the live pictures itself, on top.
    fn update_links(&self) {
        let (fade, zoom, _) = self.state();
        let (x, y) = (self.origin.0 + self.page.size.0 / 2.0, self.origin.1 + self.page.size.1);
        for (link, thumb) in &self.links {
            let a = thumb.area.moved(self.origin.0, self.origin.1);
            let z = |v: f32, about: f32| (about + (v - about) * zoom).round() as i32;
            let show = DWM_THUMBNAIL_PROPERTIES {
                dwFlags: DWM_TNP_RECTDESTINATION | DWM_TNP_VISIBLE | DWM_TNP_OPACITY,
                rcDestination: RECT { left: z(a.l, x), top: z(a.t, y), right: z(a.r, x), bottom: z(a.b, y) },
                opacity: (fade * 255.0) as u8,
                fVisible: true.into(),
                ..Default::default()
            };
            unsafe {
                let _ = DwmUpdateThumbnailProperties(*link, &show);
            }
        }
    }

    /// Opens at once, for the preview picture.
    pub fn pretend(&mut self, gfx: &Gfx, mut strip: Strip, hot: Option<Action>) {
        let at = ((strip.area.x - self.area.x) as f32, (strip.area.y - self.area.y) as f32);
        self.photo = gfx.backdrop(&strip, at).ok().map(|back| {
            strip.clean = Vec::new();
            (strip, back)
        });
        self.open.jump(1.0);
        self.hot = hot.and_then(|a| self.page.spots.iter().position(|s| s.action == a));
        self.choose_first();
    }
}

impl Drop for Panel {
    fn drop(&mut self) {
        unsafe {
            for (link, _) in &self.links {
                let _ = DwmUnregisterThumbnail(*link);
            }
            if self.shown() && !self.hand_over {
                let _ = ShowWindow(self.window, SW_HIDE);
            }
        }
    }
}
