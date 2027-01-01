//! Hiding the Windows taskbar, and above all bringing it back.
//!
//! Nothing in Windows is changed for good. The taskbar is set to hide itself, as
//! in Settings, and then made invisible. Whether it hid itself before is written
//! down first, so that it can be undone even after a crash or a power cut. A
//! second small process waits for the dock to end and brings the taskbar back,
//! whatever the reason was.

use crate::registry;
use crate::version;
use crate::wallpaper::Area;
use crate::winkey;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use windows::core::{w, HSTRING, PWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED};
use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST};
use windows::Win32::System::SystemInformation::GetTickCount64;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

pub const KEY: &str = if crate::TRIAL { r"Software\GlassDockTrial" } else { r"Software\GlassDock" };
/// Exists only while the taskbar is hidden. 1 = it already hid itself before.
const UNDO: &str = "TaskbarHidItself";

fn taskbar() -> Option<HWND> {
    unsafe { FindWindowW(w!("Shell_TrayWnd"), None).ok().filter(|w| !w.is_invalid()) }
}

/// Whether this window is the taskbar.
pub fn is_taskbar(window: HWND) -> bool {
    taskbar() == Some(window)
}

fn bar(window: HWND) -> APPBARDATA {
    APPBARDATA { cbSize: size_of::<APPBARDATA>() as u32, hWnd: window, ..Default::default() }
}

fn hides_itself(window: HWND) -> bool {
    unsafe { SHAppBarMessage(ABM_GETSTATE, &mut bar(window)) as u32 & ABS_AUTOHIDE != 0 }
}

fn set_hides_itself(window: HWND, on: bool) {
    let mut data = bar(window);
    data.lParam = LPARAM(if on { ABS_AUTOHIDE } else { ABS_ALWAYSONTOP } as isize);
    unsafe { SHAppBarMessage(ABM_SETSTATE, &mut data) };
}

/// Hides the taskbar. Safe to call again, for example after Explorer restarted.
pub fn hide() {
    let Some(window) = taskbar() else { return };
    if registry::read_number(KEY, UNDO).is_none() {
        registry::write_number(KEY, UNDO, hides_itself(window) as u32);
    }
    if !hides_itself(window) {
        set_hides_itself(window, true);
    }
    conceal();
}

/// Makes the taskbar invisible again if Explorer showed it.
pub fn conceal() {
    if let Some(window) = taskbar() {
        unsafe {
            if IsWindowVisible(window).as_bool() {
                let _ = ShowWindowAsync(window, SW_HIDE);
            }
        }
    }
}

/// Lets the user see the taskbar for a moment, with the keyboard on its icons.
pub fn peek() {
    if let Some(window) = taskbar() {
        unsafe {
            let _ = ShowWindow(window, SW_SHOWNA);
        }
        press(&[VK_LWIN, VK_B]);
    }
}

/// What the user is doing with the taskbar after `peek`.
#[derive(Clone, Copy, PartialEq)]
pub enum Peek {
    /// The cursor is on it, or on something it opened.
    Busy,
    /// It still has the keyboard, but the cursor is elsewhere.
    Waiting,
    Done,
}

pub fn peek_state() -> Peek {
    // The flyout with hidden icons, and the menus of icons.
    let opened = |class: &str| class.starts_with("TopLevelWindowForOverflow") || class == "NotifyIconOverflowWindow" || class == "#32768";
    unsafe {
        let mut cursor = POINT::default();
        let _ = GetCursorPos(&mut cursor);
        let below = GetAncestor(WindowFromPoint(cursor), GA_ROOT);
        let front = class_name(GetForegroundWindow());
        if is_taskbar(below) || opened(&class_name(below)) || opened(&front) {
            Peek::Busy
        } else if front == "Shell_TrayWnd" {
            Peek::Waiting
        } else {
            Peek::Done
        }
    }
}

/// Undoes `hide`. Does nothing if the taskbar was not hidden.
pub fn restore() {
    let Some(before) = registry::read_number(KEY, UNDO) else { return };
    let Some(window) = taskbar() else { return };
    unsafe {
        let _ = ShowWindow(window, SW_SHOWNA);
    }
    set_hides_itself(window, before != 0);
    registry::delete(KEY, UNDO);
}

