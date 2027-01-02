//! Pictures of the user's own: for the menu bar, the Start button and single apps.
//! The dock keeps a small copy of each in its folder, so the original can be moved
//! or deleted. They never leave this PC.

use crate::apps::AppId;
use crate::gfx::{Gfx, Picture};
use crate::icons::{self, Icon};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use windows::core::{w, Interface, Result, GUID, HSTRING, PROPVARIANT};
use windows::Win32::Foundation::{E_FAIL, GENERIC_READ, GENERIC_WRITE};
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_ALL};
use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
use windows::Win32::UI::Shell::*;

/// What a picture is for.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Place {
    /// At the left end of the menu bar.
    Bar,
    /// The Start button.
    Start,
    /// The app with this number on the dock.
    App(u32),
}

/// One that is ready to be drawn.
#[derive(Clone)]
pub struct Own {
    pub picture: Picture,
    /// The same shape in white, to be drawn in any colour. If nothing of it is
    /// see-through, it would only be a box, so there is none.
    pub plain: Option<Picture>,
    /// Which part of its width and height is not empty.
    pub fills: (f32, f32),
}

impl Own {
    pub fn new(gfx: &Gfx, icon: &Icon) -> Result<Own> {
        let fills = |icon: &Icon| {
            let (l, t, r, b) = icons::bounds(&icon.px, icon.size as usize, icon.size as usize).unwrap_or((0, 0, 1, 1));
            (r - l, b - t)
        };
        let (w, h) = fills(icon);
        let solid = icon.px.chunks_exact(4).filter(|p| p[3] > 250).count();
        let flat = solid as f32 > 0.97 * (w * h) as f32;
        // A photograph gets round corners.
        let round = (flat && (w, h) == (icon.size as usize, icon.size as usize)).then(|| icons::tile(icon));
        let icon = round.as_ref().unwrap_or(icon);
        let ((w, h), side) = (fills(icon), icon.size as f32);
        let upload = |px: &[u8]| gfx.picture(icon.size, icon.size, px, true);
        let white = || upload(&icon.px.chunks_exact(4).flat_map(|p| [p[3]; 4]).collect::<Vec<u8>>());
        Ok(Own {
            picture: upload(&icon.px)?,
            plain: if flat { None } else { white().ok() },
            fills: (w as f32 / side, h as f32 / side),
        })
    }
}

/// How large they are kept, in pixels.
const SIDE: u32 = icons::SIZE_PX as u32;
/// While they are read, the longer side has at most this many.
const MOST: u32 = 512;

fn folder() -> PathBuf {
    crate::folder().join("pictures")
}

/// Where the copy for the menu bar or the Start button is.
pub fn file(place: Place) -> PathBuf {
    folder().join(if place == Place::Start { "start.png" } else { "bar.png" })
}

/// Where the copy for an app is. The name of the file does not tell which one it is.
pub fn of_app(id: &AppId) -> PathBuf {
    let name = if id.model.is_empty() { &id.exe } else { &id.model };
    let hash = name.to_lowercase().bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ b as u64).wrapping_mul(0x0100_0000_01b3));
    folder().join(format!("app-{hash:016x}.png"))
}

/// The copies for apps that are there.
pub fn all_apps() -> HashSet<PathBuf> {
    std::fs::read_dir(folder()).into_iter().flatten().flatten().map(|f| f.path())
        .filter(|p| p.file_name().is_some_and(|n| n.to_string_lossy().starts_with("app-"))).collect()
}

/// Lets the user choose a picture. `None` if they changed their mind. This waits for
/// them, so it needs a thread of its own.
pub fn choose(owner: isize) -> Option<PathBuf> {
    // With this, Windows remembers the folder for the dock alone.
    const DOCK: GUID = GUID::from_u128(0x6f0d1c6e_5b0b_4a5e_9f0e_6a1f3d0c2b71 + crate::TRIAL as u128);
    unsafe {
        let dialog: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_ALL).ok()?;
        let _ = dialog.SetClientGuid(&DOCK);
        if let Ok(pictures) = SHGetKnownFolderItem::<_, IShellItem>(&FOLDERID_Pictures, KF_FLAG_DEFAULT, None) {
            let _ = dialog.SetDefaultFolder(&pictures);
        }
        let kinds = [
            COMDLG_FILTERSPEC { pszName: w!("Pictures and icons"), pszSpec: w!("*.png;*.ico;*.jpg;*.jpeg;*.webp;*.gif;*.bmp;*.tif;*.tiff;*.heic;*.exe") },
            COMDLG_FILTERSPEC { pszName: w!("All files"), pszSpec: w!("*.*") },
        ];
        dialog.SetFileTypes(&kinds).ok()?;
        dialog.SetOptions(dialog.GetOptions().ok()? | FOS_FORCEFILESYSTEM | FOS_FILEMUSTEXIST | FOS_NOCHANGEDIR | FOS_DONTADDTORECENT).ok()?;
        let _ = dialog.SetTitle(w!("Choose a picture"));
        dialog.Show(crate::apps::hwnd(owner)).ok()?;
        let path = dialog.GetResult().ok()?.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
        Some(PathBuf::from(crate::wallpaper::take_string(path)))
    }
}

