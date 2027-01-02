//! Icons in high resolution, for apps, files and packaged (Store) apps.

use windows::core::{Interface, Result, HSTRING};
use windows::Win32::Foundation::{E_FAIL, SIZE};
use windows::Win32::Graphics::Gdi::{DeleteObject, GetDIBits, GetDC, GetObjectW, ReleaseDC, BITMAP, BITMAPINFO, BITMAPINFOHEADER, DIB_RGB_COLORS, HBITMAP};
use windows::Win32::UI::Shell::{IShellItemImageFactory, SHCreateItemFromParsingName, SIIGBF_BIGGERSIZEOK, SIIGBF_ICONONLY};

/// Large enough for a fully enlarged icon on a high-resolution screen.
pub const SIZE_PX: usize = 256;

/// A square icon: B, G, R, A, multiplied by alpha.
#[derive(Clone, PartialEq)]
pub struct Icon {
    pub size: u32,
    pub px: Vec<u8>,
}

/// The icon of anything Explorer can show, by its path. The thread must have COM.
pub fn load(path: &str) -> Result<Icon> {
    // Reading a program directly is quicker, and does not depend on Explorer,
    // which can answer with a standard icon while it is busy.
    if path.to_lowercase().ends_with(".exe") {
        if let Some(icon) = of_program(path) {
            return Ok(icon);
        }
    }
    unsafe {
        let item: IShellItemImageFactory = SHCreateItemFromParsingName(&HSTRING::from(path), None)?;
        let side = SIZE_PX as i32;
        let bitmap = item.GetImage(SIZE { cx: side, cy: side }, SIIGBF_ICONONLY | SIIGBF_BIGGERSIZEOK)?;
        let pixels = read_bitmap(bitmap);
        let _ = DeleteObject(bitmap);
        let (w, h, px) = pixels.ok_or(E_FAIL)?;
        Ok(match inside_frame(&px, w, h) {
            Some((side, small)) => fit(&small, side, side),
            None => fit(&px, w, h),
        })
    }
}

/// Old programs only have a small icon. Explorer puts it in the middle of a thin
/// frame, where it looks lost. This returns only the middle.
fn inside_frame(px: &[u8], w: usize, h: usize) -> Option<(usize, Vec<u8>)> {
    const EDGE: usize = 8;
    let (l, t, r, b) = bounds(px, w, h)?;
    if w != h || w < 128 || (r - l).min(b - t) < w * 3 / 4 {
        return None;
    }
    let seen = |x: usize, y: usize| px[(y * w + x) * 4 + 3] > 24;
    let mut inner = (w, h, 0, 0);
    for y in t + EDGE..b - EDGE {
        for x in (l + EDGE..r - EDGE).filter(|x| seen(*x, y)) {
            inner = (inner.0.min(x), inner.1.min(y), inner.2.max(x + 1), inner.3.max(y + 1));
        }
    }
    let side = inner.2.checked_sub(inner.0)?.max(inner.3 - inner.1);
    // The frame goes all around, and what it holds is small.
    let framed = (l..r).filter(|x| seen(*x, t + 1)).count() > (r - l) * 3 / 4;
    if side > w / 3 || !framed {
        return None;
    }
    let mut small = Vec::with_capacity(side * side * 4);
    for y in 0..side {
        for x in 0..side {
            let at = ((inner.1 + y).min(h - 1) * w + (inner.0 + x).min(w - 1)) * 4;
            small.extend_from_slice(&px[at..at + 4]);
        }
    }
    Some((side, small))
}

/// The icon a window shows in its title bar. Small, but better than none.
pub fn of_window(handle: isize) -> Option<Icon> {
    use windows::Win32::Foundation::{LPARAM, WPARAM};
    use windows::Win32::UI::WindowsAndMessaging::*;
    unsafe {
        let window = crate::apps::hwnd(handle);
        let mut found = 0usize;
        // A window that hangs must not hang this too.
        SendMessageTimeoutW(window, WM_GETICON, WPARAM(ICON_BIG as usize), LPARAM(0), SMTO_ABORTIFHUNG, 300, Some(&mut found));
        if found == 0 {
            found = GetClassLongPtrW(window, GCLP_HICON);
        }
        if found == 0 {
            return None;
        }
        from_handle(HICON(found as *mut _))
    }
}

