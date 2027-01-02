//! The dock: what is on it, where it goes, how it reacts and how it is drawn.
//! It also passes events on to the menu bar and the Start menu (dock/top.rs), to
//! the clock on the desktop (dock/desk.rs), and to the settings window (dock/app.rs).
//!
//! Each screen has a dock of its own; dock/all.rs keeps them together. The one on the
//! main screen also does what is only needed once: it has the clock and the
//! settings, loads the icons, and hides the Windows taskbar.

use crate::app::AppWindow;
use crate::apps::{self, AppId, Pin, Window, Windows};
use crate::art;
use crate::bar::{Bar, Part, Status};
use crate::clock::Clock;
use crate::genie::Genie;
use crate::gfx::*;
use crate::icons::{self, Icon};
use crate::menus::{self, Front};
use crate::motion::*;
use crate::notes;
use crate::pages::{self, Controls, Inbox, Row};
use crate::panel::{Panel, PanelKind, Room};
use crate::pictures::{self, Own, Place};
use crate::prefs::Section;
use crate::scene;
use crate::screens::{self, Screen};
use crate::settings::{self, Number, Settings, Switch};
use crate::start::{self, StartMenu};
use crate::status::{self, Battery, Net, Sound, Volume};
use crate::system::{self, Kind as RadioKind};
use crate::taskbar::{self, Cover, Peek};
use crate::ui::{glass_color, Action, ACCENTS, Kit, Look, Page, Slider, Texts, Theme};
use crate::user;
use crate::version;
use crate::wallpaper::{self, Area, Loaded, Strip, Wanted};
use crate::work::{beside, beside_waiting, Button, Event, From, Key, Post};
use std::collections::HashSet;
use std::path::PathBuf;
use std::rc::Rc;
use windows::core::Result;
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

mod all;
mod app;
mod desk;
mod top;

pub use all::{Docks, Maker};

// All lengths are in units: 1/96 inch, multiplied by the screen's scaling.
/// Half the width of the wave, in icons.
const REACH: f32 = 2.7;
const PAD_X: f32 = 5.0;
const PAD_TOP: f32 = 6.0;
const PAD_BOTTOM: f32 = 9.0;
/// Left and right of a dock that is as wide as the screen.
const MARGIN: f32 = 6.0;
/// Free space between the dock and maximised windows.
const HEADROOM: f32 = 6.0;
const DIVIDER: f32 = 13.0;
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
const TIMER_WIN: usize = 8;
const TIMER_EDGE: usize = 9;
const TIMER_REFRESH: usize = 10;
const TIMER_TRASH: usize = 11;
const TIMER_BAR: usize = 12;
const TIMER_APPS: usize = 13;
const TIMER_DESK: usize = 14;
const TIMER_SCREENS: usize = 15;
const TIMER_REVEAL: usize = 16;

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
    /// Opens the Start menu.
    Start,
    /// Between the pinned apps and the others that are open.
    Divider,
    App(App),
    /// Between the apps and the Trash.
    Tail,
    Trash,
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
    pub gap: f32,
    /// Between the dock and the edge of the screen.
    pub lift: f32,
    /// How round its corners are.
    pub corner: f32,
    /// The unit of the menu bar, which has a size of its own.
    pub bar: f32,
    /// The menu bar is always there, so nothing else may lie on its place.
    pub topped: bool,
    /// There is space for the largest icons. While a slider changes their size, the
    /// surface then stays as it is.
    pub roomy: bool,
}

impl Metrics {
    pub fn new(unit: f32, monitor: Area, ground: i32, settings: &Settings) -> Metrics {
        let number = |which| settings.get(which) as f32;
        let icon = (number(Number::Icon) * unit).round();
        Metrics {
            unit,
            monitor,
            ground,
            icon,
            lift: number(Number::Lift) * unit,
            corner: (icon + (PAD_TOP + PAD_BOTTOM) * unit) * (number(Number::Corners) / 100.0).max(0.03),
            bar: unit * number(Number::BarSize) / 100.0,
            topped: settings.get(Number::BarShow) == 0,
            gain: number(Number::Magnify) / 100.0,
            gap: number(Number::Gap) * unit,
            roomy: false,
        }
    }
    /// The width of an icon with the space around it.
    fn slot(&self) -> f32 {
        self.icon + self.gap
    }
    fn glass_height(&self) -> f32 {
        self.icon + (PAD_TOP + PAD_BOTTOM) * self.unit
    }
    /// What the dock takes from the screen.
    pub fn reserved(&self) -> i32 {
        (self.glass_height() + self.lift + HEADROOM * self.unit).round() as i32
    }
    /// The drawing surface also holds enlarged and hopping icons, and labels.
    pub fn height(&self) -> i32 {
        let most = |which: Number| which.range().1 as f32;
        let (icon, gain) = if self.roomy { (most(Number::Icon) * self.unit, most(Number::Magnify) / 100.0) } else { (self.icon, self.gain) };
        let lift = if self.roomy { most(Number::Lift) * self.unit } else { self.lift };
        let glass = icon + (PAD_TOP + PAD_BOTTOM) * self.unit;
        (glass + lift + icon * (gain + HOP_HEIGHT) + LABEL * self.unit).ceil() as i32
    }
    /// The surface's place on the screen.
    pub fn surface(&self) -> Area {
        Area { x: self.monitor.x, y: self.ground - self.height(), w: self.monitor.w, h: self.height() }
    }
    fn glass_bottom(&self) -> f32 {
        self.height() as f32 - self.lift
    }
    fn strip(&self) -> Area {
        // The glass also shows what lies a little above it.
        let h = ((self.glass_height() + self.lift + 60.0 * self.unit) as i32).min(self.monitor.h);
        Area { x: self.monitor.x, y: self.ground - h, w: self.monitor.w, h }
    }
}

/// The wallpaper behind the glass, and how bright it is.
struct Behind {
    back: Backdrop,
    strip: Strip,
    /// A photograph of an app instead of the wallpaper.
    photo: bool,
}

#[derive(Clone, Copy)]
pub struct Handles {
    /// Receives messages, never shown.
    pub hub: HWND,
    /// Shows the dock and lets all clicks through.
    pub show: HWND,
    /// Lies over the dock, invisible, and takes the clicks.
    pub touch: HWND,
    pub panel: HWND,
    pub bar: HWND,
    pub start: HWND,
    /// On the desktop, behind all apps. Only on the main screen.
    pub clock: HWND,
    /// The settings. Unlike the others, it is an ordinary window, and there is one
    /// for all screens.
    pub app: HWND,
}

impl Handles {
    /// All that can be seen, except for the settings.
    fn visible(&self) -> [isize; 6] {
        [self.show, self.touch, self.panel, self.bar, self.start, self.clock].map(|w| w.0 as isize)
    }
}

/// What the docks on the other screens have to know, or can do better.
#[derive(Clone, Copy, Debug, PartialEq)]
enum News {
    /// The settings or the pinned apps have changed.
    Settings,
    /// The Windows key was pressed.
    WinKey,
    /// It is time to look which screens there are.
    Screens,
}

pub struct Dock {
    gfx: Rc<Gfx>,
    surface: Option<Surface>,
    handles: Handles,
    /// What the user has chosen for the Start button. The one for the menu bar is in
    /// `bar`.
    own_start: Option<Own>,
    /// Counts the changes to both of them.
    owns: u32,
    /// The pictures they have chosen for apps.
    own_apps: HashSet<PathBuf>,
    /// The cursor is at the edge where the menu bar is hidden.
    revealing: bool,
    /// Brings events to this dock.
    post: Option<Post>,
    /// The same for the one on the main screen.
    home: Option<Post>,
    key: Key,
    /// It is on another screen than the main one.
    side: bool,
    screen: Option<Screen>,
    /// There are several screens.
    many: bool,
    news: Vec<News>,
    /// Counts the changes to the icons. On other screens: which of them it has.
    icons: u32,
    pub settings: Settings,
    metrics: Metrics,
    /// Everything has to be put in its place again.
    anew: bool,
    clock: f32,

