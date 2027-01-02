//! Finds the wallpaper and prepares the strip of it that lies behind the dock:
//! once as it is, for the clear rim of the glass, and once blurred.
//!
//! Runs on a short-lived thread, only when the wallpaper or the screen changes.

use crate::registry;
use crate::screens;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use windows::core::{w, Interface, Result, HSTRING, PCWSTR, PROPVARIANT, PWSTR};
use windows::Win32::Foundation::{GENERIC_READ, RECT};
use windows::Win32::Graphics::Imaging::*;

use windows::Win32::System::Com::*;
use windows::Win32::UI::Shell::{DesktopWallpaper, IDesktopWallpaper};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Area {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl Area {
    /// The smallest one that holds both.
    pub fn with(self, other: Area) -> Area {
        let (x, y) = (self.x.min(other.x), self.y.min(other.y));
        let (r, b) = ((self.x + self.w).max(other.x + other.w), (self.y + self.h).max(other.y + other.h));
        Area { x, y, w: r - x, h: b - y }
    }

    pub fn has(self, x: i32, y: i32) -> bool {
        x >= self.x && x < self.x + self.w && y >= self.y && y < self.y + self.h
    }

    pub fn middle(self) -> (i32, i32) {
        (self.x + self.w / 2, self.y + self.h / 2)
    }

    /// How far away a place is, 0 if it lies in here.
    pub fn distance(self, x: i32, y: i32) -> i32 {
        let beyond = |v: i32, start: i32, size: i32| (start - v).max(v - (start + size - 1)).max(0);
        beyond(x, self.x, self.w).saturating_add(beyond(y, self.y, self.h))
    }
}

impl From<RECT> for Area {
    fn from(r: RECT) -> Area {
        Area { x: r.left, y: r.top, w: r.right - r.left, h: r.bottom - r.top }
    }
}

/// What lies behind the glass. Pixels are B, G, R, 255.
#[derive(Clone)]
pub struct Strip {
    pub area: Area,
    pub clean: Vec<u8>,
    /// Half the size of `clean`: it is blurred, so nothing is lost.
    pub soft: Vec<u8>,
    pub soft_size: (u32, u32),
    /// How bright it is on average, 0..1.
    pub light: f32,
    /// Changes whenever the wallpaper or how it is shown changes.
    pub signature: u64,
}

impl Strip {
    /// How bright it is between two places on the screen, 0..1.
    pub fn light_at(&self, l: f32, t: f32, r: f32, b: f32) -> f32 {
        let (w, h) = (self.soft_size.0 as usize, self.soft_size.1 as usize);
        let to = |v: f32, start: i32, n: usize| (((v - start as f32) / 2.0).max(0.0) as usize).min(n - 1);
        let (l, r) = (to(l, self.area.x, w), to(r, self.area.x, w));
        let (t, b) = (to(t, self.area.y, h), to(b, self.area.y, h));
        let (mut sum, mut n) = (0.0, 0.0);
        for y in (t..=b).step_by(3) {
            for x in (l..=r).step_by(5) {
                let p = &self.soft[(y * w + x) * 4..];
                sum += 0.0722 * p[0] as f32 + 0.7152 * p[1] as f32 + 0.2126 * p[2] as f32;
                n += 255.0;
            }
        }
        if n > 0.0 { sum / n } else { 0.0 }
    }
}

pub enum Loaded {
    /// One for each part that was asked for.
    New(Vec<Strip>),
    /// Still the wallpaper that is already used.
    Same,
    /// Windows is still writing the new picture; look again shortly.
    NotReady,
}

/// How Windows fits the picture to the screen (`DESKTOP_WALLPAPER_POSITION`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Fit {
    Center,
    Tile,
    Stretch,
    Fit,
    Fill,
    Span,
}

