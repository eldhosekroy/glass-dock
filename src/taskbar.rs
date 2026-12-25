//! Hiding the Windows taskbar, and above all bringing it back.
//!
//! Nothing in Windows is changed for good. The taskbar is set to hide itself, as
//! in Settings, and then made invisible. Whether it hid itself before is written
//! down first, so that it can be undone even after a crash or a power cut. A
//! second small process waits for the dock to end and brings the taskbar back,
//! whatever the reason was.

use crate::registry;
use crate::wallpaper::Area;
use windows::core::{w, HSTRING, PWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST};
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

pub const KEY: &str = r"Software\GlassDock";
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
    let class_of = |window: HWND| unsafe {
        let mut name = [0u16; 64];
        let n = GetClassNameW(window, &mut name).max(0) as usize;
        String::from_utf16_lossy(&name[..n])
    };
    // The flyout with hidden icons, and the menus of icons.
    let opened = |class: &str| class.starts_with("TopLevelWindowForOverflow") || class == "NotifyIconOverflowWindow" || class == "#32768";
    unsafe {
        let mut cursor = POINT::default();
        let _ = GetCursorPos(&mut cursor);
        let below = GetAncestor(WindowFromPoint(cursor), GA_ROOT);
        let front = class_of(GetForegroundWindow());
        if is_taskbar(below) || opened(&class_of(below)) || opened(&front) {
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

/// Presses keys together and lets go of them.
pub fn press(keys: &[VIRTUAL_KEY]) {
    let key = |k: &VIRTUAL_KEY, up: bool| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT { wVk: *k, dwFlags: if up { KEYEVENTF_KEYUP } else { KEYBD_EVENT_FLAGS(0) }, ..Default::default() },
        },
    };
    let all: Vec<INPUT> = keys.iter().map(|k| key(k, false)).chain(keys.iter().rev().map(|k| key(k, true))).collect();
    unsafe { SendInput(&all, size_of::<INPUT>() as i32) };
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

/// Whether the window in front covers this whole monitor.
pub fn full_screen_app(monitor: Area) -> bool {
    unsafe {
        let front = GetForegroundWindow();
        if front.is_invalid() || !IsWindowVisible(front).as_bool() {
            return false;
        }
        let mut name = [0u16; 64];
        let n = GetClassNameW(front, &mut name).max(0) as usize;
        let class = String::from_utf16_lossy(&name[..n]);
        // The desktop, the Start menu and the like also cover the screen.
        if ["Progman", "WorkerW", "Shell_TrayWnd", "XamlExplorerHostIslandWindow", "Windows.UI.Core.CoreWindow", "ForegroundStaging"].contains(&class.as_str()) {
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
pub const HUB_CLASS: windows::core::PCWSTR = w!("GlassDockHub");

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
