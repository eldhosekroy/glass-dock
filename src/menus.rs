//! What is in the menus of the menu bar.
//!
//! Windows gives no way to show the menus of other apps here. So File, Edit and
//! the others press the keys that nearly all apps share for these things.

use crate::apps;
use crate::bar::Part;
use crate::pages::Row;
use crate::prefs::Section;
use crate::status::Battery;
use crate::system::Power;
use crate::ui::Action;
use windows::Win32::UI::Input::KeyboardAndMouse::*;

/// The app in front.
#[derive(Clone, Debug, Default)]
pub struct Front {
    pub name: String,
    /// Its window. 0 = the desktop is in front.
    pub window: isize,
    /// All its windows.
    pub windows: Vec<isize>,
    /// Its item on the dock. 0 = none.
    pub item: u32,
    pub pinned: bool,
    /// It is the dock's own settings window.
    pub own: bool,
    /// A command line, where Ctrl + C means something else.
    pub console: bool,
}

/// How keys pressed together are written.
pub fn key_names(keys: &[VIRTUAL_KEY]) -> String {
    let name = |k: &VIRTUAL_KEY| match *k {
        VK_CONTROL => "Ctrl".into(),
        VK_SHIFT => "Shift".into(),
        VK_MENU => "Alt".into(),
        VK_LWIN => "Win".into(),
        VK_TAB => "Tab".into(),
        VK_LEFT => "←".into(),
        VK_RIGHT => "→".into(),
        VK_OEM_PLUS => "+".into(),
        VK_OEM_MINUS => "−".into(),
        VK_OEM_PERIOD => ".".into(),
        VIRTUAL_KEY(k) if (VK_F1.0..=VK_F12.0).contains(&k) => format!("F{}", k - VK_F1.0 + 1),
        VIRTUAL_KEY(k) => char::from_u32(k as u32).unwrap_or('?').to_string(),
    };
    keys.iter().map(name).collect::<Vec<String>>().join(" ")
}

fn item(name: &str, action: Action) -> Row {
    Row::Item(name.into(), action)
}

pub fn rows(part: Part, front: &Front, battery: Option<Battery>) -> Vec<Row> {
    match part {
        Part::Logo => vec![
            item("About This PC", Action::Uri("ms-settings:about")),
            Row::Line,
            item("System Settings…", Action::Uri("ms-settings:")),
            item("App Store…", Action::Uri("ms-windows-store:")),
            Row::Line,
            item("Glass Dock Settings…", Action::Settings(Section::Look)),
            item("Dock…", Action::Settings(Section::Dock)),
            item("Menu Bar…", Action::Settings(Section::Bar)),
            Row::Line,
            item("Force Quit…", Action::Uri("taskmgr.exe")),
            Row::Line,
            item("Sleep", Action::Sleep),
            item("Restart…", Action::Ask(Power::Restart)),
            item("Shut Down…", Action::Ask(Power::ShutDown)),
            Row::Line,
            item("Lock Screen", Action::Lock),
            item("Log Out…", Action::Ask(Power::LogOut)),
        ],
        Part::App => app(front),
        Part::Menu(0) => {
            let mut rows = vec![
                Row::Keys("New", &[VK_CONTROL, VK_N]),
                Row::Keys("New Tab", &[VK_CONTROL, VK_T]),
                Row::Keys("Open…", &[VK_CONTROL, VK_O]),
                Row::Line,
                Row::Keys("Save", &[VK_CONTROL, VK_S]),
                Row::Keys("Save As…", &[VK_CONTROL, VK_SHIFT, VK_S]),
                Row::Line,
                Row::Keys("Print…", &[VK_CONTROL, VK_P]),
            ];
            if front.window != 0 {
                rows.extend([Row::Line, Row::Keys("Close Tab", &[VK_CONTROL, VK_W]), item("Close Window", Action::Close(front.window))]);
            }
            rows
        }
        Part::Menu(1) => {
            let (copy, paste): (&'static [_], &'static [_]) = if front.console {
                (&[VK_CONTROL, VK_SHIFT, VK_C], &[VK_CONTROL, VK_SHIFT, VK_V])
            } else {
                (&[VK_CONTROL, VK_C], &[VK_CONTROL, VK_V])
            };
            vec![
                Row::Keys("Undo", &[VK_CONTROL, VK_Z]),
                Row::Keys("Redo", &[VK_CONTROL, VK_Y]),
                Row::Line,
                Row::Keys("Cut", &[VK_CONTROL, VK_X]),
                Row::Keys("Copy", copy),
                Row::Keys("Paste", paste),
                Row::Keys("Select All", &[VK_CONTROL, VK_A]),
                Row::Line,
                Row::Keys("Find…", &[VK_CONTROL, VK_F]),
                Row::Line,
                Row::Keys("Clipboard History", &[VK_LWIN, VK_V]),
                Row::Keys("Emoji & Symbols", &[VK_LWIN, VK_OEM_PERIOD]),
            ]
        }
        Part::Menu(2) => vec![
            Row::Keys("Zoom In", &[VK_CONTROL, VK_OEM_PLUS]),
            Row::Keys("Zoom Out", &[VK_CONTROL, VK_OEM_MINUS]),
            Row::Keys("Actual Size", &[VK_CONTROL, VK_0]),
            Row::Line,
            Row::Keys("Reload", &[VK_CONTROL, VK_R]),
            Row::Keys("Full Screen", &[VK_F11]),
            Row::Line,
            Row::Keys("Mission Control", &[VK_LWIN, VK_TAB]),
            Row::Keys("Show Desktop", &[VK_LWIN, VK_D]),
        ],
        Part::Menu(3) => {
            let mut rows = Vec::new();
            if front.own {
                rows.push(item("Minimise", Action::MinimizeSettings));
            } else if front.window != 0 {
                let zoom = if apps::is_maximized(front.window) { "Restore" } else { "Zoom" };
                rows.extend([
                    item("Minimise", Action::Minimize(front.window)),
                    item(zoom, Action::Zoom(front.window)),
                    Row::Line,
                    Row::Keys("Move to Left Side", &[VK_LWIN, VK_LEFT]),
                    Row::Keys("Move to Right Side", &[VK_LWIN, VK_RIGHT]),
                ]);
            }
            let windows: Vec<Row> = front.windows.iter().take(10).map(|w| Row::Item(apps::title(*w), Action::Show(*w))).collect();
            if !rows.is_empty() && !windows.is_empty() {
                rows.push(Row::Line);
            }
            rows.extend(windows);
            if rows.is_empty() {
                rows.push(Row::Note("No windows".into()));
            }
            rows
        }
        Part::Menu(_) => {
            let mut rows = Vec::new();
            if front.window != 0 {
                rows.push(Row::Keys("Help for This App", &[VK_F1]));
            }
            rows.push(item("Windows Help…", Action::Uri("ms-contact-support:")));
            rows
        }
        Part::Battery => {
            let Some(b) = battery else { return vec![Row::Note("No battery".into())] };
            vec![
                Row::Note(format!("Battery: {}%", b.percent)),
                Row::Note(format!("Power Source: {}", if b.charging { "Power Adapter" } else { "Battery" })),
                Row::Line,
                item("Battery Settings…", Action::Uri("ms-settings:powersleep")),
            ]
        }
        _ => Vec::new(),
    }
}

