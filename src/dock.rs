//! The dock: what is on it, where it goes, how it reacts and how it is drawn.

use crate::apps::{self, AppId, Pin, Window, Windows};
use crate::genie::Genie;
use crate::gfx::*;
use crate::icons::{self, Icon};
use crate::motion::*;
use crate::notes;
use crate::pages::{self, Controls, Inbox, Row};
use crate::panel::{Panel, PanelKind, Room};
use crate::scene;
use crate::settings::{self, Settings};
use crate::status::{self, Battery, Net, Sound, Volume};
use crate::system::{self, Kind as RadioKind};
use crate::taskbar::{self, Cover, Peek};
use crate::ui::{Action, Kit, Page, Slider, Texts};
use crate::wallpaper::{self, Area, Loaded, Strip, Wanted};
use crate::work::{beside, beside_waiting, Button, Event, From, Post};
use windows::core::Result;
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

// All lengths are in units: 1/96 inch, multiplied by the screen's scaling.
const ICON: [f32; 3] = [30.0, 37.0, 46.0];
const GAIN: [f32; 3] = [0.0, 0.4, 0.8];
/// Half the width of the wave, in icons.
const REACH: f32 = 2.7;
const GAP: f32 = 7.0;
const PAD_X: f32 = 5.0;
const PAD_TOP: f32 = 6.0;
const PAD_BOTTOM: f32 = 9.0;
const MARGIN: f32 = 6.0;
/// Free space between the dock and maximised windows.
const HEADROOM: f32 = 6.0;
const DIVIDER: f32 = 13.0;
/// Between the apps and the status area.
const STATUS_GAP: f32 = 11.0;
const LABEL: f32 = 40.0;
/// How high an icon hops, in icons.
const HOP_HEIGHT: f32 = 0.5;

const TIMER_CLOCK: usize = 1;
const TIMER_SYNC: usize = 2;
const TIMER_PREVIEW: usize = 3;
const TIMER_LEAVE: usize = 4;
const TIMER_PEEK: usize = 5;
const TIMER_WALLPAPER: usize = 6;
const TIMER_TRIM: usize = 7;
const TIMER_NOTE: usize = 8;
const TIMER_EDGE: usize = 9;
const TIMER_REFRESH: usize = 10;

/// A new wallpaper is written in small steps; this long after one, it is worth a look.
const WALLPAPER_PAUSE: u32 = 60;
const WALLPAPER_TRIES: u32 = 18;
/// The Windows taskbar goes away again after this many quarter seconds.
const PEEKS: u32 = 10;
/// Seconds until an app that shows no window stops hopping.
const PATIENCE: f32 = 9.0;

pub struct App {
    id: AppId,
    pin: Option<Pin>,
    /// The one used last comes first.
    windows: Vec<isize>,
    name: String,
}

pub enum Kind {
    Start,
    Divider,
    App(App),
}

struct Hop {
    since: f32,
    stop: Option<f32>,
}

struct Item {
    number: u32,
    kind: Kind,
    /// 0 = not there, 1 = fully there.
    room: Spring,
    /// Distance from its place, while others are moved past it.
    shift: Spring,
    press: Spring,
    /// The mark below open apps: 0 = none, 1 = a dot, 2 = a line for the app in front.
    dot: Spring,
    tag: Spring,
    hop: Option<Hop>,
    icon: Option<Picture>,
    label: Option<Picture>,
}

/// What the cursor can be on.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Spot {
    Item(u32),
    /// Shows the Windows taskbar, for its icons.
    Tray,
    /// Network, volume and battery.
    Quick,
    Clock,
    /// On the glass, but on nothing in particular.
    Glass,
}

struct Drag {
    number: u32,
    /// From the cursor to the middle of the icon.
    grab: (f32, f32),
    from: (f32, f32),
    /// The cursor has moved far enough to mean it.
    real: bool,
}

/// Sizes in pixels for the current screen.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Metrics {
    pub unit: f32,
    pub monitor: Area,
    /// The line on the screen that the dock stands on.
    pub ground: i32,
    pub icon: f32,
    pub gain: f32,
}

impl Metrics {
    pub fn new(unit: f32, monitor: Area, ground: i32, settings: &Settings) -> Metrics {
        Metrics { unit, monitor, ground, icon: (ICON[settings.size] * unit).round(), gain: GAIN[settings.magnify] }
    }
    fn glass_height(&self) -> f32 {
        self.icon + (PAD_TOP + PAD_BOTTOM) * self.unit
    }
    /// What the dock takes from the screen.
    pub fn reserved(&self) -> i32 {
        (self.glass_height() + (MARGIN + HEADROOM) * self.unit).round() as i32
    }
    /// The drawing surface also holds enlarged and hopping icons, and labels.
    pub fn height(&self) -> i32 {
        let above = self.icon * (self.gain + HOP_HEIGHT) + LABEL * self.unit;
        (self.glass_height() + MARGIN * self.unit + above).ceil() as i32
    }
    /// The surface's place on the screen.
    pub fn surface(&self) -> Area {
        Area { x: self.monitor.x, y: self.ground - self.height(), w: self.monitor.w, h: self.height() }
    }
    fn glass_bottom(&self) -> f32 {
        self.height() as f32 - MARGIN * self.unit
    }
    fn strip(&self) -> Area {
        // The glass also shows what lies a little above it.
        let h = ((self.glass_height() + (MARGIN + 60.0) * self.unit) as i32).min(self.monitor.h);
        Area { x: self.monitor.x, y: self.ground - h, w: self.monitor.w, h }
    }
}

/// Texts and symbols of the status area, ready to draw.
/// `scale` makes them fit the size of the dock.
struct StatusArt {
    scale: f32,
    tray: Picture,
    net: Picture,
    /// All bars of the Wi-Fi symbol, drawn faintly behind the ones that are lit.
    bars: Option<Picture>,
    volume: Picture,
    battery: Option<Picture>,
    percent: Option<Picture>,
    time: Picture,
    date: Picture,
}

#[derive(Default)]
struct StatusState {
    net: Net,
    volume: Option<Volume>,
    battery: Option<Battery>,
    time: (String, String),
}

/// Where the parts of the status area are.
#[derive(Clone, Copy, Default)]
struct StatusPlaces {
    /// Where it begins, after the line that separates it from the apps.
    l: f32,
    tray: Rect,
    quick: Rect,
    clock: Rect,
}

/// The wallpaper behind the glass, and how bright it is.
struct Behind {
    back: Backdrop,
    strip: Strip,
    /// A photograph of an app instead of the wallpaper.
    photo: bool,
}

pub struct Handles {
    /// Receives messages, never shown.
    pub hub: HWND,
    /// Shows the dock and lets all clicks through.
    pub show: HWND,
    /// Lies over the dock, invisible, and takes the clicks.
    pub touch: HWND,
    pub panel: HWND,
}

pub struct Dock {
    gfx: Gfx,
    surface: Option<Surface>,
    handles: Handles,
    post: Option<Post>,
    pub settings: Settings,
    metrics: Metrics,
    clock: f32,

    items: Vec<Item>,
    next: u32,
    windows: Windows,
    front: isize,

    status: StatusState,
    art: Option<StatusArt>,
    sound: Option<Sound>,
    /// Fades in the light behind the part under the cursor.
    glow: [Spring; 3],
    note: Option<(Spot, Picture)>,
    note_on: Spring,

    cursor: Option<(f32, f32)>,
    hover: Option<Spot>,
    pressed: Option<Spot>,
    drag: Option<Drag>,
    wave_at: Spring,
    wave_on: Spring,

    behind: Option<Behind>,
    before: Option<Behind>,
    /// Kept aside while the glass shows a photograph.
    wallpaper: Option<Behind>,
    fade: f32,
    asked: u32,
    tries: u32,
    /// 0 = dark glass and white text, 1 = the reverse.
    ink: Spring,

    /// 0 = below the screen, 1 = in place.
    shown: Spring,
    /// What lies where the dock is.
    cover: Cover,
    /// In a full-screen app: how long the cursor has been at the lower edge.
    pushes: u32,
    /// The windows are hidden completely, so that games run undisturbed.
    concealed: bool,
    peeking: bool,
    /// Quarter seconds since the cursor left the Windows taskbar.
    peeks: u32,
    /// The dock hides itself and the cursor is not on it.
    away: bool,

    panel: Option<Panel>,
    /// The panel before, on its way out.
    leaving: Option<Panel>,
    photos: u32,
    texts: Texts,
    pub dark: bool,
    pub controls: Controls,
    pub inbox: Inbox,
    /// The latest brightness asked for, and whether the last one is still being set.
    brightness: (Option<u8>, bool),
    genie: Option<Genie>,
    touch_area: Vec<Area>,
    pub broken: bool,
    pub quit: bool,
    dirty: bool,
}

impl Item {
    fn new(number: u32, kind: Kind, here: bool) -> Item {
        let mut room = Spring::new(if here { 1.0 } else { 0.0 }, FLUID);
        room.to = 1.0;
        Item {
            number,
            kind,
            room,
            shift: Spring::new(0.0, FLUID),
            press: Spring::new(0.0, SNAPPY),
            dot: Spring::new(0.0, FLUID),
            tag: Spring::new(0.0, SNAPPY),
            hop: None,
            icon: None,
            label: None,
        }
    }
    fn app(&self) -> Option<&App> {
        match &self.kind {
            Kind::App(app) => Some(app),
            _ => None,
        }
    }
    fn app_mut(&mut self) -> Option<&mut App> {
        match &mut self.kind {
            Kind::App(app) => Some(app),
            _ => None,
        }
    }
    fn pinned(&self) -> bool {
        self.app().is_some_and(|a| a.pin.is_some())
    }
    fn is_divider(&self) -> bool {
        matches!(self.kind, Kind::Divider)
    }
    fn leaving(&self) -> bool {
        self.room.to == 0.0 && !self.is_divider()
    }
}

/// An item on the glass, after the wave has moved it.
#[derive(Clone, Copy)]
struct Place {
    l: f32,
    r: f32,
    scale: f32,
}

impl Dock {
    pub fn new(handles: Handles, post: Option<Post>, settings: Settings) -> Result<Dock> {
        let gfx = Gfx::new()?;
        let mut dock = Dock {
            gfx,
            surface: None,
            handles,
            post,
            metrics: Metrics::default(),
            clock: 0.0,
            items: Vec::new(),
            next: 0,
            windows: Windows::default(),
            front: 0,
            status: StatusState::default(),
            art: None,
            sound: None,
            glow: [Spring::new(0.0, SNAPPY); 3],
            note: None,
            note_on: Spring::new(0.0, SNAPPY),
            cursor: None,
            hover: None,
            pressed: None,
            drag: None,
            wave_at: Spring::new(0.0, TRACK),
            wave_on: Spring::new(0.0, FLUID),
            behind: None,
            before: None,
            wallpaper: None,
            fade: 1.0,
            asked: 0,
            tries: 0,
            ink: Spring::new(0.0, SOFT),
            shown: Spring::new(0.0, SOFT),
            cover: Cover::None,
            pushes: 0,
            concealed: false,
            peeking: false,
            peeks: 0,
            away: false,
            panel: None,
            leaving: None,
            photos: 0,
            texts: Texts::default(),
            dark: system::dark_mode(),
            controls: Controls::default(),
            inbox: Inbox::default(),
            brightness: (None, false),
            genie: None,
            touch_area: Vec::new(),
            broken: false,
            quit: false,
            dirty: true,
            settings,
        };
        dock.away = dock.settings.hide == 2;
        dock.add(Kind::Start);
        for pin in dock.settings.pins.clone() {
            dock.add(Kind::App(App { id: pin.id.clone(), name: pin.name.clone(), pin: Some(pin), windows: Vec::new() }));
        }
        dock.add(Kind::Divider);
        let divider = dock.items.len() - 1;
        dock.items[divider].room.jump(0.0);
        for item in &mut dock.items {
            item.room.jump(item.room.to);
        }
        Ok(dock)
    }

