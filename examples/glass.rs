//! Draws the bare glass on the current wallpaper, to judge its look.
use glass_dock::gfx::*;
use glass_dock::wallpaper::{self, Area, Loaded, Wanted};
use windows::core::{Interface, HSTRING};
use windows::Win32::Foundation::GENERIC_WRITE;
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::System::Com::*;

fn main() -> windows::core::Result<()> {
    unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()? };
    let u = 1.25;
    let monitor = Area { x: 0, y: 0, w: 1920, h: 1200 };
    let strip = Area { x: 0, y: 1200 - 240, w: 1920, h: 240 };
    let want = Wanted { monitor, desktop: monitor, strip, blur: 9.0 * u };
    let s = match std::env::args().nth(2) {
        Some(p) => wallpaper::from_file(&p, &want)?,
        None => match wallpaper::load(&want, 0, false) { Loaded::New(s) => s, _ => panic!() },
    };
    println!("light {}", s.light);
    let g = Gfx::new()?;
    let back = Backdrop {
        clean: g.picture(1920, 240, &s.clean, false)?,
        soft: g.picture(s.soft_size.0, s.soft_size.1, &s.soft, false)?,
        at: (0.0, 0.0), step: 1.0,
    };
    let (target, read) = g.hidden(1920, 240)?;
    let f = g.frame(&target, u);
    f.sprite(Rect::new(0.0, 0.0, 1920.0, 240.0), &back.clean, &SpriteLook::default());
    let bottom = 240.0 - 8.0 * u;
    let look = GlassLook { radius: 22.0 * u, opacity: 1.0, tint: if s.light < 0.5 { [0.05, 0.06, 0.08, 0.22] } else { [1.0, 1.0, 1.0, 0.22] }, rim: 1.0, shadow: 0.30, glow: (900.0, 200.0, 1.0) };
    f.glass(Rect::new(560.0, bottom - 60.0 * u, 800.0, 60.0 * u), &look, &back);
    f.glass(Rect::new(1920.0 - 300.0, bottom - 60.0 * u, 290.0, 60.0 * u), &GlassLook { glow: (0.0, 0.0, 0.0), ..look }, &back);
    let mut x = 575.0;
    for name in [r"C:\Windows\explorer.exe", r"C:\Windows\System32\notepad.exe", r"C:\Windows\System32\mspaint.exe", r"C:\Windows\regedit.exe", r"shell:AppsFolder\windows.immersivecontrolpanel_cw5n1h2txyewy!microsoft.windows.immersivecontrolpanel"] {
        match glass_dock::icons::load(name) {
            Ok(i) => {
                let p = g.picture(i.size, i.size, &i.px, true)?;
                let size = 44.0 * u;
                f.sprite(Rect::new(x, bottom - 52.0 * u, size, size), &p, &SpriteLook { shadow: 0.35, ..Default::default() });
            }
            Err(e) => println!("{name}: {e}"),
        }
        x += 52.0 * u;
    }
    let t = g.text("10:42", Font { size: 14.0 * u, weight: 600, symbols: false }, 400.0)?;
    f.text(1780.0, bottom - 48.0 * u, &t, WHITE);
    save(&read(&g)?, 1920, 240, &std::env::args().nth(1).unwrap_or("target/glass.png".into()))
}

fn save(px: &[u8], w: u32, h: u32, path: &str) -> windows::core::Result<()> {
    unsafe {
        let f: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_ALL)?;
        let stream = f.CreateStream()?;
        stream.InitializeFromFilename(&HSTRING::from(path), GENERIC_WRITE.0)?;
        let enc = f.CreateEncoder(&GUID_ContainerFormatPng, std::ptr::null())?;
        enc.Initialize(&stream, WICBitmapEncoderNoCache)?;
        let mut frame = None;
        enc.CreateNewFrame(&mut frame, std::ptr::null_mut())?;
        let frame = frame.unwrap();
        frame.Initialize(None)?;
        frame.SetSize(w, h)?;
        let mut fmt = GUID_WICPixelFormat32bppBGRA;
        frame.SetPixelFormat(&mut fmt)?;
        frame.WritePixels(h, w * 4, px)?;
        frame.Commit()?;
        enc.Commit()?;
        let _ = stream.cast::<windows::core::IUnknown>();
    }
    Ok(())
}
