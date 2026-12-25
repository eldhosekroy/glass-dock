//! Draws the dock into a picture without starting it:
//!
//!     cargo run --release --example preview -- out.png [wallpaper.jpg]
//!
//! It shows the dock at rest, with the cursor on it, and while an app opens.

use glass_dock::apps::{AppId, Window};
use glass_dock::dock::{Dock, Handles, Metrics};
use glass_dock::icons;
use glass_dock::settings::Settings;
use glass_dock::wallpaper::{self, Area, Loaded};
use windows::core::{Result, HSTRING};
use windows::Win32::Foundation::{GENERIC_WRITE, HWND};
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::System::Com::*;

fn main() -> Result<()> {
    unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()? };
    let out = std::env::args().nth(1).unwrap_or_else(|| "preview.png".into());
    let wall = std::env::args().nth(2);
    let mut all = Vec::new();
    let mut size = (0, 0);
    for scene in 0..3 {
        let (px, w, h) = picture(scene, wall.as_deref())?;
        all.extend(px);
        size = (w, size.1 + h);
    }
    save(&all, size.0, size.1, &out)
}

fn picture(scene: usize, wall: Option<&str>) -> Result<(Vec<u8>, u32, u32)> {
    let settings = Settings::load();
    let none = || HWND::default();
    let mut dock = Dock::new(Handles { hub: none(), show: none(), touch: none(), panel: none() }, None, settings.clone())?;
    let monitor = Area { x: 0, y: 0, w: 1920, h: 1200 };
    let metrics = Metrics::new(1.25, monitor, 1200, &settings);
    dock.fit(metrics);
    dock.pretend();
    let want = dock.wanted();
    let strip = match wall {
        Some(path) => wallpaper::from_file(path, &want)?,
        None => match wallpaper::load(&want, 0, false) {
            Loaded::New(strip) => strip,
            _ => return Err(windows::core::Error::empty()),
        },
    };
    dock.set_backdrop(strip);
    // Some apps that are open but not pinned.
    let windir = std::env::var("SystemRoot").unwrap_or_default();
    let mut windows: Vec<Window> = [r"\regedit.exe", r"\System32\notepad.exe", r"\explorer.exe"].iter().enumerate()
        .map(|(i, exe)| Window { handle: i as isize + 1, id: AppId { model: String::new(), exe: format!("{windir}{exe}") } })
        .collect();
    dock.apply(windows.clone());
    for (number, _, places) in dock.list() {
        let icon = places.iter().find_map(|p| icons::load(p).ok());
        dock.set_icon(number, icon, None);
    }
    let run = |dock: &mut Dock, seconds: f32| (0..(seconds * 60.0) as usize).for_each(|_| dock.step(1.0 / 60.0));
    run(&mut dock, 1.5);
    let numbers: Vec<u32> = dock.list().iter().map(|i| i.0).collect();
    match scene {
        1 => {
            dock.point(dock.middle_of(numbers[2]));
            run(&mut dock, 0.6);
        }
        2 => {
            windows.push(Window { handle: 9, id: AppId { model: String::new(), exe: format!(r"{windir}\System32\cmd.exe") } });
            dock.apply(windows);
            let last = dock.list().last().unwrap().0;
            dock.set_icon(last, icons::load(&format!(r"{windir}\System32\cmd.exe")).ok(), None);
            run(&mut dock, 0.09);
        }
        _ => {}
    }
    let (w, h) = (monitor.w as u32, metrics.height() as u32);
    let (target, read) = dock.gfx().hidden(w, h)?;
    dock.draw(&target, true);
    Ok((read(dock.gfx())?, w, h))
}

fn save(px: &[u8], w: u32, h: u32, path: &str) -> Result<()> {
    unsafe {
        let factory: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_ALL)?;
        let stream = factory.CreateStream()?;
        stream.InitializeFromFilename(&HSTRING::from(path), GENERIC_WRITE.0)?;
        let encoder = factory.CreateEncoder(&GUID_ContainerFormatPng, std::ptr::null())?;
        encoder.Initialize(&stream, WICBitmapEncoderNoCache)?;
        let mut frame = None;
        encoder.CreateNewFrame(&mut frame, std::ptr::null_mut())?;
        let frame = frame.unwrap();
        frame.Initialize(None)?;
        frame.SetSize(w, h)?;
        let mut format = GUID_WICPixelFormat32bppBGRA;
        frame.SetPixelFormat(&mut format)?;
        frame.WritePixels(h, w * 4, px)?;
        frame.Commit()?;
        encoder.Commit()
    }
}