    fn add(&mut self, kind: Kind) -> u32 {
        self.next += 1;
        self.items.push(Item::new(self.next, kind, false));
        self.next
    }

    fn item(&mut self, number: u32) -> Option<&mut Item> {
        self.items.iter_mut().find(|i| i.number == number)
    }

    // -----------------------------------------------------------------------
    // Setting up and following the screen.

    /// Everything that needs the real desktop. Not used by the preview.
    pub fn start(&mut self) {
        self.sound = self.post.clone().and_then(|p| Sound::new(p).ok());
        self.status.volume = self.sound.as_ref().and_then(Sound::read);
        self.status.battery = status::battery();
        status::watch_battery(self.handles.hub);
        self.status.time = status::clock();
        if let Some(post) = self.post.clone() {
            beside(move || {
                post.send(Event::Net(status::network()));
                status::watch_network(post);
            });
        }
        self.front = unsafe { GetForegroundWindow() }.0 as isize;
        self.arrange();
        self.sync();
        // At first it always shows itself, and hides a moment later if it has to.
        self.away = false;
        self.aim();
        self.timer(TIMER_LEAVE, 2200);
        self.timer(TIMER_CLOCK, status::until_next_minute());
        self.timer(TIMER_TRIM, 4000);
    }

    fn timer(&self, id: usize, ms: u32) {
        unsafe { SetTimer(self.handles.hub, id, ms, None) };
    }

    fn stop_timer(&self, id: usize) {
        unsafe {
            let _ = KillTimer(self.handles.hub, id);
        }
    }

    /// Message that Windows sends about the space kept free for the dock.
    pub const WM_SPACE: u32 = WM_APP + 2;

    /// Finds the screen, takes its space there and fits the dock to it.
    pub fn arrange(&mut self) {
        let Some((unit, monitor)) = primary_monitor() else { return };
        if self.settings.replace {
            taskbar::hide();
        } else {
            taskbar::restore();
        }
        let first = Metrics::new(unit, monitor, monitor.y + monitor.h, &self.settings);
        let ground = if self.settings.hide > 0 {
            taskbar::release(self.handles.hub);
            if self.settings.replace { first.ground } else { taskbar::work_area_bottom() }
        } else {
            taskbar::reserve(self.handles.hub, monitor, first.reserved(), Self::WM_SPACE)
        };
        self.fit(Metrics { ground, ..first });
        self.ask_backdrop();
        self.check_cover();
    }

    /// Uses these sizes from now on.
    pub fn fit(&mut self, metrics: Metrics) {
        if metrics == self.metrics && self.surface.is_some() {
            return;
        }
        let scaled = metrics.unit != self.metrics.unit || metrics.icon != self.metrics.icon;
        self.metrics = metrics;
        (self.panel, self.leaving) = (None, None);
        self.texts = Texts::default();
        self.genie = None;
        let area = metrics.surface();
        if !self.handles.show.is_invalid() {
            unsafe {
                let flags = SWP_NOACTIVATE | SWP_SHOWWINDOW;
                let _ = SetWindowPos(self.handles.show, HWND_TOPMOST, area.x, area.y, area.w, area.h, flags);
                let _ = SetWindowPos(self.handles.touch, HWND_TOPMOST, area.x, area.y, area.w, area.h, flags);
            }
            let (w, h) = (area.w as u32, area.h as u32);
            let done = match &mut self.surface {
                Some(surface) => self.gfx.resize(surface, w, h),
                None => self.gfx.surface(self.handles.show, w, h).map(|s| self.surface = Some(s)),
            };
            self.broken |= done.is_err();
        }
        self.touch_area.clear();
        if scaled {
            self.art = None;
            self.note = None;
            for item in &mut self.items {
                item.label = None;
            }
        }
        self.make_pictures();
        self.dirty = true;
    }

    /// Makes the labels, symbols and texts that are missing.
    fn make_pictures(&mut self) {
        let u = self.metrics.unit;
        let font = Font { size: 13.0 * u, weight: 500, symbols: false };
        for item in &mut self.items {
            if item.label.is_none() {
                let name = match &item.kind {
                    Kind::Start => "Start",
                    Kind::App(app) if !app.name.is_empty() => &app.name,
                    _ => continue,
                };
                item.label = self.gfx.text(name, font, 260.0 * u).ok();
            }
            if item.icon.is_none() {
                match &item.kind {
                    Kind::Start => item.icon = start_icon(&self.gfx).ok(),
                    Kind::App(app) if item.hop.is_none() || app.pin.is_some() => {}
                    _ => {}
                }
            }
        }
        if self.art.is_none() {
            self.art = self.status_art().ok();
        }
    }

    fn status_art(&self) -> Result<StatusArt> {
        let scale = (self.metrics.icon / self.metrics.unit / 34.0).clamp(0.9, 1.2);
        let u = self.metrics.unit * scale;
        let symbol = |s: &str, size: f32| self.gfx.text(s, Font { size: size * u, weight: 400, symbols: true }, 100.0 * u);
        let text = |s: &str, size: f32, weight: i32| self.gfx.text(s, Font { size: size * u, weight, symbols: false }, 300.0 * u);
        let s = &self.status;
        let net = match s.net {
            Net::Offline => "\u{F384}",
            Net::Wired => "\u{E839}",
            Net::Wifi(bars) => pages::wifi_symbol(bars),
        };
        let volume = pages::volume_symbol(s.volume);
        let (battery, percent) = match s.battery {
            None => (None, None),
            Some(b) => {
                let base = if b.charging { 0xEBAB } else { 0xEBA0 };
                let glyph = char::from_u32(base + (b.percent as u32 + 5) / 10).unwrap_or(' ');
                (Some(symbol(&glyph.to_string(), 17.5)?), Some(text(&format!("{}%", b.percent), 11.5, 500)?))
            }
        };
        Ok(StatusArt {
            scale,
            tray: symbol("\u{E70E}", 10.0)?,
            net: symbol(net, 14.0)?,
            bars: if matches!(s.net, Net::Wifi(_)) { Some(symbol("\u{E701}", 14.0)?) } else { None },
            volume: symbol(volume, 14.0)?,
            battery,
            percent,
            time: text(&s.time.0, 13.0, 600)?,
            date: text(&s.time.1, 10.5, 400)?,
        })
    }

    // -----------------------------------------------------------------------
    // The wallpaper behind the glass.

    fn ask_backdrop(&mut self) {
        let Some(post) = self.post.clone() else { return };
        self.asked += 1;
        let (id, wait) = (self.asked, self.tries < WALLPAPER_TRIES && self.behind.is_some());
        let want = self.wanted();
        let now = self.wallpaper.as_ref().or(self.behind.as_ref());
        let known = now.map_or(0, |b| b.strip.signature);
        beside(move || post.send(Event::Backdrop(id, wallpaper::load(&want, known, wait))));
    }

    pub fn wanted(&self) -> Wanted {
        let desktop = unsafe {
            Area {
                x: GetSystemMetrics(SM_XVIRTUALSCREEN),
                y: GetSystemMetrics(SM_YVIRTUALSCREEN),
                w: GetSystemMetrics(SM_CXVIRTUALSCREEN),
                h: GetSystemMetrics(SM_CYVIRTUALSCREEN),
            }
        };
        Wanted { monitor: self.metrics.monitor, desktop, strip: self.metrics.strip(), blur: 9.0 * self.metrics.unit }
    }

    pub fn set_backdrop(&mut self, strip: Strip) {
        self.put_behind(strip, false);
    }

    /// Shows this through the glass from now on, fading over from what was there.
    fn put_behind(&mut self, mut strip: Strip, photo: bool) {
        let on = self.metrics.surface();
        let at = ((strip.area.x - on.x) as f32, (strip.area.y - on.y) as f32);
        let Ok(back) = self.gfx.backdrop(&strip, at) else { return };
        strip.clean = Vec::new(); // only the blurred copy is still needed, for its brightness
        let now = Behind { back, strip, photo };
        if !photo && self.behind.as_ref().is_some_and(|b| b.photo) {
            self.wallpaper = Some(now); // waits until the photograph is no longer needed
            return;
        }
        let before = self.behind.replace(now);
        // The size may have changed; then the old one no longer fits.
        let fits = before.as_ref().is_some_and(|b| b.strip.area == self.behind.as_ref().unwrap().strip.area);
        self.fade = if fits && self.shown.at > 0.0 { 0.0 } else { 1.0 };
        if photo {
            self.wallpaper = before;
        } else {
            self.before = before.filter(|_| fits);
        }
        self.dirty = true;
    }

    /// The dock is about to rise over an app: its glass shows the app.
    fn take_photo(&mut self) {
        if self.post.is_none() || self.shown.at > 0.02 {
            return;
        }
        self.drop_photo();
        let area = self.metrics.strip();
        self.put_behind(scene::capture(area, self.wanted().blur, None), true);
        self.fade = 1.0;
        let light = self.light();
        self.ink.jump(if light > 0.59 { 1.0 } else { 0.0 });
    }

    /// Back to the wallpaper.
    fn drop_photo(&mut self) {
        if self.behind.as_ref().is_some_and(|b| b.photo) && self.wallpaper.is_some() {
            self.behind = self.wallpaper.take();
            self.dirty = true;
        }
    }

    /// How bright it is behind the dock.
    fn light(&self) -> f32 {
        let Some(Behind { strip, .. }) = &self.behind else { return 0.0 };
        let (on, (glass, ..)) = (self.metrics.surface(), self.layout());
        let (x, y) = (on.x as f32, on.y as f32);
        strip.light_at(glass.l + x, glass.t + y, glass.r + x, glass.b + y)
    }

    // -----------------------------------------------------------------------
    // Apps.

    /// Compares the dock with the windows that are open.
    fn sync(&mut self) {
        let list = self.windows.list();
        self.apply(list);
    }

    /// Puts these windows on the dock.
    pub fn apply(&mut self, list: Vec<Window>) {
        let before: Vec<(u32, usize)> = self.items.iter().filter_map(|i| Some((i.number, i.app()?.windows.len()))).collect();
        for app in self.items.iter_mut().filter_map(Item::app_mut) {
            app.windows.clear();
        }
        for window in list {
            let found = self.items.iter().position(|i| i.app().is_some_and(|a| a.id.owns(&window.id)));
            let index = found.unwrap_or_else(|| {
                let kind = Kind::App(App { id: window.id.clone(), pin: None, windows: Vec::new(), name: String::new() });
                let number = self.add(kind);
                self.fetch(number, Some(window.handle));
                self.items.len() - 1
            });
            if let Some(app) = self.items[index].app_mut() {
                app.windows.push(window.handle);
            }
        }
        let clock = self.clock;
        for item in &mut self.items {
            let Kind::App(app) = &item.kind else { continue };
            let count = app.windows.len();
            item.room.to = if app.pin.is_some() || count > 0 { 1.0 } else { 0.0 };
            // The app has opened its window, so it can stop hopping.
            if let Some(hop) = &mut item.hop {
                let had = before.iter().find(|b| b.0 == item.number).map_or(0, |b| b.1);
                if count > had && hop.stop.is_none() {
                    hop.stop = Some(clock - hop.since);
                }
            }
        }
        let others = self.items.iter().any(|i| i.app().is_some() && !i.pinned() && !i.leaving());
        for item in self.items.iter_mut().filter(|i| i.is_divider()) {
            item.room.to = if others { 1.0 } else { 0.0 };
        }
        self.mark_front();
        if let Some(panel) = &self.panel {
            // A preview of a window that is gone, or a new window: show them again.
            if panel.kind == PanelKind::Previews {
                let owner = panel.owner;
                let count = self.item(owner).and_then(|i| i.app().map(|a| a.windows.len())).unwrap_or(0);
                let had = before.iter().find(|b| b.0 == owner).map_or(0, |b| b.1);
                if count == 0 {
                    self.close_panel();
                } else if count != had {
                    self.open_previews(owner);
                }
            }
        }
        self.dirty = true;
    }