/// Where the whole picture lands, in screen pixels. It may overhang the screen.
pub fn place(fit: Fit, img: (i32, i32), monitor: Area, desktop: Area) -> Area {
    let on = if fit == Fit::Span { desktop } else { monitor };
    let (iw, ih) = (img.0.max(1) as f64, img.1.max(1) as f64);
    let (sx, sy) = (on.w as f64 / iw, on.h as f64 / ih);
    let (w, h) = match fit {
        Fit::Tile => return Area { x: on.x, y: on.y, w: img.0, h: img.1 },
        Fit::Center => (iw, ih),
        Fit::Stretch => (on.w as f64, on.h as f64),
        Fit::Fit => (iw * sx.min(sy), ih * sx.min(sy)),
        Fit::Fill | Fit::Span => (iw * sx.max(sy), ih * sx.max(sy)),
    };
    let (w, h) = (w.round() as i32, h.round() as i32);
    Area { x: on.x + (on.w - w) / 2, y: on.y + (on.h - h) / 2, w, h }
}

/// How many pixels become one, across and down, in a rough copy.
const ROUGH: usize = 4;

/// Which screen, which part of it, and how much to blur (in pixels).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Wanted {
    pub monitor: Area,
    pub desktop: Area,
    pub strip: Area,
    pub blur: f32,
    /// Only for a background that is blurred so much that nothing can be made out:
    /// a small copy is enough, and none that is clean.
    pub rough: bool,
}

/// Reads parts of the wallpaper, all of the same monitor, unless its signature is `known`.
/// With `wait`, a picture that Windows has not finished is reported instead of
/// guessed. The thread must have COM.
pub fn load(wants: &[Wanted], known: u64, wait: bool) -> Loaded {
    let Some(first) = wants.first() else { return Loaded::Same };
    let current = Current::read(first.monitor);
    let mut hash = std::collections::hash_map::DefaultHasher::new();
    (&current.path, current.fit, current.color).hash(&mut hash);
    for want in wants {
        (want.monitor, want.desktop, want.strip, want.blur.to_bits()).hash(&mut hash);
    }
    if current.is_copy {
        // Windows rewrites its copy several times per change, so its date says
        // little. The content does.
        std::fs::read(&current.path).ok().hash(&mut hash);
    } else if let Ok(meta) = std::fs::metadata(&current.path) {
        (meta.len(), meta.modified().ok()).hash(&mut hash);
    }
    let signature = hash.finish();
    if wait && current.copy_missing {
        return Loaded::NotReady;
    }
    if signature == known {
        return Loaded::Same;
    }
    // Unpacking the picture takes the longest, so it is done once for all parts.
    let all = wants.iter().skip(1).fold(first.strip, |all, want| all.with(want.strip));
    let mut px = current.color.repeat((all.w * all.h) as usize);
    let drawn = current.path.is_empty() || draw_picture(&mut px, &Wanted { strip: all, ..*first }, &current.path, current.fit).is_ok();
    if wait && !drawn {
        return Loaded::NotReady;
    }
    Loaded::New(wants.iter().map(|want| finish(cut(&px, all, want.strip), want, signature)).collect())
}

/// Adds the blurred copy, the way it is wanted.
fn finish(px: Vec<u8>, want: &Wanted, signature: u64) -> Strip {
    if !want.rough {
        return soften(px, want.strip, want.blur, signature);
    }
    // Made smaller before it is blurred, not after. It looks the same and takes
    // only a small part of the time.
    let (w, h) = (want.strip.w as usize, want.strip.h as usize);
    let (sw, sh) = ((w / ROUGH).max(1), (h / ROUGH).max(1));
    let mut small = Vec::with_capacity(sw * sh * 4);
    for i in 0..sw * sh {
        let (x, y) = (i % sw * ROUGH, i / sw * ROUGH);
        for c in 0..4 {
            let row = |y: usize| (x..x + ROUGH).map(|x| px[(y.min(h - 1) * w + x.min(w - 1)) * 4 + c] as usize).sum::<usize>();
            small.push(((y..y + ROUGH).map(row).sum::<usize>() / (ROUGH * ROUGH)) as u8);
        }
    }
    let area = Area { w: sw as i32, h: sh as i32, ..want.strip };
    Strip { area: want.strip, clean: Vec::new(), ..soften(small, area, want.blur / ROUGH as f32, signature) }
}

