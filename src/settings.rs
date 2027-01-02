//! What the dock remembers, kept in the user's registry.

use crate::apps::{self, Pin};
use crate::clock::WHOLE;
use crate::registry::*;
use crate::taskbar::KEY;

const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const RUN_NAME: &str = if crate::TRIAL { "GlassDockTrial" } else { "GlassDock" };

/// What is either on or off. In the same order as `SWITCHES`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Switch {
    /// Puts icons on rounded tiles, like on a Mac.
    Tiles,
    /// Pours windows into the dock when they are minimised from it.
    Genie,
    /// Icons hop while their app opens.
    Hop,
    /// Shows the windows of the app under the cursor.
    Previews,
    /// Shows the Trash at the end of the dock.
    Trash,
    // What the menu bar shows.
    Menus,
    Sound,
    Battery,
    Percent,
    Wifi,
    Search,
    Control,
    Tray,
    Weekday,
    Date,
    /// The Windows key opens this Start menu instead of Windows' own.
    WinKey,
    /// Hides the Windows taskbar while the dock runs.
    Replace,
    /// The app is in the list of all apps.
    Listed,
    /// The Start menu shows the files opened lately.
    Recent,
    /// Shows a clock on the desktop.
    Clock,
    ClockDate,
    /// It cannot be dragged.
    ClockLock,
    /// Every screen has a dock and a menu bar, not only the main one.
    Screens,
    /// The name of what the cursor is on, above the dock.
    Names,
    /// A click on the app in front minimises it.
    ClickAway,
    /// The marks below open apps have the accent colour.
    MarkColor,
    /// The Start button has the accent colour.
    StartColor,
    /// The Start menu opens with all apps.
    StartAll,
    /// The user's own picture in the menu bar is drawn in the colour of its text.
    LogoPlain,
    Seconds,
}

/// The name in the registry, and what holds at first.
const SWITCHES: [(&str, bool); 30] = [
    ("Tiles", true),
    ("Genie", true),
    ("Hop", true),
    ("Previews", true),
    ("Trash", false),
    ("BarMenus", true),
    ("BarSound", true),
    ("BarBattery", true),
    ("BarPercent", true),
    ("BarWifi", true),
    ("BarSearch", true),
    ("BarControl", true),
    ("BarTray", true),
    ("BarWeekday", true),
    ("BarDate", true),
    ("WindowsKey", !crate::TRIAL),
    ("ReplaceTaskbar", !crate::TRIAL),
    ("StartMenu", !crate::TRIAL),
    ("StartRecent", true),
    ("Clock", true),
    ("ClockDate", true),
    ("ClockLocked", false),
    ("AllScreens", true),
    ("Names", true),
    ("ClickMinimises", true),
    ("MarkColour", false),
    ("StartColour", false),
    ("StartWithAll", false),
    ("BarIconPlain", false),
    ("BarSeconds", false),
];

/// What has a value. In the same order as `NUMBERS`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Number {
    /// How large icons are, in units.
    Icon,
    /// How much they grow under the cursor, in percent.
    Magnify,
    /// Space between icons, in units.
    Gap,
    /// 0 = clear glass, 100 = frosted.
    Glass,
    /// Behind the menu bar: 0 = nothing, 100 = the blurred wallpaper.
    Bar,
    /// When the dock hides: 0 = never, 1 = while a window is in its place, 2 = always.
    Hide,
    /// Pinned apps side by side in the Start menu.
    Columns,
    /// One of `ui::ACCENTS`, or after them the user's own.
    Accent,
    /// Of the clock on the desktop: small, medium or large.
    ClockSize,
    /// 0 = like Windows, 1 = 12 hours, 2 = 24 hours.
    ClockTime,
    /// Where it is, as in `clock::Form`.
    ClockX,
    ClockY,
    /// The hue of the user's own colour, in degrees.
    Hue,
    /// The colour of the glass: 0 = none, then `ui::ACCENTS`, then the user's own.
    Tint,
    /// How round the dock is, in percent of its height.
    Corners,
    /// Between the dock and the edge of the screen, in units.
    Lift,
    /// Below open apps: 0 = a dot, and a line for the one in front, 1 = dots, 2 = none.
    Mark,
    /// The Start button, one of `art::STARTS`.
    StartIcon,
    /// How fast everything moves: 0 = calmly, 1 = as usual, 2 = quickly, 3 = at once.
    Speed,
    /// At the left end of the menu bar, one of `art::LOGOS`.
    Logo,
    /// The menu bar: 0 = always there, 1 = only with the cursor at the edge, 2 = never.
    BarShow,
    /// How large it is, in percent.
    BarSize,
    /// 0 = like Windows, 1 = 12 hours, 2 = 24 hours.
    BarTime,
    /// The Start menu opens in the middle (0) or at the left (1).
    StartPlace,
    /// The clock on the desktop lies on glass (0) or is only text (1).
    ClockGlass,
    /// Its digits: thin, usual or thick.
    ClockWeight,
    /// They are white or black (0), or have the accent colour (1).
    ClockColor,
}