    fn mark_front(&mut self) {
        let front = if apps::is_minimized(self.front) { 0 } else { self.front };
        for item in &mut self.items {
            let Kind::App(app) = &item.kind else { continue };
            item.dot.to = match (app.windows.is_empty(), app.windows.contains(&front)) {
                (true, _) => 0.0,
                (_, false) => 1.0,
                (_, true) => 2.0,
            };
        }
    }

    /// Loads an icon, and a name if there is none yet.
    fn fetch(&mut self, number: u32, window: Option<isize>) {
        let Some(post) = self.post.clone() else { return };
        let Some(app) = self.item(number).and_then(|i| i.app_mut()) else { return };
        let (places, id, named) = (places(app), app.id.clone(), !app.name.is_empty());
        let tiles = self.settings.tiles;
        let dress = move |icon: Option<Icon>| if tiles { icon.map(|i| icons::tile(&i)) } else { icon };
        beside(move || {
            // Explorer sometimes needs a second try, above all right after an app
            // was installed or updated.
            let load = |_| {
                let icon = places.iter().find_map(|p| icons::load(p).ok());
                if icon.is_none() {
                    std::thread::sleep(std::time::Duration::from_millis(250));
                }
                icon
            };
            let icon = (0..3).find_map(load).or_else(|| window.and_then(icons::of_window));
            let name = (!named).then(|| apps::name_of(&id, window));
            let first = icon.clone();
            post.send(Event::Icon(number, dress(icon), name));
            // Explorer can be wrong while it is busy. Now it has had some time.
            std::thread::sleep(std::time::Duration::from_secs(4));
            let again = load(0).filter(|icon| Some(icon) != first.as_ref());
            if again.is_some() {
                post.send(Event::Icon(number, dress(again), None));
            }
        });
    }

    /// Loads the icons of everything pinned. Other apps get theirs when they open.
    pub fn fetch_all(&mut self) {
        let all: Vec<u32> = self.items.iter().filter(|i| i.pinned() && i.icon.is_none()).map(|i| i.number).collect();
        for number in all {
            self.fetch(number, None);
        }
    }

    pub fn set_icon(&mut self, number: u32, icon: Option<Icon>, name: Option<String>) {
        let picture = icon.and_then(|i| self.gfx.picture(i.size, i.size, &i.px, true).ok())
            .or_else(|| blank_icon(&self.gfx).ok());
        if let Some(item) = self.item(number) {
            item.icon = picture;
            if let (Some(name), Some(app)) = (name, item.app_mut()) {
                app.name = name;
                item.label = None;
            }
        }
        self.make_pictures();
        self.dirty = true;
    }

    /// Opens an app that is not running, or another window of it.
    fn launch(&mut self, number: u32) {
        let clock = self.clock;
        let Some(item) = self.item(number) else { return };
        let Some(app) = item.app() else { return };
        let places = places(app);
        item.hop = Some(Hop { since: clock, stop: None });
        beside(move || {
            let _ = places.iter().any(|p| apps::open(p));
        });
    }

    fn click_app(&mut self, number: u32) {
        let front = unsafe { GetForegroundWindow() }.0 as isize;
        let Some(app) = self.item(number).and_then(|i| i.app_mut()) else { return };
        app.windows.retain(|w| apps::exists(*w));
        match app.windows.as_slice() {
            [] => self.launch(number),
            [only] if *only == front && !apps::is_minimized(front) => self.minimize(number, front),
            // Its next window; clicking on walks through all of them.
            [.., last] if app.windows.contains(&front) => apps::show(*last),
            [first, ..] => apps::show(*first),
        }
    }

    fn minimize(&mut self, number: u32, window: isize) {
        let place = self.layout().1.iter().zip(&self.items).find(|(_, i)| i.number == number).map(|(p, _)| *p);
        if let (true, Some(p)) = (self.settings.genie, place) {
            let m = self.metrics;
            let area = m.surface();
            let top = area.y as f32 + m.glass_bottom() - (PAD_BOTTOM * m.unit) - m.icon * p.scale;
            let middle = area.x as f32 + (p.l + p.r) / 2.0;
            let half = m.icon * p.scale * 0.36;
            self.genie = Genie::start(&self.gfx, window, (middle - half, middle + half, top + m.icon * 0.35), self.handles.show);
            if self.genie.is_some() {
                return;
            }
        }
        apps::minimize(window);
    }

    // -----------------------------------------------------------------------
    // Places. The whole layout follows from the items' springs and the wave.

    /// Places without the wave, around the middle of the screen, with smaller
    /// icons if there are very many. Last comes where the status area begins.
    fn rest(&self) -> (f32, Vec<(f32, f32)>, f32) {
        let m = &self.metrics;
        let u = m.unit;
        let slot = m.icon + GAP * u;
        let widths: Vec<f32> = self.items.iter().map(|i| {
            i.room.at.max(0.0) * if i.is_divider() { DIVIDER * u } else { slot }
        }).collect();
        let total: f32 = widths.iter().sum();
        let status = self.status_width();
        // The wave needs some room too.
        let free = m.monitor.w as f32 - 2.0 * (MARGIN + PAD_X) * u - status - m.gain * REACH * slot;
        let squeeze = (free / total.max(1.0)).clamp(0.2, 1.0);
        let mut x = (m.monitor.w as f32 - total * squeeze - status) / 2.0;
        let places = widths.iter().map(|w| {
            let l = x;
            x += w * squeeze;
            (l, x)
        }).collect();
        (squeeze, places, x)
    }

    fn wave(&self) -> Wave {
        let slot = self.metrics.icon + GAP * self.metrics.unit;
        Wave { center: self.wave_at.at, reach: REACH * slot, gain: self.metrics.gain * self.wave_on.at.max(0.0) }
    }

    /// The glass of the dock, each item as it is drawn, and the status area.
    fn layout(&self) -> (Rect, Vec<Place>, StatusPlaces) {
        let m = &self.metrics;
        let (_, rest, end) = self.rest();
        let wave = self.wave();
        let places: Vec<Place> = rest.iter().map(|(l, r)| Place {
            l: wave.map(*l),
            r: wave.map(*r),
            scale: wave.scale((l + r) / 2.0),
        }).collect();
        let bottom = m.glass_bottom();
        let top = bottom - m.glass_height();
        let status = self.status_places(wave.map(end), top, bottom);
        let l = places.first().map_or(status.l, |p| p.l);
        (Rect { l: l - PAD_X * m.unit, t: top, r: status.clock.r + PAD_X * m.unit, b: bottom }, places, status)
    }

    /// Widths of the parts of the status area.
    fn status_cells(&self) -> [f32; 3] {
        let Some(art) = &self.art else { return [0.0; 3] };
        let u = self.metrics.unit * art.scale;
        let mut quick = art.net.w + art.volume.w + 23.0 * u;
        if let (Some(b), Some(p)) = (&art.battery, &art.percent) {
            quick += b.w + p.w + 11.0 * u;
        }
        let tray = if self.settings.replace { 22.0 * u } else { 0.0 };
        [tray, quick, art.time.w.max(art.date.w) + 15.0 * u]
    }

    fn status_width(&self) -> f32 {
        self.status_cells().iter().sum::<f32>() + STATUS_GAP * self.metrics.unit
    }

    fn status_places(&self, l: f32, top: f32, bottom: f32) -> StatusPlaces {
        let inset = 5.0 * self.metrics.unit;
        let mut x = l + STATUS_GAP * self.metrics.unit;
        let [tray, quick, clock] = self.status_cells().map(|w| {
            let cell = Rect { l: x, t: top + inset, r: x + w, b: bottom - inset };
            x += w;
            cell
        });
        StatusPlaces { l, tray, quick, clock }
    }

    /// What lies at a place on the surface.
    fn spot(&self, x: f32, y: f32) -> Option<Spot> {
        let m = &self.metrics;
        let (glass, places, status) = self.layout();
        if x < glass.l || x >= glass.r {
            return None;
        }
        if x >= status.l {
            let inside = |r: Rect| x >= r.l && x < r.r;
            return (y >= glass.t).then_some(match () {
                _ if x >= status.clock.l => Spot::Clock,
                _ if inside(status.quick) => Spot::Quick,
                _ if inside(status.tray) => Spot::Tray,
                _ => Spot::Glass,
            });
        }
        let foot = m.glass_bottom() - PAD_BOTTOM * m.unit;
        for (item, p) in self.items.iter().zip(&places) {
            if x >= p.l && x < p.r && !item.is_divider() && !item.leaving() && y >= (foot - m.icon * p.scale).min(glass.t) {
                return Some(Spot::Item(item.number));
            }
        }
        (y >= glass.t).then_some(Spot::Glass)
    }

    /// Tells Windows where the dock takes clicks. Everywhere else they go to
    /// whatever lies below.
    fn update_touch(&mut self) {
        let m = self.metrics;
        let area = m.surface();
        let whole = |r: Rect| Area { x: r.l.floor() as i32, y: r.t.floor() as i32, w: r.w().ceil() as i32, h: r.h().ceil() as i32 };
        let edge = area.h as f32;
        let (glass, ..) = self.layout();
        let mut all = Vec::new();
        if self.peeking || (self.away && self.cover == Cover::Screen) {
            // Out of the way completely.
        } else if self.away {
            // A thin line along the edge, a little wider than the dock.
            all.push(whole(Rect { t: edge - 2.0, b: edge, ..glass.grow(60.0 * m.unit) }));
        } else {
            let on_item = matches!(self.hover, Some(Spot::Item(_))) || self.drag.is_some();
            let high = if on_item { m.icon * m.gain + 2.0 * m.unit } else { 0.0 };
            // Telling Windows is slow, so while the glass changes its width this
            // is done in large steps.
            let step = if on_item || self.wave_on.moving() { 48.0 } else { 1.0 };
            let (l, r) = ((glass.l / step).floor() * step, (glass.r / step).ceil() * step);
            all.push(whole(Rect { l, t: glass.t - high, r, b: edge }));
        }
        if all != self.touch_area && !self.handles.touch.is_invalid() {
            touch_only(self.handles.touch, &all);
            self.touch_area = all;
        }
    }

    // -----------------------------------------------------------------------
    // Events.