    items: Vec<Item>,
    next: u32,
    windows: Windows,
    front: isize,

    status: Status,
    sound: Option<Sound>,
    bar: Bar,
    start: StartMenu,
    app: AppWindow,
    /// The clock on the desktop, and the latest wallpaper asked for it.
    face: Clock,
    clock_asked: u32,
    /// Windows starts the dock at sign-in.
    startup: bool,
    /// What was typed into the search.
    query: String,
    /// The app that the menu bar shows.
    named: Front,
    /// Something is in the Trash.
    full: bool,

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
    /// In a full-screen app: at which edge the cursor is, and for how long.
    pushes: (i32, u32),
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
    /// The one of them that is for the Start menu.
    start_photo: u32,
    texts: Texts,
    pub dark: bool,
    pub controls: Controls,
    pub inbox: Inbox,
    /// The latest brightness asked for, and whether the last one is still being set.
    brightness: (Option<u8>, bool),
    genie: Option<Genie>,
    touch_area: Vec<Area>,
    /// A slider has changed the sizes.
    unfit: bool,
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
        matches!(self.kind, Kind::Divider | Kind::Tail)
    }
    fn leaving(&self) -> bool {
        self.room.to == 0.0 && !self.is_divider()
    }
}

/// An item on the glass, after the wave has moved it.
#[derive(Clone, Copy)]
struct Seat {
    l: f32,
    r: f32,
    scale: f32,
}

impl Dock {
    pub fn new(handles: Handles, post: Option<Post>, settings: Settings) -> Result<Dock> {
        Ok(Dock::with(Rc::new(Gfx::new()?), handles, post, settings))
    }

    pub fn with(gfx: Rc<Gfx>, handles: Handles, post: Option<Post>, settings: Settings) -> Dock {
        let mut dock = Dock {
            gfx,
            surface: None,
            own_start: None,
            owns: 0,
            own_apps: HashSet::new(),
            revealing: false,
            home: post.clone(),
            post,
            key: 0,
            side: false,
            screen: None,
            many: false,
            news: Vec::new(),
            icons: 0,
            // Until the screen is known.
            metrics: Metrics::new(1.0, Area { x: 0, y: 0, w: 1280, h: 720 }, 720, &settings),
            anew: false,
            clock: 0.0,
            items: Vec::new(),
            next: 0,
            windows: Windows::default(),
            front: 0,
            status: Status::default(),
            sound: None,
            bar: Bar::new(handles.bar),
            start: StartMenu::new(handles.start),
            app: AppWindow::new(handles.app),
            face: Clock::new(handles.clock),
            clock_asked: 0,
            startup: false,
            query: String::new(),
            named: Front::default(),
            full: false,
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
            pushes: (0, 0),
            concealed: false,
            peeking: false,
            peeks: 0,
            away: false,
            panel: None,
            leaving: None,
            photos: 0,
            start_photo: 0,
            texts: Texts::default(),
            dark: system::dark_mode(),
            controls: Controls::default(),
            inbox: Inbox::default(),
            brightness: (None, false),
            genie: None,
            touch_area: Vec::new(),
            unfit: false,
            broken: false,
            quit: false,
            dirty: true,
            handles,
            settings,
        };
        dock.away = dock.settings.get(Number::Hide) == 2;
        if dock.settings.get(Number::BarShow) == 2 {
            dock.bar.start_away();
        }
        dock.shape_start();
        dock.add(Kind::Start);
        for pin in dock.settings.pins.clone() {
            dock.add(Kind::App(App { id: pin.id.clone(), name: pin.name.clone(), pin: Some(pin), windows: Vec::new() }));
        }
        dock.add(Kind::Divider);
        let divider = dock.items.len() - 1;
        dock.items[divider].room.jump(0.0);
        dock.add(Kind::Tail);
        dock.show_trash();
        for item in &mut dock.items {
            item.room.jump(item.room.to);
        }
        dock
    }

    /// Another one, for a screen beside the main one.
    fn beside(main: &Dock, handles: Handles, post: Option<Post>, key: Key) -> Dock {
        let home = main.post.clone();
        let handles = Handles { app: main.handles.app, ..handles };
        let mut dock = Dock::with(main.gfx.clone(), handles, post, main.settings.clone());
        (dock.home, dock.key, dock.side, dock.many) = (home, key, true, true);
        dock.bar.aside = true;
        dock.icons = main.icons.wrapping_sub(1);
        (dock.status, dock.full) = (main.status.clone(), main.full);
        dock
    }

    fn add(&mut self, kind: Kind) -> u32 {
        self.next += 1;
        let at = self.tail();
        self.items.insert(at, Item::new(self.next, kind, false));
        self.next
    }

    /// The Trash comes or goes, with the line before it.
    fn show_trash(&mut self) {
        let on = self.settings.is(Switch::Trash);
        if on && !self.items.iter().any(|i| matches!(i.kind, Kind::Trash)) {
            self.items.push(Item::new(u32::MAX, Kind::Trash, false));
        }
        for item in self.items.iter_mut().filter(|i| matches!(i.kind, Kind::Tail | Kind::Trash)) {
            item.room.to = if on { 1.0 } else { 0.0 };
        }
    }

    /// Where the apps end.
    fn tail(&self) -> usize {
        self.items.iter().position(|i| matches!(i.kind, Kind::Tail)).unwrap_or(self.items.len())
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
        self.status.time = self.time();
        self.front = unsafe { GetForegroundWindow() }.0 as isize;
        self.arrange();
        self.sync();
        // At first it always shows itself, and hides a moment later if it has to.
        self.away = false;
        self.aim();
        self.timer(TIMER_LEAVE, 2200);
        self.timer(TIMER_CLOCK, self.until_it_changes());
        if self.side {
            return; // the rest is the same for all screens
        }
        status::watch_battery(self.handles.hub);
        if let Some(post) = self.post.clone() {
            beside(move || {
                post.send(Event::Net(status::network()));
                status::watch_network(post);
            });
        }
        self.own_apps = pictures::all_apps();
        self.fetch_own(Place::Bar);
        self.fetch_own(Place::Start);
        self.look_at_trash();
        system::watch_trash(self.handles.hub, Self::WM_TRASH);
        self.timer(TIMER_TRIM, 4000);
        self.timer(TIMER_APPS, 1500);
        if self.settings.is(Switch::Listed) {
            beside(|| apps::list_itself(true));
        }
        if settings::is_new() {
            self.save();
            self.open_app(None);
        }
    }

