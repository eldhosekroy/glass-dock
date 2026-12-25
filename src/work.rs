//! What can happen, and running slow things beside the dock so that it never
//! waits for them.

use crate::icons::Icon;
use crate::status::{Net, Volume};
use crate::wallpaper::Loaded;
use std::sync::mpsc::Sender;
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE};
use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_APP};

/// Wakes the main window, which then looks at the events.
pub const WM_WAKE: u32 = WM_APP + 1;

/// Which window an input event came from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum From {
    Dock,
    Panel,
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
    Key(u16),
    /// The menu lost the keyboard: the user clicked somewhere else.
    PanelInactive,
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
    /// Explorer started again and with it the taskbar.
    Explorer,
    /// The Windows taskbar came back by itself.
    TaskbarShown,
    /// An app went to, or came back from, full screen.
    FullScreen,
    Battery,
    TimeChanged,
    Net(Net),
    Volume(Option<Volume>),
    SoundDevice,
    /// The icon and name for the item with this number.
    Icon(u32, Option<Icon>, Option<String>),
    Quit,
}

/// Sends events to the dock from any thread.
#[derive(Clone)]
pub struct Post {
    sender: Sender<Event>,
    window: isize,
}

impl Post {
    pub fn new(sender: Sender<Event>, window: HWND) -> Post {
        Post { sender, window: window.0 as isize }
    }

    pub fn send(&self, event: Event) {
        if self.sender.send(event).is_ok() {
            unsafe {
                let _ = PostMessageW(HWND(self.window as _), WM_WAKE, WPARAM(0), LPARAM(0));
            }
        }
    }
}

/// Runs something on a thread of its own, which ends right after.
pub fn beside(job: impl FnOnce() + Send + 'static) {
    std::thread::spawn(move || unsafe {
        let com = CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE);
        job();
        if com.is_ok() {
            CoUninitialize();
        }
    });
}