    pub fn handle(&mut self, event: Event) {
        match event {
            Event::Move(From::Dock, x, y) => {
                let area = self.metrics.surface();
                self.point(Some((x as f32 - area.x as f32, y as f32 - area.y as f32)));
            }
            Event::Leave(From::Dock) => {
                if self.drag.as_ref().is_none_or(|d| !d.real) {
                    self.point(None);
                }
            }
            Event::Down(From::Dock, button) => self.down(button),
            Event::Up(From::Dock, button) => self.up(button),
            Event::Wheel(From::Dock, turns) => self.wheel(turns),
            Event::Move(From::Panel, x, y) => {
                self.stop_timer(TIMER_LEAVE);
                if let Some(panel) = &mut self.panel {
                    panel.point(Some((x, y)));
                }
                self.follow_slider();
            }
            Event::Leave(From::Panel) => {
                if let Some(panel) = &mut self.panel {
                    panel.point(None);
                    if panel.kind == PanelKind::Previews {
                        self.timer(TIMER_LEAVE, 260);
                    }
                }
            }
            Event::Down(From::Panel, Button::Left) => {
                if let Some(panel) = &mut self.panel {
                    panel.grab();
                }
                self.follow_slider();
            }
            Event::Up(From::Panel, Button::Left) => {
                let Some(panel) = self.panel.as_mut().filter(|p| p.shown()) else { return };
                if panel.release() {
                    return;
                }
                match panel.action() {
                    Some(action) => self.act(action),
                    // Beside everything: like a click outside.
                    None if panel.kind != PanelKind::Previews => self.close_panel(),
                    None => {}
                }
            }
            Event::Up(From::Panel, Button::Middle) => {
                if let Some(Action::Show(window)) = self.panel.as_ref().filter(|p| p.kind == PanelKind::Previews).and_then(Panel::action) {
                    apps::close(window);
                }
            }
            Event::Wheel(From::Panel, turns) => match self.panel.as_ref().and_then(Panel::action) {
                Some(Action::Slide(which)) => {
                    let now = match which {
                        Slider::Volume => self.status.volume.map_or(0.0, |v| v.level),
                        Slider::Brightness => self.controls.brightness.unwrap_or(0) as f32 / 100.0,
                    };
                    self.slide(which, now + 0.04 * turns);
                }
                _ => {
                    if let Some(panel) = &mut self.panel {
                        panel.wheel(turns);
                    }
                }
            },
            Event::Down(From::Panel, _) | Event::Up(From::Panel, _) => {}
            Event::Key(key) => match VIRTUAL_KEY(key) {
                VK_ESCAPE => self.close_panel(),
                VK_RETURN | VK_SPACE => {
                    if let Some(action) = self.panel.as_ref().and_then(Panel::action) {
                        self.act(action);
                    }
                }
                _ => {
                    if let Some(panel) = &mut self.panel {
                        panel.key(key);
                    }
                }
            },
            Event::PanelInactive => {
                if self.panel.as_ref().is_some_and(|p| p.kind != PanelKind::Previews && p.shown() && !p.is_new()) {
                    self.close_panel();
                }
            }
            Event::Timer(id) => self.tick(id),
            Event::Windows => self.timer(TIMER_SYNC, 30),
            Event::Front(window) => {
                let ours = [self.handles.panel, self.handles.touch, self.handles.show].iter().any(|h| h.0 as isize == window);
                if !ours && window != 0 && window != self.front && !taskbar::is_taskbar(apps::hwnd(window)) {
                    self.front = window;
                    self.mark_front();
                    self.timer(TIMER_SYNC, 30); // the order of the windows changed
                    self.dirty = true;
                }
                self.check_cover();
            }
            Event::Attention(window) => {
                let clock = self.clock;
                let front = self.front;
                let asks = |i: &&mut Item| i.app().is_some_and(|a| a.windows.contains(&window) && !a.windows.contains(&front));
                if let Some(item) = self.items.iter_mut().find(asks) {
                    if item.hop.is_none() {
                        item.hop = Some(Hop { since: clock, stop: Some(HOP * 1.5) });
                    }
                }
            }
            Event::Screen => {
                self.metrics.unit = 0.0; // everything is measured again
                self.arrange();
            }
            Event::Wallpaper => {
                self.tries = 0;
                self.timer(TIMER_WALLPAPER, WALLPAPER_PAUSE);
            }
            Event::Backdrop(id, loaded) if id == self.asked => match loaded {
                Loaded::New(strip) => self.set_backdrop(strip),
                Loaded::Same => {}
                Loaded::NotReady => {
                    self.tries += 1;
                    self.timer(TIMER_WALLPAPER, 90);
                }
            },
            Event::Backdrop(..) => {} // a newer look is on its way
            Event::Explorer => self.arrange(),
            Event::TaskbarShown => {
                if self.settings.replace && !self.peeking {
                    taskbar::conceal();
                }
            }
            Event::Cover => self.check_cover(),
            Event::Theme => {
                self.dark = system::dark_mode();
                self.refresh_panel();
            }
            Event::Photo(id, strip) => {
                if id == self.photos {
                    self.show_panel(strip);
                }
            }
            Event::Radios(radios, name) => {
                (self.controls.radios, self.controls.network) = (radios, name);
                self.refresh_panel();
            }
            Event::Networks(networks) => {
                self.controls.networks = networks;
                self.refresh_panel();
            }
            Event::Brightness(now) => {
                if !self.brightness.1 {
                    self.controls.brightness = now;
                    self.refresh_panel();
                }
            }
            Event::BrightnessSet => {
                self.brightness.1 = false;
                self.set_brightness();
            }
            Event::Media(media) => {
                if media != self.controls.media {
                    let cover = media.as_ref().and_then(|m| m.cover.as_ref());
                    self.controls.cover = cover.and_then(|c| self.gfx.picture(c.size, c.size, &c.px, true).ok());
                    self.controls.media = media;
                    self.refresh_panel();
                }
            }
            Event::Notes(list) => {
                self.inbox.denied = list.is_none();
                let list = list.unwrap_or_default();
                self.inbox.icons = list.iter().map(|n| n.icon.as_ref().and_then(|i| self.gfx.picture(i.size, i.size, &i.px, true).ok())).collect();
                self.inbox.notes = Some(list);
                self.refresh_panel();
            }
            Event::Battery => {
                let now = status::battery();
                if now != self.status.battery {
                    self.status.battery = now;
                    self.new_art();
                    self.refresh_panel();
                }
            }
            Event::TimeChanged => self.tick(TIMER_CLOCK),
            Event::Net(net) => {
                if net != self.status.net {
                    self.status.net = net;
                    self.new_art();
                    if matches!(self.panel_kind(), Some(PanelKind::Control | PanelKind::Wifi)) {
                        self.fetch_radios(0);
                    }
                }
            }
            Event::Volume(volume) => {
                if volume != self.status.volume {
                    self.status.volume = volume;
                    self.new_art();
                    self.refresh_panel();
                    if self.hover == Some(Spot::Quick) {
                        self.make_note(Spot::Quick);
                    }
                }
            }
            Event::SoundDevice => {
                if let Some(sound) = &mut self.sound {
                    sound.connect();
                    let now = sound.read();
                    self.handle(Event::Volume(now));
                }
            }
            Event::Icon(number, icon, name) => self.set_icon(number, icon, name),
            Event::Quit => self.quit = true,
        }
    }

    fn new_art(&mut self) {
        self.art = self.status_art().ok();
        self.dirty = true;
    }

    fn tick(&mut self, id: usize) {
        self.stop_timer(id);
        match id {
            TIMER_CLOCK => {
                let now = status::clock();
                if now != self.status.time {
                    self.status.time = now;
                    self.new_art();
                }
                self.timer(TIMER_CLOCK, status::until_next_minute());
                // Signal strength has no event of its own.
                if let (Net::Wifi(_), Some(post)) = (self.status.net, self.post.clone()) {
                    beside(move || post.send(Event::Net(status::network())));
                }
            }
            TIMER_SYNC => {
                self.sync();
                self.check_cover();
            }
            TIMER_PREVIEW => {
                if let (Some(Spot::Item(number)), None, None) = (self.hover, &self.pressed, &self.drag) {
                    if !self.panel.as_ref().is_some_and(|p| p.kind != PanelKind::Previews || p.owner == number) {
                        self.open_previews(number);
                    }
                }
            }
            TIMER_LEAVE => {
                if self.panel_kind() == Some(PanelKind::Previews) && !matches!(self.hover, Some(Spot::Item(_))) {
                    self.close_panel();
                }
                if self.hover.is_none() && self.panel.is_none() && self.drag.is_none() && self.hides() {
                    self.away = true;
                    self.aim();
                }
            }
            TIMER_EDGE if self.cover == Cover::Screen && self.away => {
                // No window lies over a full-screen app, so the cursor is looked
                // at instead. It has to stay at the edge for a moment.
                let (glass, ..) = self.layout();
                let x = self.metrics.monitor.x;
                let there = taskbar::cursor_at_edge(self.metrics.monitor, x + glass.l as i32, x + glass.r as i32);
                self.pushes = if there { self.pushes + 1 } else { 0 };
                if self.pushes >= 3 {
                    self.away = false;
                    self.aim();
                    self.timer(TIMER_LEAVE, 1500);
                } else {
                    self.timer(TIMER_EDGE, 150);
                }
            }
            TIMER_REFRESH => match self.panel_kind() {
                Some(PanelKind::Control) => {
                    self.fetch_media();
                    self.timer(TIMER_REFRESH, 1200);
                }
                Some(PanelKind::Column) => {
                    self.fetch_notes();
                    self.timer(TIMER_REFRESH, 4000);
                }
                _ => {}
            },
            TIMER_PEEK => {
                self.peeks = match taskbar::peek_state() {
                    Peek::Busy => 0,
                    Peek::Waiting => self.peeks + 1,
                    Peek::Done => PEEKS,
                };
                if self.peeks < PEEKS {
                    self.timer(TIMER_PEEK, 250);
                } else {
                    self.peeking = false;
                    taskbar::conceal();
                    // Back to the app from before, unless another was chosen.
                    if taskbar::peek_state() == Peek::Waiting {
                        let open = self.windows.list();
                        let last = open.iter().map(|w| w.handle).filter(|w| !apps::is_minimized(*w));
                        if let Some(window) = last.clone().find(|w| *w == self.front).or(last.clone().next()) {
                            apps::show(window);
                        }
                    }
                    self.aim();
                }
            }
            TIMER_WALLPAPER => self.ask_backdrop(),
            // Takes a moment, so it waits until nobody is looking.
            TIMER_TRIM if self.moving() || self.hover.is_some() || self.panel.is_some() => self.timer(TIMER_TRIM, 4000),
            TIMER_TRIM => {
                self.gfx.trim();
                unsafe {
                    use windows::Win32::System::Threading::{GetCurrentProcess, SetProcessWorkingSetSize};
                    let _ = SetProcessWorkingSetSize(GetCurrentProcess(), usize::MAX, usize::MAX);
                }
            }
            TIMER_NOTE => {
                if let Some(spot) = self.hover {
                    self.make_note(spot);
                }
            }
            _ => {}
        }
    }

    /// Looks whether an app lies where the dock is.
    fn check_cover(&mut self) {
        let (m, on, (glass, ..)) = (self.metrics, self.metrics.surface(), self.layout());
        let top = on.y + glass.t as i32;
        let dock = Area { x: on.x + glass.l as i32, y: top, w: glass.w() as i32, h: m.ground - top };
        let ours = [&self.handles.panel, &self.handles.touch, &self.handles.show].map(|h| h.0 as isize);
        let now = taskbar::cover(m.monitor, dock, &ours);
        if now == self.cover {
            return;
        }
        self.cover = now;
        if now == Cover::Screen {
            self.close_panel();
            self.point(None);
        }
        let busy = self.hover.is_some() || self.panel.is_some() || self.drag.is_some();
        if !self.hides() {
            self.away = false;
            self.drop_photo();
        } else if !busy {
            self.away = true;
        }
        self.aim();
    }

