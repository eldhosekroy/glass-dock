//! What can happen, and running slow things beside the dock so that it never
//! waits for them.

use crate::apps::Pin;
use crate::icons::Icon;
use crate::notes::Note;
use crate::pictures::Place;
use crate::prefs::Section;
use crate::status::{Net, Volume};
use crate::system::{Media, Networks, Radios};
use crate::user::Recent;
use crate::wallpaper::{Loaded, Strip};
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT, COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, COINIT_MULTITHREADED};
use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_APP};

/// Wakes the main window, which then looks at the events.
pub const WM_WAKE: u32 = WM_APP + 1;

/// Which window an input event came from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum From {
    Dock,
    Panel,
    Bar,
    Start,
    App,
    /// The clock on the desktop.
    Clock,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Button {
    Left,
    Right,
    Middle,
}

pub enum Event {
    /// Cursor position in screen pixels.
    Move(From, i32, i32),
    Leave(From),
    Down(From, Button),
    Up(From, Button),
    /// Turns of the wheel, away from the user is positive.
    Wheel(From, f32),
    Key(From, u16),
    /// Something was typed.
    Char(From, char),
    /// The menu lost the keyboard: the user clicked somewhere else.
    PanelInactive,
    /// The Start menu lost the keyboard to this window.
    StartInactive(isize),
    /// The settings window got the keyboard, or lost it.
    AppActive(bool),
    AppClose,
    /// The app was started once more: its window should open.
    AppOpen(Option<Section>),
    /// The Windows key was pressed.
    WinKey,
    Timer(usize),
    /// Windows were opened, closed or changed.
    Windows,
    /// This window is now in front.
    Front(isize),
    /// This window wants attention.
    Attention(isize),
    /// The screen, its resolution or scaling changed.
    Screen,
    /// The wallpaper may have changed.
    Wallpaper,
    Backdrop(u32, Loaded),
    /// The part of it behind the clock on the desktop.
    ClockBack(u32, Strip),
    /// The desktop went above all windows, or back below them.
    Order,
    /// Explorer started again and with it the taskbar.
    Explorer,
    /// The Windows taskbar came back by itself.
    TaskbarShown,
    /// A window may cover the dock now, or no longer.
    Cover,
    /// Windows switched between dark and light.
    Theme,
    /// The photograph for the panel with this number.
    Photo(u32, Strip),
    Radios(Radios, String),
    Networks(Networks),
    Brightness(Option<u8>),
    /// A change of the brightness is done.
    BrightnessSet,
    Media(Option<Media>),
    Notes(Option<Vec<Note>>),
    Battery,
    TimeChanged,
    Net(Net),
    Volume(Option<Volume>),
    SoundDevice,
    /// All apps there are.
    Apps(Vec<Pin>),
    /// An icon for the Start menu: which list of apps, and which app in it.
    AppIcon(u32, usize, Icon),
    AppsDone,
    /// The files opened lately, with their icons.
    Files(Vec<(Recent, Option<Icon>)>),
    /// The user's name and picture.
    User(String, Option<Icon>),
    /// The icon of this program.
    Badge(Icon),
    /// The user's own picture for this place, if there is one.
    Own(Place, Option<Icon>),
    /// They have chosen a new one. `false` if it could not be read.
    Picked(Place, bool),
    /// Something in the Trash changed.
    TrashChanged,
    /// Whether something is in it.
    Trash(bool),
    /// The icon and name for the item with this number.
    Icon(u32, Option<Icon>, Option<String>),
    Quit,
}

impl Event {
    /// Once more for the next dock, if this is about the whole PC and so concerns the
    /// docks on all screens.
    pub fn for_all(&self) -> Option<Event> {
        Some(match self {
            Event::Windows => Event::Windows,
            Event::Front(window) => Event::Front(*window),
            Event::Attention(window) => Event::Attention(*window),
            Event::Wallpaper => Event::Wallpaper,
            Event::Explorer => Event::Explorer,
            Event::Cover => Event::Cover,
            Event::Theme => Event::Theme,
            Event::TimeChanged => Event::TimeChanged,
            Event::Battery => Event::Battery,
            Event::Net(net) => Event::Net(*net),
            Event::Trash(full) => Event::Trash(*full),
            _ => return None,
        })
    }
}

/// Which dock an event is for. 0 = the one on the main screen.
pub type Key = isize;

pub type Sender = std::sync::mpsc::Sender<(Key, Event)>;

/// Sends events to a dock from any thread.
#[derive(Clone)]
pub struct Post {
    sender: Sender,
    to: Key,
    window: isize,
}

impl Post {
    /// `window` is any window of the thread that receives them.
    pub fn new(sender: Sender, to: Key, window: HWND) -> Post {
        Post { sender, to, window: window.0 as isize }
    }

    pub fn send(&self, event: Event) {
        if self.sender.send((self.to, event)).is_ok() {
            unsafe {
                let _ = PostMessageW(HWND(self.window as _), WM_WAKE, WPARAM(0), LPARAM(0));
            }
        }
    }
}

/// Runs something on a thread of its own, which ends right after.
pub fn beside(job: impl FnOnce() + Send + 'static) {
    run(COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE, job);
}

/// The same for Windows' newer interfaces, where one waits for answers.
pub fn beside_waiting(job: impl FnOnce() + Send + 'static) {
    run(COINIT_MULTITHREADED, job);
}

fn run(kind: COINIT, job: impl FnOnce() + Send + 'static) {
    let job = move || unsafe {
        let com = CoInitializeEx(None, kind);
        job();
        if com.is_ok() {
            CoUninitialize();
        }
    };
    // A PC that is very busy can refuse another thread. Then this is left out, which
    // is better than ending. The same holds if the job itself fails.
    let _ = std::thread::Builder::new().spawn(job);
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc::channel;

    #[test]
    fn a_job_that_fails_takes_nothing_else_with_it() {
        let (sender, results) = channel();
        beside(|| panic!("on purpose"));
        beside(move || sender.send(5).unwrap());
        assert_eq!(results.recv().unwrap(), 5);
    }

    #[test]
    fn only_what_concerns_all_screens_goes_to_all() {
        assert!(Event::Trash(true).for_all().is_some_and(|e| matches!(e, Event::Trash(true))));
        assert!(Event::Front(8).for_all().is_some_and(|e| matches!(e, Event::Front(8))));
        assert!(Event::Move(From::Dock, 1, 2).for_all().is_none());
        assert!(Event::Timer(3).for_all().is_none());
        assert!(Event::WinKey.for_all().is_none()); // or every Start menu would open
        assert!(Event::Quit.for_all().is_none());
    }
}