/// A part of a picture.
fn cut(px: &[u8], all: Area, part: Area) -> Vec<u8> {
    let row = |y: i32| ((y - all.y) * all.w + part.x - all.x) as usize * 4;
    (part.y..part.y + part.h).flat_map(|y| &px[row(y)..][..part.w as usize * 4]).copied().collect()
}

/// Uses a given picture as if it were the wallpaper (for the preview).
pub fn from_file(path: &str, want: &Wanted) -> Result<Strip> {
    let mut px = vec![0u8; (want.strip.w * want.strip.h * 4) as usize];
    draw_picture(&mut px, want, path, Fit::Fill)?;
    Ok(finish(px, want, 1))
}

/// Adds the blurred copy. `blur` is in pixels.
pub fn soften(clean: Vec<u8>, area: Area, blur: f32, signature: u64) -> Strip {
    let (w, h) = (area.w as usize, area.h as usize);
    let (sw, sh) = ((w / 2).max(1), (h / 2).max(1));
    // 8.8 fixed point, so that repeated blurring does not lose shades.
    let mut half = vec![[0u16; 3]; sw * sh];
    let mut sum = [0f64; 3];
    for (i, out) in half.iter_mut().enumerate() {
        let (x, y) = (i % sw * 2, i / sw * 2);
        for c in 0..3 {
            let at = |x: usize, y: usize| clean[(y.min(h - 1) * w + x.min(w - 1)) * 4 + c] as u16;
            out[c] = (at(x, y) + at(x + 1, y) + at(x, y + 1) + at(x + 1, y + 1)) << 6;
            sum[c] += out[c] as f64;
        }
    }
    let n = (half.len() * 65280) as f64;
    let light = (0.0722 * sum[0] + 0.7152 * sum[1] + 0.2126 * sum[2]) / n;

    // Three box blurs in a row look the same as one Gaussian blur.
    let sigma = blur / 2.0;
    let radius = (((4.0 * sigma * sigma + 1.0).sqrt() - 1.0) / 2.0).round() as usize;
    let mut line = vec![[0u16; 3]; sw.max(sh)];
    if radius > 0 {
        for _ in 0..3 {
            for y in 0..sh {
                box_blur(&mut half, y * sw, 1, sw, radius, &mut line);
            }
            for x in 0..sw {
                box_blur(&mut half, x, sw, sh, radius, &mut line);
            }
        }
    }
    let soft = half.iter().flat_map(|p| [(p[0] >> 8) as u8, (p[1] >> 8) as u8, (p[2] >> 8) as u8, 255]).collect();
    Strip { area, clean, soft, soft_size: (sw as u32, sh as u32), light: light as f32, signature }
}

fn box_blur(px: &mut [[u16; 3]], start: usize, step: usize, n: usize, r: usize, line: &mut [[u16; 3]]) {
    for i in 0..n {
        line[i] = px[start + i * step];
    }
    let width = (2 * r + 1) as u32;
    let at = |i: isize| line[i.clamp(0, n as isize - 1) as usize];
    let mut sum = [0u32; 3];
    for i in -(r as isize)..=r as isize {
        let p = at(i);
        for c in 0..3 {
            sum[c] += p[c] as u32;
        }
    }
    for i in 0..n as isize {
        let (add, sub) = (at(i + r as isize + 1), at(i - r as isize));
        let out = &mut px[start + i as usize * step];
        for c in 0..3 {
            out[c] = ((sum[c] + width / 2) / width) as u16;
            sum[c] = sum[c] + add[c] as u32 - sub[c] as u32;
        }
    }
}

// ---------------------------------------------------------------------------
// Which wallpaper is showing.

