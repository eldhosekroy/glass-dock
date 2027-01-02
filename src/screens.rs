//! The screens of this PC: where each one lies and how much it is scaled.

use crate::wallpaper::Area;
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};
use windows::Win32::Foundation::{BOOL, HWND, LPARAM, POINT, RECT};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::WindowsAndMessaging::{GetWindowRect, MONITORINFOF_PRIMARY};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Screen {
    pub area: Area,
    /// Pixels per unit of length.
    pub unit: f32,
    pub main: bool,
}

/// How many screens a debug build pretends to have, by cutting the real one into
/// pieces side by side. 0 = it does not.
static PRETEND: AtomicU32 = AtomicU32::new(0);

pub fn pretend(count: u32) {
    if crate::TRIAL {
        PRETEND.store(count, Relaxed);
    }
}

/// Whether Windows knows these screens too.
pub fn are_real() -> bool {
    PRETEND.load(Relaxed) == 0
}

/// All screens, the main one first and then from left to right. While Windows
/// switches between screens, there can be none for a moment.
pub fn all() -> Vec<Screen> {
    unsafe extern "system" fn each(monitor: HMONITOR, _: HDC, _: *mut RECT, list: LPARAM) -> BOOL {
        (*(list.0 as *mut Vec<HMONITOR>)).push(monitor);
        true.into()
    }
    let mut found: Vec<HMONITOR> = Vec::new();
    unsafe {
        let _ = EnumDisplayMonitors(None, None, Some(each), LPARAM(&mut found as *mut _ as isize));
    }
    let real = tidy(found.into_iter().filter_map(read).collect());
    match (PRETEND.load(Relaxed), real.first()) {
        (0, _) | (_, None) => real,
        (count, Some(whole)) => pieces(*whole, count as i32),
    }
}

fn tidy(mut all: Vec<Screen>) -> Vec<Screen> {
    all.retain(|s| s.area.w > 0 && s.area.h > 0);
    all.sort_by_key(|s| (!s.main, s.area.x, s.area.y));
    let mut seen = Vec::new(); // two screens can show the same picture
    all.retain(|s| !seen.contains(&s.area) && { seen.push(s.area); true });
    all
}

/// Every second one is scaled a little differently, as it often is in reality.
fn pieces(whole: Screen, count: i32) -> Vec<Screen> {
    let w = whole.area.w / count;
    (0..count).map(|i| Screen {
        area: Area { x: whole.area.x + i * w, w, ..whole.area },
        unit: if i % 2 == 0 { whole.unit } else { whole.unit * 0.8 },
        main: i == 0,
    }).collect()
}

fn info(monitor: HMONITOR) -> Option<MONITORINFO> {
    let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    unsafe { GetMonitorInfoW(monitor, &mut info) }.as_bool().then_some(info)
}

fn read(monitor: HMONITOR) -> Option<Screen> {
    let info = info(monitor)?;
    let (mut dpi, mut same) = (96, 96);
    unsafe {
        let _ = GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi, &mut same);
    }
    Some(Screen { area: info.rcMonitor.into(), unit: dpi.max(48) as f32 / 96.0, main: info.dwFlags & MONITORINFOF_PRIMARY != 0 })
}

/// Lower edge of the space that a screen has for windows.
pub fn work_area_bottom(screen: Area) -> i32 {
    let rect = RECT { left: screen.x, top: screen.y, right: screen.x + screen.w, bottom: screen.y + screen.h };
    let bottom = screen.y + screen.h;
    info(unsafe { MonitorFromRect(&rect, MONITOR_DEFAULTTONEAREST) }).map_or(bottom, |i| i.rcWork.bottom.min(bottom))
}

/// The screen on which most of a window lies.
pub fn of_window(window: HWND) -> Area {
    info(unsafe { MonitorFromWindow(window, MONITOR_DEFAULTTONEAREST) }).map_or(Area::default(), |i| i.rcMonitor.into())
}

/// Whether most of a window lies on this screen.
pub fn is_on(window: HWND, screen: Area) -> bool {
    if are_real() {
        return of_window(window) == screen;
    }
    let (x, y) = place_of(window).middle();
    screen.has(x, y)
}

/// Windows' name for the device that shows exactly this part of the desktop.
pub fn path_of(screen: Area) -> Option<String> {
    use windows::core::PCWSTR;
    const INTERFACE_NAME: u32 = 1; // EDD_GET_DEVICE_INTERFACE_NAME
    let text = |wide: &[u16]| String::from_utf16_lossy(wide.split(|c| *c == 0).next().unwrap_or_default());
    let (x, y) = screen.middle();
    unsafe {
        let monitor = MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONULL);
        let mut info = MONITORINFOEXW::default();
        info.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
        if !GetMonitorInfoW(monitor, &mut info as *mut _ as *mut MONITORINFO).as_bool() || Area::from(info.monitorInfo.rcMonitor) != screen {
            return None;
        }
        let mut device = DISPLAY_DEVICEW { cb: size_of::<DISPLAY_DEVICEW>() as u32, ..Default::default() };
        let found = EnumDisplayDevicesW(PCWSTR(info.szDevice.as_ptr()), 0, &mut device, INTERFACE_NAME).as_bool();
        found.then(|| text(&device.DeviceID)).filter(|id| !id.is_empty())
    }
}

/// Where a window lies.
pub fn place_of(window: HWND) -> Area {
    let mut rect = RECT::default();
    unsafe {
        let _ = GetWindowRect(window, &mut rect);
    }
    rect.into()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn screen(x: i32, y: i32, w: i32, h: i32, main: bool) -> Screen {
        Screen { area: Area { x, y, w, h }, unit: 1.0, main }
    }

    #[test]
    fn the_main_screen_comes_first_and_copies_count_once() {
        let (left, main, right) = (screen(-1280, 200, 1280, 1024, false), screen(0, 0, 1920, 1080, true), screen(1920, -300, 2560, 1440, false));
        assert_eq!(tidy(vec![right, left, main]), [main, left, right]);
        assert_eq!(tidy(vec![main, screen(0, 0, 1920, 1080, false)]), [main]);
        assert_eq!(tidy(vec![main, screen(5, 5, 0, 0, false)]), [main]);
        assert!(tidy(vec![]).is_empty());
    }

    #[test]
    fn a_pretended_screen_is_a_piece_of_the_real_one() {
        let all = pieces(screen(0, 0, 1920, 1200, true), 3);
        assert_eq!(all.iter().map(|s| (s.area.x, s.area.w, s.main)).collect::<Vec<_>>(), [(0, 640, true), (640, 640, false), (1280, 640, false)]);
    }

    #[test]
    fn this_pc_has_a_main_screen() {
        let all = all();
        assert!(all.first().is_some_and(|s| s.main && s.unit > 0.0));
        let area = all[0].area;
        let bottom = work_area_bottom(area);
        assert!(bottom > area.y && bottom <= area.y + area.h);
    }
}