/// Reads a picture as a square icon. The thread must have COM.
pub fn read(path: &Path) -> Result<Icon> {
    if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("exe")) {
        return icons::load(&path.to_string_lossy());
    }
    unsafe {
        let factory: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_ALL)?;
        let decoder = factory.CreateDecoderFromFilename(&HSTRING::from(path), None, GENERIC_READ, WICDecodeMetadataCacheOnDemand)?;
        // An icon file holds several sizes, and the largest is the best.
        let (mut best, mut most) = (None, 0);
        for i in 0..decoder.GetFrameCount()?.min(32) {
            let Ok(frame) = decoder.GetFrame(i) else { continue };
            let (mut w, mut h) = (0, 0);
            if frame.GetSize(&mut w, &mut h).is_ok() && w.min(h) > most {
                (best, most) = (Some((frame, w, h)), w.min(h));
            }
        }
        let (frame, w, h) = best.ok_or(E_FAIL)?;
        let scale = (MOST as f32 / w.max(h) as f32).min(1.0);
        let small = |side: u32| ((side as f32 * scale).round() as u32).max(1);
        let scaler = factory.CreateBitmapScaler()?;
        scaler.Initialize(&frame, small(w), small(h), WICBitmapInterpolationModeFant)?;
        let converter = factory.CreateFormatConverter()?;
        converter.Initialize(&scaler, &GUID_WICPixelFormat32bppPBGRA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom)?;
        let (mut w, mut h) = (small(w), small(h));
        let mut px = vec![0u8; (w * h * 4) as usize];
        converter.CopyPixels(std::ptr::null(), w * 4, &mut px)?;
        // Cameras do not turn a picture themselves, they only write down how it has
        // to be turned.
        match turned(&frame) {
            3 => px = px.chunks_exact(4).rev().flatten().copied().collect(),
            way @ (6 | 8) => {
                px = quarter(&px, w as usize, h as usize, way == 6);
                (w, h) = (h, w);
            }
            _ => {}
        }
        Ok(square(&px, w as usize, h as usize))
    }
}

/// How a photograph has to be turned: 1 = not at all, 3 = upside down, 6 = to the
/// right, 8 = to the left.
unsafe fn turned(frame: &IWICBitmapFrameDecode) -> u16 {
    let Ok(about) = frame.GetMetadataQueryReader() else { return 1 };
    for name in [w!("/app1/ifd/{ushort=274}"), w!("/ifd/{ushort=274}")] {
        let mut value = PROPVARIANT::default();
        if about.GetMetadataByName(name, &mut value).is_ok() {
            return u16::try_from(&value).unwrap_or(1);
        }
    }
    1
}

/// Turned by a quarter.
fn quarter(px: &[u8], w: usize, h: usize, right: bool) -> Vec<u8> {
    let mut out = Vec::with_capacity(px.len());
    for y in 0..w {
        for x in 0..h {
            let (from_x, from_y) = if right { (y, h - 1 - x) } else { (w - 1 - y, x) };
            out.extend_from_slice(&px[(from_y * w + from_x) * 4..][..4]);
        }
    }
    out
}

/// The middle of a photograph, or all of a picture that is see-through somewhere.
fn square(px: &[u8], w: usize, h: usize) -> Icon {
    if px.chunks_exact(4).any(|p| p[3] < 250) {
        return icons::fit(px, w, h);
    }
    let side = w.min(h);
    let (l, t) = ((w - side) / 2, (h - side) / 2);
    // Without any space around it, so that it fills a whole tile.
    Icon { size: side as u32, px: (t..t + side).flat_map(|y| &px[(y * w + l) * 4..][..side * 4]).copied().collect() }
}

/// Keeps a copy. What was there before is only replaced once the new one is whole.
pub fn keep(icon: &Icon, to: &Path) -> Result<()> {
    std::fs::create_dir_all(to.parent().unwrap_or(Path::new("")))?;
    let new = to.with_extension("new");
    write(&icons::shrink(icon.clone(), SIDE), &new)?;
    std::fs::rename(&new, to)?;
    Ok(())
}

/// Forgets a copy.
pub fn forget(path: &Path) {
    let _ = std::fs::remove_file(path);
}