    /// Writes the settings down. The other docks follow them.
    fn save(&mut self) {
        if self.post.is_some() {
            self.settings.save();
        }
        self.news.push(News::Settings);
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
    /// Message that Windows sends when something in the Trash changes.
    pub const WM_TRASH: u32 = WM_APP + 3;

    /// Goes to this screen. With `anew`, also if it is already there, as Windows may
    /// have moved its windows.
    fn go_to(&mut self, screen: Screen, anew: bool) {
        if self.screen != Some(screen) || anew {
            self.screen = Some(screen);
            self.anew = true;
            self.arrange();
        }
    }

    /// Takes its space on the screen and fits the dock to it.
    fn arrange(&mut self) {
        let Some(Screen { area: monitor, unit, .. }) = self.screen else { return };
        self.unfit = false;
        let replace = self.settings.is(Switch::Replace);
        if !self.side {
            if replace {
                taskbar::hide();
            } else {
                taskbar::restore();
            }
            self.take_windows_key();
        }
        let first = Metrics::new(unit, monitor, monitor.y + monitor.h, &self.settings);
        let ground = if !screens::are_real() {
            first.ground // Windows could not keep space free inside a screen
        } else {
            if self.settings.get(Number::BarShow) == 0 {
                taskbar::reserve_top(self.handles.bar, monitor, (crate::bar::HEIGHT * first.bar).round() as i32);
            } else {
                taskbar::release(self.handles.bar);
            }
            if self.settings.get(Number::Hide) == 0 {
                taskbar::reserve(self.handles.hub, monitor, first.reserved(), Self::WM_SPACE)
            } else {
                taskbar::release(self.handles.hub);
                if replace { first.ground } else { screens::work_area_bottom(monitor) }
            }
        };
        self.fit(Metrics { ground, ..first });
        self.ask_backdrop();
        self.check_cover();
        self.aim_bar();
    }

    /// The lowest place that the menu bar takes, if it is always there.
    fn top(&self) -> i32 {
        let bar = self.bar.area();
        if self.metrics.topped { bar.y + bar.h } else { bar.y }
    }

    fn take_windows_key(&self) {
        if !self.side {
            taskbar::take_windows_key(self.handles.hub, self.settings.is(Switch::WinKey));
        }
    }

    /// Uses these sizes from now on.
    pub fn fit(&mut self, metrics: Metrics) {
        let anew = std::mem::take(&mut self.anew);
        if metrics == self.metrics && self.surface.is_some() && !anew {
            return;
        }
        let scaled = metrics.unit != self.metrics.unit || metrics.icon != self.metrics.icon;
        self.metrics = metrics;
        self.broken |= !self.bar.fit(&self.gfx, metrics.bar, metrics.monitor, anew);
        let m = metrics.monitor;
        self.start.fit(metrics.unit, m, (self.top(), m.y + m.h - metrics.reserved()));
        self.fit_clock();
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
            self.broken |= self.gfx.fit(&mut self.surface, self.handles.show, area.w as u32, area.h as u32).is_err();
        }
        self.touch_area.clear();
        if scaled {
            for item in &mut self.items {
                item.label = None;
            }
        }
        self.settle_backdrops();
        self.make_pictures();
        self.update_bar();
        if self.app.is_open() {
            self.fit_app();
        }
        self.dirty = true;
    }

    /// Makes the labels and pictures that are missing.
    fn make_pictures(&mut self) {
        let u = self.metrics.unit;
        let font = Font { size: 13.0 * u, weight: 500, symbols: false, large: false };
        let colors = if self.settings.is(Switch::StartColor) { art::shaded(self.accent()) } else { art::BLUE };
        for item in &mut self.items {
            if item.label.is_none() {
                let name = match &item.kind {
                    Kind::Start => "Start",
                    Kind::Trash => "Trash",
                    Kind::App(app) if !app.name.is_empty() => &app.name,
                    _ => continue,
                };
                item.label = self.gfx.text(name, font, 260.0 * u).ok();
            }
            if item.icon.is_none() {
                match &item.kind {
                    Kind::Start => {
                        let which = art::STARTS[self.settings.get(Number::StartIcon) as usize];
                        let own = self.own_start.as_ref().filter(|_| which == art::Start::Own).map(|o| o.picture.clone());
                        item.icon = own.or_else(|| art::start(&self.gfx, which, colors).ok());
                    }
                    Kind::Trash => item.icon = art::trash(&self.gfx, self.full).ok(),
                    _ => {}
                }
            }
        }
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
        beside(move || {
            post.send(Event::Backdrop(id, wallpaper::load(&want, known, wait)));
        });
    }

    /// The parts of the wallpaper behind the dock, the menu bar, the settings and,
    /// if there is one, the clock.
    pub fn wanted(&self) -> Vec<Wanted> {
        let desktop = desk::desktop();
        let u = self.metrics.unit;
        let part = |strip, blur, rough| Wanted { monitor: self.metrics.monitor, desktop, strip, blur, rough };
        let mut all = vec![part(self.metrics.strip(), 9.0 * u, false), part(self.bar.area(), 14.0 * u, false)];
        if !self.side {
            all.push(part(self.metrics.monitor, 44.0 * u, true));
            all.extend(self.face.is_on().then(|| self.clock_wants()));
        }
        all
    }

    pub fn set_backdrop(&mut self, strips: Vec<Strip>) {
        let mut strips = strips.into_iter();
        if let (Some(dock), Some(bar)) = (strips.next(), strips.next()) {
            self.put_behind(dock, false);
            self.bar.set_back(&self.gfx, bar);
            self.dirty = true;
        }
        if let Some(all) = strips.next() {
            self.app.set_back(&self.gfx, all);
        }
        if let Some(clock) = strips.next() {
            self.set_clock_back(None, clock);
        }
    }

    /// The surface may have moved; what is behind it has not.
    fn settle_backdrops(&mut self) {
        let on = self.metrics.surface();
        for behind in [&mut self.behind, &mut self.before, &mut self.wallpaper].into_iter().flatten() {
            behind.back.at = ((behind.strip.area.x - on.x) as f32, (behind.strip.area.y - on.y) as f32);
        }
    }

