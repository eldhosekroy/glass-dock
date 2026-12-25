//! What the dock remembers, kept in the user's registry.

use crate::apps::{self, Pin};
use crate::registry::*;
use crate::taskbar::KEY;

const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const RUN_NAME: &str = if crate::TRIAL { "GlassDockTrial" } else { "GlassDock" };

#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    /// 0 = small, 1 = medium, 2 = large.
    pub size: usize,
    /// How much icons grow under the cursor. 0 = not at all.
    pub magnify: usize,
    /// When the dock hides: 0 = never, 1 = while a window fills the screen, 2 = always.
    pub hide: usize,
    /// Puts icons on rounded tiles, like on a Mac.
    pub tiles: bool,
    /// Hide the Windows taskbar while the dock runs.
    pub replace: bool,
    /// Pour windows into the dock when they are minimised from it.
    pub genie: bool,
    /// The Windows key opens the Launchpad instead of the Start menu.
    pub win_key: bool,
    /// Shows the Trash at the end of the dock.
    pub trash: bool,
    pub pins: Vec<Pin>,
}

impl Settings {
    /// The first time, the dock starts with what is pinned to the taskbar.
    pub fn load() -> Settings {
        let on = |name, default: bool| read_number(KEY, name).map_or(default, |v| v != 0);
        let choice = |name, default: u32| read_number(KEY, name).unwrap_or(default).min(2) as usize;
        Settings {
            size: choice("Size", 1),
            magnify: choice("Magnify", 2),
            // "AutoHide" is how version 0.1 stored it.
            hide: if on("AutoHide", false) && read_number(KEY, "Hide").is_none() { 2 } else { choice("Hide", 1) },
            tiles: on("Tiles", true),
            replace: on("ReplaceTaskbar", !crate::TRIAL),
            genie: on("Genie", true),
            win_key: on("WindowsKey", !crate::TRIAL),
            trash: on("Trash", false),
            pins: read_text(KEY, "Pins").map_or_else(apps::taskbar_pins, |t| apps::read_pins(&t)),
        }
    }

    pub fn save(&self) {
        write_number(KEY, "Size", self.size as u32);
        write_number(KEY, "Magnify", self.magnify as u32);
        write_number(KEY, "Hide", self.hide as u32);
        write_number(KEY, "Tiles", self.tiles as u32);
        write_number(KEY, "ReplaceTaskbar", self.replace as u32);
        write_number(KEY, "Genie", self.genie as u32);
        write_number(KEY, "WindowsKey", self.win_key as u32);
        write_number(KEY, "Trash", self.trash as u32);
        write_text(KEY, "Pins", &apps::save_pins(&self.pins));
    }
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
}
