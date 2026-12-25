//! Pictures the dock draws itself, all of its own design.

use crate::gfx::*;
use windows::core::Result;
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;

const S: f32 = 256.0;

fn color(c: Color) -> D2D1_COLOR_F {
    D2D1_COLOR_F { r: c[0], g: c[1], b: c[2], a: c[3] }
}

fn point(x: f32, y: f32) -> D2D_POINT_2F {
    D2D_POINT_2F { x, y }
}

fn round(x: f32, y: f32, w: f32, h: f32, r: f32) -> D2D1_ROUNDED_RECT {
    D2D1_ROUNDED_RECT { rect: D2D_RECT_F { left: x, top: y, right: x + w, bottom: y + h }, radiusX: r, radiusY: r }
}

fn oval(x: f32, y: f32, rx: f32, ry: f32) -> D2D1_ELLIPSE {
    D2D1_ELLIPSE { point: point(x, y), radiusX: rx, radiusY: ry }
}

unsafe fn plain(d: &ID2D1DeviceContext, c: Color) -> Result<ID2D1SolidColorBrush> {
    d.CreateSolidColorBrush(&color(c), None)
}

/// From one colour to another between two points.
unsafe fn blend(d: &ID2D1DeviceContext, colors: [Color; 2], from: (f32, f32), to: (f32, f32)) -> Result<ID2D1LinearGradientBrush> {
    let stops = [
        D2D1_GRADIENT_STOP { position: 0.0, color: color(colors[0]) },
        D2D1_GRADIENT_STOP { position: 1.0, color: color(colors[1]) },
    ];
    let base: ID2D1RenderTarget = windows::core::Interface::cast(d)?;
    let stops = base.CreateGradientStopCollection(&stops, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP)?;
    let line = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES { startPoint: point(from.0, from.1), endPoint: point(to.0, to.1) };
    base.CreateLinearGradientBrush(&line, None, &stops)
}

/// A tile like that of an app.
unsafe fn tile(d: &ID2D1DeviceContext, colors: [Color; 2]) -> Result<()> {
    let brush = blend(d, colors, (60.0, 0.0), (196.0, S))?;
    d.FillRoundedRectangle(&round(4.0, 4.0, S - 8.0, S - 8.0, 58.0), &brush);
    Ok(())
}

/// For apps whose icon cannot be read.
pub fn blank(gfx: &Gfx) -> Result<Picture> {
    gfx.paint(S as u32, S as u32, true, |d| unsafe { tile(d, [[0.62, 0.65, 0.70, 1.0], [0.42, 0.45, 0.50, 1.0]]) })
}

/// Four panes of light on a blue tile, for the Start menu.
pub fn start(gfx: &Gfx) -> Result<Picture> {
    gfx.paint(S as u32, S as u32, true, |d| unsafe {
        tile(d, [[0.23, 0.60, 1.0, 1.0], [0.06, 0.33, 0.93, 1.0]])?;
        for (i, light) in [1.0, 0.86, 0.86, 0.72].into_iter().enumerate() {
            let (x, y) = ((i % 2) as f32, (i / 2) as f32);
            d.FillRoundedRectangle(&round(66.0 + x * 66.0, 66.0 + y * 66.0, 58.0, 58.0, 14.0), &plain(d, [1.0, 1.0, 1.0, light])?);
        }
        Ok(())
    })
}