/// When the dock itself last pressed the Windows key.
static PRESSED: AtomicU64 = AtomicU64::new(0);

/// Whether the Windows key was just pressed by `press` and not by the user.
pub fn pressed_by_us() -> bool {
    unsafe { GetTickCount64() }.saturating_sub(PRESSED.load(Relaxed)) < 400
}

/// A key without a meaning. Windows does not open the Start menu if it was
/// pressed together with the Windows key.
pub const SILENT: VIRTUAL_KEY = VIRTUAL_KEY(0xE8);

/// Whether the Windows key is held down, and whether another key is, or was
/// since the last call.
pub fn windows_key() -> (bool, bool, bool) {
    let key = |k: u16| unsafe { GetAsyncKeyState(k as i32) } as u16;
    let (mut down, mut was) = (false, false);
    for k in (8..=0xFE).filter(|k| ![VK_LWIN.0, VK_RWIN.0, SILENT.0].contains(k)) {
        let state = key(k);
        down |= state & 0x8000 != 0;
        was |= state & 1 != 0;
    }
    ((key(VK_LWIN.0) | key(VK_RWIN.0)) & 0x8000 != 0, down, was)
}

/// Takes over a tap on the Windows key, or gives it back. Either way, `window` gets
/// WM_HOTKEY.
pub fn take_windows_key(window: HWND, on: bool) {
    if !on {
        winkey::stop();
    }
    let on = on && !(version::is_ten() && winkey::watch(window));
    for (id, key) in [(1, VK_LWIN), (2, VK_RWIN)] {
        unsafe {
            let _ = UnregisterHotKey(window, id);
            if on {
                let _ = RegisterHotKey(window, id, MOD_WIN | MOD_NOREPEAT, key.0 as u32);
            }
        }
    }
}

/// Presses keys together and lets go of them.
pub fn press(keys: &[VIRTUAL_KEY]) {
    if keys.contains(&VK_LWIN) {
        PRESSED.store(unsafe { GetTickCount64() }, Relaxed);
    }
    let key = |k: &VIRTUAL_KEY, up: bool| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT { wVk: *k, dwFlags: if up { KEYEVENTF_KEYUP } else { KEYBD_EVENT_FLAGS(0) }, ..Default::default() },
        },
    };
    let all: Vec<INPUT> = keys.iter().map(|k| key(k, false)).chain(keys.iter().rev().map(|k| key(k, true))).collect();
    unsafe { SendInput(&all, size_of::<INPUT>() as i32) };
}

