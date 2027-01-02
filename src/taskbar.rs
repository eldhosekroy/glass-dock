//! Hiding the Windows taskbar, and above all bringing it back.
//!
//! Nothing in Windows is changed for good. The taskbar is set to hide itself, as
//! in Settings, and then made invisible. Whether it hid itself before is written
//! down first, so that it can be undone even after a crash or a power cut. A
//! second small process waits for the dock to end and brings the taskbar back,
//! whatever the reason was.

use crate::apps;
use crate::crash;
use crate::registry;
use crate::screens;
use crate::version;
use crate::wallpaper::Area;
use crate::winkey;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use windows::core::{w, HSTRING, PWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED};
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

/// The taskbars of the other screens, if the user has them.
fn others() -> Vec<HWND> {
    let mut all = Vec::new();
    unsafe {
        while let Ok(next) = FindWindowExW(None, all.last().copied().unwrap_or_default(), w!("Shell_SecondaryTrayWnd"), None) {
            // Windows may take one away in between; then this would go on forever.
            if next.is_invalid() || all.contains(&next) {
                break;
            }
            all.push(next);
        }
    }
    all
}

/// All taskbars, the one of the main screen first.
pub fn all() -> Vec<HWND> {
    taskbar().into_iter().chain(others()).collect()
}

/// Whether this window is a taskbar.
pub fn is_taskbar(window: HWND) -> bool {
    matches!(class_name(window).as_str(), "Shell_TrayWnd" | "Shell_SecondaryTrayWnd")
}

/// There is a dock on every screen, so the other taskbars go as well.
static EVERYWHERE: AtomicBool = AtomicBool::new(false);

/// Chooses whether the taskbars of the other screens are hidden too, from the next
/// `hide` on. If not, they come back at once.
pub fn hide_everywhere(on: bool) {
    if EVERYWHERE.swap(on, Relaxed) && !on && registry::read_number(KEY, UNDO).is_some() {
        reveal(&others());
    }
}