/// The first icon inside a program file.
fn of_program(path: &str) -> Option<Icon> {
    use windows::Win32::UI::WindowsAndMessaging::{DestroyIcon, PrivateExtractIconsW, HICON};
    let mut name = [0u16; 260];
    let wide: Vec<u16> = path.encode_utf16().collect();
    name.get_mut(..wide.len()).filter(|_| wide.len() < 260)?.copy_from_slice(&wide);
    let mut found = [HICON::default()];
    unsafe {
        let side = SIZE_PX as i32;
        let count = PrivateExtractIconsW(&name, 0, side, side, Some(&mut found), None, 0);
        if count == 0 || count == u32::MAX || found[0].is_invalid() {
            return None;
        }
        let icon = from_handle(found[0]);
        let _ = DestroyIcon(found[0]);
        icon
    }
}

unsafe fn from_handle(handle: windows::Win32::UI::WindowsAndMessaging::HICON) -> Option<Icon> {
    use windows::Win32::UI::WindowsAndMessaging::{GetIconInfo, ICONINFO};
    let mut info = ICONINFO::default();
    GetIconInfo(handle, &mut info).ok()?;
    let pixels = read_bitmap(info.hbmColor);
    let _ = DeleteObject(info.hbmColor);
    let _ = DeleteObject(info.hbmMask);
    let (w, h, mut px) = pixels?;
    // These come without being multiplied by alpha.
    for p in px.chunks_exact_mut(4) {
        for c in 0..3 {
            p[c] = (p[c] as u16 * p[3] as u16 / 255) as u8;
        }
    }
    Some(fit(&px, w, h))
}

