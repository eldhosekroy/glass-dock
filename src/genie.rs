//! Pours a window into the dock when it is minimised from there.
//!
//! Windows does not let one app bend the windows of another. So this takes a
//! picture of the window, puts it exactly over it, minimises the real window
//! without its own animation, and bends the picture.

use crate::apps;
use crate::gfx::*;
use crate::motion::smooth;
use crate::wallpaper::Area;
use std::ffi::c_void;
use windows::core::w;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Storage::Xps::{PrintWindow, PRINT_WINDOW_FLAGS};
use windows::Win32::UI::WindowsAndMessaging::*;

/// Seconds from the window to the icon.
const LENGTH: f32 = 0.42;

pub struct Genie {
    canvas: HWND,
    surface: Option<Surface>,
    picture: Picture,
    source: isize,
    from: Rect,
    /// Left, right and top of the icon.
    into: (f32, f32, f32),
    t: f32,
    sent: bool,
}

impl Genie {
    /// `into` is in screen pixels. `None` if there is no picture of the window;
    /// then it is simply minimised. The picture is shown below `below`.
    pub fn start(gfx: &Gfx, window: isize, into: (f32, f32, f32), below: HWND) -> Option<Genie> {
        unsafe {
            let source = apps::hwnd(window);
            let mut whole = RECT::default();
            GetWindowRect(source, &mut whole).ok()?;
            // Without the invisible border that Windows adds for resizing.
            let mut seen = whole;
            let _ = DwmGetWindowAttribute(source, DWMWA_EXTENDED_FRAME_BOUNDS, &mut seen as *mut _ as *mut c_void, size_of::<RECT>() as u32);
            let (w, h) = (seen.right - seen.left, seen.bottom - seen.top);
            if w < 50 || h < 50 || w > 8000 || h > 8000 {
                return None;
            }
            let px = snapshot(source, whole, seen)?;
            let picture = gfx.picture(w as u32, h as u32, &px, false).ok()?;

            // From the top of the window to the icon, wide enough for both.
            let l = seen.left.min(into.0 as i32) - 2;
            let r = seen.right.max(into.1 as i32) + 2;
            let area = Area { x: l, y: seen.top, w: r - l, h: (into.2 as i32 - seen.top).max(h) };
            let style = WS_EX_NOREDIRECTIONBITMAP | WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TOPMOST;
            let canvas = CreateWindowExW(style, w!("GlassDockShow"), None, WS_POPUP, area.x, area.y, area.w, area.h, None, None, None, None).ok()?;
            let surface = gfx.surface(canvas, area.w as u32, area.h as u32).ok();
            let (x, y) = (area.x as f32, area.y as f32);
            let mut genie = Genie {
                canvas,
                surface,
                picture,
                source: window,
                from: Rect::new(seen.left as f32 - x, seen.top as f32 - y, w as f32, h as f32),
                into: (into.0 - x, into.1 - x, into.2 - y),
                t: 0.0,
                sent: false,
            };
            genie.surface.as_ref()?;
            genie.draw(gfx);
            let _ = SetWindowPos(canvas, below, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW);
            Some(genie)
        }
    }

    fn draw(&mut self, gfx: &Gfx) -> bool {
        let Some(surface) = &self.surface else { return false };
        let t = self.t / LENGTH;
        let bend = smooth(t / 0.45);
        let slide = smooth((t - 0.18) / 0.82);
        let Some(target) = surface.target() else { return false };
        let f = gfx.frame(target, 1.0);
        f.pour(self.from, self.into, bend, slide, 1.0 - smooth((t - 0.86) / 0.14), &self.picture);
        surface.present(true)
    }

    /// Returns false when it is done.
    pub fn frame(&mut self, gfx: &Gfx, dt: f32) -> bool {
        if !self.sent {
            // The picture is on screen now, so the window below can go.
            self.sent = true;
            set_transitions(self.source, false);
            apps::minimize(self.source);
        }
        self.t += dt.min(0.034);
        self.draw(gfx) && self.t < LENGTH
    }
}

impl Drop for Genie {
    fn drop(&mut self) {
        self.surface = None;
        unsafe {
            let _ = DestroyWindow(self.canvas);
        }
        if self.sent {
            set_transitions(self.source, true);
        }
    }
}

/// Switches Windows' own animation for one window.
fn set_transitions(window: isize, on: bool) {
    let off = BOOL::from(!on);
    unsafe {
        let _ = DwmSetWindowAttribute(apps::hwnd(window), DWMWA_TRANSITIONS_FORCEDISABLED, &off as *const _ as *const c_void, 4);
    }
}

/// The window as it looks now, only its visible part.
unsafe fn snapshot(window: HWND, whole: RECT, seen: RECT) -> Option<Vec<u8>> {
    let (w, h) = (whole.right - whole.left, whole.bottom - whole.top);
    let screen = GetDC(None);
    let dc = CreateCompatibleDC(screen);
    let info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w,
            biHeight: -h,
            biPlanes: 1,
            biBitCount: 32,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut bits: *mut c_void = std::ptr::null_mut();
    let bitmap = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut bits, None, 0);
    ReleaseDC(None, screen);
    let mut result = None;
    if let (Ok(bitmap), false) = (&bitmap, bits.is_null()) {
        let old = SelectObject(dc, *bitmap);
        const RENDER_FULL_CONTENT: PRINT_WINDOW_FLAGS = PRINT_WINDOW_FLAGS(2);
        if PrintWindow(window, dc, RENDER_FULL_CONTENT).as_bool() {
            let all = std::slice::from_raw_parts(bits as *const u8, (w * h * 4) as usize);
            let (x, y) = ((seen.left - whole.left).max(0) as usize, (seen.top - whole.top).max(0) as usize);
            let (sw, sh) = ((seen.right - seen.left) as usize, (seen.bottom - seen.top) as usize);
            if x + sw <= w as usize && y + sh <= h as usize {
                let mut px = Vec::with_capacity(sw * sh * 4);
                for row in y..y + sh {
                    px.extend_from_slice(&all[(row * w as usize + x) * 4..][..sw * 4]);
                }
                // Some windows give only black; that would look worse than nothing.
                let blank = px.chunks_exact(4).step_by(997).all(|p| p[..3] == [0, 0, 0]);
                result = (!blank).then_some(px);
            }
        }
        SelectObject(dc, old);
    }
    if let Ok(bitmap) = bitmap {
        let _ = DeleteObject(bitmap);
    }
    let _ = DeleteDC(dc);
    result
}