/// Gives one of our windows the keyboard. Windows only allows that to the program
/// that made the last input, and letting go of the Windows key goes to the app in
/// front. So if it refuses, an empty mouse event (it moves nothing) comes from us.
pub fn to_front(window: HWND) {
    unsafe {
        let _ = SetForegroundWindow(window);
        if GetForegroundWindow() != window {
            SendInput(&[INPUT { r#type: INPUT_MOUSE, ..Default::default() }], size_of::<INPUT>() as i32);
            let _ = SetForegroundWindow(window);
        }
    }
}

/// Gives the settings window round corners, and a frame that fits its colour. On
/// Windows 10 the window does both itself, so Windows should draw nothing there.
pub fn dress(window: HWND, dark: bool) {
    use windows::Win32::Graphics::Dwm::*;
    let ten = version::is_ten();
    let (round, dark) = (if ten { DWMWCP_DONOTROUND } else { DWMWCP_ROUND }, BOOL::from(dark));
    unsafe {
        if ten {
            let _ = DwmSetWindowAttribute(window, DWMWA_NCRENDERING_POLICY, &DWMNCRP_DISABLED as *const _ as _, 4);
        }
        let _ = DwmSetWindowAttribute(window, DWMWA_WINDOW_CORNER_PREFERENCE, &round as *const _ as _, 4);
        let _ = DwmSetWindowAttribute(window, DWMWA_USE_IMMERSIVE_DARK_MODE, &dark as *const _ as _, 4);
    }
}

// ---------------------------------------------------------------------------
// Room for the dock, so that maximised windows end above it.

/// Keeps `height` pixels at the bottom of the screen free. Windows reports
/// full-screen apps with `message`. Returns the lower edge of the free space:
/// the taskbar, if it is there, stays below it.
pub fn reserve(window: HWND, monitor: Area, height: i32, message: u32) -> i32 {
    let mut data = bar(window);
    data.uCallbackMessage = message;
    data.uEdge = ABE_BOTTOM;
    data.rc = RECT { left: monitor.x, top: monitor.y + monitor.h - height, right: monitor.x + monitor.w, bottom: monitor.y + monitor.h };
    unsafe {
        SHAppBarMessage(ABM_NEW, &mut data); // fails harmlessly if already there
        SHAppBarMessage(ABM_QUERYPOS, &mut data);
        data.rc.top = data.rc.bottom - height;
        SHAppBarMessage(ABM_SETPOS, &mut data);
    }
    data.rc.bottom
}

/// The same at the top of the screen, for the menu bar.
pub fn reserve_top(window: HWND, monitor: Area, height: i32) {
    let mut data = bar(window);
    data.uEdge = ABE_TOP;
    data.rc = RECT { left: monitor.x, top: monitor.y, right: monitor.x + monitor.w, bottom: monitor.y + height };
    unsafe {
        SHAppBarMessage(ABM_NEW, &mut data);
        SHAppBarMessage(ABM_QUERYPOS, &mut data);
        data.rc.bottom = data.rc.top + height;
        SHAppBarMessage(ABM_SETPOS, &mut data);
    }
}

/// Lower edge of the space for windows on the main screen.
pub fn work_area_bottom() -> i32 {
    let mut rect = RECT::default();
    unsafe {
        let _ = SystemParametersInfoW(SPI_GETWORKAREA, 0, Some(&mut rect as *mut _ as _), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0));
    }
    rect.bottom
}

pub fn release(window: HWND) {
    unsafe { SHAppBarMessage(ABM_REMOVE, &mut bar(window)) };
}

/// What lies where the dock is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Cover {
    None,
    /// A window that fills the screen, or snapped to a side of it.
    Window,
    /// A full-screen app: a video, a presentation or a game.
    Screen,
}

fn class_name(window: HWND) -> String {
    let mut name = [0u16; 64];
    let n = unsafe { GetClassNameW(window, &mut name) }.max(0) as usize;
    String::from_utf16_lossy(&name[..n])
}

/// Puts a window right above the desktop, below all apps. After Win + D the desktop
/// lies on top of everything, and the window has to follow it there and back.
pub fn lay_on_desktop(window: HWND) {
    let put = |after: HWND| unsafe {
        let _ = SetWindowPos(window, after, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
    };
    unsafe {
        let mut on = RECT::default();
        let _ = GetWindowRect(window, &mut on);
        let is_desktop = |other: HWND| {
            let mut r = RECT::default();
            let _ = GetWindowRect(other, &mut r);
            let meets = r.left < on.right && r.right > on.left && r.top < on.bottom && r.bottom > on.top;
            meets && matches!(class_name(other).as_str(), "Progman" | "WorkerW")
        };
        // Is the desktop somewhere between the window and the front?
        let mut next = GetWindow(window, GW_HWNDPREV);
        while let Ok(above) = next {
            next = GetWindow(above, GW_HWNDPREV);
            if IsWindowVisible(above).as_bool() && is_desktop(above) {
                return put(next.unwrap_or(HWND_TOP));
            }
        }
        // Is an app somewhere between the window and the desktop?
        let mut next = GetWindow(window, GW_HWNDNEXT);
        while let Ok(below) = next {
            next = GetWindow(below, GW_HWNDNEXT);
            let mut cloaked = 0u32;
            let _ = DwmGetWindowAttribute(below, DWMWA_CLOAKED, &mut cloaked as *mut _ as _, 4);
            if !IsWindowVisible(below).as_bool() || IsIconic(below).as_bool() || cloaked != 0 {
                continue;
            }
            if !is_desktop(below) {
                put(HWND_BOTTOM);
            }
            return;
        }
    }
}

/// Finds out what covers the dock's place. `dock` is that place on the screen;
/// the windows in `ours` do not count.
pub fn cover(monitor: Area, dock: Area, ours: &[isize]) -> Cover {
    if full_screen_app(monitor, ours) {
        return Cover::Screen;
    }
    struct Search<'a> {
        dock: Area,
        ours: &'a [isize],
        found: Cover,
    }
    unsafe extern "system" fn each(window: HWND, search: LPARAM) -> BOOL {
        let search = &mut *(search.0 as *mut Search);
        if !IsWindowVisible(window).as_bool() || IsIconic(window).as_bool() || !covers(window, search.dock) {
            return true.into();
        }
        let class = class_name(window);
        if class == "Progman" || class == "WorkerW" {
            return false.into(); // the desktop hides everything behind it, as after Win + D
        }
        let mut cloaked = 0u32;
        let _ = DwmGetWindowAttribute(window, DWMWA_CLOAKED, &mut cloaked as *mut _ as _, 4);
        let passive = GetWindowLongPtrW(window, GWL_EXSTYLE) as u32 & (WS_EX_TOOLWINDOW.0 | WS_EX_TRANSPARENT.0) != 0;
        if cloaked != 0 || passive || NOT_APPS.contains(&class.as_str()) || search.ours.contains(&(window.0 as isize)) {
            return true.into();
        }
        search.found = Cover::Window;
        false.into()
    }
    let mut search = Search { dock, ours, found: Cover::None };
    unsafe {
        let _ = EnumWindows(Some(each), LPARAM(&mut search as *mut _ as isize)); // from front to back
    }
    search.found
}

/// Whether a window is maximised or reaches down over the dock with most of the
/// height of the screen, like one that is snapped to the side.
unsafe fn covers(window: HWND, dock: Area) -> bool {
    let mut r = RECT::default();
    let _ = GetWindowRect(window, &mut r);
    let meets = r.left < dock.x + dock.w && r.right > dock.x && r.top < dock.y && r.bottom > dock.y;
    // A snapped window ends at the edge, except for its invisible frame. One that
    // was pushed beyond the edge by hand does not count.
    let bottom = dock.y + dock.h;
    let snapped = (-2..=16).contains(&(r.bottom - bottom)) && r.bottom - r.top > bottom / 2;
    meets && (IsZoomed(window).as_bool() || snapped)
}

/// The desktop, the Start menu and the like also cover the screen. The last two are
/// Task View and Alt + Tab on Windows 10.
const NOT_APPS: [&str; 8] = [
    "Progman", "WorkerW", "Shell_TrayWnd", "XamlExplorerHostIslandWindow", "Windows.UI.Core.CoreWindow", "ForegroundStaging",
    "MultitaskingViewFrame", "TaskSwitcherWnd",
];

/// Whether the window in front covers this whole monitor.
fn full_screen_app(monitor: Area, ours: &[isize]) -> bool {
    unsafe {
        let front = GetForegroundWindow();
        if front.is_invalid() || ours.contains(&(front.0 as isize)) || !IsWindowVisible(front).as_bool() || NOT_APPS.contains(&class_name(front).as_str()) {
            return false;
        }
        let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        let _ = GetMonitorInfoW(MonitorFromWindow(front, MONITOR_DEFAULTTONEAREST), &mut info);
        let mut rect = RECT::default();
        let _ = GetWindowRect(front, &mut rect);
        let covers = rect.left <= monitor.x && rect.top <= monitor.y
            && rect.right >= monitor.x + monitor.w && rect.bottom >= monitor.y + monitor.h;
        // A maximised window can reach a few pixels over the edges, but it keeps
        // its frame.
        let maximized = IsZoomed(front).as_bool() && GetWindowLongPtrW(front, GWL_STYLE) as u32 & WS_CAPTION.0 == WS_CAPTION.0;
        covers && Area::from(info.rcMonitor) == monitor && !maximized
    }
}

/// How a window lies on the screen, in short. It changes when the window is
/// maximised, snapped or made full screen, but rarely while it is moved.
pub fn posture(window: HWND, bottom: i32) -> (bool, bool, bool) {
    let mut r = RECT::default();
    unsafe {
        let _ = GetWindowRect(window, &mut r);
        (IsZoomed(window).as_bool(), (-2..=16).contains(&(r.bottom - bottom)), r.top <= 0)
    }
}

/// Where the cursor touches the upper (-1) or lower (1) edge of the screen, if
/// it can be seen. Games hide it.
pub fn cursor_at_edge(monitor: Area) -> Option<(i32, i32)> {
    let mut info = CURSORINFO { cbSize: size_of::<CURSORINFO>() as u32, ..Default::default() };
    let known = unsafe { GetCursorInfo(&mut info) }.is_ok() && info.flags == CURSOR_SHOWING;
    let at = info.ptScreenPos;
    let edge = (at.y >= monitor.y + monitor.h - 2) as i32 - (at.y <= monitor.y + 1) as i32;
    (known && edge != 0 && at.x >= monitor.x && at.x < monitor.x + monitor.w).then_some((edge, at.x))
}

// ---------------------------------------------------------------------------
// The guard.

/// Starts the second process, which watches over this one.
pub fn start_guard() -> Option<HANDLE> {
    unsafe {
        let exe = std::env::current_exe().ok()?;
        let mut line: Vec<u16> = format!("\"{}\" --guard {}\0", exe.display(), GetCurrentProcessId()).encode_utf16().collect();
        let start = STARTUPINFOW { cb: size_of::<STARTUPINFOW>() as u32, ..Default::default() };
        let mut process = PROCESS_INFORMATION::default();
        CreateProcessW(&HSTRING::from(exe.as_os_str()), PWSTR(line.as_mut_ptr()), None, None, false, PROCESS_CREATION_FLAGS(0), None, None, &start, &mut process).ok()?;
        let _ = CloseHandle(process.hThread);
        Some(process.hProcess)
    }
}

/// The class of the dock's hidden main window.
pub const HUB_CLASS: windows::core::PCWSTR = if crate::TRIAL { w!("GlassDockTrialHub") } else { w!("GlassDockHub") };

/// Runs in the second process: waits for the dock to end, or for Ctrl + Alt + D,
/// and brings the taskbar back. It sleeps all the time in between.
pub fn guard(pid: u32) {
    unsafe {
        let Ok(dock) = OpenProcess(PROCESS_SYNCHRONIZE | PROCESS_TERMINATE, false, pid) else {
            restore();
            return;
        };
        let _ = RegisterHotKey(None, 1, MOD_CONTROL | MOD_ALT | MOD_NOREPEAT, VK_D.0 as u32);
        let _ = SetProcessWorkingSetSize(GetCurrentProcess(), usize::MAX, usize::MAX);
        loop {
            let woke = MsgWaitForMultipleObjects(Some(&[dock]), false, INFINITE, QS_ALLINPUT);
            if woke != WAIT_EVENT(WAIT_OBJECT_0.0 + 1) {
                break; // the dock has ended
            }
            let mut message = MSG::default();
            while PeekMessageW(&mut message, None, 0, 0, PM_REMOVE).as_bool() {
                if message.message != WM_HOTKEY {
                    continue;
                }
                // Ask first. If the dock no longer answers, end it.
                if let Ok(hub) = FindWindowW(HUB_CLASS, None) {
                    let _ = PostMessageW(hub, WM_CLOSE, WPARAM(0), LPARAM(0));
                }
                if WaitForSingleObject(dock, 1500) != WAIT_OBJECT_0 {
                    let _ = TerminateProcess(dock, 1);
                }
            }
        }
        // A dock that starts again right away takes over the taskbar itself.
        std::thread::sleep(std::time::Duration::from_millis(300));
        if FindWindowW(HUB_CLASS, None).map_or(true, |w| w.is_invalid()) {
            restore();
        }
    }
}