    /// Whether the dock goes away when it is not used.
    fn hides(&self) -> bool {
        match self.settings.hide {
            0 => self.cover == Cover::Screen,
            1 => self.cover != Cover::None,
            _ => true,
        }
    }

    /// Sends the dock into place or below the screen.
    fn aim(&mut self) {
        let to = if self.peeking || self.away { 0.0 } else { 1.0 };
        if self.concealed && (to == 1.0 || self.cover != Cover::Screen) {
            self.conceal(false);
        }
        if to == 1.0 && self.shown.to == 0.0 {
            if self.cover == Cover::None {
                self.drop_photo();
            } else {
                self.take_photo();
            }
        }
        self.shown.to = to;
        if self.away && self.cover == Cover::Screen {
            self.pushes = 0;
            self.timer(TIMER_EDGE, 150);
        }
        self.dirty = true;
    }

    /// Takes the dock's windows off the screen, or back.
    fn conceal(&mut self, on: bool) {
        self.concealed = on;
        for window in [self.handles.touch, self.handles.show] {
            unsafe {
                let flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | if on { SWP_HIDEWINDOW } else { SWP_SHOWWINDOW };
                let _ = SetWindowPos(window, HWND_TOPMOST, 0, 0, 0, 0, flags);
            }
        }
    }

    /// The cursor is now here, or nowhere on the dock.
    pub fn point(&mut self, at: Option<(f32, f32)>) {
        let was = self.hover;
        self.cursor = at;
        if let (Some(drag), Some((x, y))) = (&mut self.drag, at) {
            let far = (x - drag.from.0).abs().max((y - drag.from.1).abs());
            if !drag.real && far > 7.0 * self.metrics.unit {
                drag.real = true;
                self.close_panel();
            }
        }
        if self.drag.as_ref().is_some_and(|d| d.real) {
            self.hover = None;
            self.wave_on.to = 0.0;
            self.reorder();
            self.dirty = true;
            return;
        }
        if at.is_some() && self.away {
            self.away = false;
            self.aim();
            self.timer(TIMER_LEAVE, 900);
        }
        self.hover = at.and_then(|(x, y)| self.spot(x, y));
        let on_item = matches!(self.hover, Some(Spot::Item(_)));
        if let (true, Some((x, _))) = (on_item, at) {
            // Coming from outside, the wave rises where the cursor is.
            if self.wave_on.at < 0.02 {
                self.wave_at.jump(x);
            }
            self.wave_at.to = x;
        }
        // An open panel keeps its icon large.
        let held = self.panel.as_ref().is_some_and(|p| p.owner != 0);
        self.wave_on.to = if on_item || held { 1.0 } else { 0.0 };
        if self.hover != was {
            self.hover_changed(was);
        }
        self.dirty |= at.is_some();
    }

    fn hover_changed(&mut self, _was: Option<Spot>) {
        self.stop_timer(TIMER_PREVIEW);
        self.stop_timer(TIMER_NOTE);
        for (glow, spot) in self.glow.iter_mut().zip([Spot::Tray, Spot::Quick, Spot::Clock]) {
            glow.to = if self.hover == Some(spot) { 1.0 } else { 0.0 };
        }
        self.note_on.to = 0.0;
        match self.hover {
            Some(Spot::Item(number)) => {
                self.stop_timer(TIMER_LEAVE);
                let open = self.item(number).and_then(|i| i.app()).is_some_and(|a| !a.windows.is_empty());
                match &self.panel {
                    // Previews follow the cursor along the dock at once.
                    Some(p) if p.kind == PanelKind::Previews && p.owner != number => {
                        if open {
                            self.timer(TIMER_PREVIEW, 70);
                        } else {
                            self.close_panel();
                        }
                    }
                    None if open => self.timer(TIMER_PREVIEW, 420),
                    _ => {}
                }
            }
            Some(Spot::Glass) | None => self.timer(TIMER_LEAVE, if self.panel.is_some() { 260 } else { 500 }),
            Some(_) => {
                self.timer(TIMER_NOTE, 350);
                self.timer(TIMER_LEAVE, 260);
            }
        }
        self.dirty = true;
    }

    /// The label above a part of the status area.
    fn make_note(&mut self, spot: Spot) {
        let s = &self.status;
        let text = match spot {
            Spot::Tray => "Show Windows taskbar".to_string(),
            Spot::Clock => status::full_date(),
            Spot::Quick => {
                let net = match s.net {
                    Net::Offline => "Offline",
                    Net::Wifi(_) => "Wi-Fi",
                    Net::Wired => "Ethernet",
                };
                let mut all = vec![net.to_string()];
                match s.volume {
                    Some(v) if v.muted => all.push("Muted".into()),
                    Some(v) => all.push(format!("Volume {}%", (v.level * 100.0).round())),
                    None => {}
                }
                if let Some(b) = s.battery {
                    all.push(format!("Battery {}%{}", b.percent, if b.charging { ", charging" } else { "" }));
                }
                all.join("  ·  ")
            }
            _ => return,
        };
        let u = self.metrics.unit;
        let font = Font { size: 13.0 * u, weight: 500, symbols: false };
        self.note = self.gfx.text(&text, font, 420.0 * u).ok().map(|p| (spot, p));
        self.note_on.to = 1.0;
        self.dirty = true;
    }

    fn down(&mut self, button: Button) {
        let Some(spot) = self.hover else { return };
        self.stop_timer(TIMER_PREVIEW);
        self.pressed = Some(spot);
        if button != Button::Left {
            return;
        }
        if let Spot::Item(number) = spot {
            let place = self.layout().1.iter().zip(&self.items).find(|(_, i)| i.number == number).map(|(p, _)| *p);
            let foot = self.metrics.glass_bottom() - PAD_BOTTOM * self.metrics.unit;
            if let Some(item) = self.items.iter_mut().find(|i| i.number == number) {
                item.press.to = 1.0;
                if let (Some(at), Some(p), Kind::App(_)) = (self.cursor, place, &item.kind) {
                    let middle = ((p.l + p.r) / 2.0, foot - self.metrics.icon * p.scale / 2.0);
                    self.drag = Some(Drag { number, grab: (middle.0 - at.0, middle.1 - at.1), from: at, real: false });
                }
            }
        }
        self.dirty = true;
    }

    fn up(&mut self, button: Button) {
        for item in &mut self.items {
            item.press.to = 0.0;
        }
        let pressed = self.pressed.take();
        self.dirty = true;
        if let Some(drag) = self.drag.take() {
            if drag.real {
                self.drop_item(drag);
                let at = self.cursor;
                self.point(at);
                return;
            }
        }
        if pressed.is_none() || pressed != self.hover {
            return;
        }
        match (button, self.hover) {
            (Button::Right, Some(spot)) => self.open_menu(spot),
            (Button::Middle, Some(Spot::Item(number))) => self.launch(number),
            (Button::Middle, Some(Spot::Quick)) => {
                if let Some(sound) = &self.sound {
                    sound.toggle_mute();
                }
            }
            (Button::Left, Some(spot)) => {
                let open = self.panel_kind();
                self.close_panel();
                self.note_on.to = 0.0;
                match spot {
                    Spot::Item(number) => match self.item(number).map(|i| &i.kind) {
                        Some(Kind::Start) => taskbar::press(&[VK_LWIN]),
                        Some(Kind::App(_)) => self.click_app(number),
                        _ => {}
                    },
                    // A second click only closes them.
                    Spot::Quick if matches!(open, Some(PanelKind::Control | PanelKind::Wifi)) => {}
                    Spot::Clock if open == Some(PanelKind::Column) => {}
                    Spot::Quick => self.open_control(),
                    Spot::Clock => self.open_column(),
                    Spot::Tray => {
                        self.peeking = true;
                        self.peeks = 0;
                        self.point(None);
                        self.aim();
                        taskbar::peek();
                        self.timer(TIMER_PEEK, 1500);
                    }
                    Spot::Glass => {}
                }
            }
            _ => {}
        }
    }

    fn wheel(&mut self, turns: f32) {
        if self.hover == Some(Spot::Quick) {
            if let Some(sound) = &self.sound {
                sound.change(turns * 0.02);
            }
            self.make_note(Spot::Quick);
        }
    }

    // -----------------------------------------------------------------------
    // Dragging.

    /// Makes room for the dragged item where the cursor is.
    fn reorder(&mut self) {
        let (Some(drag), Some((x, _))) = (&self.drag, self.cursor) else { return };
        let Some(from) = self.items.iter().position(|i| i.number == drag.number) else { return };
        let middle = x + drag.grab.0;
        let (_, rest, _) = self.rest();
        // Pinned apps stay left of the divider, the others right of it.
        let pinned = self.items[from].pinned();
        let mut to = from;
        for (i, (l, r)) in rest.iter().enumerate() {
            let same = self.items[i].app().is_some() && self.items[i].pinned() == pinned;
            if same && ((i < from && middle < (l + r) / 2.0 && i < to) || (i > from && middle > (l + r) / 2.0)) {
                to = i;
            }
        }
        if to == from {
            return;
        }
        let item = self.items.remove(from);
        self.items.insert(to, item);
        // Everything that jumped starts from where it was and glides over.
        let (_, now, _) = self.rest();
        let old = |number: u32| {
            // Position in the old order: undo the move.
            let i = self.items.iter().position(|i| i.number == number).unwrap_or(0);
            if i == to { from } else if from < to && i >= from && i < to { i + 1 } else if to < from && i > to && i <= from { i - 1 } else { i }
        };
        let moves: Vec<f32> = self.items.iter().enumerate().map(|(i, item)| rest[old(item.number)].0 - now[i].0).collect();
        for (item, by) in self.items.iter_mut().zip(moves) {
            item.shift.nudge(by);
        }
    }

    fn drop_item(&mut self, drag: Drag) {
        let up = self.cursor.map_or(0.0, |(_, y)| self.metrics.glass_bottom() - self.metrics.glass_height() - y);
        let Some((x, y)) = self.cursor else { return };
        let index = self.items.iter().position(|i| i.number == drag.number);
        if let Some(i) = index {
            // It glides from the hand to its place.
            let (_, rest, _) = self.rest();
            let by = x + drag.grab.0 - (rest[i].0 + rest[i].1) / 2.0;
            self.items[i].shift.jump(0.0);
            self.items[i].shift.nudge(by);
            let _ = y;
            // Pulled far away from the dock: no longer pinned.
            if up > self.metrics.icon * 1.2 && self.items[i].pinned() {
                self.unpin(drag.number);
                return;
            }
        }
        self.save_pins();
    }

    fn save_pins(&mut self) {
        self.settings.pins = self.items.iter().filter_map(|i| i.app()?.pin.clone()).collect();
        if self.post.is_some() {
            self.settings.save();
        }
    }

    fn pin(&mut self, number: u32) {
        let Some(from) = self.items.iter().position(|i| i.number == number) else { return };
        let Some(app) = self.items[from].app_mut() else { return };
        app.pin = Some(Pin { name: app.name.clone(), id: app.id.clone(), link: String::new() });
        let item = self.items.remove(from);
        let to = self.items.iter().position(Item::is_divider).unwrap_or(self.items.len());
        self.items.insert(to, item);
        self.save_pins();
        self.sync();
    }