    /// Shows this through the glass from now on, fading over from what was there.
    fn put_behind(&mut self, mut strip: Strip, photo: bool) {
        let on = self.metrics.surface();
        let at = ((strip.area.x - on.x) as f32, (strip.area.y - on.y) as f32);
        let Ok(back) = self.gfx.backdrop(&strip, at) else { return };
        strip.clean = Vec::new(); // only the blurred copy is still needed, for its brightness
        let area = strip.area;
        let now = Behind { back, strip, photo };
        if !photo && self.behind.as_ref().is_some_and(|b| b.photo) {
            self.wallpaper = Some(now); // waits until the photograph is no longer needed
            return;
        }
        let before = self.behind.replace(now);
        // The size may have changed; then the old one no longer fits.
        let fits = before.as_ref().is_some_and(|b| b.strip.area == area);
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
        self.put_behind(scene::capture(area, 9.0 * self.metrics.unit, &[]), true);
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
            let found = self.items.iter().find(|i| i.app().is_some_and(|a| a.id.owns(&window.id))).map(|i| i.number);
            let number = found.unwrap_or_else(|| {
                let kind = Kind::App(App { id: window.id.clone(), pin: None, windows: Vec::new(), name: String::new() });
                let number = self.add(kind);
                self.fetch(number, Some(window.handle));
                number
            });
            if let Some(app) = self.item(number).and_then(Item::app_mut) {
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
        for item in self.items.iter_mut().filter(|i| matches!(i.kind, Kind::Divider)) {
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
        self.name_front();
    }

    /// Loads an icon, and a name if there is none yet. That happens on the main screen
    /// only; the other docks take them from there.
    fn fetch(&mut self, number: u32, window: Option<isize>) {
        let Some(post) = self.post.clone().filter(|_| !self.side) else { return };
        let Some(app) = self.item(number).and_then(|i| i.app_mut()) else { return };
        let (places, id, named) = (places(app), app.id.clone(), !app.name.is_empty());
        let app_id = id.clone();
        let tiles = self.settings.is(Switch::Tiles);
        let dress = move |icon: Option<Icon>| if tiles { icon.map(|i| icons::tile(&i)) } else { icon };
        let own = Some(pictures::of_app(&app_id)).filter(|p| self.own_apps.contains(p));
        beside(move || {
            if let Some(icon) = own.and_then(|p| pictures::read(&p).ok()) {
                let name = (!named).then(|| apps::name_of(&id, window));
                return post.send(Event::Icon(number, dress(Some(icon)), name));
            }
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
            .or_else(|| art::blank(&self.gfx).ok());
        if let Some(item) = self.item(number) {
            item.icon = picture;
            if let (Some(name), Some(app)) = (name, item.app_mut()) {
                app.name = name;
                item.label = None;
                self.name_front();
            }
        }
        self.icons = self.icons.wrapping_add(1);
        self.make_pictures();
        self.app.touch();
        self.dirty = true;
    }

    /// Shows the same icons and names, and the same Start menu, as the main screen.
    fn mirror(&mut self, main: &Dock) {
        self.start.follow(&main.start);
        if self.owns != main.owns {
            self.owns = main.owns;
            (self.bar.own, self.own_start) = (main.bar.own.clone(), main.own_start.clone());
            self.draw_start_button();
            self.update_bar();
        }
        let new = self.icons != main.icons;
        if !new && !self.items.iter().any(|i| i.app().is_some() && i.icon.is_none()) {
            return;
        }
        self.icons = main.icons;
        let mut changed = false;
        for item in &mut self.items {
            let icon = item.icon.is_some();
            let Some(app) = item.app_mut() else { continue };
            let same = |i: &&Item| i.app().is_some_and(|a| a.id == app.id || a.id.owns(&app.id));
            let Some((from, name)) = main.items.iter().find(same).and_then(|i| Some((i, &i.app()?.name))) else { continue };
            if from.icon.is_none() || (icon && !new) {
                continue;
            }
            let named = !name.is_empty() && *name != app.name;
            if named {
                app.name = name.clone();
                item.label = None;
            }
            item.icon = from.icon.clone();
            changed = true;
        }
        if changed {
            self.make_pictures();
            self.name_front();
            self.dirty = true;
        }
    }

    /// Opens an app that is not running, or another window of it.
    fn launch(&mut self, number: u32) {
        let (clock, hops) = (self.clock, self.animates(Switch::Hop));
        let Some(item) = self.item(number) else { return };
        let Some(app) = item.app() else { return };
        let places = places(app);
        item.hop = hops.then_some(Hop { since: clock, stop: None });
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
            [only] if *only == front && !apps::is_minimized(front) => {
                if self.settings.is(Switch::ClickAway) {
                    self.minimize(number, front);
                }
            }
            // Its next window; clicking on walks through all of them.
            [.., last] if app.windows.contains(&front) => apps::show(*last),
            [first, ..] => apps::show(*first),
        }
    }

    fn minimize(&mut self, number: u32, window: isize) {
        let place = self.layout().1.iter().zip(&self.items).find(|(_, i)| i.number == number).map(|(p, _)| *p);
        let m = self.metrics;
        let near = screens::is_on(apps::hwnd(window), m.monitor);
        if let (true, Some(p)) = (self.animates(Switch::Genie) && near, place) {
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
    /// icons if there are very many.
    fn places(&self) -> (f32, Vec<(f32, f32)>) {
        let m = &self.metrics;
        let u = m.unit;
        let slot = m.slot();
        let widths: Vec<f32> = self.items.iter().map(|i| {
            i.room.at.max(0.0) * if i.is_divider() { DIVIDER * u } else { slot }
        }).collect();
        let total: f32 = widths.iter().sum();
        // The wave needs some room too.
        let free = m.monitor.w as f32 - 2.0 * (MARGIN + PAD_X) * u - m.gain * REACH * slot;
        let squeeze = (free / total.max(1.0)).clamp(0.2, 1.0);
        let mut x = (m.monitor.w as f32 - total * squeeze) / 2.0;
        let places = widths.iter().map(|w| {
            let l = x;
            x += w * squeeze;
            (l, x)
        }).collect();
        (squeeze, places)
    }

    fn wave(&self) -> Wave {
        Wave { center: self.wave_at.at, reach: REACH * self.metrics.slot(), gain: self.metrics.gain * self.wave_on.at.max(0.0) }
    }

    /// The glass of the dock, and each item as it is drawn.
    fn layout(&self) -> (Rect, Vec<Seat>) {
        let m = &self.metrics;
        let (_, rest) = self.places();
        let wave = self.wave();
        let places: Vec<Seat> = rest.iter().map(|(l, r)| Seat {
            l: wave.map(*l),
            r: wave.map(*r),
            scale: wave.scale((l + r) / 2.0),
        }).collect();
        let bottom = m.glass_bottom();
        let top = bottom - m.glass_height();
        let middle = m.monitor.w as f32 / 2.0;
        let (l, r) = (places.first().map_or(middle, |p| p.l), places.last().map_or(middle, |p| p.r));
        (Rect { l: l - PAD_X * m.unit, t: top, r: r + PAD_X * m.unit, b: bottom }, places)
    }

    /// What lies at a place on the surface.
    fn spot(&self, x: f32, y: f32) -> Option<Spot> {
        let m = &self.metrics;
        let (glass, places) = self.layout();
        if x < glass.l || x >= glass.r {
            return None;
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
            taskbar::cut(self.handles.touch, &all);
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
            Event::Wheel(From::Dock, _) => {}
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
                    // Beside the page: like a click outside.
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
                        Slider::Setting(_) => return,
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
            Event::Key(From::Panel, key) => match VIRTUAL_KEY(key) {
                VK_ESCAPE => self.close_panel(),
                VK_SPACE if self.panel_kind() == Some(PanelKind::Search) => {}
                VK_RETURN | VK_SPACE => {
                    if let Some(action) = self.panel.as_ref().and_then(Panel::action) {
                        self.act(action);
                    }
                }
                key @ (VK_LEFT | VK_RIGHT) if self.bar.open.is_some_and(Part::is_title) => self.next_title(key == VK_RIGHT),
                _ => {
                    if let Some(panel) = &mut self.panel {
                        panel.key(key);
                    }
                }
            },
            Event::Char(From::Panel, letter) => self.write_query(letter),
            Event::Move(From::Bar, ..) | Event::Leave(From::Bar) | Event::Down(From::Bar, _) | Event::Up(From::Bar, _) | Event::Wheel(From::Bar, _) => self.on_bar(event),
            Event::Move(From::Start, ..) | Event::Leave(From::Start) | Event::Down(From::Start, _) | Event::Up(From::Start, _) | Event::Wheel(From::Start, _)
            | Event::Key(From::Start, _) | Event::Char(From::Start, _) | Event::StartInactive(_) => self.on_start(event),
            Event::Move(From::App, ..) | Event::Leave(From::App) | Event::Down(From::App, _) | Event::Up(From::App, _) | Event::Wheel(From::App, _)
            | Event::Key(From::App, _) | Event::Char(From::App, _) | Event::AppActive(_) | Event::AppClose | Event::AppOpen(_) => self.on_app(event),
            Event::Move(From::Clock, ..) | Event::Leave(From::Clock) | Event::Down(From::Clock, _) | Event::Up(From::Clock, _) | Event::Wheel(From::Clock, _) => self.on_clock(event),
            Event::Badge(icon) => self.set_badge(&icon),
            Event::Own(place, icon) => self.set_own(place, icon.as_ref()),
            Event::Picked(place, good) => self.take_picture(place, good),
            Event::Key(..) | Event::Char(..) => {}
            Event::WinKey => {
                if taskbar::pressed_by_us() {
                    return; // for example Win + D from the menu bar
                }
                let (_, other, _) = taskbar::windows_key();
                if !other {
                    taskbar::press(&[taskbar::SILENT]); // or the Start menu opens
                    self.timer(TIMER_WIN, 10);
                }
            }
            Event::Apps(all) => self.set_apps(all),
            Event::AppIcon(list, i, icon) => {
                self.start.set_icon(&self.gfx, list, i, &icon);
                self.app.touch();
            }
            Event::AppsDone => self.timer(TIMER_TRIM, 2000),
            Event::Files(files) => self.set_files(files),
            Event::User(name, picture) => {
                self.start.user = (name, picture.and_then(|p| self.gfx.picture(p.size, p.size, &p.px, true).ok()));
                self.start.renew();
                self.dirty = true;
            }
            Event::TrashChanged => self.timer(TIMER_TRASH, 400),
            Event::Trash(full) => {
                if full != self.full {
                    self.full = full;
                    self.items.iter_mut().filter(|i| matches!(i.kind, Kind::Trash)).for_each(|i| i.icon = None);
                    self.make_pictures();
                    self.dirty = true;
                }
            }
            Event::PanelInactive => {
                if self.panel.as_ref().is_some_and(|p| p.kind != PanelKind::Previews && p.shown() && !p.is_new()) {
                    self.close_panel();
                }
            }
            Event::Timer(id) => self.tick(id),
            Event::Windows => self.timer(TIMER_SYNC, 30),
            Event::Front(window) => {
                let ours = apps::is_own(window);
                // Right after it was opened, this can be the app from before, which got
                // the keyboard back from a panel.
                if !ours && window != 0 && self.start.is_settled() {
                    self.close_start(false);
                }
                if !ours && window != 0 && window != self.front && !taskbar::is_taskbar(apps::hwnd(window)) {
                    self.front = window;
                    self.mark_front();
                    self.timer(TIMER_SYNC, 30); // the order of the windows changed
                    self.dirty = true;
                }
                self.lay_clock();
                // The desktop goes up or down a little later than the front changes.
                self.timer(TIMER_DESK, 300);
                self.check_cover();
            }
            Event::Attention(window) => {
                let clock = self.clock;
                let front = if self.animates(Switch::Hop) { self.front } else { window };
                let asks = |i: &&mut Item| i.app().is_some_and(|a| a.windows.contains(&window) && !a.windows.contains(&front));
                if let Some(item) = self.items.iter_mut().find(asks) {
                    if item.hop.is_none() {
                        item.hop = Some(Hop { since: clock, stop: Some(HOP * 1.5) });
                    }
                }
            }
            // While screens come and go, Windows reports this again and again.
            Event::Screen => self.timer(TIMER_SCREENS, 250),
            Event::Wallpaper => {
                self.tries = 0;
                self.timer(TIMER_WALLPAPER, WALLPAPER_PAUSE);
            }
            Event::Backdrop(id, loaded) if id == self.asked => match loaded {
                Loaded::New(strips) => {
                    self.set_backdrop(strips);
                    // The driver keeps room for more pictures. With a slide show
                    // that adds up.
                    self.timer(TIMER_TRIM, 4000);
                }
                Loaded::Same => {}
                Loaded::NotReady => {
                    self.tries += 1;
                    self.timer(TIMER_WALLPAPER, 90);
                }
            },
            Event::Backdrop(..) => {} // a newer look is on its way
            Event::ClockBack(id, strip) => self.set_clock_back(Some(id), strip),
            Event::Order => self.lay_clock(),
            Event::Explorer => self.arrange(),
            Event::TaskbarShown => {
                if self.settings.is(Switch::Replace) && !self.peeking {
                    taskbar::conceal();
                }
            }
            Event::Cover => self.check_cover(),
            Event::Theme => {
                self.dark = system::dark_mode();
                self.refresh_panel();
                self.app.touch();
                if !self.side {
                    taskbar::dress(self.handles.app, self.dark);
                }
            }
            Event::Photo(id, strip) => {
                if id == self.start_photo {
                    self.start.show(&self.gfx, strip);
                    self.dirty = true;
                } else if id == self.photos {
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
                    self.update_bar();
                    self.refresh_panel();
                }
            }
            Event::TimeChanged => {
                self.tick(TIMER_CLOCK);
                if version::is_ten() {
                    // The PC may have slept, after which Windows can forget about this.
                    self.take_windows_key();
                }
            }
            Event::Net(net) => {
                if net != self.status.net {
                    self.status.net = net;
                    self.update_bar();
                    if matches!(self.panel_kind(), Some(PanelKind::Control | PanelKind::Wifi)) {
                        self.fetch_radios(0);
                    }
                }
            }
            Event::Volume(volume) => {
                if volume != self.status.volume {
                    self.status.volume = volume;
                    self.update_bar();
                    self.refresh_panel();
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

    fn tick(&mut self, id: usize) {
        self.stop_timer(id);
        match id {
            TIMER_CLOCK => {
                self.show_time();
                self.tell_time();
                self.timer(TIMER_CLOCK, self.until_it_changes());
                // Signal strength has no event of its own. Once a minute is enough.
                let due = !self.settings.is(Switch::Seconds) || status::until_next_minute() > 58_500;
                if let (true, Net::Wifi(_), Some(post), false) = (due, self.status.net, self.post.clone(), self.side) {
                    beside(move || post.send(Event::Net(status::network())));
                }
            }
            TIMER_SYNC => {
                self.sync();
                self.lay_clock();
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
                if self.hover.is_none() && self.panel.is_none() && self.drag.is_none() && self.hides() && !self.start.is_open() && !self.app.holds() {
                    self.away = true;
                    self.aim();
                }
            }
            TIMER_EDGE if self.cover == Cover::Screen && (self.away || self.bar.is_away()) => {
                // No window lies over a full-screen app, so the cursor is looked
                // at instead. It has to stay at the edge for a moment.
                let x = self.metrics.monitor.x as f32;
                let glass = self.layout().0.moved(x, 0.0);
                let at = taskbar::cursor_at_edge(self.metrics.monitor).filter(|(edge, x)| match edge {
                    1 => self.away && glass.l <= *x as f32 && glass.r > *x as f32,
                    _ => self.bar.is_away() && self.settings.get(Number::BarShow) != 2,
                });
                self.pushes = match at {
                    Some((edge, _)) if edge == self.pushes.0 => (edge, self.pushes.1 + 1),
                    Some((edge, _)) => (edge, 1),
                    None => (0, 0),
                };
                if self.pushes.1 >= 3 {
                    if self.pushes.0 == 1 {
                        self.away = false;
                        self.aim();
                        self.timer(TIMER_LEAVE, 1500);
                    } else {
                        self.show_menu_bar();
                        self.timer(TIMER_BAR, 1500);
                    }
                    self.pushes = (0, 0);
                }
                self.timer(TIMER_EDGE, 150);
            }
            TIMER_BAR => {
                if self.bar_hides() && !self.bar.is_used() {
                    self.bar.set_away(true, self.bar_notices());
                    if self.cover == Cover::Screen {
                        self.timer(TIMER_EDGE, 150);
                    }
                }
            }
            TIMER_REVEAL => {
                // Only passing by does not count.
                let at = taskbar::cursor_at_edge(self.metrics.monitor).filter(|(edge, _)| *edge == -1);
                if let (true, Some((_, x))) = (std::mem::take(&mut self.revealing) && self.bar.is_away(), at) {
                    self.show_menu_bar();
                    self.bar.point(Some((x, self.metrics.monitor.y)));
                }
            }
            TIMER_WIN => {
                let (held, other, was) = taskbar::windows_key();
                if other || was {
                    // Together with another key it means something else.
                } else if held {
                    self.timer(TIMER_WIN, 10);
                } else {
                    self.news.push(News::WinKey); // for the screen with the cursor
                }
            }
            TIMER_DESK => {
                self.lay_clock();
                let front = unsafe { GetForegroundWindow() }.0 as isize;
                if front != 0 && !apps::is_own(front) && self.start.is_settled() {
                    self.close_start(false); // it was too early to tell before
                }
            }
            TIMER_SCREENS => self.news.push(News::Screens),
            TIMER_TRASH => self.look_at_trash(),
            TIMER_APPS => {
                self.list_apps();
                self.fetch_files();
                self.fetch_user();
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
            TIMER_TRIM if self.side => {} // the one on the main screen does it for all
            // Takes a moment, so it waits until nobody is looking.
            TIMER_TRIM if self.moving() || self.hover.is_some() || self.panel.is_some() || self.start.is_open() => self.timer(TIMER_TRIM, 4000),
            TIMER_TRIM => {
                self.app.let_go();
                self.gfx.trim();
                unsafe {
                    use windows::Win32::System::Threading::{GetCurrentProcess, SetProcessWorkingSetSize};
                    let _ = SetProcessWorkingSetSize(GetCurrentProcess(), usize::MAX, usize::MAX);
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
        let now = taskbar::cover(m.monitor, dock);
        if now == self.cover {
            return;
        }
        let before = std::mem::replace(&mut self.cover, now);
        if now == Cover::Screen {
            self.close_panel();
            self.point(None);
        }
        if (before == Cover::Screen) != (now == Cover::Screen) {
            self.aim_bar();
        }
        let busy = self.hover.is_some() || self.panel.is_some() || self.drag.is_some() || self.start.is_open();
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
        match self.settings.get(Number::Hide) {
            0 => self.cover == Cover::Screen,
            1 if self.app.is_active() => self.cover == Cover::Screen,
            1 => self.cover != Cover::None,
            _ => true,
        }
    }

    /// Whether this animation is wanted, and not all of them are off.
    fn animates(&self, what: Switch) -> bool {
        self.settings.is(what) && self.settings.get(Number::Speed) != 3
    }

    /// Whether the menu bar goes away when it is not used.
    fn bar_hides(&self) -> bool {
        self.cover == Cover::Screen || self.settings.get(Number::BarShow) != 0
    }

    /// Whether it still notices the cursor at the edge then. Over a full-screen app
    /// nothing of it may be left, so that is found out in another way.
    fn bar_notices(&self) -> bool {
        self.cover != Cover::Screen && self.settings.get(Number::BarShow) == 1
    }

    /// Shows the menu bar or sends it away, as the settings and the app in front ask.
    fn aim_bar(&mut self) {
        let edge = self.bar_notices();
        if edge && !self.bar.is_away() {
            self.timer(TIMER_BAR, 1800); // a moment later, so that one sees where it goes
        } else {
            if self.bar.is_away() && !self.bar_hides() {
                self.show_menu_bar();
            }
            self.bar.set_away(self.bar_hides(), edge);
        }
        if self.cover == Cover::Screen {
            self.timer(TIMER_EDGE, 150);
        }
        self.dirty = true;
    }

    fn show_menu_bar(&mut self) {
        self.bar.set_away(false, false);
        if self.settings.is(Switch::Seconds) {
            self.tick(TIMER_CLOCK); // while nobody sees it, it only counts minutes
        }
        self.dirty = true;
    }

    /// The time for the menu bar.
    fn time(&self) -> [String; 3] {
        status::clock(self.settings.get(Number::BarTime), self.settings.is(Switch::Seconds))
    }

    fn show_time(&mut self) {
        let now = self.time();
        if now != self.status.time {
            self.status.time = now;
            self.update_bar();
        }
    }

    fn until_it_changes(&self) -> u32 {
        let counts = self.settings.is(Switch::Seconds) && !self.bar.is_away();
        if counts { status::until_next_second() } else { status::until_next_minute() }
    }

    /// Sends the dock into place or below the screen.
    fn aim(&mut self) {
        let to = if (self.peeking || self.away) && !self.start.is_open() { 0.0 } else { 1.0 };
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
        if self.cover == Cover::Screen {
            self.pushes = (0, 0);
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
        // Below the Start menu there is no room for large icons.
        self.wave_on.to = if (on_item || held) && !self.start.is_open() { 1.0 } else { 0.0 };
        if self.hover != was {
            self.hover_changed(was);
        }
        self.dirty |= at.is_some();
    }

    fn hover_changed(&mut self, _was: Option<Spot>) {
        self.stop_timer(TIMER_PREVIEW);
        match self.hover {
            Some(Spot::Item(number)) => {
                self.stop_timer(TIMER_LEAVE);
                let shows = self.settings.is(Switch::Previews) && !self.start.is_open();
                let open = shows && self.item(number).and_then(|i| i.app()).is_some_and(|a| !a.windows.is_empty());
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
        }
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
            (Button::Left, Some(Spot::Item(number))) => {
                self.close_panel();
                match self.item(number).map(|i| &i.kind) {
                    Some(Kind::Start) => self.toggle_start(),
                    Some(Kind::App(_)) => {
                        self.click_app(number);
                        self.close_start(false);
                    }
                    Some(Kind::Trash) => {
                        self.close_start(false);
                        self.act(Action::OpenTrash);
                    }
                    _ => {}
                }
            }
            _ => {}
        }
    }

    // -----------------------------------------------------------------------
    // Dragging.

    /// Makes room for the dragged item where the cursor is.
    fn reorder(&mut self) {
        let (Some(drag), Some((x, _))) = (&self.drag, self.cursor) else { return };
        let Some(from) = self.items.iter().position(|i| i.number == drag.number) else { return };
        let middle = x + drag.grab.0;
        let (_, rest) = self.places();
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
        let (_, now) = self.places();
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
            let (_, rest) = self.places();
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
        self.save();
        self.pin_start();
    }

    /// Something was clicked on another screen.
    fn rest(&mut self) {
        if self.panel.is_some() {
            self.close_panel();
        }
        self.close_start(false);
    }

    /// Takes over what was changed on another screen.
    fn follow(&mut self, new: &Settings) {
        let old = std::mem::replace(&mut self.settings, new.clone());
        if old.pins != new.pins {
            self.take_pins();
            if self.post.is_some() {
                self.sync();
            }
            self.app.touch();
        }
        if (&old.pins, &old.start) != (&new.pins, &new.start) {
            self.pin_start();
        }
        if old.values() == new.values() {
            return;
        }
        self.show_trash();
        self.draw_start_button();
        self.shape_start();
        self.arrange();
        self.show_time();
        self.update_bar();
        self.timer(TIMER_CLOCK, self.until_it_changes());
        let seen = [Number::Icon, Number::Magnify, Number::Gap, Number::Glass, Number::Hide, Number::Tint, Number::Corners, Number::Lift, Number::Mark];
        if seen.iter().any(|n| old.get(*n) != new.get(*n)) {
            self.show_dock();
        }
    }

    /// Puts the pinned apps in the order of the settings. What moves glides over.
    fn take_pins(&mut self) {
        let was: Vec<(u32, f32)> = self.items.iter().zip(self.rest_places()).map(|(i, l)| (i.number, l)).collect();
        let mut others: Vec<Item> = std::mem::take(&mut self.items);
        let mut items: Vec<Item> = Vec::new();
        items.extend(others.iter().position(|i| matches!(i.kind, Kind::Start)).map(|i| others.remove(i)));
        let mut new = Vec::new();
        for pin in &self.settings.pins {
            let same = |i: &Item| i.app().is_some_and(|a| a.id == pin.id);
            let owns = |i: &Item| i.app().is_some_and(|a| a.id.owns(&pin.id));
            let found = others.iter().position(same).or_else(|| others.iter().position(owns));
            let mut item = found.map_or_else(|| {
                self.next += 1;
                new.push(self.next);
                Item::new(self.next, Kind::App(App { id: pin.id.clone(), name: pin.name.clone(), pin: None, windows: Vec::new() }), false)
            }, |i| others.remove(i));
            if let Some(app) = item.app_mut() {
                app.pin = Some(pin.clone());
            }
            item.room.to = 1.0;
            items.push(item);
        }
        for mut item in others {
            if let Some(app) = item.app_mut() {
                app.pin = None;
                if app.windows.is_empty() {
                    item.room.to = 0.0;
                }
            }
            items.push(item);
        }
        self.items = items;
        let now = self.rest_places();
        for (item, l) in self.items.iter_mut().zip(now) {
            if let Some((_, before)) = was.iter().find(|(number, _)| *number == item.number) {
                item.shift.nudge(before - l);
            }
        }
        for number in new {
            self.fetch(number, None);
        }
        self.make_pictures();
        self.dirty = true;
    }

    /// Where each item begins, without the wave.
    fn rest_places(&self) -> Vec<f32> {
        self.places().1.into_iter().map(|(l, _)| l).collect()
    }

    fn pin(&mut self, number: u32) {
        let Some(from) = self.items.iter().position(|i| i.number == number) else { return };
        let Some(app) = self.items[from].app_mut() else { return };
        app.pin = Some(Pin { name: app.name.clone(), id: app.id.clone(), link: String::new() });
        let item = self.items.remove(from);
        let to = self.divider();
        self.items.insert(to, item);
        self.save_pins();
        self.sync();
    }

    /// Where the pinned apps end.
    fn divider(&self) -> usize {
        self.items.iter().position(Item::is_divider).unwrap_or(self.items.len())
    }

    fn unpin(&mut self, number: u32) {
        let Some(from) = self.items.iter().position(|i| i.number == number) else { return };
        if let Some(app) = self.items[from].app_mut() {
            app.pin = None;
        }
        let item = self.items.remove(from);
        let to = self.tail();
        self.items.insert(to, item);
        self.save_pins();
        self.sync();
    }

    // -----------------------------------------------------------------------
    // Panels.

    /// How panels should look.
    fn look(&self) -> Look {
        Look::of(self.dark, &self.settings)
    }

    fn accent(&self) -> Color {
        Theme::new(Look { dark: true, ..self.look() }).accent
    }

    fn panel_kind(&self) -> Option<PanelKind> {
        self.panel.as_ref().map(|p| p.kind)
    }

    fn close_panel(&mut self) {
        let Some(panel) = self.panel.take() else { return };
        self.bar.open = None;
        if panel.shown() {
            if unsafe { GetForegroundWindow() } == self.handles.panel {
                self.give_back_keyboard();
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
        if self.bar_hides() {
            self.timer(TIMER_BAR, 700);
        }
    }

    /// The keyboard goes back to where it was before a panel or the Start menu.
    fn give_back_keyboard(&self) {
        let to = if self.start.is_open() { self.handles.start.0 as isize } else { self.front };
        if apps::exists(to) && !apps::is_minimized(to) {
            unsafe {
                let _ = SetForegroundWindow(apps::hwnd(to));
            }
        }
    }

    /// Where a panel above the dock may be, for the item it belongs to.
    fn room(&self, owner: u32) -> Room {
        let m = &self.metrics;
        let area = m.surface();
        let (x, y) = (area.x as f32, area.y as f32);
        let (glass, places) = self.layout();
        let edge = 8.0 * m.unit;
        let place = places.iter().zip(&self.items).find(|(_, i)| owner != 0 && i.number == owner).map(|(p, _)| *p);
        let grown = if owner != 0 { m.icon * m.gain + 2.0 * m.unit } else { 0.0 };
        Room {
            left: x + edge,
            top: self.top() as f32,
            right: x + area.w as f32 - edge,
            bottom: y + glass.t - grown - 9.0 * m.unit,
            at: x + match place {
                Some(p) => (p.l + p.r) / 2.0,
                None => self.cursor.map_or(area.w as f32 / 2.0, |c| c.0),
            },
            lean: 0.5,
            hangs: None,
        }
    }

    /// Opens a panel as soon as there is a photograph of what lies behind it.
    fn open_panel(&mut self, kind: PanelKind, owner: u32, room: Room, page: Result<Page>) {
        let (Some(post), Ok(page)) = (self.post.clone(), page) else { return };
        // From one menu of the menu bar to the next, without a gap.
        let instant = room.hangs.is_some() && kind == PanelKind::Menu && self.panel.as_ref().is_some_and(|p| p.is_menu() && p.shown());
        if let Some(old) = self.panel.take().filter(Panel::shown) {
            self.leaving = Some(old); // stays until the new one can take its place
        }
        let mut panel = Panel::new(self.handles.panel, kind, owner, page, self.metrics.unit, self.look(), room);
        panel.instant = instant;
        self.photos += 1;
        let (id, blur, area, m) = (self.photos, 13.0 * self.metrics.unit, panel.area(), self.metrics.monitor);
        let (l, t) = (area.x.max(m.x), area.y.max(m.y));
        let (r, b) = ((area.x + area.w).min(m.x + m.w), (area.y + area.h).min(m.y + m.h));
        let area = Area { x: l, y: t, w: (r - l).max(2), h: (b - t).max(2) };
        // What is just closing will be gone by the time the panel is there.
        let mut without = Vec::new();
        if self.leaving.is_some() {
            without.push(self.handles.panel.0 as isize);
        }
        if !self.start.is_open() {
            without.push(self.handles.start.0 as isize);
        }
        beside(move || post.send(Event::Photo(id, scene::capture(area, blur, &without))));
        self.panel = Some(panel);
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
        let room = self.room(number);
        let kit = Kit::new(&self.gfx, self.metrics.unit, self.look(), &mut self.texts);
        let page = pages::previews(kit, &sizes, room.right - room.left);
        self.bar.open = None;
        self.open_panel(PanelKind::Previews, number, room, page);
    }

    fn open_menu(&mut self, spot: Spot) {
        let number = if let Spot::Item(n) = spot { n } else { 0 };
        let rows = self.menu_rows(number);
        let kit = Kit::new(&self.gfx, self.metrics.unit, self.look(), &mut self.texts);
        let page = pages::menu(kit, &rows);
        let owner = if self.items.iter().any(|i| i.number == number && i.app().is_some()) { number } else { 0 };
        self.bar.open = None;
        let room = self.room(owner);
        self.open_panel(PanelKind::Menu, owner, room, page);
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
        if number == u32::MAX {
            return vec![Row::Item("Open".into(), Action::OpenTrash), Row::Line, Row::Item("Empty Trash…".into(), Action::EmptyTrash)];
        }
        vec![
            Row::Item("Dock Settings…".into(), Action::Settings(Section::Dock)),
            Row::Item("Choose Apps…".into(), Action::Settings(Section::Apps)),
            Row::Line,
            Row::Item("Quit Glass Dock".into(), Action::Quit),
        ]
    }

    /// The page of a panel that shows changing things.
    fn live_page(&mut self, kind: PanelKind) -> Result<Page> {
        let c = &mut self.controls;
        (c.net, c.volume, c.battery) = (self.status.net, self.status.volume, self.status.battery);
        let found = if kind == PanelKind::Search { self.results() } else { Vec::new() };
        let kit = Kit::new(&self.gfx, self.metrics.unit, self.look(), &mut self.texts);
        match kind {
            PanelKind::Sound => pages::sound(kit, self.status.volume),
            PanelKind::Search => pages::search(kit, &self.query, &found),
            PanelKind::Wifi => pages::wifi(kit, &self.controls),
            PanelKind::Column => pages::column(kit, &self.inbox, status::today()),
            _ => pages::control(kit, &self.controls),
        }
    }

    /// Shows what has changed in the Control Centre or the column.
    fn refresh_panel(&mut self) {
        let Some(kind) = self.panel_kind().filter(|k| k.is_live()) else { return };
        let (look, page) = (self.look(), self.live_page(kind));
        if let (Some(panel), Ok(page)) = (&mut self.panel, page) {
            panel.set_theme(look);
            panel.set_page(page);
        }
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
        let tiles = self.settings.is(Switch::Tiles);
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
                self.update_bar();
            }
            Slider::Brightness => {
                let percent = (value * 100.0).round() as u8;
                self.controls.brightness = Some(percent);
                self.brightness.0 = Some(percent);
                self.set_brightness();
            }
            Slider::Setting(_) => {} // only in the settings window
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
        // What was chosen in a menu of the Start menu closes both.
        if self.start.is_open() && matches!(action, Action::Uri(_) | Action::Lock | Action::Sleep | Action::Ask(_)) {
            self.close_panel();
            self.close_start(true);
        }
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
            Action::Settings(section) => self.open_app(Some(section)),
            Action::Flip(what) => {
                if self.panel.as_ref().is_some_and(Panel::is_menu) {
                    self.close_panel(); // it was chosen in the menu of the clock
                }
                self.flip(what);
            }
            Action::Choose(which, value) => {
                self.change(which, value);
                self.changed(which);
            }
            Action::Style(style) => self.dress(style),
            Action::Picture(place) => self.ask_for_picture(place),
            Action::NoPicture(place) => self.drop_picture(place),
            Action::Dark(on) if on != self.dark => self.act(Action::DarkMode),
            Action::Dark(_) => {}
            Action::Startup => {
                settings::set_start_with_windows(!settings::starts_with_windows());
                self.startup = settings::starts_with_windows();
            }
            Action::Shift(number, by) => self.shift(number, by),
            Action::Reset => self.reset(),
            Action::CloseSettings | Action::MinimizeSettings => self.act_app(action),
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
                taskbar::press(&[VK_LWIN, if version::is_ten() { VK_A } else { VK_N }]);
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
            other => self.act_top(other),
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
            || self.bar.moving()
            || self.start.moving()
            || self.app.moving()
            || self.face.moving()
            || [&self.wave_at, &self.wave_on, &self.shown, &self.ink].iter().any(|s| s.moving())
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

    /// One image: move, draw, show. With `wait`, it waits until the screen is ready
    /// for the next one.
    fn frame(&mut self, dt: f32, wait: bool) {
        // Springs follow any pace, so this is all it takes to move faster or slower.
        let dt = dt * [0.62, 1.0, 1.7, 30.0][self.settings.get(Number::Speed) as usize];
        if std::mem::take(&mut self.unfit) {
            let m = self.metrics;
            self.fit(Metrics { roomy: true, ..Metrics::new(m.unit, m.monitor, m.ground, &self.settings) });
        }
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
        if self.bar.moving() {
            ok &= self.bar.frame(&self.gfx, dt);
        }
        if self.start.moving() {
            let look = self.look();
            let (done, new) = self.start.frame(&self.gfx, dt, look);
            ok &= done;
            if new {
                self.raise();
            }
        }
        if self.app.moving() {
            let facts = self.facts();
            ok &= self.app.frame(&self.gfx, dt, &facts);
        }
        if self.face.moving() {
            let tone = self.tone();
            ok &= self.face.frame(&self.gfx, dt, &tone);
        }
        if let Some(surface) = &self.surface {
            match surface.target() {
                Some(target) => {
                    self.draw(target, false);
                    ok &= surface.present(wait);
                }
                None => ok = false,
            }
        }
        if self.cover == Cover::Screen && self.shown.to == 0.0 && !self.shown.moving() && !self.concealed {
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
        let hide = (1.0 - self.shown.at) * (m.glass_height() + m.lift + 30.0 * u);
        if self.shown.at <= 0.001 && !self.shown.moving() {
            return;
        }
        f.lift = hide;

        let (glass, places) = self.layout();
        let light = self.ink.at.clamp(0.0, 1.0);
        let mix = |a: f32, b: f32| a + (b - a) * light;
        // Over an app the glass is a little stronger, as text can lie behind it.
        let strong = if behind.photo { 0.20 } else { 0.0 };
        let strength = frosted(self.settings.get(Number::Glass), 0.02, mix(0.24, 0.30) + strong);
        let look = GlassLook {
            radius: m.corner,
            opacity: 1.0,
            tint: glass_color(self.settings.get(Number::Tint), self.settings.get(Number::Hue), light, strength),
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
        let foot = glass.b - PAD_BOTTOM * u;
        let (squeeze, ..) = self.places();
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
            if let (Some(label), true) = (&item.label, item.tag.at > 0.004 && self.settings.is(Switch::Names)) {
                let top = foot - m.icon * p.scale;
                self.draw_label(&f, (p.l + p.r) / 2.0, top - 10.0 * u, label, item.tag.at);
            }
        }
    }

    fn draw_item(&self, f: &Frame, item: &Item, p: &Seat, foot: f32, squeeze: f32, ink: Color) {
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
        let (dot, mark) = (item.dot.at.max(0.0), self.settings.get(Number::Mark));
        if dot > 0.01 && mark != 2 {
            let small = 3.4 * u * dot.min(1.0);
            let wide = small + if mark == 0 { (dot - 1.0).clamp(0.0, 1.2) * 9.0 * u } else { 0.0 };
            let front = (dot - 1.0).clamp(0.0, 1.0);
            let color = if self.settings.is(Switch::MarkColor) {
                alpha(self.accent(), 0.80 + 0.20 * front)
            } else {
                alpha(ink, 0.55 + 0.35 * front)
            };
            f.plain(Rect::around(middle, foot + 4.6 * u, wide, small), small, color, 0.0);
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

    // -----------------------------------------------------------------------
    // For the preview picture and measurements.

    pub fn gfx(&self) -> &Gfx {
        &self.gfx
    }

    /// Fills in made-up status values.
    pub fn pretend(&mut self) {
        self.status = Status {
            net: Net::Wifi(4),
            volume: Some(Volume { level: 0.6, muted: false }),
            battery: Some(Battery { percent: 82, charging: false }),
            time: [self.time()[0].clone(), self.time()[1].clone(), "9:41".into()],
        };
        self.named = Front { name: "File Explorer".into(), window: 1, item: 1, ..Default::default() };
        self.update_bar();
        self.shown.jump(1.0);
    }

    /// A panel that is open already, for the preview picture. With `part`, it hangs
    /// from the menu bar.
    pub fn pretend_panel(&mut self, kind: PanelKind, owner: u32, part: Option<Part>, strip: Strip, hot: Option<Action>) -> Result<Panel> {
        self.bar.open = part;
        let page = if kind == PanelKind::Menu {
            let rows = part.map_or_else(|| self.menu_rows(owner), |p| menus::rows(p, &self.named, self.status.battery));
            pages::menu(Kit::new(&self.gfx, self.metrics.unit, self.look(), &mut self.texts), &rows)?
        } else if kind == PanelKind::Ask {
            pages::ask(Kit::new(&self.gfx, self.metrics.unit, self.look(), &mut self.texts), crate::system::Power::Restart)?
        } else {
            self.live_page(kind)?
        };
        let room = match part {
            Some(part) => self.room_below(part),
            None if kind == PanelKind::Search => self.room_for_search(),
            None if kind == PanelKind::Ask => self.room_in_the_middle(0.3),
            None => self.room(owner),
        };
        let mut panel = Panel::new(self.handles.panel, kind, owner, page, self.metrics.unit, self.look(), room);
        panel.pretend(&self.gfx, strip, hot);
        Ok(panel)
    }

    /// Words in the search field, for the preview picture.
    pub fn pretend_query(&mut self, query: &str) {
        self.query = query.into();
    }

    pub fn draw_bar(&self, target: &Target) {
        self.bar.draw(&mut self.gfx.frame(target, self.metrics.unit));
    }

    pub fn bar(&mut self) -> &mut Bar {
        &mut self.bar
    }

    /// The Start menu, and what is needed to draw it.
    pub fn start_menu(&mut self) -> (&mut StartMenu, &Gfx, &mut Texts) {
        (&mut self.start, &self.gfx, &mut self.texts)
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
        let (glass, places) = self.layout();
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

impl Drop for Dock {
    /// Gives the space on the screen back.
    fn drop(&mut self) {
        if self.post.is_some() {
            taskbar::release(self.handles.hub);
            taskbar::release(self.handles.bar);
        }
    }
}