/// The name in the registry, what holds at first, the least and the most.
const NUMBERS: [(&str, u32, u32, u32); 27] = [
    ("IconSize", 37, 24, 64),
    ("MagnifyBy", 80, 0, 120),
    ("Gap", 7, 2, 16),
    ("Glass", 50, 0, 100),
    ("BarBack", 0, 0, 100),
    ("Hide", 1, 0, 2),
    ("StartColumns", 6, 5, 8),
    ("Accent", 0, 0, 8),
    ("ClockSize", 0, 0, 2),
    ("ClockTime", 0, 0, 2),
    ("ClockX", WHOLE, 0, WHOLE),
    ("ClockY", 0, 0, WHOLE),
    ("Hue", 170, 0, 359),
    ("GlassColour", 0, 0, 9),
    ("Corners", 36, 0, 50),
    ("EdgeSpace", 6, 0, 30),
    ("OpenMark", 0, 0, 2),
    ("StartIcon", 0, 0, 4),
    ("Speed", 1, 0, 3),
    ("BarIcon", 0, 0, 15),
    ("BarShow", 0, 0, 2),
    ("BarSize", 100, 85, 140),
    ("BarTime", 0, 0, 2),
    ("StartPlace", 0, 0, 1),
    ("ClockGlass", 0, 0, 1),
    ("ClockWeight", 1, 0, 2),
    ("ClockColour", 0, 0, 1),
];

/// What a style decides about. Everything else stays as the user has it.
const STYLED: [Number; 10] = [
    Number::Icon, Number::Magnify, Number::Gap, Number::Glass, Number::Tint,
    Number::Corners, Number::Lift, Number::Mark, Number::Bar, Number::BarSize,
];

/// Looks that go well together, to begin with. The first one is how it all is at first.
pub const STYLES: [(&str, [u32; STYLED.len()]); 5] = [
    ("Original", [37, 80, 7, 50, 0, 36, 6, 0, 0, 100]),
    ("Clear", [40, 60, 9, 0, 0, 50, 12, 1, 0, 100]),
    ("Frosted", [37, 50, 7, 92, 0, 28, 6, 0, 85, 100]),
    ("Compact", [28, 50, 4, 50, 0, 30, 3, 1, 0, 90]),
    ("Colourful", [44, 90, 10, 50, 2, 44, 10, 0, 30, 108]),
];