fn reveal(all: &[HWND]) {
    for window in all {
        unsafe {
            let _ = ShowWindow(*window, SW_SHOWNA);
        }
    }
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
    for window in if EVERYWHERE.load(Relaxed) { all() } else { taskbar().into_iter().collect() } {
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
    reveal(&all());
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

pub fn release(window: HWND) {
    unsafe { SHAppBarMessage(ABM_REMOVE, &mut bar(window)) };
}

/// The whole window is there again.
pub fn uncut(window: HWND) {
    unsafe { windows::Win32::Graphics::Gdi::SetWindowRgn(window, None, false) };
}

/// Leaves only these areas of a window. Everywhere else, clicks go to what lies below.
pub fn cut(window: HWND, areas: &[Area]) {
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

/// Finds out what covers the dock's place. `dock` is that place on the screen
/// `monitor`. The dock's own windows do not count.
pub fn cover(monitor: Area, dock: Area) -> Cover {
    struct Search {
        monitor: Area,
        dock: Area,
        /// The app in front is on another screen. Then the first one that lies on
        /// this screen can still fill it, like a film beside one's work.
        elsewhere: bool,
        found: Cover,
    }
    unsafe extern "system" fn each(window: HWND, search: LPARAM) -> BOOL {
        let search = &mut *(search.0 as *mut Search);
        if !IsWindowVisible(window).as_bool() || IsIconic(window).as_bool() {
            return true.into();
        }
        let (on, dock) = (screens::place_of(window), search.dock);
        let meets = on.x < dock.x + dock.w && on.x + on.w > dock.x && on.y < dock.y && on.y + on.h > dock.y;
        let (x, y) = on.middle();
        let first = search.elsewhere && (meets || search.monitor.has(x, y));
        if !meets && !first {
            return true.into();
        }
        let class = class_name(window);
        if meets && (class == "Progman" || class == "WorkerW") {
            return false.into(); // the desktop hides everything behind it, as after Win + D
        }
        let over = meets && covers(window, on, search.monitor);
        if !over && !first {
            return true.into();
        }
        let mut cloaked = 0u32;
        let _ = DwmGetWindowAttribute(window, DWMWA_CLOAKED, &mut cloaked as *mut _ as _, 4);
        let passive = GetWindowLongPtrW(window, GWL_EXSTYLE) as u32 & (WS_EX_TOOLWINDOW.0 | WS_EX_TRANSPARENT.0) != 0;
        if cloaked != 0 || passive || NOT_APPS.contains(&class.as_str()) || apps::is_own(window.0 as isize) {
            return true.into();
        }
        // Without a title it is no app, but something that only lies over one.
        if first && GetWindowTextLengthW(window) > 0 {
            search.elsewhere = false;
            if fills(window, search.monitor) {
                search.found = Cover::Screen;
                return false.into();
            }
        }
        if over {
            search.found = Cover::Window;
        }
        (!over).into()
    }
    let front = unsafe { GetForegroundWindow() };
    if is_full_screen(front, monitor) {
        return Cover::Screen;
    }
    let mut search = Search { monitor, dock, elsewhere: !screens::is_on(front, monitor), found: Cover::None };
    unsafe {
        let _ = EnumWindows(Some(each), LPARAM(&mut search as *mut _ as isize)); // from front to back
    }
    search.found
}

/// Whether a window is maximised or reaches down to the edge with most of the
/// height of the screen, like one that is snapped to the side.
fn covers(window: HWND, on: Area, monitor: Area) -> bool {
    // A snapped window ends at the edge, except for its invisible frame. One that
    // was pushed beyond the edge by hand does not count.
    let beyond = on.y + on.h - (monitor.y + monitor.h);
    let snapped = (-2..=16).contains(&beyond) && on.h > monitor.h / 2;
    snapped || unsafe { IsZoomed(window) }.as_bool()
}

/// The desktop, the Start menu and the like also cover the screen. The last two are
/// Task View and Alt + Tab on Windows 10.
const NOT_APPS: [&str; 9] = [
    "Progman", "WorkerW", "Shell_TrayWnd", "Shell_SecondaryTrayWnd", "XamlExplorerHostIslandWindow", "Windows.UI.Core.CoreWindow",
    "ForegroundStaging", "MultitaskingViewFrame", "TaskSwitcherWnd",
];

/// Whether this is an app that covers the whole screen.
fn is_full_screen(window: HWND, monitor: Area) -> bool {
    let seen = !window.is_invalid() && unsafe { IsWindowVisible(window) }.as_bool();
    seen && fills(window, monitor) && !NOT_APPS.contains(&class_name(window).as_str()) && !apps::is_own(window.0 as isize)
}

fn fills(window: HWND, monitor: Area) -> bool {
    let on = screens::place_of(window);
    // A maximised window can reach a few pixels over the edges, but it keeps its
    // frame.
    let maximized = unsafe { IsZoomed(window).as_bool() && GetWindowLongPtrW(window, GWL_STYLE) as u32 & WS_CAPTION.0 == WS_CAPTION.0 };
    on.with(monitor) == on && !maximized
}

/// How a window lies on its screen, in short. It changes when the window is
/// maximised, snapped, made full screen or moved to another screen, but rarely while
/// it is moved.
pub type Posture = (i32, i32, bool, bool, bool);

pub fn posture(window: HWND) -> Posture {
    let (on, m) = (screens::place_of(window), screens::of_window(window));
    (m.x, m.y, unsafe { IsZoomed(window) }.as_bool(), (-2..=16).contains(&(on.y + on.h - m.y - m.h)), on.y <= m.y)
}

/// Where the cursor touches the upper (-1) or lower (1) edge of the screen, if
/// it can be seen. Games hide it.
pub fn cursor_at_edge(monitor: Area) -> Option<(i32, i32)> {
    let mut info = CURSORINFO { cbSize: size_of::<CURSORINFO>() as u32, ..Default::default() };
    let known = unsafe { GetCursorInfo(&mut info) }.is_ok() && info.flags == CURSOR_SHOWING;
    let at = info.ptScreenPos;
    let edge = (at.y >= monitor.y + monitor.h - 2) as i32 - (at.y <= monitor.y + 1) as i32;
    (known && edge != 0 && monitor.has(at.x, at.y)).then_some((edge, at.x))
}

// ---------------------------------------------------------------------------
// The guard.

/// Starts the second process, which watches over this one. `tries` tells how often
/// the dock has failed in a row.
pub fn start_guard(tries: u32) -> Option<HANDLE> {
    unsafe {
        let exe = std::env::current_exe().ok()?;
        let mut line: Vec<u16> = format!("\"{}\" --guard {} {tries}\0", exe.display(), GetCurrentProcessId()).encode_utf16().collect();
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
/// and brings the taskbar back. If the dock has failed, it is started again. In
/// between, this sleeps all the time.
pub fn guard(pid: u32, tries: u32) {
    unsafe {
        let Ok(dock) = OpenProcess(PROCESS_SYNCHRONIZE | PROCESS_TERMINATE | PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else {
            restore();
            return;
        };
        let start = GetTickCount64();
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
        let mut code = 0;
        if GetExitCodeProcess(dock, &mut code).is_ok() && crash::has_failed(code) {
            restore();
            return crash::start_again(tries, (GetTickCount64() - start) / 1000);
        }
        // A dock that starts again right away takes over the taskbar itself.
        std::thread::sleep(std::time::Duration::from_millis(300));
        if FindWindowW(HUB_CLASS, None).map_or(true, |w| w.is_invalid()) {
            restore();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Screens can lie left of the main one or above it, where numbers are negative.
    #[test]
    fn a_window_covers_the_dock_of_its_own_screen() {
        let none = HWND::default();
        for monitor in [Area { x: 0, y: 0, w: 1920, h: 1080 }, Area { x: -2560, y: -1440, w: 2560, h: 1440 }, Area { x: 1920, y: 400, w: 1280, h: 1024 }] {
            let bottom = monitor.y + monitor.h;
            let window = |h: i32, beyond: i32| Area { x: monitor.x, y: bottom + beyond - h, w: monitor.w / 2, h };
            assert!(covers(none, window(monitor.h - 30, 0), monitor)); // snapped to the side
            assert!(covers(none, window(monitor.h - 30, 7), monitor)); // with an invisible frame
            assert!(!covers(none, window(monitor.h / 3, 0), monitor)); // small
            assert!(!covers(none, window(monitor.h - 30, 60), monitor)); // pushed over the edge
            assert!(!covers(none, window(monitor.h - 90, -60), monitor)); // ends above the dock
            assert!(fills(none, monitor) == (screens::place_of(none).with(monitor) == screens::place_of(none)));
        }
    }

    #[test]
    fn all_taskbars_are_found() {
        for window in all() {
            assert!(is_taskbar(window));
        }
        assert!(!is_taskbar(HWND::default()));
    }
}
