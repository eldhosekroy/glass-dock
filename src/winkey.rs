//! A tap on the Windows key, on Windows 10.
//!
//! Windows 11 hands the key over as a hot key (see `taskbar::take_windows_key`), but
//! nobody promises that for Windows 10. So there, the dock looks at the keyboard the
//! way other tools do. This runs on a thread of its own that sleeps between keys, as
//! Windows waits for the answer before it passes a key on. It only tells a tap on the
//! Windows key from everything else, and remembers and stores nothing.

use crate::taskbar::{self, SILENT};
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU32, Ordering::Relaxed};
use std::sync::mpsc::channel;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::Threading::{GetCurrentThread, GetCurrentThreadId, SetThreadPriority, THREAD_PRIORITY_HIGHEST};
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// The tests use keys that no keyboard has, so they open nothing.
const KEYS: [VIRTUAL_KEY; 2] = if cfg!(test) { [VK_F23, VK_F24] } else { [VK_LWIN, VK_RWIN] };

/// Gets WM_HOTKEY after each tap.
static TELL: AtomicIsize = AtomicIsize::new(0);
/// The thread that looks at the keyboard. 0 = none.
static THREAD: AtomicU32 = AtomicU32::new(0);
/// Nothing else was pressed since the Windows key went down.
static ALONE: AtomicBool = AtomicBool::new(false);

/// Starts looking. Safe to call again: Windows sometimes drops such a hook, for
/// example after sleep, so that makes a new one. Returns whether it works.
pub fn watch(window: HWND) -> bool {
    TELL.store(window.0 as isize, Relaxed);
    let thread = THREAD.load(Relaxed);
    if thread != 0 {
        return unsafe { PostThreadMessageW(thread, WM_APP, WPARAM(0), LPARAM(0)) }.is_ok();
    }
    let (tell, started) = channel();
    let look = move || unsafe {
        let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_HIGHEST);
        let hook = || SetWindowsHookExW(WH_KEYBOARD_LL, Some(on_key), None, 0).ok();
        let mut now = hook();
        let mut message = MSG::default();
        let _ = PeekMessageW(&mut message, None, 0, 0, PM_NOREMOVE); // from now on it can get messages
        let _ = tell.send(if now.is_some() { GetCurrentThreadId() } else { 0 });
        while now.is_some() && GetMessageW(&mut message, None, 0, 0).0 > 0 {
            if message.message == WM_APP {
                let _ = now.take().map(|h| UnhookWindowsHookEx(h));
                now = hook();
            }
        }
        let _ = now.map(|h| UnhookWindowsHookEx(h));
        // If it ended by itself, the next call starts a new one.
        let _ = THREAD.compare_exchange(GetCurrentThreadId(), 0, Relaxed, Relaxed);
    };
    let begun = std::thread::Builder::new().stack_size(64 << 10).spawn(look).is_ok();
    let thread = if begun { started.recv().unwrap_or(0) } else { 0 };
    THREAD.store(thread, Relaxed);
    thread != 0
}

pub fn stop() {
    let thread = THREAD.swap(0, Relaxed);
    if thread != 0 {
        unsafe {
            let _ = PostThreadMessageW(thread, WM_QUIT, WPARAM(0), LPARAM(0));
        }
    }
}

unsafe extern "system" fn on_key(code: i32, w: WPARAM, l: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 {
        let key = VIRTUAL_KEY((*(l.0 as *const KBDLLHOOKSTRUCT)).vkCode as u16);
        let down = matches!(w.0 as u32, WM_KEYDOWN | WM_SYSKEYDOWN);
        if !KEYS.contains(&key) {
            if down && key != SILENT {
                ALONE.store(false, Relaxed);
            }
        } else if down {
            // This still tells how the key was before. Held down, it repeats.
            if GetAsyncKeyState(key.0 as i32) >= 0 {
                ALONE.store(true, Relaxed);
            }
        } else if ALONE.swap(false, Relaxed) {
            // Windows gets this one before it hears that the key was let go of, and
            // then leaves its own Start menu closed.
            taskbar::press(&[SILENT]);
            let _ = PostMessageW(HWND(TELL.load(Relaxed) as _), WM_HOTKEY, WPARAM(1), LPARAM(0));
        }
    }
    CallNextHookEx(None, code, w, l)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};
    use windows::core::w;

    /// How often it told about a tap, within a moment.
    fn taps(window: HWND) -> usize {
        let (start, mut count) = (Instant::now(), 0);
        while start.elapsed() < Duration::from_millis(250) {
            let mut message = MSG::default();
            while unsafe { PeekMessageW(&mut message, window, WM_HOTKEY, WM_HOTKEY, PM_REMOVE) }.as_bool() {
                count += 1;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        count
    }

    #[test]
    fn only_a_tap_alone_counts() {
        let window = unsafe { CreateWindowExW(WINDOW_EX_STYLE(0), w!("STATIC"), None, WINDOW_STYLE(0), 0, 0, 0, 0, HWND_MESSAGE, None, None, None) }.unwrap();
        assert!(watch(window));
        taskbar::press(&[VK_F24]);
        assert_eq!(taps(window), 1);
        taskbar::press(&[VK_F24, VK_F22]); // together with another key
        assert_eq!(taps(window), 0);
        taskbar::press(&[VK_F23]);
        taskbar::press(&[VK_F23]);
        assert_eq!(taps(window), 2);
        assert!(watch(window)); // a new hook
        assert_eq!(taps(window), 0);
        taskbar::press(&[VK_F24]);
        assert_eq!(taps(window), 1);
        stop();
        assert_eq!(taps(window), 0);
        taskbar::press(&[VK_F24]);
        assert_eq!(taps(window), 0);
    }
}
