//! The pages of the settings window. They are put together anew for every image
//! that is drawn, so everything on them can glide to where it belongs.

use crate::art::{Logo, Start, BLUE, LOGOS, STARTS};
use crate::gfx::*;
use crate::motion::*;
use crate::pictures::{Own, Place};
use crate::settings::{Number, Settings, Switch, STYLES};
use crate::ui::*;
use windows::core::Result;

/// The pages, in the order of the list at the left.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Section {
    #[default]
    Look,
    Dock,
    Apps,
    Bar,
    Start,
    Clock,
    General,
}

impl Section {
    pub const ALL: [Section; 7] = [Section::Look, Section::Dock, Section::Apps, Section::Bar, Section::Start, Section::Clock, Section::General];

    pub fn name(self) -> &'static str {
        match self {
            Section::Look => "Appearance",
            Section::Dock => "Dock",
            Section::Apps => "Apps in the Dock",
            Section::Bar => "Menu Bar",
            Section::Start => "Start Menu",
            Section::Clock => "Clock",
            Section::General => "General",
        }
    }

    /// Its symbol and the colour of the tile under it.
    fn sign(self) -> (&'static str, Color) {
        match self {
            Section::Look => ("\u{E790}", [0.93, 0.31, 0.52, 1.0]),
            Section::Dock => ("\u{E90E}", [0.16, 0.48, 0.98, 1.0]),
            Section::Apps => ("\u{E71D}", [0.62, 0.35, 0.92, 1.0]),
            Section::Bar => ("\u{E700}", [0.20, 0.66, 0.90, 1.0]),
            Section::Start => ("\u{E80A}", [0.96, 0.55, 0.16, 1.0]),
            Section::Clock => ("\u{E823}", [0.19, 0.70, 0.40, 1.0]),
            Section::General => ("\u{E713}", [0.50, 0.51, 0.55, 1.0]),
        }
    }

    pub fn next(self, forward: bool) -> Section {
        let now = self as usize;
        Section::ALL[if forward { (now + 1).min(Section::ALL.len() - 1) } else { now.saturating_sub(1) }]
    }
}

/// An app on the page "Apps in the Dock".
pub struct Shown {
    pub number: u32,
    pub name: String,
    pub icon: Option<Picture>,
    /// It has a picture that the user chose.
    pub own: bool,
}

/// What the pages show.
pub struct Facts {
    pub settings: Settings,
    pub dark: bool,
    pub startup: bool,
    /// This PC has a battery.
    pub battery: bool,
    /// It has more than one screen.
    pub screens: bool,
    /// The pinned apps, by their numbers on the dock.
    pub pins: Vec<Shown>,
    /// The others that match the search, by their numbers in the Start menu.
    pub others: Vec<Shown>,
    /// The user's own pictures for the menu bar and the Start button.
    pub own: [Option<Own>; 2],
}

/// What the window itself remembers, and what the pages depend on.
#[derive(Default)]
pub struct State {
    pub section: Section,
    /// What was typed into the search field.
    pub query: String,
    /// The user is asked whether everything should really be reset.
    pub sure: bool,
    /// The file chosen for this place could not be read.
    pub bad: Option<Place>,
    /// The window has the keyboard.
    pub active: bool,
}

/// Values on their way to a new one, by the action they belong to.
#[derive(Default)]
pub struct Motions(Vec<(Action, Spring)>);

impl Motions {
    /// Sends it there, and tells where it is now. New ones are there at once.
    fn ease(&mut self, key: Action, to: f32) -> f32 {
        if let Some((_, spring)) = self.0.iter_mut().find(|m| m.0 == key) {
            spring.to = to;
            return spring.at;
        }
        self.0.push((key, Spring::new(to, Feel { speed: 22.0, damping: 0.86 })));
        to
    }

    pub fn step(&mut self, dt: f32) {
        self.0.iter_mut().for_each(|m| m.1.step(dt, 0.002));
    }

    pub fn moving(&self) -> bool {
        self.0.iter().any(|m| m.1.moving())
    }
}

// ---------------------------------------------------------------------------
// The list at the left. Its page covers the whole window.

/// Around the list, and how wide it is.
pub const INSET: f32 = 8.0;
pub const SIDE: f32 = 204.0;
/// Height of the title above the page, which stays while the page scrolls.
pub const HEAD: f32 = 52.0;

pub fn side(mut k: Kit, m: &mut Motions, state: &State, icon: Option<&Picture>, high: f32) -> Result<Page> {
    let (u, t) = (k.u, k.theme);
    let area = Rect { l: INSET * u, t: INSET * u, r: (INSET + SIDE) * u, b: high - INSET * u }.snapped();
    k.glass(area, 15.0);

    // The three lights of a Mac window. The last one is off, as the window has a
    // fixed size.
    let grey = if t.dark { [1.0, 1.0, 1.0, 0.20] } else { [0.0, 0.0, 0.0, 0.16] };
    let light = |i: usize| Rect::around(area.l + (20.0 + 20.0 * i as f32) * u, area.t + 20.0 * u, 12.5 * u, 12.5 * u);
    let lights = [
        (Action::CloseSettings, rgb(255, 95, 87), "\u{E8BB}"),
        (Action::MinimizeSettings, rgb(254, 188, 46), "\u{E921}"),
    ];
    let spots = [0, 1].map(|i| k.spot(light(i).grow(3.0 * u), 9.0, lights[i].0, Lit::No));
    for (i, (_, color, _)) in lights.iter().enumerate() {
        k.plain(light(i), 6.3, if state.active { *color } else { grey });
    }
    k.plain(light(2), 6.3, grey);
    k.when(spots, |k| {
        for (i, (_, color, symbol)) in lights.iter().enumerate() {
            k.plain(light(i), 6.3, *color);
            let mark = k.symbol(symbol, 6.5)?;
            k.middle(mark, light(i).cx(), light(i).cy(), [0.0, 0.0, 0.0, 0.62]);
        }
        Ok(())
    })?;

    // Who this is.
    let badge = Rect::new(area.l + 13.0 * u, area.t + 44.0 * u, 38.0 * u, 38.0 * u);
    if let Some(icon) = icon {
        k.image(badge, icon.clone(), 0.0);
    }
    let name = k.text("Glass Dock", 14.0, 650, area.w())?;
    k.left(name, badge.r + 9.0 * u, badge.cy() - 8.0 * u, t.ink);
    let version = k.text(concat!("Version ", env!("CARGO_PKG_VERSION")), 11.5, 400, area.w())?;
    k.left(version, badge.r + 9.0 * u, badge.cy() + 9.0 * u, t.dim);

    let line = 33.0 * u;
    let top = badge.b + 14.0 * u;
    let row = |i: f32| Rect::new(area.l + 8.0 * u, top + i * line, area.w() - 16.0 * u, line - 3.0 * u);
    let now = m.ease(Action::Nothing, state.section as usize as f32);
    k.plain(row(now), 8.0, if state.active { t.accent } else { grey });
    for (i, section) in Section::ALL.into_iter().enumerate() {
        let area = row(i as f32);
        k.spot(area, 8.0, Action::Settings(section), if section == state.section { Lit::No } else { Lit::Glow });
        let (symbol, color) = section.sign();
        let tile = Rect::around(area.l + 18.0 * u, area.cy(), 20.0 * u, 20.0 * u).snapped();
        if section == state.section {
            k.plain(tile.grow(1.0 * u), 6.5, [1.0, 1.0, 1.0, 0.34]); // it may have the same colour
        }
        k.plain(tile, 5.5, color);
        let symbol = k.symbol(symbol, 11.5)?;
        k.middle(symbol, tile.cx(), tile.cy(), WHITE);
        let name = k.text(section.name(), 13.0, 500, area.w() - 40.0 * u)?;
        let chosen = state.active && (now - i as f32).abs() < 0.5;
        k.left(name, tile.r + 9.0 * u, area.cy(), if chosen { WHITE } else { t.ink });
    }
    Ok(k.finish(area.r, high))
}