struct Current {
    path: String,
    is_copy: bool,
    /// Windows makes a copy of this kind of wallpaper, but it isn't there (yet).
    copy_missing: bool,
    fit: Fit,
    color: [u8; 4], // B, G, R, 255
}

impl Current {
    fn read(monitor: Area) -> Current {
        let mut now = Current { path: String::new(), is_copy: false, copy_missing: false, fit: Fit::Fill, color: [0, 0, 0, 255] };
        if unsafe { now.ask(monitor) }.is_err() {
            now.path = transcoded();
        }
        // Windows keeps a JPEG copy, much quicker to read than a large original.
        // Centred and tiled pictures need their true size, so they are left alone.
        if !matches!(now.fit, Fit::Center | Fit::Tile) {
            if let Some(copy) = windows_copy(&now.path) {
                (now.path, now.is_copy) = (copy, true);
            } else {
                now.copy_missing = !now.path.is_empty();
            }
        }
        // The original may be gone (deleted, unplugged).
        if !now.path.is_empty() && !Path::new(&now.path).is_file() {
            now.path = transcoded();
        }
        now
    }

    unsafe fn ask(&mut self, monitor: Area) -> Result<()> {
        let desktop: IDesktopWallpaper = CoCreateInstance(&DesktopWallpaper, None, CLSCTX_ALL)?;
        self.fit = match desktop.GetPosition()?.0 {
            0 => Fit::Center,
            1 => Fit::Tile,
            2 => Fit::Stretch,
            3 => Fit::Fit,
            5 => Fit::Span,
            _ => Fit::Fill,
        };
        let c = desktop.GetBackgroundColor()?.0;
        self.color = [(c >> 16) as u8, (c >> 8) as u8, c as u8, 255];
        // Each screen can have a picture of its own. Screens that are scaled in
        // different ways can have other places here, so the name of the device counts
        // as well. If neither helps, it is the closest one.
        let (name, (x, y)) = (screens::path_of(monitor), monitor.middle());
        let mut closest = i32::MAX;
        for i in 0..desktop.GetMonitorDevicePathCount()? {
            let Ok(id) = desktop.GetMonitorDevicePathAt(i) else { continue };
            let named = name.as_ref().is_some_and(|n| id.to_string().is_ok_and(|id| id.eq_ignore_ascii_case(n)));
            // A screen that is not connected now has no place.
            let on = desktop.GetMonitorRECT(PCWSTR(id.0)).map(Area::from).ok().filter(|a| a.w > 0 && a.h > 0);
            let far = if named || on == Some(monitor) { -1 } else { on.map_or(i32::MAX, |a| a.distance(x, y)) };
            if far < closest {
                closest = far;
                self.path = desktop.GetWallpaper(PCWSTR(id.0)).map(take_string).unwrap_or_default();
            }
            CoTaskMemFree(Some(id.0 as _));
        }
        if self.path.is_empty() {
            // Same picture on every monitor, or a plain colour (stays empty).
            self.path = desktop.GetWallpaper(None).map(take_string).unwrap_or_default();
        }
        Ok(())
    }
}

/// Copies text that Windows allocated, and frees it.
pub fn take_string(p: PWSTR) -> String {
    if p.is_null() {
        return String::new();
    }
    unsafe {
        let s = String::from_utf16_lossy(p.as_wide());
        CoTaskMemFree(Some(p.0 as _));
        s
    }
}

/// Finds Windows' copy of the picture at `path`. The registry records which
/// picture each copy was made from; anything unexpected there means `None`.
fn windows_copy(path: &str) -> Option<String> {
    let copies = [("TranscodedImageCache".to_string(), "TranscodedWallpaper".to_string())]
        .into_iter()
        .chain((0..8).map(|i| (format!("TranscodedImageCache_{i:03}"), format!("Transcoded_{i:03}"))));
    for (record, file) in copies {
        let Some(data) = registry::read_bytes(r"Control Panel\Desktop", &record) else { continue };
        // 24 bytes of sizes and dates, then the path.
        let text: Vec<u16> = data.get(24..).unwrap_or(&[]).chunks_exact(2)
            .map(|c| u16::from_le_bytes([c[0], c[1]])).take_while(|c| *c != 0).collect();
        let copy = themes_folder().join(file);
        if !path.is_empty() && String::from_utf16_lossy(&text) == path && copy.is_file() {
            return Some(copy.to_string_lossy().into_owned());
        }
    }
    None
}

