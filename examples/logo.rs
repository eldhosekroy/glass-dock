//! Draws the logo with the dock's own glass, and writes logo/Logo.png and
//! logo/GlassDock.ico:
//!
//!     cargo run --example logo

use glass_dock::gfx::*;
use windows::core::Result;
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;

#[path = "common/png.rs"]
mod png;

fn main() -> Result<()> {
    unsafe { windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_APARTMENTTHREADED).ok()? };
    let gfx = Gfx::new()?;
    let _ = std::fs::create_dir_all("logo");
    let mut pictures = Vec::new();
    for size in [16u32, 20, 24, 32, 40, 48, 64, 256] {
        pictures.push((size, png::encode(&draw(&gfx, size)?, size, size)?));
    }
    std::fs::write("logo/Logo.png", png::encode(&draw(&gfx, 512)?, 512, 512)?).unwrap();
    std::fs::write("logo/GlassDock.ico", ico(&pictures)).unwrap();
    Ok(())
}

/// A list of the pictures, then the pictures.
fn ico(pictures: &[(u32, Vec<u8>)]) -> Vec<u8> {
    let mut out = vec![0, 0, 1, 0, pictures.len() as u8, 0];
    let mut at = 6 + 16 * pictures.len() as u32;
    for (size, data) in pictures {
        let side = if *size == 256 { 0 } else { *size as u8 };
        out.extend([side, side, 0, 0, 1, 0, 32, 0]);
        out.extend((data.len() as u32).to_le_bytes());
        out.extend(at.to_le_bytes());
        at += data.len() as u32;
    }
    pictures.iter().for_each(|(_, data)| out.extend(data));
    out
}

fn draw(gfx: &Gfx, size: u32) -> Result<Vec<u8>> {
    let s = size as f32;
    let color = |r, g, b| D2D1_COLOR_F { r, g, b, a: 1.0 };
    // A dusk sky with soft hills of light, to have something to bend.
    let paint = |clip: bool| gfx.paint(size, size, false, |d| unsafe {
        let base: ID2D1RenderTarget = windows::core::Interface::cast(d)?;
        let stops = [
            D2D1_GRADIENT_STOP { position: 0.0, color: color(0.36, 0.22, 0.92) },
            D2D1_GRADIENT_STOP { position: 0.55, color: color(0.13, 0.48, 1.0) },
            D2D1_GRADIENT_STOP { position: 1.0, color: color(0.10, 0.85, 0.90) },
        ];
        let stops = base.CreateGradientStopCollection(&stops, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP)?;
        let line = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
            startPoint: D2D_POINT_2F { x: s * 0.2, y: 0.0 },
            endPoint: D2D_POINT_2F { x: s * 0.8, y: s },
        };
        let brush = base.CreateLinearGradientBrush(&line, None, &stops)?;
        let (inset, radius) = if clip { (s * 0.03, s * 0.225) } else { (-s, 0.0) };
        let rect = D2D_RECT_F { left: inset, top: inset, right: s - inset, bottom: s - inset };
        d.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect, radiusX: radius, radiusY: radius }, &brush);
        Ok(())
    });
    let (tile, wide) = (paint(true)?, paint(false)?);
    let back = Backdrop { clean: wide.clone(), soft: wide, at: (0.0, 0.0), step: 1.0 };
    let (target, read) = gfx.hidden(size, size)?;
    let f = gfx.frame(&target, s / 170.0);
    f.sprite(Rect::new(0.0, 0.0, s, s), &tile, &SpriteLook::default());
    let glass = Rect::around(s * 0.5, s * 0.60, s * 0.76, s * 0.31);
    let look = GlassLook { radius: s * 0.115, opacity: 1.0, tint: [1.0, 1.0, 1.0, 0.22], rim: 1.0, shadow: 0.35, glow: (0.0, 0.0, 0.0) };
    f.glass(glass, &look, &back);
    // Three apps, the middle one enlarged.
    let foot = glass.b - s * 0.065;
    for (x, side, shade) in [(0.27, 0.165, 0.92), (0.50, 0.285, 1.0), (0.73, 0.165, 0.92)] {
        let side = side * s;
        f.plain(Rect::around(x * s, foot - side / 2.0, side, side), side * 0.27, [1.0, 1.0, 1.0, shade], 0.0);
    }
    read(gfx)
}