    fn unpin(&mut self, number: u32) {
        let Some(from) = self.items.iter().position(|i| i.number == number) else { return };
        if let Some(app) = self.items[from].app_mut() {
            app.pin = None;
        }
        let item = self.items.remove(from);
        self.items.push(item);
        self.save_pins();
        self.sync();
    }

    // -----------------------------------------------------------------------
    // Panels.

    fn panel_kind(&self) -> Option<PanelKind> {
        self.panel.as_ref().map(|p| p.kind)
    }

    fn close_panel(&mut self) {
        let Some(panel) = self.panel.take() else { return };
        if panel.shown() {
            if unsafe { GetForegroundWindow() } == self.handles.panel && apps::exists(self.front) && !apps::is_minimized(self.front) {
                unsafe {
                    let _ = SetForegroundWindow(apps::hwnd(self.front));
                }
            }
            self.leaving = Some(panel);
        }
        if let Some(old) = &mut self.leaving {
            old.close();
        }
        self.stop_timer(TIMER_REFRESH);
        self.wave_on.to = if matches!(self.hover, Some(Spot::Item(_))) { 1.0 } else { 0.0 };
        self.dirty = true;
        if self.hides() {
            self.timer(TIMER_LEAVE, 500);
        }
    }

    /// Where a panel may be, for the item or part it belongs to.
    fn room(&self, kind: PanelKind, owner: u32) -> Room {
        let m = &self.metrics;
        let area = m.surface();
        let (x, y) = (area.x as f32, area.y as f32);
        let (glass, places, status) = self.layout();
        let edge = 8.0 * m.unit;
        let place = places.iter().zip(&self.items).find(|(_, i)| owner != 0 && i.number == owner).map(|(p, _)| *p);
        let grown = if owner != 0 { m.icon * m.gain + 2.0 * m.unit } else { 0.0 };
        let mut room = Room {
            left: x + edge,
            top: m.monitor.y as f32,
            right: x + area.w as f32 - edge,
            bottom: y + glass.t - grown - 9.0 * m.unit,
            center: x + match (kind, place) {
                (PanelKind::Control | PanelKind::Wifi, _) => status.quick.cx(),
                (_, Some(p)) => (p.l + p.r) / 2.0,
                _ => self.cursor.map_or(area.w as f32 / 2.0, |c| c.0),
            },
        };
        if kind == PanelKind::Column {
            room.right = (m.monitor.x + m.monitor.w) as f32 - 12.0 * m.unit;
            if x + glass.r < room.right - (pages::COLUMN + 20.0) * m.unit {
                room.bottom = m.ground as f32; // the dock is not in the way
            }
        }
        room
    }

    /// Opens a panel as soon as there is a photograph of what lies behind it.
    fn open_panel(&mut self, kind: PanelKind, owner: u32, page: Result<Page>) {
        let (Some(post), Ok(page)) = (self.post.clone(), page) else { return };
        let room = self.room(kind, owner);
        if let Some(old) = self.panel.take().filter(Panel::shown) {
            self.leaving = Some(old); // stays until the new one can take its place
        }
        let panel = Panel::new(self.handles.panel, kind, owner, page, self.metrics.unit, self.dark, room);
        self.photos += 1;
        let (id, blur, area, m) = (self.photos, 13.0 * self.metrics.unit, panel.area(), self.metrics.monitor);
        let (l, t) = (area.x.max(m.x), area.y.max(m.y));
        let (r, b) = ((area.x + area.w).min(m.x + m.w), (area.y + area.h).min(m.y + m.h));
        let area = Area { x: l, y: t, w: (r - l).max(2), h: (b - t).max(2) };
        let without = self.leaving.is_some().then_some(self.handles.panel.0 as isize);
        beside(move || post.send(Event::Photo(id, scene::capture(area, blur, without))));
        self.panel = Some(panel);
        self.note_on.to = 0.0;
        self.dirty = true;
    }

    fn show_panel(&mut self, strip: Strip) {
        let Some(panel) = &mut self.panel else { return };
        if panel.shown() {
            return;
        }
        if let Some(old) = &mut self.leaving {
            old.hand_over = true;
        }
        self.leaving = None;
        if !panel.show(&self.gfx, strip) {
            self.panel = None;
            unsafe {
                let _ = ShowWindow(self.handles.panel, SW_HIDE);
            }
        }
        self.dirty = true;
    }

    fn open_previews(&mut self, number: u32) {
        let windows = self.item(number).and_then(|i| i.app()).map(|a| a.windows.clone()).unwrap_or_default();
        if windows.is_empty() || self.handles.panel.is_invalid() {
            return;
        }
        let sizes: Vec<_> = windows.iter().map(|w| (*w, apps::picture_size(self.handles.panel, *w))).collect();
        let room = self.room(PanelKind::Previews, number);
        let kit = Kit::new(&self.gfx, self.metrics.unit, self.dark, &mut self.texts);
        let page = pages::previews(kit, &sizes, room.right - room.left);
        self.open_panel(PanelKind::Previews, number, page);
    }

    fn open_menu(&mut self, spot: Spot) {
        let number = if let Spot::Item(n) = spot { n } else { 0 };
        let rows = self.menu_rows(number);
        let kit = Kit::new(&self.gfx, self.metrics.unit, self.dark, &mut self.texts);
        let page = pages::menu(kit, &rows);
        let owner = if self.items.iter().any(|i| i.number == number && i.app().is_some()) { number } else { 0 };
        self.open_panel(PanelKind::Menu, owner, page);
    }