impl Number {
    /// The least and the most it can be.
    pub fn range(self) -> (u32, u32) {
        let (_, _, least, most) = NUMBERS[self as usize];
        (least, most)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    switches: [bool; SWITCHES.len()],
    numbers: [u32; NUMBERS.len()],
    pub pins: Vec<Pin>,
    /// What is pinned to the Start menu, once the user has changed it.
    pub start: Option<Vec<Pin>>,
}

impl Default for Settings {
    fn default() -> Settings {
        Settings { switches: SWITCHES.map(|s| s.1), numbers: NUMBERS.map(|n| n.1), pins: Vec::new(), start: None }
    }
}

impl Settings {
    /// The first time, the dock starts with what is pinned to the taskbar.
    pub fn load() -> Settings {
        let mut now = Settings::default();
        // Until version 0.3 there were three sizes each, and "AutoHide" is how
        // version 0.1 stored that.
        let old = |name: &str, all: [u32; 3]| read_number(KEY, name).and_then(|i| all.get(i as usize).copied());
        now.set(Number::Icon, old("Size", [30, 37, 46]).unwrap_or(37));
        now.set(Number::Magnify, old("Magnify", [0, 40, 80]).unwrap_or(80));
        now.set(Number::Hide, old("AutoHide", [1, 2, 2]).unwrap_or(1));
        for (value, (name, _)) in now.switches.iter_mut().zip(SWITCHES) {
            *value = read_number(KEY, name).map_or(*value, |v| v != 0);
        }
        for (value, (name, _, least, most)) in now.numbers.iter_mut().zip(NUMBERS) {
            *value = read_number(KEY, name).unwrap_or(*value).clamp(least, most);
        }
        now.pins = read_text(KEY, "Pins").map_or_else(apps::taskbar_pins, |t| apps::read_pins(&t));
        now.start = read_text(KEY, "StartPins").map(|t| apps::read_pins(&t));
        now
    }

    pub fn save(&self) {
        for (value, (name, _)) in self.switches.iter().zip(SWITCHES) {
            write_number(KEY, name, *value as u32);
        }
        for (value, (name, ..)) in self.numbers.iter().zip(NUMBERS) {
            write_number(KEY, name, *value);
        }
        write_text(KEY, "Pins", &apps::save_pins(&self.pins));
        if let Some(pins) = &self.start {
            write_text(KEY, "StartPins", &apps::save_pins(pins));
        }
    }

    pub fn is(&self, what: Switch) -> bool {
        self.switches[what as usize]
    }

    pub fn flip(&mut self, what: Switch) {
        self.switches[what as usize] ^= true;
    }

    pub fn get(&self, what: Number) -> u32 {
        self.numbers[what as usize]
    }

    pub fn set(&mut self, what: Number, value: u32) {
        let (least, most) = what.range();
        self.numbers[what as usize] = value.clamp(least, most);
    }

    /// Changes the one that is stored under this name. `false` if there is none.
    pub fn name(&mut self, name: &str, value: u32) -> bool {
        if let Some(i) = NUMBERS.iter().position(|n| n.0 == name) {
            self.numbers[i] = value.clamp(NUMBERS[i].2, NUMBERS[i].3);
        } else if let Some(i) = SWITCHES.iter().position(|s| s.0 == name) {
            self.switches[i] = value != 0;
        } else {
            return false;
        }
        true
    }

    /// Looks like one of `STYLES` from now on.
    pub fn dress(&mut self, style: usize) {
        for (what, value) in STYLED.into_iter().zip(STYLES[style.min(STYLES.len() - 1)].1) {
            self.set(what, value);
        }
    }

    /// Which of `STYLES` it looks like, if the user has changed nothing since.
    pub fn style(&self) -> Option<usize> {
        STYLES.iter().position(|(_, values)| STYLED.into_iter().zip(*values).all(|(what, value)| self.get(what) == value))
    }

    /// The same without the pinned apps, which are many words.
    pub fn values(&self) -> Settings {
        Settings { switches: self.switches, numbers: self.numbers, pins: Vec::new(), start: None }
    }