// ---------------------------------------------------------------------------
// The pages.

enum Control {
    Switch(bool, Action),
    /// What the left and the right end mean.
    Slider(Number, [&'static str; 2]),
    Choice(Number, &'static [&'static str]),
    Button(&'static str, Action, bool),
    Buttons([(&'static str, Action); 2]),
    /// All hues, for the user's own colour.
    Hues,
    Text(&'static str),
}

struct Line {
    title: &'static str,
    about: &'static str,
    control: Control,
    /// Has no effect now, so it is shown faintly.
    off: bool,
}

fn line(title: &'static str, about: &'static str, control: Control) -> Line {
    Line { title, about, control, off: false }
}

struct Maker<'a, 'b> {
    k: Kit<'a>,
    m: &'b mut Motions,
    facts: &'b Facts,
    l: f32,
    w: f32,
    y: f32,
    /// What is above or below this cannot be seen and is left out.
    seen: (f32, f32),
}

/// A page, between the edges `l` and `r` of the window. Its top is at 0. Of a long
/// one, only the part `seen` is needed.
pub fn main(k: Kit, m: &mut Motions, state: &State, facts: &Facts, (l, r): (f32, f32), seen: (f32, f32)) -> Result<Page> {
    let mut p = Maker { k, m, facts, l, w: r - l, y: 2.0, seen };
    match state.section {
        Section::Look => p.look()?,
        Section::Dock => p.dock(state)?,
        Section::Apps => p.apps(state)?,
        Section::Bar => p.bar(state)?,
        Section::Start => p.start()?,
        Section::Clock => p.clock()?,
        Section::General => p.general(state)?,
    }
    let (w, h) = (r, p.y + 6.0 * p.k.u);
    Ok(p.k.finish(w, h))
}

impl Maker<'_, '_> {
    fn flip(&self, title: &'static str, about: &'static str, what: Switch) -> Line {
        line(title, about, Control::Switch(self.facts.settings.is(what), Action::Flip(what)))
    }

    fn look(&mut self) -> Result<()> {
        self.styles()?;
        self.modes()?;
        self.colors("Accent colour", Number::Accent)?;
        self.colors("Glass colour", Number::Tint)?;
        let s = &self.facts.settings;
        if s.get(Number::Accent) as usize == ACCENTS.len() || s.get(Number::Tint) as usize > ACCENTS.len() {
            self.card(&[line("Your own colour", "Move it to the colour you like.", Control::Hues)])?;
        }
        let icons = self.flip("Mac-style icons", "Puts every icon on the same rounded tile.", Switch::Tiles);
        let glass = line("Glass", "Of the dock and the clock", Control::Slider(Number::Glass, ["Clear", "Frosted"]));
        self.card(&[glass, icons])?;
        self.card(&[line("Animations", "", Control::Choice(Number::Speed, &["Calm", "Normal", "Quick", "Off"]))])
    }

    fn dock(&mut self, state: &State) -> Result<()> {
        self.card(&[
            line("Size", "", Control::Slider(Number::Icon, ["Small", "Large"])),
            line("Magnification", "", Control::Slider(Number::Magnify, ["Off", "Large"])),
            line("Space between icons", "", Control::Slider(Number::Gap, ["Tight", "Wide"])),
            line("Corners", "", Control::Slider(Number::Corners, ["Square", "Round"])),
            line("Distance from the edge", "", Control::Slider(Number::Lift, ["None", "Far"])),
        ])?;
        self.card(&[line("Hide the dock", "", Control::Choice(Number::Hide, &["Never", "Behind windows", "Always"]))])?;
        self.starts()?;
        self.own_picture(Place::Start, state)?;
        let still = self.facts.settings.get(Number::Speed) == 3;
        let accent = self.flip("Marks in the accent colour", "", Switch::MarkColor);
        self.card(&[
            line("Mark below open apps", "", Control::Choice(Number::Mark, &["Dot and line", "Dots", "None"])),
            Line { off: self.facts.settings.get(Number::Mark) == 2, ..accent },
        ])?;
        let lines = [
            Line { off: still, ..self.flip("Genie effect", "Windows pour into the dock when you minimise them.", Switch::Genie) },
            Line { off: still, ..self.flip("Icons hop while an app opens", "", Switch::Hop) },
            self.flip("Show names above icons", "", Switch::Names),
            self.flip("Show windows above an icon", "Stay on an icon for a moment to see them.", Switch::Previews),
            self.flip("A click minimises the app in front", "", Switch::ClickAway),
            self.flip("Trash in the dock", "", Switch::Trash),
        ];
        self.card(&lines)
    }

    fn bar(&mut self, state: &State) -> Result<()> {
        self.logos()?;
        self.own_picture(Place::Bar, state)?;
        self.card(&[line("Show the menu bar", "", Control::Choice(Number::BarShow, &["Always", "At the top edge", "Never"]))])?;
        self.card(&[
            line("Size", "", Control::Slider(Number::BarSize, ["Small", "Large"])),
            line("Background", "", Control::Slider(Number::Bar, ["See-through", "Frosted"])),
        ])?;
        self.heading("Show in the menu bar")?;
        let has = |mut line: Line, on: bool| {
            line.off = !on;
            line
        };
        let s = &self.facts.settings;
        let lines = [
            self.flip("Menus of the app in front", "File, Edit, View, Window and Help", Switch::Menus),
            self.flip("Sound", "", Switch::Sound),
            has(self.flip("Battery", "", Switch::Battery), self.facts.battery),
            has(self.flip("Battery percentage", "", Switch::Percent), self.facts.battery && s.is(Switch::Battery)),
            self.flip("Wi-Fi", "", Switch::Wifi),
            self.flip("Search", "", Switch::Search),
            self.flip("Control Centre", "", Switch::Control),
            has(self.flip("Arrow to the Windows taskbar", "For the icons of apps in the background.", Switch::Tray), s.is(Switch::Replace)),
        ];
        self.card(&lines)?;
        self.heading("Clock")?;
        let lines = [
            line("Time", "", Control::Choice(Number::BarTime, &["Like Windows", "12 hours", "24 hours"])),
            self.flip("Seconds", "Needs a little more power.", Switch::Seconds),
            self.flip("Day of the week", "", Switch::Weekday),
            self.flip("Date", "", Switch::Date),
        ];
        self.card(&lines)
    }

    fn start(&mut self) -> Result<()> {
        let key = self.flip("Open with the Windows key", "Ctrl + Esc still opens the Windows Start menu.", Switch::WinKey);
        self.card(&[key])?;
        self.card(&[
            line("Place", "", Control::Choice(Number::StartPlace, &["In the middle", "At the left"])),
            line("Pinned apps side by side", "", Control::Choice(Number::Columns, &["5", "6", "7", "8"])),
            self.flip("Open with all apps", "Instead of the pinned ones.", Switch::StartAll),
            self.flip("Show recent files", "The files you opened last, below the pinned apps.", Switch::Recent),
        ])?;
        self.card(&[line("Pin an app, or take it away", "Do this in the Start menu itself.", Control::Text("Right-click the app"))])
    }

    fn clock(&mut self) -> Result<()> {
        let show = self.flip("Show a clock on the desktop", "It lies on your wallpaper, behind all windows.", Switch::Clock);
        self.card(&[show])?;
        if !self.facts.settings.is(Switch::Clock) {
            return Ok(());
        }
        self.card(&[
            line("Size", "", Control::Choice(Number::ClockSize, &["Small", "Medium", "Large"])),
            line("Time", "", Control::Choice(Number::ClockTime, &["Like Windows", "12 hours", "24 hours"])),
            self.flip("Date", "", Switch::ClockDate),
        ])?;
        self.card(&[
            line("Style", "", Control::Choice(Number::ClockGlass, &["On glass", "Only text"])),
            line("Digits", "", Control::Choice(Number::ClockWeight, &["Thin", "Normal", "Bold"])),
            line("Colour", "", Control::Choice(Number::ClockColor, &["Black or white", "Accent colour"])),
        ])?;
        self.card(&[
            line("Move it", "", Control::Text("Drag it on the desktop")),
            self.flip("Lock its place", "Then it cannot be moved by accident.", Switch::ClockLock),
        ])
    }

    fn general(&mut self, state: &State) -> Result<()> {
        let lines = [
            line("Start with Windows", "", Control::Switch(self.facts.startup, Action::Startup)),
            self.flip("Replace the Windows taskbar", "It comes back when you switch this off or quit.", Switch::Replace),
            Line { off: !self.facts.screens, ..self.flip("Show on every screen", "Each one gets a dock, a menu bar and a Start menu.", Switch::Screens) },
            self.flip("List Glass Dock with your apps", "So you find these settings in the Start menu.", Switch::Listed),
        ];
        self.card(&lines)?;
        self.card(&[line("Get the Windows taskbar back", "Works at any time, and quits Glass Dock.", Control::Text("Ctrl + Alt + D"))])?;
        let (name, about) = if state.sure {
            ("Reset Now", "Click again to reset everything here.")
        } else {
            ("Reset…", "Your apps stay in the dock.")
        };
        self.card(&[
            line("Reset all settings", about, Control::Button(name, Action::Reset, state.sure)),
            line("Quit Glass Dock", "The Windows taskbar comes back.", Control::Button("Quit", Action::Quit, false)),
        ])
    }

    // -----------------------------------------------------------------------
    // Pieces of pages.

    /// The ground for a group of rows.
    fn ground(&mut self, h: f32) -> Rect {
        let (u, dark) = (self.k.u, self.k.theme.dark);
        let area = Rect::new(self.l, self.y, self.w, h).snapped();
        self.k.plain(area, 12.0, if dark { [1.0, 1.0, 1.0, 0.085] } else { [0.0, 0.0, 0.0, 0.055] });
        self.k.plain(area.grow(-1.0), 12.0 - 1.0 / u, if dark { [0.155, 0.155, 0.170, 0.94] } else { [1.0, 1.0, 1.0, 0.92] });
        self.y = area.b + 13.0 * u;
        area
    }

    fn rule(&mut self, area: Rect, y: f32) {
        let u = self.k.u;
        let color = alpha(self.k.theme.line, 0.7);
        self.k.plain(Rect::new(area.l + 14.0 * u, y.round(), area.w() - 28.0 * u, 1.0), 0.0, color);
    }

    fn heading(&mut self, text: &str) -> Result<()> {
        let u = self.k.u;
        let text = self.k.text(text, 12.5, 650, self.w)?;
        let color = self.k.theme.dim;
        self.y += 3.0 * u;
        self.k.left(text, self.l + 4.0 * u, self.y + 7.0 * u, color);
        self.y += 20.0 * u;
        Ok(())
    }

    fn card(&mut self, lines: &[Line]) -> Result<()> {
        let u = self.k.u;
        let high = |l: &Line| match l.control {
            Control::Slider(..) => 53.0 * u,
            Control::Hues => 53.0 * u,
            _ if !l.about.is_empty() => 51.0 * u,
            _ => 41.0 * u,
        };
        let area = self.ground(lines.iter().map(high).sum());
        let mut y = area.t;
        for (i, l) in lines.iter().enumerate() {
            if i > 0 {
                self.rule(area, y);
            }
            self.row(l, Rect::new(area.l, y, area.w(), high(l)))?;
            y += high(l);
        }
        Ok(())
    }

    fn row(&mut self, l: &Line, area: Rect) -> Result<()> {
        let (u, t) = (self.k.u, self.k.theme);
        let faint = if l.off { 0.42 } else { 1.0 };
        let r = area.r - 14.0 * u;
        if let (Control::Switch(_, action), false) = (&l.control, l.off) {
            self.k.spot(area, 12.0, *action, Lit::No); // all of the row can be clicked
        }
        let x = area.l + 14.0 * u;
        let title = self.k.text(l.title, 13.0, 500, area.w() * 0.66)?;
        let up = if l.about.is_empty() { 0.0 } else { 8.5 * u };
        self.k.left(title, x, area.cy() - up, alpha(t.ink, faint));
        if !l.about.is_empty() {
            let about = self.k.text(l.about, 11.5, 400, area.w() * 0.72)?;
            self.k.left(about, x, area.cy() + up, alpha(t.dim, faint));
        }
        match &l.control {
            Control::Switch(on, action) => {
                let at = self.m.ease(*action, if *on { 1.0 } else { 0.0 });
                let before = self.k.page.pieces.len();
                self.k.switch(r, area.cy(), at);
                if l.off {
                    for piece in &mut self.k.page.pieces[before..] {
                        if let Piece::Plain(_, _, color) = piece {
                            color[3] *= 0.45;
                        }
                    }
                }
            }
            Control::Slider(which, ends) => self.slider(*which, *ends, Rect::new(r - 236.0 * u, area.t + 9.0 * u, 236.0 * u, 20.0 * u))?,
            Control::Choice(which, names) => self.choice(*which, names, r, area.cy())?,
            Control::Button(name, action, urgent) => {
                self.button(name, *action, *urgent, r, area.cy())?;
            }
            Control::Buttons(all) => {
                let mut r = r;
                for (name, action) in all.iter().rev() {
                    r = self.button(name, *action, false, r, area.cy())? - 8.0 * u;
                }
            }
            Control::Hues => self.hues(Rect::new(r - 236.0 * u, area.cy() - 10.0 * u, 236.0 * u, 20.0 * u)),
            Control::Text(text) => {
                let text = self.k.text(text, 12.5, 500, 200.0 * u)?;
                self.k.right(text, r, area.cy(), t.dim);
            }
        }
        Ok(())
    }

    /// A button that ends at `r`. Returns where it begins.
    fn button(&mut self, name: &str, action: Action, urgent: bool, r: f32, cy: f32) -> Result<f32> {
        let (u, t) = (self.k.u, self.k.theme);
        let name = self.k.text(name, 12.5, 500, 200.0 * u)?;
        let w = name.w + 26.0 * u;
        let on = Rect::new(r - w, cy - 13.0 * u, w, 26.0 * u).snapped();
        self.k.plain(on, 13.0, if urgent { RED } else { t.cell });
        self.k.spot(on, 13.0, action, Lit::Glow);
        self.k.middle(name, on.cx(), on.cy(), if urgent { WHITE } else { t.ink });
        Ok(on.l)
    }

    /// A white knob that stands out a little.
    fn knob(&mut self, on: Rect, radius: f32) {
        let u = self.k.u;
        self.k.plain(on.moved(0.0, 0.8 * u).grow(1.0 * u), radius + 1.0, [0.0, 0.0, 0.0, 0.13]);
        self.k.plain(on.grow(0.5 * u), radius + 0.5, [0.0, 0.0, 0.0, 0.10]);
        self.k.plain(on, radius, WHITE);
    }

    fn slider(&mut self, which: Number, ends: [&str; 2], area: Rect) -> Result<()> {
        let (u, t) = (self.k.u, self.k.theme);
        let (least, most) = which.range();
        let value = (self.facts.settings.get(which) - least) as f32 / (most - least) as f32;
        self.k.spot(area, 10.0, Action::Slide(Slider::Setting(which)), Lit::No);
        let half = area.h() / 2.0;
        let track = Rect::around(area.cx(), area.cy(), area.w() - 8.0 * u, 4.6 * u);
        let x = area.l + half + value * (area.w() - 2.0 * half);
        self.k.plain(track, 2.3, t.cell);
        self.k.plain(Rect { r: x, ..track }, 2.3, t.accent);
        self.knob(Rect::around(x, area.cy(), 22.0 * u, 15.0 * u), 7.5);
        let y = area.b + 7.5 * u;
        let [left, right] = [self.k.text(ends[0], 10.5, 400, 100.0 * u)?, self.k.text(ends[1], 10.5, 400, 100.0 * u)?];
        self.k.left(left, track.l, y, t.dim);
        self.k.right(right, track.r, y, t.dim);
        Ok(())
    }

    /// A slider through all hues.
    fn hues(&mut self, area: Rect) {
        let (u, dark) = (self.k.u, self.k.theme.dark);
        let (least, most) = Number::Hue.range();
        let now = self.facts.settings.get(Number::Hue);
        self.k.spot(area, 10.0, Action::Slide(Slider::Setting(Number::Hue)), Lit::No);
        let half = area.h() / 2.0;
        let track = Rect::around(area.cx(), area.cy(), area.w() - 8.0 * u, 7.0 * u);
        const PARTS: u32 = 120;
        for i in 0..PARTS {
            // Each one reaches to the end, and the next one lies on top of it.
            let l = track.l + (track.w() - 7.0 * u) * i as f32 / PARTS as f32;
            self.k.plain(Rect { l, ..track }, 3.5, accent(ACCENTS.len(), i * 360 / PARTS, dark));
        }
        let x = area.l + half + (now - least) as f32 / (most - least) as f32 * (area.w() - 2.0 * half);
        let knob = Rect::around(x, area.cy(), 20.0 * u, 20.0 * u);
        self.knob(knob, 10.0);
        self.k.plain(knob.grow(-3.0 * u), 7.0, accent(ACCENTS.len(), now, dark));
    }

    /// A few choices side by side. The light behind the chosen one glides.
    fn choice(&mut self, which: Number, names: &[&str], r: f32, cy: f32) -> Result<()> {
        let (u, t) = (self.k.u, self.k.theme);
        let least = which.range().0;
        let now = self.facts.settings.get(which) - least;
        let texts = names.iter().map(|n| self.k.text(n, 12.5, 500, 160.0 * u)).collect::<Result<Vec<_>>>()?;
        let wide = texts.iter().fold(20.0 * u, |w: f32, p| w.max(p.w)) + 20.0 * u;
        let whole = Rect::new(r - wide * names.len() as f32, cy - 14.0 * u, wide * names.len() as f32, 28.0 * u);
        self.k.plain(whole, 9.0, alpha(t.cell, 0.72));
        let at = self.m.ease(Action::Choose(which, least), now as f32);
        let cell = |i: f32| Rect::new(whole.l + i * wide, whole.t, wide, whole.h()).grow(-2.0 * u);
        if t.dark {
            self.k.plain(cell(at), 7.0, [1.0, 1.0, 1.0, 0.24]);
        } else {
            self.knob(cell(at), 7.0);
        }
        for (i, text) in texts.into_iter().enumerate() {
            let on = cell(i as f32);
            self.k.spot(on, 7.0, Action::Choose(which, least + i as u32), if i as u32 == now { Lit::No } else { Lit::Glow });
            self.k.middle(text, on.cx(), on.cy(), t.ink);
        }
        Ok(())
    }

    /// Light and dark, as two small desktops.
    fn modes(&mut self) -> Result<()> {
        let (u, t) = (self.k.u, self.k.theme);
        let area = self.ground(100.0 * u);
        let title = self.k.text("Mode", 13.0, 500, area.w())?;
        self.k.left(title, area.l + 14.0 * u, area.cy() - 8.5 * u, t.ink);
        let about = self.k.text("For the dock, Windows and its apps", 11.5, 400, area.w() * 0.55)?;
        self.k.left(about, area.l + 14.0 * u, area.cy() + 8.5 * u, t.dim);
        for (i, (name, dark)) in [("Light", false), ("Dark", true)].into_iter().enumerate() {
            let on = Rect::new(area.r - (14.0 + 84.0 * (2 - i) as f32 - 8.0) * u, area.t + 12.0 * u, 76.0 * u, 52.0 * u).snapped();
            let chosen = dark == self.facts.dark;
            if chosen {
                self.k.plain(on.grow(3.0 * u), 11.0, t.accent);
                self.k.plain(on.grow(1.2 * u), 9.2, if t.dark { [0.155, 0.155, 0.170, 1.0] } else { WHITE });
            }
            let (sky, window, bar, dock) = match dark {
                false => (rgb(126, 182, 240), rgb(250, 250, 252), rgb(214, 218, 226), [1.0, 1.0, 1.0, 0.62]),
                true => (rgb(40, 52, 96), rgb(44, 44, 50), rgb(84, 84, 94), [1.0, 1.0, 1.0, 0.24]),
            };
            self.k.plain(on, 8.0, sky);
            let sheet = Rect::new(on.l + 15.0 * u, on.t + 9.0 * u, 46.0 * u, 27.0 * u);
            self.k.plain(sheet, 4.0, window);
            for (n, w) in [30.0, 20.0].into_iter().enumerate() {
                self.k.plain(Rect::new(sheet.l + 8.0 * u, sheet.t + (9.0 + 7.0 * n as f32) * u, w * u, 3.0 * u), 1.5, bar);
            }
            self.k.plain(Rect::around(on.cx(), on.b - 7.0 * u, 34.0 * u, 7.0 * u), 3.0, dock);
            for n in 0..4 {
                let x = on.cx() + (n as f32 - 1.5) * 7.0 * u;
                self.k.plain(Rect::around(x, on.b - 7.0 * u, 4.4 * u, 4.4 * u), 1.3, ACCENTS[[0, 6, 4, 2][n]].1);
            }
            self.k.spot(Rect { b: area.b - 8.0 * u, ..on }, 8.0, Action::Dark(dark), Lit::No);
            let name = self.k.text(name, 12.0, if chosen { 650 } else { 450 }, on.w())?;
            self.k.middle(name, on.cx(), on.b + 14.0 * u, t.ink);
        }
        Ok(())
    }

    /// All colours as dots. The last one is the user's own, and glass can also have
    /// none, which comes first.
    fn colors(&mut self, title: &str, which: Number) -> Result<()> {
        let (u, t) = (self.k.u, self.k.theme);
        let area = self.ground(51.0 * u);
        let (now, last) = (self.facts.settings.get(which), which.range().1);
        let hue = self.facts.settings.get(Number::Hue);
        // Where the first of `ACCENTS` is.
        let first = last - ACCENTS.len() as u32;
        let title = self.k.text(title, 13.0, 500, area.w())?;
        self.k.left(title, area.l + 14.0 * u, area.cy() - 8.5 * u, t.ink);
        let name = match now.checked_sub(first) {
            None => "None",
            Some(i) => ACCENTS.get(i as usize).map_or("Your own", |a| a.0),
        };
        let name = self.k.text(name, 11.5, 400, area.w())?;
        self.k.left(name, area.l + 14.0 * u, area.cy() + 8.5 * u, t.dim);
        for i in 0..=last {
            let (x, y) = (area.r - (25.0 + 29.0 * (last - i) as f32) * u, area.cy());
            let action = Action::Choose(which, i);
            let on = self.m.ease(action, if i == now { 1.0 } else { 0.0 });
            self.k.spot(Rect::around(x, y, 28.0 * u, 28.0 * u), 14.0, action, Lit::Glow);
            let dot = |side: f32| Rect::around(x, y, side * u, side * u);
            if i < first {
                self.k.plain(dot(19.0), 9.5, t.cell);
                let stroke = self.k.symbol("\u{E738}", 9.0)?;
                if on < 0.5 {
                    self.k.middle(stroke, x, y, t.dim);
                }
            } else if i == last {
                // All hues around the chosen one.
                for part in 0..8 {
                    let (sin, cos) = (part as f32 * std::f32::consts::FRAC_PI_4).sin_cos();
                    let around = Rect::around(x + 7.3 * u * cos, y + 7.3 * u * sin, 5.6 * u, 5.6 * u);
                    self.k.plain(around, 2.8, accent(ACCENTS.len(), part * 45, t.dark));
                }
                self.k.plain(dot(13.5), 6.75, accent(ACCENTS.len(), hue, t.dark));
            } else {
                self.k.plain(dot(19.0), 9.5, accent((i - first) as usize, hue, t.dark));
            }
            if on > 0.01 {
                let color = if i < first { t.ink } else { WHITE };
                self.k.plain(dot(7.0 * on), 3.5 * on, color);
            }
        }
        Ok(())
    }

    /// The ready-made looks, each as a small screen.
    fn styles(&mut self) -> Result<()> {
        let (u, t) = (self.k.u, self.k.theme);
        let area = self.ground(104.0 * u);
        let now = self.facts.settings.style();
        let wide = (area.w() - 20.0 * u) / STYLES.len() as f32;
        for (i, (name, v)) in STYLES.iter().enumerate() {
            let on = Rect::new(area.l + 10.0 * u + i as f32 * wide + 6.0 * u, area.t + 13.0 * u, wide - 12.0 * u, 56.0 * u).snapped();
            let chosen = now == Some(i);
            if chosen {
                self.k.plain(on.grow(3.0 * u), 11.0, t.accent);
                self.k.plain(on.grow(1.2 * u), 9.2, if t.dark { [0.155, 0.155, 0.170, 1.0] } else { WHITE });
            }
            let (sky, far) = if t.dark { (rgb(40, 52, 96), rgb(66, 60, 128)) } else { (rgb(126, 182, 240), rgb(160, 190, 246)) };
            self.k.plain(on, 8.0, sky);
            self.k.plain(Rect { t: on.t + 20.0 * u, ..on }, 8.0, far);
            let [icon, _, gap, glass, tint, corners, lift, mark, bar, size] = *v;
            // The menu bar with the dock's sign, then the dock with its icons.
            let strip = Rect { b: on.t + 7.0 * u * size as f32 / 100.0, ..on };
            self.k.plain(strip, 3.0, [1.0, 1.0, 1.0, 0.04 + 0.34 * bar as f32 / 100.0]);
            self.k.plain(Rect::new(on.l + 6.0 * u, strip.cy() - 0.8 * u, 12.0 * u, 1.6 * u), 0.8, [1.0, 1.0, 1.0, 0.85]);
            let (side, space) = (icon as f32 * 0.23 * u, gap as f32 * 0.23 * u);
            let high = side + 5.0 * u;
            let b = on.b - (1.2 + 0.28 * lift as f32) * u;
            let sheet = Rect { l: on.cx() - 2.5 * (side + space) - 1.5 * u, t: b - high, r: on.cx() + 2.5 * (side + space) + 1.5 * u, b };
            let round = high / u * corners as f32 / 100.0;
            self.k.plain(sheet.grow(0.7 * u), round + 0.7, [1.0, 1.0, 1.0, 0.34]);
            let mut color = glass_color(tint, 0, if t.dark { 0.0 } else { 1.0 }, frosted(glass, 0.02, 0.30));
            color[3] = (color[3] + 0.10).min(0.94);
            self.k.plain(sheet, round, color);
            for n in 0..5 {
                let x = on.cx() + (n as f32 - 2.0) * (side + space);
                let y = sheet.t + 1.8 * u + side / 2.0;
                self.k.plain(Rect::around(x, y, side, side), side / u * 0.27, ACCENTS[[0, 6, 4, 2, 1][n]].1);
                if n < 2 {
                    let w = if mark == 0 && n == 0 { 3.4 } else { 1.3 };
                    self.k.plain(Rect::around(x, y + side / 2.0 + 1.5 * u, w * u, 1.3 * u), 0.65, [1.0, 1.0, 1.0, 0.85]);
                }
            }
            self.k.spot(Rect { b: area.b - 8.0 * u, ..on }, 8.0, Action::Style(i), Lit::No);
            let name = self.k.text(name, 12.0, if chosen { 650 } else { 450 }, on.w())?;
            self.k.middle(name, on.cx(), on.b + 15.0 * u, t.ink);
        }
        Ok(())
    }

    /// Signs to choose from, side by side below a title. `draw` puts one of them on
    /// its tile.
    #[allow(clippy::type_complexity)]
    fn signs(&mut self, title: &str, which: Number, order: &[usize], side: f32, draw: &dyn Fn(&mut Self, usize, Rect, bool) -> Result<Action>) -> Result<()> {
        let (u, t) = (self.k.u, self.k.theme);
        let area = self.ground((side + 49.0) * u);
        let now = self.facts.settings.get(which) as usize;
        let title = self.k.text(title, 13.0, 500, area.w())?;
        self.k.left(title, area.l + 14.0 * u, area.t + 17.0 * u, t.ink);
        if self.facts.own[if which == Number::Logo { 0 } else { 1 }].is_none() {
            let hint = self.k.text("+ is for a picture of your own", 11.5, 400, area.w())?;
            let x = area.r - 14.0 * u - hint.w;
            self.k.left(hint, x, area.t + 17.0 * u, t.dim);
        }
        let step = ((area.w() - 28.0 * u - side * u) / (order.len() - 1).max(1) as f32).min((side + 12.0) * u);
        for (n, i) in order.iter().copied().enumerate() {
            let on = Rect::new(area.l + 14.0 * u + n as f32 * step, area.t + 34.0 * u, side * u, side * u).snapped();
            let radius = side * 0.28;
            let chosen = self.m.ease(Action::Choose(which, i as u32), if i == now { 1.0 } else { 0.0 }).clamp(0.0, 1.0);
            if chosen > 0.01 {
                self.k.plain(on.grow(3.4 * u), radius + 3.4, alpha(t.accent, chosen));
                let card = if t.dark { [0.155, 0.155, 0.170, chosen] } else { [1.0, 1.0, 1.0, chosen] };
                self.k.plain(on.grow(1.5 * u), radius + 1.5, card);
            }
            let action = draw(self, i, on, i == now)?;
            self.k.spot(on, radius, action, Lit::Glow);
        }
        Ok(())
    }

    /// What is at the left end of the menu bar.
    fn logos(&mut self) -> Result<()> {
        // The user's own and nothing at all come last.
        let (mut order, last): (Vec<usize>, Vec<usize>) = (0..LOGOS.len()).partition(|i| !matches!(LOGOS[*i], Logo::Own | Logo::None));
        order.extend(last);
        let own = self.facts.own[0].clone();
        let plain = self.facts.settings.is(Switch::LogoPlain);
        self.signs("Icon at the top left", Number::Logo, &order, 26.0, &|p, i, on, chosen| {
            let (u, t) = (p.k.u, p.k.theme);
            if LOGOS[i] != Logo::Own {
                p.k.plain(on, 7.3, if chosen { t.accent } else { t.cell });
            }
            let ink = if chosen { WHITE } else { t.ink };
            let bar = |p: &mut Self, x: f32, y: f32, w: f32, h: f32, r: f32| p.k.plain(Rect::new(on.cx() + x * u, on.cy() + y * u, w * u, h * u), r, ink);
            match LOGOS[i] {
                Logo::Dock => {
                    for (x, side) in [(-7.9, 4.7), (-2.5, 7.8), (6.0, 4.7)] {
                        bar(p, x - if side > 5.0 { 0.0 } else { 0.3 }, 2.6 - side, side, side, 1.5);
                    }
                    bar(p, -9.2, 4.3, 18.4, 1.5, 0.7);
                }
                Logo::Windows => {
                    for (x, y) in [(-6.4, -6.4), (0.4, -6.4), (-6.4, 0.4), (0.4, 0.4)] {
                        bar(p, x, y, 6.0, 6.0, 0.3);
                    }
                }
                Logo::Symbol(s) => {
                    let sign = p.k.symbol(s, 14.0)?;
                    p.k.middle(sign, on.cx(), on.cy(), ink);
                }
                Logo::None => {
                    let sign = p.k.symbol("\u{E738}", 11.0)?;
                    p.k.middle(sign, on.cx(), on.cy(), alpha(ink, 0.6));
                }
                Logo::Own => return p.own_sign(own.as_ref(), Place::Bar, Number::Logo, i, on, if plain { ink } else { WHITE }),
            }
            Ok(Action::Choose(Number::Logo, i as u32))
        })
    }

    /// What the Start button shows.
    fn starts(&mut self) -> Result<()> {
        let (mut order, last): (Vec<usize>, Vec<usize>) = (0..STARTS.len()).partition(|i| STARTS[*i] != Start::Own);
        order.extend(last);
        let own = self.facts.own[1].clone();
        let accent = self.facts.settings.is(Switch::StartColor);
        self.signs("Start button", Number::StartIcon, &order, 38.0, &|p, i, on, _| {
            let (u, t) = (p.k.u, p.k.theme);
            if STARTS[i] == Start::Own {
                return p.own_sign(own.as_ref(), Place::Start, Number::StartIcon, i, on, WHITE);
            }
            let blue: Color = std::array::from_fn(|c| (BLUE[0][c] + BLUE[1][c]) / 2.0);
            p.k.plain(on, 10.6, if accent { t.accent } else { blue });
            // As `art::start` draws it, where the tile is 256 wide.
            let s = on.w() / 256.0;
            let bar = |p: &mut Self, x: f32, y: f32, w: f32, h: f32, r: f32| p.k.plain(Rect::new(on.l + x * s, on.t + y * s, w * s, h * s), r * s / u, WHITE);
            match STARTS[i] {
                Start::Windows => [(62.0, 62.0), (131.0, 62.0), (62.0, 131.0), (131.0, 131.0)].into_iter().for_each(|(x, y)| bar(p, x, y, 63.0, 63.0, 5.0)),
                Start::Dots => (0..9).for_each(|n| bar(p, 59.0 + (n % 3) as f32 * 52.0, 59.0 + (n / 3) as f32 * 52.0, 34.0, 34.0, 17.0)),
                Start::Dock => {
                    for (x, side) in [(50.0, 38.0), (96.0, 64.0), (168.0, 38.0)] {
                        bar(p, x, 153.0 - side, side, side, side * 0.28);
                    }
                    bar(p, 52.0, 164.0, 152.0, 12.0, 6.0);
                }
                _ => [(66.0, 66.0), (132.0, 66.0), (66.0, 132.0), (132.0, 132.0)].into_iter().for_each(|(x, y)| bar(p, x, y, 58.0, 58.0, 14.0)),
            }
            Ok(Action::Choose(Number::StartIcon, i as u32))
        })
    }

    /// The tile for the user's own picture. Without one yet, a click asks for it.
    fn own_sign(&mut self, own: Option<&Own>, place: Place, which: Number, i: usize, on: Rect, color: Color) -> Result<Action> {
        let (u, t) = (self.k.u, self.k.theme);
        let Some(own) = own else {
            self.k.plain(on, on.w() / u * 0.28, t.cell);
            let sign = self.k.symbol("\u{E710}", 11.0)?;
            self.k.middle(sign, on.cx(), on.cy(), t.ink);
            return Ok(Action::Picture(place));
        };
        if place == Place::Bar {
            self.k.plain(on, on.w() / u * 0.28, if color == WHITE || self.facts.settings.get(which) as usize != i { t.cell } else { t.accent });
        }
        let inside = on.grow(if place == Place::Bar { -3.0 * u } else { 0.0 });
        match &own.plain {
            Some(plain) if color != WHITE || place == Place::Bar && self.facts.settings.is(Switch::LogoPlain) => self.k.tinted(inside, plain.clone(), color),
            _ => self.k.image(inside, own.picture.clone(), 0.0),
        }
        Ok(Action::Choose(which, i as u32))
    }

    /// What can be done with the user's own picture, if that is chosen.
    fn own_picture(&mut self, place: Place, state: &State) -> Result<()> {
        let s = &self.facts.settings;
        let (at, chosen) = match place {
            Place::Start => (1, STARTS[s.get(Number::StartIcon) as usize] == Start::Own),
            _ => (0, LOGOS[s.get(Number::Logo) as usize] == Logo::Own),
        };
        let mut lines = Vec::new();
        if state.bad == Some(place) {
            lines.push(line("This file could not be used", "Try another picture, for example a PNG or JPG file.", Control::Button("Choose…", Action::Picture(place), false)));
        } else if chosen {
            let about = "The dock keeps a small copy of it, only on this PC.";
            lines.push(match &self.facts.own[at] {
                Some(_) => line("Your picture", about, Control::Buttons([("Remove", Action::NoPicture(place)), ("Change…", Action::Picture(place))])),
                None => line("Your picture", "It is not there any more.", Control::Button("Choose…", Action::Picture(place), false)),
            });
        }
        if let (Place::Bar, true, Some(own)) = (place, chosen, &self.facts.own[0]) {
            let plain = self.flip("In the colour of the text", "For pictures with a see-through background.", Switch::LogoPlain);
            lines.push(Line { off: own.plain.is_none(), ..plain });
        }
        if place == Place::Start && !chosen {
            lines.push(self.flip("Start button in the accent colour", "", Switch::StartColor));
        }
        if lines.is_empty() {
            return Ok(());
        }
        self.card(&lines)
    }

    // -----------------------------------------------------------------------
    // Apps in the dock.

    fn apps(&mut self, state: &State) -> Result<()> {
        let (u, t, facts) = (self.k.u, self.k.theme, self.facts);
        let high = 42.0 * u;
        let note = |p: &mut Self, text: &str| -> Result<()> {
            let area = p.ground(high);
            let text = p.k.text(text, 12.5, 400, area.w() - 28.0 * u)?;
            p.k.left(text, area.l + 14.0 * u, area.cy(), t.dim);
            Ok(())
        };
        if let Some(place @ Place::App(_)) = state.bad {
            let button = Control::Button("Choose…", Action::Picture(place), false);
            self.card(&[line("This file could not be used", "Try another picture, for example a PNG or JPG file.", button)])?;
        }
        if facts.pins.is_empty() {
            note(self, "No apps yet. Add some below.")?;
        } else {
            let area = self.ground(facts.pins.len() as f32 * high);
            let last = facts.pins.len() - 1;
            for (i, app) in facts.pins.iter().enumerate() {
                let row = Rect::new(area.l, area.t + i as f32 * high, area.w(), high);
                if self.app(row, i, app)? {
                    self.round(row.r - 26.0 * u, row.cy(), "\u{E738}", Action::Unpin(app.number), true)?;
                    self.round(row.r - 58.0 * u, row.cy(), "\u{E70D}", Action::Shift(app.number, 1), i < last)?;
                    self.round(row.r - 86.0 * u, row.cy(), "\u{E70E}", Action::Shift(app.number, -1), i > 0)?;
                    // Another picture for it, and back to its own.
                    self.round(row.r - 118.0 * u, row.cy(), "\u{E8B9}", Action::Picture(Place::App(app.number)), true)?;
                    if app.own {
                        self.round(row.r - 146.0 * u, row.cy(), "\u{E7A7}", Action::NoPicture(Place::App(app.number)), true)?;
                    }
                }
            }
        }

        if !facts.pins.is_empty() {
            let text = self.k.text("The picture button gives an app another icon.", 11.5, 400, self.w)?;
            self.y -= 4.0 * u;
            self.k.left(text, self.l + 4.0 * u, self.y + 4.0 * u, t.dim);
            self.y += 20.0 * u;
        }
        self.heading("Add an app")?;
        let field = Rect::new(self.l, self.y, self.w, 32.0 * u).snapped();
        self.y = field.b + 9.0 * u;
        self.k.plain(field, 10.0, alpha(t.cell, 0.72));
        let symbol = self.k.symbol("\u{E721}", 12.5)?;
        self.k.middle(symbol, field.l + 19.0 * u, field.cy(), t.dim);
        let x = field.l + 34.0 * u;
        let mut caret = x;
        if state.query.is_empty() {
            let text = self.k.text("Type to search", 13.0, 400, field.w())?;
            self.k.left(text, x + 4.0 * u, field.cy(), alpha(t.ink, 0.40));
        } else {
            let text = self.k.text(&state.query.replace(' ', "\u{A0}"), 13.0, 400, field.w() - 50.0 * u)?;
            caret += text.w;
            self.k.left(text, x, field.cy(), t.ink);
        }
        if state.active {
            self.k.plain(Rect::around(caret + 0.5 * u, field.cy(), 1.4 * u, 16.0 * u), 0.7, t.accent);
        }
        if facts.others.is_empty() {
            return note(self, if state.query.is_empty() { "Looking for your apps…" } else { "No other app has this name." });
        }
        let area = self.ground(facts.others.len() as f32 * high);
        for (i, app) in facts.others.iter().enumerate() {
            let row = Rect::new(area.l, area.t + i as f32 * high, area.w(), high);
            if self.app(row, i, app)? {
                self.round(row.r - 26.0 * u, row.cy(), "\u{E710}", Action::Keep(app.number as usize), true)?;
            }
        }
        Ok(())
    }

    /// An app in a list. Returns `false` if it cannot be seen.
    fn app(&mut self, row: Rect, i: usize, Shown { name, icon, .. }: &Shown) -> Result<bool> {
        if row.b < self.seen.0 || row.t > self.seen.1 {
            return Ok(false);
        }
        let (u, t) = (self.k.u, self.k.theme);
        if i > 0 {
            self.rule(row, row.t);
        }
        let on = Rect::new(row.l + 13.0 * u, row.cy() - 14.0 * u, 28.0 * u, 28.0 * u).snapped();
        match icon {
            Some(icon) => self.k.image(on, icon.clone(), 0.0),
            None => self.k.plain(on, 7.0, t.cell),
        }
        let name = self.k.text(name, 13.0, 500, row.w() - 210.0 * u)?;
        self.k.left(name, on.r + 11.0 * u, row.cy(), t.ink);
        Ok(true)
    }

    fn round(&mut self, x: f32, y: f32, symbol: &str, action: Action, on: bool) -> Result<()> {
        let (u, t) = (self.k.u, self.k.theme);
        let area = Rect::around(x, y, 25.0 * u, 25.0 * u).snapped();
        self.k.plain(area, 12.5, alpha(t.cell, if on { 0.8 } else { 0.35 }));
        if on {
            self.k.spot(area, 12.5, action, Lit::Glow);
        }
        let symbol = self.k.symbol(symbol, 10.0)?;
        self.k.middle(symbol, area.cx(), area.cy(), alpha(t.ink, if on { 1.0 } else { 0.3 }));
        Ok(())
    }
}