/// Pixels of a bitmap, top row first.
unsafe fn read_bitmap(bitmap: HBITMAP) -> Option<(usize, usize, Vec<u8>)> {
    let mut info = BITMAP::default();
    GetObjectW(bitmap, size_of::<BITMAP>() as i32, Some(&mut info as *mut _ as _));
    let (w, h) = (info.bmWidth, info.bmHeight.abs());
    if w <= 0 || h <= 0 {
        return None;
    }
    let mut head = BITMAPINFO {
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
    let mut px = vec![0u8; (w * h * 4) as usize];
    let screen = GetDC(None);
    let rows = GetDIBits(screen, bitmap, 0, h as u32, Some(px.as_mut_ptr() as _), &mut head, DIB_RGB_COLORS);
    ReleaseDC(None, screen);
    if rows == 0 {
        return None;
    }
    if px.chunks_exact(4).all(|p| p[3] == 0) {
        // An old icon without transparency.
        px.chunks_exact_mut(4).for_each(|p| p[3] = 255);
    }
    Some((w as usize, h as usize, px))
}

/// The smallest box around everything visible.
pub fn bounds(px: &[u8], w: usize, h: usize) -> Option<(usize, usize, usize, usize)> {
    let (mut l, mut t, mut r, mut b) = (w, h, 0, 0);
    for (i, p) in px.chunks_exact(4).enumerate() {
        if p[3] > 24 {
            let (x, y) = (i % w, i / w);
            (l, t, r, b) = (l.min(x), t.min(y), r.max(x + 1), b.max(y + 1));
        }
    }
    (l < r).then_some((l, t, r, b))
}

/// Icons come with very different empty borders. This cuts them off and centres
/// the rest, so that all icons in the dock look equally large.
pub fn fit(px: &[u8], w: usize, h: usize) -> Icon {
    let (l, t, r, b) = bounds(px, w, h).unwrap_or((0, 0, w, h));
    let content = (r - l).max(b - t);
    // A little air stays, so that smooth edges are not cut.
    let side = (content + content / 24 + 2).min(SIZE_PX);
    let scale = content.max(1) as f32 / (side as f32 - 2.0).min(content as f32).max(1.0);
    let (cx, cy) = ((l + r) as f32 / 2.0, (t + b) as f32 / 2.0);
    let mut out = vec![0u8; side * side * 4];
    for y in 0..side {
        for x in 0..side {
            let sx = cx + (x as f32 + 0.5 - side as f32 / 2.0) * scale - 0.5;
            let sy = cy + (y as f32 + 0.5 - side as f32 / 2.0) * scale - 0.5;
            let (fx, fy) = (sx.floor(), sy.floor());
            let (tx, ty) = (sx - fx, sy - fy);
            let mut sum = [0.0f32; 4];
            for (dx, dy, k) in [(0, 0, (1.0 - tx) * (1.0 - ty)), (1, 0, tx * (1.0 - ty)), (0, 1, (1.0 - tx) * ty), (1, 1, tx * ty)] {
                let (x, y) = (fx as i32 + dx, fy as i32 + dy);
                if k > 0.0 && x >= 0 && y >= 0 && (x as usize) < w && (y as usize) < h {
                    let p = &px[(y as usize * w + x as usize) * 4..][..4];
                    for c in 0..4 {
                        sum[c] += p[c] as f32 * k;
                    }
                }
            }
            for c in 0..4 {
                out[(y * side + x) * 4 + c] = (sum[c] + 0.5) as u8;
            }
        }
    }
    Icon { size: side as u32, px: out }
}

/// Half as large as often as that still leaves at least `side` pixels.
pub fn shrink(mut icon: Icon, side: u32) -> Icon {
    while icon.size / 2 >= side && icon.size % 2 == 0 {
        let (from, to) = (icon.size as usize, icon.size as usize / 2);
        let mut px = Vec::with_capacity(to * to * 4);
        for i in 0..to * to {
            let at = (i / to * 2 * from + i % to * 2) * 4;
            for c in 0..4 {
                let sum: u32 = [0, 4, from * 4, from * 4 + 4].iter().map(|d| icon.px[at + d + c] as u32).sum();
                px.push(((sum + 2) / 4) as u8);
            }
        }
        icon = Icon { size: to as u32, px };
    }
    icon
}

/// Puts an icon on a rounded tile, like on a Mac. An icon that already is such a
/// tile only gets the same corners as the others.
pub fn tile(icon: &Icon) -> Icon {
    const S: usize = SIZE_PX;
    const HALF: f32 = 124.0;
    // How much of a pixel lies inside the tile. The same shape as in dock.hlsl.
    let inside = |x: f32, y: f32| {
        let q = |v: f32| ((v - S as f32 / 2.0).abs() - HALF + 58.0).max(0.0);
        let d = (q(x).powf(2.5) + q(y).powf(2.5)).powf(0.4) - 58.0;
        (0.5 - d).clamp(0.0, 1.0)
    };
    let from = icon.size as f32;
    let look = |x: f32, y: f32| -> [f32; 4] {
        // Between the nearest four pixels.
        let (x, y) = (x - 0.5, y - 0.5);
        let (l, t) = (x.floor(), y.floor());
        let mut sum = [0.0; 4];
        for (dx, dy) in [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0), (1.0, 1.0)] {
            let (px, py) = (l + dx, t + dy);
            let k = (1.0 - (x - px).abs()) * (1.0 - (y - py).abs());
            if px >= 0.0 && py >= 0.0 && px < from && py < from {
                let p = &icon.px[(py as usize * icon.size as usize + px as usize) * 4..][..4];
                (0..4).for_each(|c| sum[c] += p[c] as f32 * k);
            }
        }
        sum
    };
    let place = |i: usize| ((i % S) as f32 + 0.5, (i / S) as f32 + 0.5);
    let whole = from / (2.0 * HALF);
    let shrink = |v: f32, scale: f32| from / 2.0 + (v - S as f32 / 2.0) * scale;

    // Does it fill the tile by itself? Is it so bright that it needs a dark one?
    let (mut filled, mut all, mut bright, mut seen) = (0.0, 0.0f32, 0.0, 0.0f32);
    for i in (0..S * S).step_by(7) {
        let (x, y) = place(i);
        let p = look(shrink(x, whole), shrink(y, whole));
        if inside(x, y) > 0.9 {
            all += 1.0;
            filled += (p[3] > 230.0) as u32 as f32;
        }
        if p[3] > 200.0 {
            seen += 1.0;
            bright += (p[0].min(p[1]).min(p[2]) > 205.0) as u32 as f32;
        }
    }
    let full = filled / all.max(1.0) > 0.93;
    let dark = bright / seen.max(1.0) > 0.42;
    let (top, bottom) = if dark { ([88.0, 74.0, 66.0], [44.0, 35.0, 30.0]) } else { ([255.0, 255.0, 255.0], [240.0, 233.0, 230.0]) };

    let mut px = vec![0u8; S * S * 4];
    for (i, out) in px.chunks_exact_mut(4).enumerate() {
        let (x, y) = place(i);
        let cover = inside(x, y);
        if cover == 0.0 {
            continue;
        }
        let scale = if full { whole } else { whole / 0.74 };
        let p = look(shrink(x, scale), shrink(y, scale));
        let down = y / S as f32;
        for c in 0..3 {
            let behind = if full { 0.0 } else { top[c] + (bottom[c] - top[c]) * down };
            out[c] = ((p[c] + behind * (1.0 - p[3] / 255.0)) * cover + 0.5) as u8;
        }
        out[3] = (if full { p[3] } else { 255.0 } * cover + 0.5) as u8;
    }
    Icon { size: S as u32, px }
}

