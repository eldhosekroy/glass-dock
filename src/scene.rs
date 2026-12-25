//! A photograph of a part of the screen. Panels, and the dock when it lies over
//! an app, use it instead of the wallpaper, so their glass shows what is really
//! behind them. Unlike Windows' own blur, it also works with energy saver on.

use crate::apps::hwnd;
use crate::wallpaper::{soften, Area, Strip};
use std::ffi::c_void;
use windows::core::Result;
use windows::Win32::Foundation::{E_FAIL, HWND};
use windows::Win32::Graphics::Dwm::DwmFlush;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::WindowsAndMessaging::{SetWindowDisplayAffinity, WDA_EXCLUDEFROMCAPTURE, WDA_NONE};

/// Photographs `area`. The windows `without`, some of our own, are not on the
/// picture. Takes about a hundredth of a second.
pub fn capture(area: Area, blur: f32, without: &[isize]) -> Strip {
    let hide = |on: bool| unsafe {
        for window in without {
            let _ = SetWindowDisplayAffinity(hwnd(*window), if on { WDA_EXCLUDEFROMCAPTURE } else { WDA_NONE });
        }
        if on && !without.is_empty() {
            let _ = DwmFlush(); // they are gone from the next image on
        }
    };
    hide(true);
    let px = unsafe { read(area) };
    hide(false);
    let grey = || [52u8, 48, 46, 255].repeat((area.w * area.h) as usize);
    soften(px.unwrap_or_else(|_| grey()), area, blur, 0)
}

unsafe fn read(area: Area) -> Result<Vec<u8>> {
    let screen = GetDC(HWND::default());
    let dc = CreateCompatibleDC(screen);
    let head = BITMAPINFOHEADER {
        biSize: size_of::<BITMAPINFOHEADER>() as u32,
        biWidth: area.w,
        biHeight: -area.h,
        biPlanes: 1,
        biBitCount: 32,
        ..Default::default()
    };
    let mut bits: *mut c_void = std::ptr::null_mut();
    let made = CreateDIBSection(dc, &BITMAPINFO { bmiHeader: head, ..Default::default() }, DIB_RGB_COLORS, &mut bits, None, 0);
    let result = made.and_then(|bitmap| {
        let old = SelectObject(dc, bitmap);
        let copied = BitBlt(dc, 0, 0, area.w, area.h, screen, area.x, area.y, SRCCOPY);
        let _ = GdiFlush();
        let px = copied.and_then(|_| if bits.is_null() { Err(E_FAIL.into()) } else {
            let mut px = std::slice::from_raw_parts(bits as *const u8, (area.w * area.h * 4) as usize).to_vec();
            px.chunks_exact_mut(4).for_each(|p| p[3] = 255);
            Ok(px)
        });
        SelectObject(dc, old);
        let _ = DeleteObject(bitmap);
        px
    });
    let _ = DeleteDC(dc);
    ReleaseDC(HWND::default(), screen);
    result
}
