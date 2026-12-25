//! Icons in high resolution, for apps, files and packaged (Store) apps.

use windows::core::{Interface, Result, HSTRING};
use windows::Win32::Foundation::{E_FAIL, SIZE};
use windows::Win32::Graphics::Gdi::{DeleteObject, GetDIBits, GetDC, GetObjectW, ReleaseDC, BITMAP, BITMAPINFO, BITMAPINFOHEADER, DIB_RGB_COLORS, HBITMAP};
use windows::Win32::UI::Shell::{IShellItemImageFactory, SHCreateItemFromParsingName, SIIGBF_BIGGERSIZEOK, SIIGBF_ICONONLY};

/// Large enough for a fully enlarged icon on a high-resolution screen.
pub const SIZE_PX: usize = 256;

/// A square icon: B, G, R, A, multiplied by alpha.
pub struct Icon {
    pub size: u32,
    pub px: Vec<u8>,
}

/// The icon of anything Explorer can show, by its path. The thread must have COM.
pub fn load(path: &str) -> Result<Icon> {
    unsafe {
        let item: IShellItemImageFactory = SHCreateItemFromParsingName(&HSTRING::from(path), None)?;
        let side = SIZE_PX as i32;
        let bitmap = item.GetImage(SIZE { cx: side, cy: side }, SIIGBF_ICONONLY | SIIGBF_BIGGERSIZEOK)?;
        let pixels = read_bitmap(bitmap);
        let _ = DeleteObject(bitmap);
        let (w, h, px) = pixels.ok_or(E_FAIL)?;
        Ok(fit(&px, w, h))
    }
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
fn bounds(px: &[u8], w: usize, h: usize) -> Option<(usize, usize, usize, usize)> {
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
fn fit(px: &[u8], w: usize, h: usize) -> Icon {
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
    fn a_full_icon_keeps_its_size() {
        let icon = fit(&[255; 256 * 256 * 4], 256, 256);
        assert_eq!(icon.size, 256);
        assert_eq!(icon.px[(128 * 256 + 128) * 4 + 3], 255);
    }
}