    pub fn menu_rows(&self, number: u32) -> Vec<Row> {
        let mut rows = Vec::new();
        if let Some(app) = self.items.iter().find(|i| i.number == number).and_then(Item::app) {
            for window in app.windows.iter().take(8) {
                rows.push(Row::Item(apps::title(*window), Action::Show(*window)));
            }
            if !rows.is_empty() {
                rows.push(Row::Line);
            }
            rows.push(Row::Item(if app.windows.is_empty() { "Open" } else { "New window" }.into(), Action::Open(number)));
            rows.push(if app.pin.is_some() {
                Row::Item("Remove from Dock".into(), Action::Unpin(number))
            } else {
                Row::Item("Keep in Dock".into(), Action::Pin(number))
            });
            match app.windows.as_slice() {
                [] => {}
                [only] => rows.push(Row::Item("Close".into(), Action::Close(*only))),
                _ => rows.push(Row::Item("Close all windows".into(), Action::CloseAll(number))),
            }
            return rows;
        }
        let s = &self.settings;
        let choice = |names: [&'static str; 3], action: fn(usize) -> Action| names.into_iter().enumerate().map(|(i, n)| (n, action(i))).collect();
        vec![
            Row::Choice("Size".into(), choice(["Small", "Medium", "Large"], Action::Size), s.size),
            Row::Choice("Magnify".into(), choice(["Off", "Some", "Full"], Action::Magnify), s.magnify),
            Row::Choice("Hide".into(), choice(["Never", "Full screen", "Always"], Action::Hide), s.hide),
            Row::Line,
            Row::Switch("Mac-style icons".into(), s.tiles, Action::Tiles),
            Row::Switch("Genie effect".into(), s.genie, Action::Genie),
            Row::Switch("Replace Windows taskbar".into(), s.replace, Action::Replace),
            Row::Switch("Start with Windows".into(), settings::starts_with_windows(), Action::Startup),
            Row::Line,
            Row::Item("Quit Glass Dock".into(), Action::Quit),
        ]
    }

    /// The page of a panel that shows changing things.
    fn live_page(&mut self, kind: PanelKind) -> Result<Page> {
        let c = &mut self.controls;
        (c.net, c.volume, c.battery) = (self.status.net, self.status.volume, self.status.battery);
        let kit = Kit::new(&self.gfx, self.metrics.unit, self.dark, &mut self.texts);
        match kind {
            PanelKind::Wifi => pages::wifi(kit, &self.controls),
            PanelKind::Column => pages::column(kit, &self.inbox, status::today()),
            _ => pages::control(kit, &self.controls),
        }
    }

    /// Shows what has changed in the Control Centre or the column.
    fn refresh_panel(&mut self) {
        let Some(kind @ (PanelKind::Control | PanelKind::Wifi | PanelKind::Column)) = self.panel_kind() else { return };
        let page = self.live_page(kind);
        if let (Some(panel), Ok(page)) = (&mut self.panel, page) {
            panel.set_theme(self.dark);
            panel.set_page(page);
        }
    }

    fn open_control(&mut self) {
        if let Some(post) = self.post.clone() {
            beside(move || post.send(Event::Brightness(system::brightness())));
        }
        self.fetch_radios(0);
        self.fetch_media();
        let page = self.live_page(PanelKind::Control);
        self.open_panel(PanelKind::Control, 0, page);
        self.timer(TIMER_REFRESH, 1200);
    }

    fn open_column(&mut self) {
        self.inbox.month = 0;
        self.fetch_notes();
        let page = self.live_page(PanelKind::Column);
        self.open_panel(PanelKind::Column, 0, page);
        self.timer(TIMER_REFRESH, 4000);
    }

    /// Switches between the Control Centre and its list of networks.
    fn turn_page(&mut self, kind: PanelKind) {
        if let Some(panel) = &mut self.panel {
            panel.kind = kind;
            self.refresh_panel();
        }
    }

    fn fetch_radios(&self, wait: u64) {
        let Some(post) = self.post.clone() else { return };
        beside_waiting(move || {
            std::thread::sleep(std::time::Duration::from_millis(wait));
            post.send(Event::Radios(system::radios(), system::network_name()));
        });
    }

    fn fetch_networks(&self) {
        let Some(post) = self.post.clone() else { return };
        beside_waiting(move || {
            let now = system::networks(false);
            let listed = matches!(now, system::Networks::List(_));
            post.send(Event::Networks(now));
            if listed {
                post.send(Event::Networks(system::networks(true)));
            }
        });
    }

    fn fetch_media(&self) {
        let Some(post) = self.post.clone() else { return };
        let before = self.controls.media.clone();
        beside_waiting(move || post.send(Event::Media(system::media(before))));
    }

    fn fetch_notes(&self) {
        let Some(post) = self.post.clone() else { return };
        let tiles = self.settings.tiles;
        beside_waiting(move || {
            let mut list = notes::read();
            for note in list.iter_mut().flatten().filter(|_| tiles) {
                note.icon = note.icon.take().map(|i| icons::tile(&i));
            }
            post.send(Event::Notes(list));
        });
    }

    fn follow_slider(&mut self) {
        if let Some((which, value)) = self.panel.as_ref().and_then(Panel::slide) {
            self.slide(which, value);
        }
    }

    fn slide(&mut self, which: Slider, value: f32) {
        let value = value.clamp(0.0, 1.0);
        match which {
            Slider::Volume => {
                if let Some(sound) = &self.sound {
                    sound.set(value);
                }
                self.status.volume = Some(Volume { level: value, muted: value < 0.005 });
                self.new_art();
            }
            Slider::Brightness => {
                let percent = (value * 100.0).round() as u8;
                self.controls.brightness = Some(percent);
                self.brightness.0 = Some(percent);
                self.set_brightness();
            }
        }
        self.refresh_panel();
    }

    /// Sets the latest brightness asked for. The screen needs a moment for each
    /// step, so steps in between are left out.
    fn set_brightness(&mut self) {
        if self.brightness.1 {
            return;
        }
        if let (Some(percent), Some(post)) = (self.brightness.0.take(), self.post.clone()) {
            self.brightness.1 = true;
            beside(move || {
                system::set_brightness(percent);
                post.send(Event::BrightnessSet);
            });
        }
    }

    fn act(&mut self, action: Action) {
        let changes_look = matches!(action, Action::Size(_) | Action::Magnify(_) | Action::Hide(_) | Action::Tiles | Action::Replace | Action::Genie | Action::Startup);
        match action {
            Action::Nothing | Action::Slide(_) => return,
            Action::Show(window) => {
                self.close_panel();
                apps::show(window);
            }
            Action::Close(window) => {
                apps::close(window);
                if self.panel.as_ref().is_some_and(Panel::is_menu) {
                    self.close_panel();
                }
            }
            Action::CloseAll(number) => {
                for window in self.item(number).and_then(|i| i.app()).map(|a| a.windows.clone()).unwrap_or_default() {
                    apps::close(window);
                }
                self.close_panel();
            }
            Action::Open(number) => {
                self.close_panel();
                self.launch(number);
            }
            Action::Pin(number) => {
                self.close_panel();
                self.pin(number);
            }
            Action::Unpin(number) => {
                self.close_panel();
                self.unpin(number);
            }
            Action::Size(n) => self.settings.size = n,
            Action::Magnify(n) => self.settings.magnify = n,
            Action::Hide(n) => {
                self.settings.hide = n;
                self.away = false;
                self.shown.to = 1.0;
            }
            Action::Tiles => {
                self.settings.tiles ^= true;
                let all: Vec<_> = self.items.iter().filter_map(|i| Some((i.number, i.app()?.windows.first().copied()))).collect();
                for (number, window) in all {
                    self.fetch(number, window);
                }
            }
            Action::Replace => self.settings.replace ^= true,
            Action::Genie => self.settings.genie ^= true,
            Action::Startup => settings::set_start_with_windows(!settings::starts_with_windows()),
            Action::Quit => self.quit = true,

            Action::Radio(kind) => {
                let radios = &mut self.controls.radios;
                let state = if kind == RadioKind::Wifi { &mut radios.wifi } else { &mut radios.bluetooth };
                let Some(on) = state.as_mut() else { return };
                *on = !*on;
                let on = *on;
                if kind == RadioKind::Wifi {
                    self.controls.networks = system::Networks::Unknown;
                }
                if let Some(post) = self.post.clone() {
                    beside_waiting(move || {
                        system::set_radio(kind, on);
                        std::thread::sleep(std::time::Duration::from_millis(700));
                        post.send(Event::Radios(system::radios(), system::network_name()));
                        if kind == RadioKind::Wifi && on {
                            post.send(Event::Networks(system::networks(true)));
                        }
                    });
                }
                self.refresh_panel();
            }
            Action::Networks => {
                self.turn_page(PanelKind::Wifi);
                self.fetch_networks();
            }
            Action::Back => self.turn_page(PanelKind::Control),
            Action::Join(i) => {
                let system::Networks::List(all) = &self.controls.networks else { return };
                let (Some(network), Some(post)) = (all.get(i).cloned(), self.post.clone()) else { return };
                beside_waiting(move || {
                    system::join(&network.name);
                    std::thread::sleep(std::time::Duration::from_secs(4));
                    post.send(Event::Radios(system::radios(), system::network_name()));
                    post.send(Event::Networks(system::networks(false)));
                });
            }
            Action::DarkMode => {
                self.dark = !self.dark;
                let on = self.dark;
                beside(move || system::set_dark_mode(on));
                self.refresh_panel();
            }
            Action::Screenshot => {
                self.close_panel();
                beside(|| {
                    // The panel should not be on it.
                    std::thread::sleep(std::time::Duration::from_millis(350));
                    apps::open("ms-screenclip:");
                });
            }
            Action::Lock => {
                self.close_panel();
                unsafe {
                    let _ = windows::Win32::System::Shutdown::LockWorkStation();
                }
            }
            Action::Media(key) => {
                if let (Some(media), system::MediaKey::PlayPause) = (&mut self.controls.media, key) {
                    media.playing ^= true;
                }
                let (post, before) = (self.post.clone(), self.controls.media.clone());
                beside_waiting(move || {
                    system::media_key(key);
                    std::thread::sleep(std::time::Duration::from_millis(400));
                    if let Some(post) = post {
                        post.send(Event::Media(system::media(before)));
                    }
                });
                self.refresh_panel();
            }
            Action::Uri(uri) => {
                self.close_panel();
                beside(move || {
                    apps::open(uri);
                });
            }
            Action::QuickSettings => {
                self.close_panel();
                taskbar::press(&[VK_LWIN, VK_A]);
            }
            Action::NotificationCenter => {
                self.close_panel();
                taskbar::press(&[VK_LWIN, VK_N]);
            }
            Action::OpenNote(i) => {
                let Some(note) = self.inbox.notes.as_ref().and_then(|n| n.get(i)) else { return };
                let app = format!(r"shell:AppsFolder\{}", note.model);
                self.remove_notes(i..i + 1);
                self.close_panel();
                beside(move || {
                    apps::open(&app);
                });
            }
            Action::RemoveNote(i) => self.remove_notes(i..i + 1),
            Action::RemoveNotes => {
                let all = self.inbox.notes.as_ref().map_or(0, Vec::len);
                self.remove_notes(0..all);
            }
            Action::Month(n) => {
                self.inbox.month = n.clamp(-1200, 1200);
                self.refresh_panel();
            }
        }
        if changes_look {
            self.settings.save();
            self.close_panel();
            self.arrange();
        }
    }

    fn remove_notes(&mut self, which: std::ops::Range<usize>) {
        let Some(notes) = self.inbox.notes.as_mut().filter(|n| n.len() >= which.end) else { return };
        let ids: Vec<u32> = notes.drain(which.clone()).map(|n| n.id).collect();
        self.inbox.icons.drain(which);
        beside_waiting(move || notes::remove(&ids));
        self.refresh_panel();
    }

    // -----------------------------------------------------------------------
    // Drawing.

    /// Whether something still moves. If not, the dock sleeps.
    pub fn moving(&self) -> bool {
        self.dirty || self.stirring()
    }

    fn stirring(&self) -> bool {
        self.fade < 1.0
            || self.genie.is_some()
            || self.panel.as_ref().is_some_and(Panel::moving)
            || self.leaving.as_ref().is_some_and(|p| p.moving() || p.gone())
            || [&self.wave_at, &self.wave_on, &self.shown, &self.note_on, &self.ink].iter().any(|s| s.moving())
            || self.glow.iter().any(Spring::moving)
            || self.items.iter().any(|i| {
                i.hop.is_some() || [&i.room, &i.shift, &i.press, &i.dot, &i.tag].iter().any(|s| s.moving())
            })
    }

    /// Moves everything on by `dt` seconds.
    pub fn step(&mut self, dt: f32) {
        self.clock += dt;
        self.dirty = false;
        let clock = self.clock;
        self.wave_at.step(dt, 0.05);
        self.wave_on.step(dt, 0.001);
        self.shown.step(dt, 0.001);
        self.note_on.step(dt, 0.004);
        for glow in self.glow.iter_mut() {
            glow.step(dt, 0.004);
        }
        let calm = self.panel.is_none() && self.drag.is_none();
        let hover = self.hover;
        for item in &mut self.items {
            item.tag.to = if calm && hover == Some(Spot::Item(item.number)) { 1.0 } else { 0.0 };
            item.room.step(dt, 0.002);
            item.shift.step(dt, 0.1);
            item.press.step(dt, 0.004);
            item.dot.step(dt, 0.004);
            item.tag.step(dt, 0.004);
            if let Some(hop) = &mut item.hop {
                let t = clock - hop.since;
                if hop.stop.is_none() && t > PATIENCE {
                    hop.stop = Some(t);
                }
                if bounce(t, hop.stop.unwrap_or(f32::MAX)).is_none() {
                    item.hop = None;
                }
            }
        }
        self.items.retain(|i| !(i.leaving() && !i.room.moving()));
        if self.fade < 1.0 {
            self.fade = (self.fade + dt / 0.45).min(1.0);
            if self.fade == 1.0 {
                self.before = None;
            }
        }
        // Dark glass with white text, unless the wallpaper is bright. Two limits,
        // so that it does not flicker between both.
        let limit = if self.ink.to > 0.5 { 0.56 } else { 0.62 };
        self.ink.to = if self.light() > limit { 1.0 } else { 0.0 };
        if self.behind.is_some() && self.ink.at == 0.0 && self.clock < 1.0 {
            self.ink.jump(self.ink.to);
        }
        self.ink.step(dt, 0.004);
    }

    /// One image: move, draw, show.
    pub fn frame(&mut self, dt: f32) {
        self.step(dt);
        self.update_touch();
        let mut ok = true;
        for panel in [&mut self.leaving, &mut self.panel].into_iter().flatten() {
            if panel.moving() {
                ok &= panel.frame(&self.gfx, dt);
            }
        }
        if self.leaving.as_ref().is_some_and(Panel::gone) {
            self.leaving = None;
        }
        if let Some(surface) = &self.surface {
            self.draw(surface.target(), false);
            ok &= surface.present();
        }
        if self.cover == Cover::Screen && self.away && !self.shown.moving() && !self.concealed {
            self.conceal(true);
        }
        if let Some(genie) = &mut self.genie {
            if !genie.frame(&self.gfx, dt) {
                self.genie = None;
            }
        }
        self.broken |= !ok;
    }

    /// Draws the dock. With `scenery`, also the wallpaper behind it.
    pub fn draw(&self, target: &Target, scenery: bool) {
        let m = self.metrics;
        let u = m.unit;
        let mut f = self.gfx.frame(target, u);
        let Some(behind) = &self.behind else { return };
        let back = &behind.back;
        if scenery {
            f.sprite(Rect::new(back.at.0, back.at.1, back.clean.w, back.clean.h), &back.clean, &SpriteLook::default());
        }
        let hide = (1.0 - self.shown.at) * (m.glass_height() + (MARGIN + 30.0) * u);
        if self.shown.at <= 0.001 && !self.shown.moving() {
            return;
        }
        f.lift = hide;

        let (glass, places, status) = self.layout();
        let light = self.ink.at.clamp(0.0, 1.0);
        let mix = |a: f32, b: f32| a + (b - a) * light;
        // Over an app the glass is a little stronger, as text can lie behind it.
        let strong = if behind.photo { 0.20 } else { 0.0 };
        let look = GlassLook {
            radius: m.glass_height() * 0.36,
            opacity: 1.0,
            tint: [mix(0.05, 1.0), mix(0.06, 1.0), mix(0.08, 1.0), mix(0.24, 0.30) + strong],
            rim: 1.0,
            shadow: 0.30,
            glow: self.cursor.map_or((0.0, 0.0, 0.0), |(x, y)| (x, y, 0.8)),
        };
        if let Some(old) = &self.before {
            f.glass(glass, &look, &old.back);
            f.glass(glass, &GlassLook { opacity: smooth(self.fade), shadow: 0.0, ..look }, back);
        } else {
            f.glass(glass, &look, back);
        }

        let ink = ink(self.ink.at);
        let line = Rect::around((status.l + STATUS_GAP * 0.45 * u).round(), glass.cy(), u.max(1.0), glass.h() * 0.52);
        f.plain(line, 0.5 * u, alpha(ink, 0.24), 0.0);
        self.draw_status(&f, &status);
        let foot = glass.b - PAD_BOTTOM * u;
        let (squeeze, ..) = self.rest();
        let dragged = self.drag.as_ref().filter(|d| d.real).map(|d| d.number);
        for (item, p) in self.items.iter().zip(&places) {
            if Some(item.number) != dragged {
                self.draw_item(&f, item, p, foot, squeeze, ink);
            }
        }
        if let (Some(drag), Some((x, y))) = (self.drag.as_ref().filter(|d| d.real), self.cursor) {
            if let Some(icon) = self.items.iter().find(|i| i.number == drag.number).and_then(|i| i.icon.as_ref()) {
                let size = m.icon * 1.12;
                // Above this height, letting go removes it from the dock.
                let high = glass.t - y > m.icon * 1.2;
                let opacity = if high { 0.55 } else { 1.0 };
                let on = Rect::around(x + drag.grab.0, y + drag.grab.1, size, size);
                f.sprite(on, icon, &SpriteLook { shadow: 0.45, opacity, ..Default::default() });
            }
        }
        for (item, p) in self.items.iter().zip(&places) {
            if let (Some(label), true) = (&item.label, item.tag.at > 0.004) {
                let top = foot - m.icon * p.scale;
                self.draw_label(&f, (p.l + p.r) / 2.0, top - 10.0 * u, label, item.tag.at);
            }
        }
        if let (Some((spot, picture)), true) = (&self.note, self.note_on.at > 0.004) {
            let over = match spot {
                Spot::Tray => status.tray,
                Spot::Clock => status.clock,
                _ => status.quick,
            };
            self.draw_label(&f, over.cx(), glass.t - 10.0 * u, picture, self.note_on.at);
        }
    }

    fn draw_item(&self, f: &Frame, item: &Item, p: &Place, foot: f32, squeeze: f32, ink: Color) {
        let m = &self.metrics;
        let u = m.unit;
        let room = item.room.at.clamp(0.0, 1.2);
        let middle = (p.l + p.r) / 2.0 + item.shift.at;
        if item.is_divider() {
            let h = m.icon * 0.72 * room;
            let line = Rect::around(middle.round(), foot - m.icon / 2.0, (1.0 * u).max(1.0), h);
            f.plain(line, 0.5 * u, alpha(ink, 0.24 * room), 0.0);
            return;
        }
        let press = item.press.at.clamp(0.0, 1.0);
        let size = m.icon * p.scale * squeeze * room * (1.0 - 0.06 * press);
        let hop = item.hop.as_ref().and_then(|h| bounce(self.clock - h.since, h.stop.unwrap_or(f32::MAX))).unwrap_or(0.0);
        let base = foot - hop * m.icon * HOP_HEIGHT;
        if let Some(icon) = &item.icon {
            let on = Rect::new(middle - size / 2.0, base - size, size, size);
            let look = SpriteLook { opacity: room.min(1.0), bright: 1.0 - 0.32 * press, shadow: 0.32, ..Default::default() };
            f.sprite(on, icon, &look);
        }
        let dot = item.dot.at.max(0.0);
        if dot > 0.01 {
            let small = 3.4 * u * dot.min(1.0);
            let wide = small + (dot - 1.0).clamp(0.0, 1.2) * 9.0 * u;
            f.plain(Rect::around(middle, foot + 4.6 * u, wide, small), small, alpha(ink, 0.55 + 0.35 * (dot - 1.0).clamp(0.0, 1.0)), 0.0);
        }
    }

    fn draw_label(&self, f: &Frame, middle: f32, bottom: f32, label: &Picture, on: f32) {
        let u = self.metrics.unit;
        let (w, h) = (label.w + 22.0 * u, label.h + 10.0 * u);
        let edge = 6.0 * u;
        let x = (middle - w / 2.0).clamp(edge, (self.metrics.monitor.w as f32 - w - edge).max(edge));
        let y = bottom - h + (1.0 - on) * 5.0 * u;
        let area = Rect::new(x, y, w, h).snapped();
        let on = on.clamp(0.0, 1.0);
        f.plain(area, 8.0 * u, [0.11, 0.11, 0.13, 0.90 * on], 0.16 * on);
        f.text(area.cx() - label.w / 2.0, area.cy() - label.h / 2.0, label, [1.0, 1.0, 1.0, 0.96 * on]);
    }

    fn draw_status(&self, f: &Frame, at: &StatusPlaces) {
        let Some(art) = &self.art else { return };
        let u = self.metrics.unit * art.scale;
        let ink = ink(self.ink.at);
        for (area, glow) in [at.tray, at.quick, at.clock].into_iter().zip(&self.glow) {
            if glow.at > 0.004 {
                f.plain(area, 11.0 * u, alpha(ink, 0.13 * glow.at), 0.0);
            }
        }
        let y = at.quick.cy();
        let put = |x: f32, p: &Picture, color: Color| {
            f.text(x, y - p.h / 2.0, p, color);
            x + p.w
        };
        if at.tray.w() > 0.0 {
            put(at.tray.cx() - art.tray.w / 2.0, &art.tray, alpha(ink, 0.85));
        }
        if let Some(bars) = &art.bars {
            put(at.quick.l + 8.0 * u, bars, alpha(ink, 0.32));
        }
        let x = put(at.quick.l + 8.0 * u, &art.net, ink);
        let x = put(x + 7.0 * u, &art.volume, ink);
        if let (Some(battery), Some(percent), Some(state)) = (&art.battery, &art.percent, self.status.battery) {
            let color = if state.percent <= 15 && !state.charging { [1.0, 0.33, 0.30, 1.0] } else { ink };
            let x = put(x + 7.0 * u, battery, color);
            put(x + 3.0 * u, percent, ink);
        }
        let gap = -1.0 * u; // the fonts have room of their own
        let height = art.time.h + art.date.h + gap;
        let top = at.clock.cy() - height / 2.0;
        f.text(at.clock.cx() - art.time.w / 2.0, top, &art.time, ink);
        f.text(at.clock.cx() - art.date.w / 2.0, top + art.time.h + gap, &art.date, alpha(ink, 0.78));
    }

    // -----------------------------------------------------------------------
    // For the preview picture and measurements.

    pub fn gfx(&self) -> &Gfx {
        &self.gfx
    }

    /// Fills in made-up status values.
    pub fn pretend(&mut self) {
        self.status = StatusState {
            net: Net::Wifi(4),
            volume: Some(Volume { level: 0.6, muted: false }),
            battery: Some(Battery { percent: 82, charging: false }),
            time: ("9:41".into(), "Tue 9 Jun".into()),
        };
        self.new_art();
        self.shown.jump(1.0);
    }

    /// A panel that is open already, for the preview picture.
    pub fn pretend_panel(&mut self, kind: PanelKind, owner: u32, strip: Strip, hot: Option<Action>) -> Result<Panel> {
        let page = if kind == PanelKind::Menu {
            let rows = self.menu_rows(owner);
            pages::menu(Kit::new(&self.gfx, self.metrics.unit, self.dark, &mut self.texts), &rows)?
        } else {
            self.live_page(kind)?
        };
        let room = self.room(kind, owner);
        let mut panel = Panel::new(self.handles.panel, kind, owner, page, self.metrics.unit, self.dark, room);
        panel.pretend(&self.gfx, strip, hot);
        Ok(panel)
    }

    /// Numbers and names of all items.
    pub fn list(&self) -> Vec<(u32, String, Vec<String>)> {
        self.items.iter().filter_map(|i| {
            let app = i.app()?;
            Some((i.number, app.name.clone(), places(app)))
        }).collect()
    }

    /// Middle of an item on the surface.
    pub fn middle_of(&self, number: u32) -> Option<(f32, f32)> {
        let (glass, places, _) = self.layout();
        let i = self.items.iter().position(|i| i.number == number)?;
        Some(((places[i].l + places[i].r) / 2.0, glass.cy()))
    }
}

fn places(app: &App) -> Vec<String> {
    app.pin.as_ref().map_or_else(|| app.id.places(), Pin::places)
}

fn ink(light: f32) -> Color {
    let v = 1.0 - 0.93 * light.clamp(0.0, 1.0);
    [v, v, v, 0.96]
}

/// The main screen and how much it is scaled.
pub fn primary_monitor() -> Option<(f32, Area)> {
    use windows::Win32::Foundation::POINT;
    use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MonitorFromPoint, MONITORINFO, MONITOR_DEFAULTTOPRIMARY};
    use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
    unsafe {
        let monitor = MonitorFromPoint(POINT::default(), MONITOR_DEFAULTTOPRIMARY);
        let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        if !GetMonitorInfoW(monitor, &mut info).as_bool() {
            return None;
        }
        let (mut dpi, mut same) = (96, 96);
        let _ = GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi, &mut same);
        Some((dpi as f32 / 96.0, Area::from(info.rcMonitor)))
    }
}