fn app(front: &Front) -> Vec<Row> {
    if front.own {
        return vec![item("Close Settings", Action::CloseSettings), Row::Line, item("Quit Glass Dock", Action::Quit)];
    }
    let mut rows = Vec::new();
    if front.item != 0 {
        rows.push(item("New Window", Action::Open(front.item)));
        rows.push(match front.pinned {
            true => item("Remove from Dock", Action::Unpin(front.item)),
            false => item("Keep in Dock", Action::Pin(front.item)),
        });
    }
    if front.window == 0 {
        rows.extend([Row::Line, item("Empty Trash…", Action::EmptyTrash)]);
    } else {
        if front.item != 0 {
            rows.extend([
                Row::Line,
                Row::Item(format!("Hide {}", front.name), Action::HideApp(front.item)),
                item("Hide Others", Action::HideOthers(front.item)),
            ]);
        }
        let quit = if front.item != 0 { Action::CloseAll(front.item) } else { Action::Close(front.window) };
        rows.extend([Row::Line, Row::Item(format!("Quit {}", front.name), quit)]);
    }
    if matches!(rows.first(), Some(Row::Line)) {
        rows.remove(0);
    }
    rows
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_have_readable_names() {
        assert_eq!(key_names(&[VK_CONTROL, VK_SHIFT, VK_S]), "Ctrl Shift S");
        assert_eq!(key_names(&[VK_LWIN, VK_OEM_PERIOD]), "Win .");
        assert_eq!(key_names(&[VK_F11]), "F11");
        assert_eq!(key_names(&[VK_CONTROL, VK_0]), "Ctrl 0");
    }

    fn actions(part: Part, front: &Front) -> Vec<Action> {
        rows(part, front, None).into_iter().filter_map(|r| match r {
            Row::Item(_, a) => Some(a),
            Row::Keys(_, k) => Some(Action::Press(k)),
            _ => None,
        }).collect()
    }

    /// Closing the desktop would ask to shut down the PC.
    #[test]
    fn the_desktop_is_never_closed() {
        let desktop = Front { name: "File Explorer".into(), item: 3, ..Default::default() };
        for part in [Part::App, Part::Menu(0), Part::Menu(1), Part::Menu(2), Part::Menu(3), Part::Menu(4)] {
            for action in actions(part, &desktop) {
                assert!(!matches!(action, Action::Close(_) | Action::CloseAll(_) | Action::Minimize(_) | Action::Zoom(_)), "{part:?}: {action:?}");
            }
        }
    }

    /// "Quit" with the name of the dock has to quit the dock, not only a window.
    #[test]
    fn its_own_window_has_its_own_menu() {
        let own = Front { name: "Glass Dock".into(), window: 5, item: 3, own: true, ..Default::default() };
        assert_eq!(actions(Part::App, &own), [Action::CloseSettings, Action::Quit]);
        assert!(!actions(Part::Menu(3), &own).contains(&Action::Zoom(5)));
    }

    #[test]
    fn copying_in_a_console_does_not_stop_it() {
        let console = Front { window: 1, console: true, ..Default::default() };
        assert!(!actions(Part::Menu(1), &console).contains(&Action::Press(&[VK_CONTROL, VK_C])));
        assert!(actions(Part::Menu(1), &Front::default()).contains(&Action::Press(&[VK_CONTROL, VK_C])));
    }
}