/// A bin of frosted glass, with crumpled paper if there is something in it.
pub fn trash(gfx: &Gfx, full: bool) -> Result<Picture> {
    let (top, bottom) = (64.0, 226.0);
    gfx.paint(S as u32, S as u32, true, |d| unsafe {
        let base: ID2D1RenderTarget = windows::core::Interface::cast(d)?;
        let factory = base.GetFactory()?;
        let shape = |points: &[(f32, f32)], sag: f32| -> Result<ID2D1PathGeometry> {
            let path = factory.CreatePathGeometry()?;
            let sink = path.Open()?;
            sink.BeginFigure(point(points[0].0, points[0].1), D2D1_FIGURE_BEGIN_FILLED);
            for (i, p) in points.iter().enumerate().skip(1) {
                if i == 2 && sag > 0.0 {
                    let size = D2D_SIZE_F { width: 58.0, height: sag };
                    let arc = D2D1_ARC_SEGMENT { point: point(p.0, p.1), size, rotationAngle: 0.0, sweepDirection: D2D1_SWEEP_DIRECTION_COUNTER_CLOCKWISE, arcSize: D2D1_ARC_SIZE_SMALL };
                    sink.AddArc(&arc);
                } else {
                    sink.AddLine(point(p.0, p.1));
                }
            }
            sink.EndFigure(D2D1_FIGURE_END_CLOSED);
            sink.Close()?;
            Ok(path)
        };
        // The back wall, seen through the opening.
        d.FillEllipse(&oval(128.0, top, 78.0, 17.0), &plain(d, [0.42, 0.45, 0.50, 0.92])?);
        if full {
            let papers: [(&[(f32, f32)], f32); 4] = [
                (&[(62.0, 66.0), (74.0, 34.0), (102.0, 26.0), (124.0, 44.0), (118.0, 74.0)], 0.90),
                (&[(134.0, 74.0), (138.0, 36.0), (166.0, 28.0), (192.0, 46.0), (190.0, 70.0)], 0.86),
                (&[(94.0, 78.0), (100.0, 36.0), (128.0, 16.0), (154.0, 34.0), (162.0, 78.0)], 0.98),
                (&[(108.0, 78.0), (128.0, 44.0), (150.0, 78.0)], 0.88),
            ];
            for (points, white) in papers {
                let paper = shape(points, 0.0)?;
                d.FillGeometry(&paper, &plain(d, [white, white, white * 1.01, 1.0])?, None);
                d.DrawGeometry(&paper, &plain(d, [0.60, 0.63, 0.68, 0.55])?, 2.0, None);
            }
        }
        let body = shape(&[(50.0, top), (70.0, bottom), (186.0, bottom), (206.0, top)], 13.0)?;
        d.FillGeometry(&body, &blend(d, [[0.97, 0.98, 1.0, 0.80], [0.70, 0.73, 0.79, 0.90]], (0.0, top), (0.0, bottom))?, None);
        // The front edge of the opening hangs a little lower than the back one.
        let light = plain(d, [1.0, 1.0, 1.0, 0.85])?;
        let dark = plain(d, [0.36, 0.40, 0.47, 0.36])?;
        for i in 1..9 {
            let t = i as f32 / 9.0;
            let bend = (t * std::f32::consts::PI).sin();
            let from = point(50.0 + 156.0 * t, top + 24.0 + 15.0 * bend);
            let to = point(70.0 + 116.0 * t, bottom - 10.0 + 11.0 * bend);
            d.DrawLine(from, to, &dark, 5.0, None);
        }
        d.DrawEllipse(&oval(128.0, top, 78.0, 17.0), &light, 7.0, None);
        d.DrawEllipse(&oval(128.0, top, 82.0, 20.5), &plain(d, [0.45, 0.49, 0.55, 0.45])?, 1.5, None);
        Ok(())
    })
}

/// The dock in small: three icons, the middle one larger. White, `h` pixels high.
pub fn logo(gfx: &Gfx, h: f32) -> Result<Picture> {
    let w = (h * 1.36).round();
    gfx.paint(w as u32, h as u32, false, |d| unsafe {
        let white = plain(d, WHITE)?;
        let (small, big, gap) = (h * 0.34, h * 0.56, h * 0.07);
        let foot = h * 0.72;
        let x = (w - 2.0 * small - big - 2.0 * gap) / 2.0;
        let put = |x: f32, s: f32| d.FillRoundedRectangle(&round(x, foot - s, s, s, s * 0.28), &white);
        put(x, small);
        put(x + small + gap, big);
        put(x + small + big + 2.0 * gap, small);
        d.FillRoundedRectangle(&round(0.0, h * 0.82, w, (h * 0.10).max(1.0), h * 0.05), &white);
        Ok(())
    })
}

/// Two switches, for the Control Centre. White, `h` pixels high.
pub fn switches(gfx: &Gfx, h: f32) -> Result<Picture> {
    let w = (h * 1.24).round();
    gfx.paint(w as u32, h as u32, false, |d| unsafe {
        let white = plain(d, WHITE)?;
        let line = (h * 0.085).max(1.0);
        let one = h * 0.44;
        let r = one / 2.0;
        // Above: off, with the knob at the left. Below: on, with a hole at the right.
        d.DrawRoundedRectangle(&round(line / 2.0, line / 2.0, w - line, one - line, r), &white, line, None);
        d.FillEllipse(&oval(r, r, r - line * 1.9, r - line * 1.9), &white);
        d.FillRoundedRectangle(&round(0.0, h - one, w, one, r), &white);
        d.SetPrimitiveBlend(D2D1_PRIMITIVE_BLEND_COPY);
        d.FillEllipse(&oval(w - r, h - r, r - line * 1.4, r - line * 1.4), &plain(d, [0.0; 4])?);
        d.SetPrimitiveBlend(D2D1_PRIMITIVE_BLEND_SOURCE_OVER);
        Ok(())
    })
}