/// Makes a window take clicks only in these areas.
fn touch_only(window: HWND, areas: &[Area]) {
    use windows::Win32::Graphics::Gdi::{CombineRgn, CreateRectRgn, DeleteObject, SetWindowRgn, RGN_OR};
    unsafe {
        let all = CreateRectRgn(0, 0, 0, 0);
        for a in areas {
            let one = CreateRectRgn(a.x, a.y, a.x + a.w, a.y + a.h);
            CombineRgn(all, all, one, RGN_OR);
            let _ = DeleteObject(one);
        }
        SetWindowRgn(window, all, false); // Windows owns the region from here on
    }
}

/// Four panes of light, on a tile like an app icon.
fn start_icon(gfx: &Gfx) -> Result<Picture> {
    tile(gfx, [[0.23, 0.60, 1.0, 1.0], [0.06, 0.33, 0.93, 1.0]], true)
}

/// For apps whose icon cannot be read.
fn blank_icon(gfx: &Gfx) -> Result<Picture> {
    tile(gfx, [[0.62, 0.65, 0.70, 1.0], [0.42, 0.45, 0.50, 1.0]], false)
}

fn tile(gfx: &Gfx, colors: [Color; 2], panes: bool) -> Result<Picture> {
    use windows::Win32::Graphics::Direct2D::Common::*;
    use windows::Win32::Graphics::Direct2D::*;
    const S: f32 = 256.0;
    let color = |c: Color| D2D1_COLOR_F { r: c[0], g: c[1], b: c[2], a: c[3] };
    gfx.paint(S as u32, S as u32, true, |d| unsafe {
        let stops = [
            D2D1_GRADIENT_STOP { position: 0.0, color: color(colors[0]) },
            D2D1_GRADIENT_STOP { position: 1.0, color: color(colors[1]) },
        ];
        let base: ID2D1RenderTarget = windows::core::Interface::cast(d)?;
        let stops = base.CreateGradientStopCollection(&stops, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP)?;
        let line = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
            startPoint: D2D_POINT_2F { x: 60.0, y: 0.0 },
            endPoint: D2D_POINT_2F { x: 196.0, y: S },
        };
        let brush = base.CreateLinearGradientBrush(&line, None, &stops)?;
        let round = |l: f32, t: f32, s: f32, r: f32| D2D1_ROUNDED_RECT {
            rect: D2D_RECT_F { left: l, top: t, right: l + s, bottom: t + s },
            radiusX: r,
            radiusY: r,
        };
        d.FillRoundedRectangle(&round(4.0, 4.0, S - 8.0, 58.0), &brush);
        if panes {
            for (i, a) in [1.0, 0.86, 0.86, 0.72].into_iter().enumerate() {
                let white = d.CreateSolidColorBrush(&color([1.0, 1.0, 1.0, a]), None)?;
                let (x, y) = ((i % 2) as f32, (i / 2) as f32);
                d.FillRoundedRectangle(&round(66.0 + x * 66.0, 66.0 + y * 66.0, 58.0, 14.0), &white);
            }
        }
        Ok(())
    })
}