    /// Everything as it was at first, except for the pinned apps.
    pub fn reset(&mut self) {
        *self = Settings { pins: std::mem::take(&mut self.pins), start: self.start.take(), ..Default::default() };
    }
}

/// Whether this version runs for the first time.
pub fn is_new() -> bool {
    read_number(KEY, NUMBERS[0].0).is_none()
}

fn startup_line() -> String {
    std::env::current_exe().map(|exe| format!("\"{}\"", exe.display())).unwrap_or_default()
}

/// Whether Windows starts this copy of the dock at sign-in.
pub fn starts_with_windows() -> bool {
    starts_from(RUN_KEY)
}

pub fn set_start_with_windows(on: bool) {
    set_start_from(RUN_KEY, on);
}

fn starts_from(key: &str) -> bool {
    read_text(key, RUN_NAME).is_some_and(|line| line.eq_ignore_ascii_case(&startup_line()))
}

fn set_start_from(key: &str, on: bool) {
    if on {
        write_text(key, RUN_NAME, &startup_line());
    } else {
        delete(key, RUN_NAME);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_startup_switch_writes_and_removes_its_entry() {
        // A key of its own, so the real startup list is never touched.
        const TEST_KEY: &str = r"Software\GlassDockTest";
        set_start_from(TEST_KEY, true);
        assert!(starts_from(TEST_KEY));
        set_start_from(TEST_KEY, false);
        assert!(!starts_from(TEST_KEY));
        delete_key(TEST_KEY);
    }

    #[test]
    fn names_and_values_belong_together() {
        assert_eq!(SWITCHES[Switch::Listed as usize].0, "StartMenu");
        assert_eq!(SWITCHES[Switch::Recent as usize].0, "StartRecent");
        assert_eq!(SWITCHES[Switch::Control as usize].0, "BarControl");
        assert_eq!(SWITCHES[Switch::ClockLock as usize].0, "ClockLocked");
        assert_eq!(SWITCHES[Switch::Screens as usize].0, "AllScreens");
        assert_eq!(NUMBERS[Number::ClockY as usize].0, "ClockY");
        assert_eq!(NUMBERS[Number::Accent as usize].0, "Accent");
        assert_eq!(NUMBERS[Number::Hide as usize].0, "Hide");
        for (name, first, least, most) in NUMBERS {
            assert!((least..=most).contains(&first), "{name}");
        }
        assert_eq!(SWITCHES[Switch::Names as usize].0, "Names");
        assert_eq!(SWITCHES[Switch::Seconds as usize].0, "BarSeconds");
        assert_eq!(NUMBERS[Number::Hue as usize].0, "Hue");
        assert_eq!(NUMBERS[Number::Logo as usize].0, "BarIcon");
        assert_eq!(NUMBERS[Number::ClockColor as usize].0, "ClockColour");
        let most = |which: Number| which.range().1 as usize;
        // After the colours comes the user's own, and glass can have none.
        assert_eq!((most(Number::Accent), most(Number::Tint)), (crate::ui::ACCENTS.len(), crate::ui::ACCENTS.len() + 1));
        assert_eq!((most(Number::Logo) + 1, most(Number::StartIcon) + 1), (crate::art::LOGOS.len(), crate::art::STARTS.len()));
    }

    #[test]
    fn a_style_is_known_until_something_is_changed() {
        let mut s = Settings::default();
        assert_eq!(s.style(), Some(0)); // how it all is at first
        for i in (0..STYLES.len()).rev() {
            s.dress(i);
            assert_eq!(s.style(), Some(i), "{}", STYLES[i].0);
        }
        s.set(Number::Lift, 20);
        assert_eq!(s.style(), None);
        // What a style does not decide about stays.
        s.set(Number::Logo, 1);
        s.dress(3);
        assert_eq!((s.get(Number::Logo), s.style()), (1, Some(3)));
    }

    #[test]
    fn values_stay_in_range_and_a_reset_keeps_the_pins() {
        let mut s = Settings { pins: vec![Pin { name: "Notes".into(), ..Default::default() }], ..Default::default() };
        s.set(Number::Icon, 500);
        assert_eq!(s.get(Number::Icon), 64);
        s.flip(Switch::Trash);
        assert!(s.is(Switch::Trash));
        s.reset();
        assert_eq!((s.get(Number::Icon), s.is(Switch::Trash), s.pins.len()), (37, false, 1));
    }
}