/// Windows' own copy of the current wallpaper.
fn transcoded() -> String {
    themes_folder().join("TranscodedWallpaper").to_string_lossy().into_owned()
}

/// Windows rewrites files here whenever the wallpaper changes.
pub fn themes_folder() -> PathBuf {
    PathBuf::from(std::env::var_os("APPDATA").unwrap_or_default()).join(r"Microsoft\Windows\Themes")
}

// ---------------------------------------------------------------------------
// Reading the picture. Windows' decoder shrinks and cuts while it reads, so a
// huge photo never sits in memory at full size.

fn draw_picture(px: &mut [u8], want: &Wanted, path: &str, fit: Fit) -> Result<()> {
    unsafe {
        let factory: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_ALL)?;
        let decoder = factory.CreateDecoderFromFilename(&HSTRING::from(path), None, GENERIC_READ, WICDecodeMetadataCacheOnDemand)?;
        let frame = decoder.GetFrame(0)?;
        let (mut w, mut h) = (0, 0);
        frame.GetSize(&mut w, &mut h)?;
        let turn = orientation(&frame);
        let full = if turn >= 5 { (h as i32, w as i32) } else { (w as i32, h as i32) };
        let at = place(fit, full, want.monitor, want.desktop);

        let scaler = factory.CreateBitmapScaler()?;
        let (sw, sh) = if turn >= 5 { (at.h, at.w) } else { (at.w, at.h) };
        scaler.Initialize(&frame, sw.max(1) as u32, sh.max(1) as u32, WICBitmapInterpolationModeFant)?;
        let converter = factory.CreateFormatConverter()?;
        converter.Initialize(&scaler, &GUID_WICPixelFormat32bppBGR, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom)?;
        let mut source: IWICBitmapSource = converter.cast()?;
        if turn != 1 {
            let turned = factory.CreateBitmapFlipRotator()?;
            turned.Initialize(&source, WICBitmapTransformOptions(TURNS[turn as usize - 1]))?;
            // Turning needs random access to the pixels, so they are kept once.
            source = factory.CreateBitmapFromSource(&turned, WICBitmapCacheOnLoad)?.cast()?;
        }

        // The part of the picture inside the strip, or each repetition of it.
        let strip = want.strip;
        let (mut x, mut y) = (at.x, at.y);
        if fit == Fit::Tile {
            let (w, h) = (at.w.max(1), at.h.max(1));
            y = strip.y - (strip.y - at.y).rem_euclid(h);
            while y < strip.y + strip.h {
                x = strip.x - (strip.x - at.x).rem_euclid(w);
                while x < strip.x + strip.w {
                    copy_part(&source, px, strip, Area { x, y, w, h })?;
                    x += w;
                }
                y += h;
            }
            return Ok(());
        }
        // Rounding can leave a gap of one pixel at the edge.
        if matches!(fit, Fit::Fill | Fit::Stretch | Fit::Span) {
            y = y.max(strip.y + strip.h - at.h);
            x = x.min(strip.x);
        }
        copy_part(&source, px, strip, Area { x, y, ..at })
    }
}

/// What to do for each EXIF orientation (1 = upright): quarter turns, then flips.
const TURNS: [i32; 8] = [0, 8, 2, 16, 1 | 8, 1, 3 | 8, 3];