fn write(icon: &Icon, to: &Path) -> Result<()> {
    // A PNG file has colours that are not multiplied by alpha.
    let px: Vec<u8> = icon.px.chunks_exact(4).flat_map(|p| {
        let part = |c: u8| (c as u32 * 255 / p[3].max(1) as u32).min(255) as u8;
        [part(p[0]), part(p[1]), part(p[2]), p[3]]
    }).collect();
    unsafe {
        let factory: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_ALL)?;
        let stream = factory.CreateStream()?;
        stream.InitializeFromFilename(&HSTRING::from(to), GENERIC_WRITE.0)?;
        let encoder = factory.CreateEncoder(&GUID_ContainerFormatPng, std::ptr::null())?;
        encoder.Initialize(&stream, WICBitmapEncoderNoCache)?;
        let mut frame = None;
        encoder.CreateNewFrame(&mut frame, std::ptr::null_mut())?;
        let frame = frame.ok_or(E_FAIL)?;
        frame.Initialize(None)?;
        frame.SetSize(icon.size, icon.size)?;
        let mut format = GUID_WICPixelFormat32bppBGRA;
        frame.SetPixelFormat(&mut format)?;
        frame.WritePixels(icon.size, icon.size * 4, &px)?;
        frame.Commit()?;
        encoder.Commit()?;
        let _ = stream.cast::<windows::Win32::System::Com::IStream>()?.Commit(Default::default());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED};

    fn com() {
        let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
    }

    fn at(icon: &Icon, x: u32, y: u32) -> [u8; 4] {
        icon.px[((y * icon.size + x) * 4) as usize..][..4].try_into().unwrap()
    }

    #[test]
    fn a_copy_looks_like_the_original() {
        com();
        let folder = std::env::temp_dir().join(format!("glass-dock-test-{}", std::process::id()));
        let to = folder.join("one.png");
        // Half see-through red in the middle of nothing.
        let mut px = vec![0u8; 100 * 100 * 4];
        for y in 20..80 {
            for x in 20..80 {
                px[(y * 100 + x) * 4..][..4].copy_from_slice(&[0, 0, 120, 120]);
            }
        }
        let icon = square(&px, 100, 100);
        keep(&icon, &to).unwrap();
        let again = read(&to).unwrap();
        let (a, b) = (at(&icon, icon.size / 2, icon.size / 2), at(&again, again.size / 2, again.size / 2));
        assert_eq!(a, [0, 0, 120, 120]);
        assert!(a.iter().zip(b).all(|(a, b)| a.abs_diff(b) <= 1), "{a:?} {b:?}");
        // What cannot be read is an error, and the copy stays as it was.
        std::fs::write(folder.join("words.png"), "no picture").unwrap();
        assert!(read(&folder.join("words.png")).is_err() && read(&folder.join("none.png")).is_err());
        forget(&to);
        assert!(read(&to).is_err());
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn of_a_photograph_the_middle_is_taken() {
        // Wide, and blue only in the middle.
        let px: Vec<u8> = (0..300 * 100).flat_map(|i| if (100..200).contains(&(i % 300)) { [250, 0, 0, 255] } else { [0, 250, 0, 255] }).collect();
        let icon = square(&px, 300, 100);
        assert_eq!((icon.size, at(&icon, 0, 50), at(&icon, 99, 50)), (100, [250, 0, 0, 255], [250, 0, 0, 255]));
        // It fills the tile of an app by itself, and gets its round corners.
        let tile = icons::tile(&icon);
        assert_eq!((at(&tile, 128, 8), at(&tile, 8, 128), at(&tile, 5, 5)), ([250, 0, 0, 255], [250, 0, 0, 255], [0; 4]));
    }

    #[test]
    fn a_picture_can_be_turned() {
        let px = |order: [u8; 6]| order.into_iter().flat_map(|v| [v; 4]).collect::<Vec<u8>>();
        // 1 2 3 over 4 5 6, to the right: 4 1, 5 2, 6 3.
        assert_eq!(quarter(&px([1, 2, 3, 4, 5, 6]), 3, 2, true), px([4, 1, 5, 2, 6, 3]));
        assert_eq!(quarter(&px([1, 2, 3, 4, 5, 6]), 3, 2, false), px([3, 6, 2, 5, 1, 4]));
    }

    #[test]
    fn each_app_has_a_picture_of_its_own() {
        let id = |model: &str, exe: &str| AppId { model: model.into(), exe: exe.into() };
        assert_eq!(of_app(&id("", r"C:\One.exe")), of_app(&id("", r"c:\one.EXE")));
        assert_ne!(of_app(&id("", r"C:\One.exe")), of_app(&id("", r"C:\Two.exe")));
        assert_ne!(of_app(&id("One", r"C:\One.exe")), of_app(&id("", r"C:\One.exe")));
    }

    #[test]
    fn only_shapes_can_be_drawn_in_one_colour() {
        let gfx = Gfx::new().unwrap();
        let own = |alpha: fn(usize) -> u8| Own::new(&gfx, &Icon { size: 64, px: (0..64 * 64).flat_map(|i| [alpha(i); 4]).collect() }).unwrap();
        assert!(own(|_| 255).plain.is_none());
        assert!(own(|i| if i % 64 > 32 && i / 64 > 20 || i % 64 < 8 { 255 } else { 0 }).plain.is_some());
        assert_eq!(own(|i| if i / 64 < 16 { 255 } else { 0 }).fills, (1.0, 0.25));
    }
}