/// The name of anything Explorer can show.
pub fn name_of(path: &str) -> Result<String> {
    use windows::Win32::UI::Shell::{IShellItem, SIGDN_NORMALDISPLAY};
    unsafe {
        let item: IShellItem = SHCreateItemFromParsingName(&HSTRING::from(path), None)?;
        Ok(crate::wallpaper::take_string(item.GetDisplayName(SIGDN_NORMALDISPLAY)?))
    }
}

/// What a program calls itself, for example "Windows Explorer" for explorer.exe.
pub fn describe(exe: &str) -> Option<String> {
    use windows::Win32::Storage::EnhancedStorage::PKEY_FileDescription;
    use windows::Win32::UI::Shell::{IShellItem, IShellItem2};
    unsafe {
        let item: IShellItem = SHCreateItemFromParsingName(&HSTRING::from(exe), None).ok()?;
        let text = item.cast::<IShellItem2>().ok()?.GetString(&PKEY_FileDescription).ok()?;
        Some(crate::wallpaper::take_string(text)).filter(|s| !s.trim().is_empty())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_borders_are_cut_off() {
        // A 20 px square in the corner of a 100 px picture.
        let mut px = vec![0u8; 100 * 100 * 4];
        for y in 5..25 {
            for x in 70..90 {
                px[(y * 100 + x) * 4..][..4].copy_from_slice(&[10, 20, 30, 255]);
            }
        }
        let icon = fit(&px, 100, 100);
        assert_eq!(icon.size, 22);
        let at = |x: usize, y: usize| icon.px[(y * 22 + x) * 4 + 3];
        assert_eq!((at(0, 0), at(1, 1), at(20, 20), at(21, 21)), (0, 255, 255, 0));
    }

    #[test]
    fn tiles_have_one_shape_and_a_fitting_colour() {
        let plain = |color: [u8; 4]| Icon { size: 256, px: color.repeat(256 * 256) };
        let at = |i: &Icon, x: usize, y: usize| -> [u8; 4] { i.px[(y * 256 + x) * 4..][..4].try_into().unwrap() };
        // A full icon stays as it is, except for its corners.
        let full = tile(&plain([40, 90, 200, 255]));
        assert_eq!((at(&full, 128, 128), at(&full, 128, 8), at(&full, 6, 6)[3]), ([40, 90, 200, 255], [40, 90, 200, 255], 0));
        // Others lie on a tile: a light one, or a dark one if they are bright.
        let dot = |color: [u8; 3]| {
            let mut i = plain([0; 4]);
            for (n, p) in i.px.chunks_exact_mut(4).enumerate() {
                let (x, y) = ((n % 256) as i32 - 128, (n / 256) as i32 - 128);
                if x * x + y * y < 110 * 110 {
                    p.copy_from_slice(&[color[0], color[1], color[2], 255]);
                }
            }
            tile(&i)
        };
        let (blue, white) = (dot([200, 80, 20]), dot([255, 255, 255]));
        assert_eq!((at(&blue, 128, 128), at(&white, 128, 128)), ([200, 80, 20, 255], [255; 4]));
        assert!(at(&blue, 128, 10)[0] > 240 && at(&white, 128, 10)[0] < 100);
    }

    #[test]
    fn a_small_icon_is_taken_out_of_its_frame() {
        let picture = |frame: bool, half: i32| -> Vec<u8> {
            (0..256 * 256i32).flat_map(|i| {
                let (x, y) = (i % 256, i / 256);
                let edge = [x, y, 255 - x, 255 - y].into_iter().min().unwrap() < 2;
                let middle = (x - 128).abs() < half && (y - 128).abs() < half;
                [7, 8, 9, if (edge && frame) || middle { 255 } else { 0 }]
            }).collect()
        };
        assert_eq!(inside_frame(&picture(true, 16), 256, 256).map(|i| i.0), Some(31));
        assert!(inside_frame(&picture(true, 100), 256, 256).is_none());
        assert!(inside_frame(&picture(false, 16), 256, 256).is_none());
        assert!(inside_frame(&picture(true, 0), 256, 256).is_none());
    }

    #[test]
    fn small_copies_keep_their_colour() {
        let icon = Icon { size: 256, px: [9, 90, 200, 255].repeat(256 * 256) };
        let small = shrink(icon.clone(), 120);
        assert_eq!((small.size, &small.px[..4]), (128, &[9u8, 90, 200, 255][..]));
        assert_eq!(shrink(icon, 200).size, 256);
    }

    #[test]
    fn a_full_icon_keeps_its_size() {
        let icon = fit(&[255; 256 * 256 * 4], 256, 256);
        assert_eq!(icon.size, 256);
        assert_eq!(icon.px[(128 * 256 + 128) * 4 + 3], 255);
    }
}