unsafe fn copy_part(source: &IWICBitmapSource, px: &mut [u8], strip: Area, at: Area) -> Result<()> {
    let (l, t) = (strip.x.max(at.x), strip.y.max(at.y));
    let (r, b) = ((strip.x + strip.w).min(at.x + at.w), (strip.y + strip.h).min(at.y + at.h));
    if l >= r || t >= b {
        return Ok(()); // the background colour shows here
    }
    let part = WICRect { X: l - at.x, Y: t - at.y, Width: r - l, Height: b - t };
    let start = (((t - strip.y) * strip.w + (l - strip.x)) * 4) as usize;
    source.CopyPixels(&part, strip.w as u32 * 4, &mut px[start..])?;
    for p in px.chunks_exact_mut(4) {
        p[3] = 255;
    }
    Ok(())
}

/// EXIF orientation. Phone photos are often stored rotated.
unsafe fn orientation(frame: &IWICBitmapFrameDecode) -> u16 {
    let read = || -> Result<u16> {
        let mut value = PROPVARIANT::default();
        frame.GetMetadataQueryReader()?.GetMetadataByName(w!("/app1/ifd/{ushort=274}"), &mut value)?;
        u16::try_from(&value)
    };
    read().ok().filter(|t| (1..=8).contains(t)).unwrap_or(1)
}

#[cfg(test)]
mod tests {
    use super::*;

    const MON: Area = Area { x: 0, y: 0, w: 1920, h: 1200 };

    #[test]
    fn placement_matches_windows() {
        let desk = Area { x: -1920, y: 0, w: 3840, h: 1200 };
        let at = |fit, img| place(fit, img, MON, desk);
        assert_eq!(at(Fit::Fill, (3840, 2160)), Area { x: -106, y: 0, w: 2133, h: 1200 });
        assert_eq!(at(Fit::Fit, (3840, 2160)), Area { x: 0, y: 60, w: 1920, h: 1080 });
        assert_eq!(at(Fit::Stretch, (100, 100)), MON);
        assert_eq!(at(Fit::Center, (100, 100)), Area { x: 910, y: 550, w: 100, h: 100 });
        assert_eq!(at(Fit::Span, (3840, 1200)), desk);
    }

    #[test]
    fn a_rough_copy_is_small_and_keeps_its_colours() {
        let want = Wanted { monitor: MON, desktop: MON, strip: Area { x: 0, y: 0, w: 321, h: 202 }, blur: 60.0, rough: true };
        let s = finish([40u8, 80, 160, 255].repeat(321 * 202), &want, 5);
        assert_eq!((s.area, s.soft_size, s.clean.len(), s.signature), (want.strip, (40, 25), 0, 5));
        assert_eq!(s.soft.len(), 40 * 25 * 4);
        assert!(s.soft.chunks_exact(4).all(|p| p == [40, 80, 160, 255]));
    }

    #[test]
    fn a_part_is_cut_from_the_right_place() {
        let (a, b) = (Area { x: -10, y: 20, w: 8, h: 4 }, Area { x: -4, y: 22, w: 9, h: 7 });
        let all = a.with(b);
        assert_eq!(all, Area { x: -10, y: 20, w: 15, h: 9 });
        assert_eq!((all.with(a), all.with(b)), (all, all));
        // Each pixel carries its place on the screen.
        let dots = |on: Area| -> Vec<u8> { (on.y..on.y + on.h).flat_map(|y| (on.x..on.x + on.w).flat_map(move |x| [(x + 100) as u8, y as u8, 7, 255])).collect() };
        for part in [a, b, all] {
            assert_eq!(cut(&dots(all), all, part), dots(part));
        }
    }

    #[test]
    fn a_flat_wallpaper_stays_flat() {
        let strip = Area { x: 0, y: 1100, w: 192, h: 100 };
        let px = [40u8, 80, 160, 255].repeat(192 * 100);
        let s = soften(px, strip, 12.0, 0);
        assert_eq!(s.soft_size, (96, 50));
        assert!(s.soft.chunks_exact(4).all(|p| p == [40, 80, 160, 255]));
        let light = (0.0722 * 40.0 + 0.7152 * 80.0 + 0.2126 * 160.0) / 255.0;
        assert!((s.light - light).abs() < 0.005);
    }
}
