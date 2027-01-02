//! Drawing with the graphics chip: Direct3D for the dock, Direct2D for text.
//! Windows puts the result on screen itself (DirectComposition), see-through
//! where nothing was drawn.

use crate::version;
use std::mem::size_of;
use windows::core::{w, Interface, Result, HSTRING, PCWSTR};
use windows::Win32::Foundation::{COLORREF, E_INVALIDARG, E_POINTER, HMODULE, HWND};
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::Direct3D::*;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::DirectComposition::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Dxgi::*;
use windows::Win32::UI::WindowsAndMessaging::{SetLayeredWindowAttributes, LWA_ALPHA};

macro_rules! shader {
    ($name:literal) => {
        include_bytes!(concat!(env!("OUT_DIR"), "/", $name, ".cso"))
    };
}

pub type Color = [f32; 4];

pub const WHITE: Color = [1.0; 4];

pub fn alpha(c: Color, a: f32) -> Color {
    [c[0], c[1], c[2], c[3] * a]
}

/// A rectangle in pixels, by its edges.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    pub l: f32,
    pub t: f32,
    pub r: f32,
    pub b: f32,
}

impl Rect {
    pub fn new(x: f32, y: f32, w: f32, h: f32) -> Rect {
        Rect { l: x, t: y, r: x + w, b: y + h }
    }
    pub fn around(cx: f32, cy: f32, w: f32, h: f32) -> Rect {
        Rect::new(cx - w / 2.0, cy - h / 2.0, w, h)
    }
    pub fn w(&self) -> f32 {
        self.r - self.l
    }
    pub fn h(&self) -> f32 {
        self.b - self.t
    }
    pub fn cx(&self) -> f32 {
        (self.l + self.r) / 2.0
    }
    pub fn cy(&self) -> f32 {
        (self.t + self.b) / 2.0
    }
    pub fn grow(&self, by: f32) -> Rect {
        Rect { l: self.l - by, t: self.t - by, r: self.r + by, b: self.b + by }
    }
    pub fn has(&self, x: f32, y: f32) -> bool {
        x >= self.l && x < self.r && y >= self.t && y < self.b
    }
    pub fn moved(&self, x: f32, y: f32) -> Rect {
        Rect { l: self.l + x, t: self.t + y, r: self.r + x, b: self.b + y }
    }
    /// Whole pixels, so that text stays sharp.
    pub fn snapped(&self) -> Rect {
        Rect::new(self.l.round(), self.t.round(), self.w(), self.h())
    }
    fn shape(&self) -> [f32; 4] {
        [self.cx(), self.cy(), self.w() / 2.0, self.h() / 2.0]
    }
}

/// What the shaders are told for each thing they draw. Same order as in dock.hlsl.
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Quad {
    rect: [f32; 4],
    uv: [f32; 4],
    color: [f32; 4],
    shape: [f32; 4],
    a: [f32; 4],
    b: [f32; 4],
    scene: [f32; 4],
    view: [f32; 4],
}

pub struct Gfx {
    device: ID3D11Device,
    ctx: ID3D11DeviceContext,
    dxgi: IDXGIDevice3,
    factory: IDXGIFactory2,
    comp: IDCompositionDevice,
    d2d: ID2D1DeviceContext,
    dwrite: IDWriteFactory,
    fonts: Fonts,
    quad: ID3D11VertexShader,
    pour: ID3D11VertexShader,
    glass: ID3D11PixelShader,
    sprite: ID3D11PixelShader,
    plain: ID3D11PixelShader,
    poured: ID3D11PixelShader,
    constants: ID3D11Buffer,
}

/// The names of the fonts, which Windows 10 has older versions of.
struct Fonts {
    symbols: PCWSTR,
    large: PCWSTR,
    text: PCWSTR,
}

impl Fonts {
    fn choose() -> Fonts {
        if version::is_ten() {
            // All symbols the dock uses have the same numbers in both.
            Fonts { symbols: w!("Segoe MDL2 Assets"), large: w!("Segoe UI"), text: w!("Segoe UI") }
        } else {
            Fonts { symbols: w!("Segoe Fluent Icons"), large: w!("Segoe UI Variable Display"), text: w!("Segoe UI Variable Text") }
        }
    }
}

/// A picture on the graphics chip.
#[derive(Clone)]
pub struct Picture {
    view: ID3D11ShaderResourceView,
    pub w: f32,
    pub h: f32,
}

/// Something to draw on.
pub struct Target {
    rtv: ID3D11RenderTargetView,
    pub w: u32,
    pub h: u32,
}

/// The visible contents of a window.
pub struct Surface {
    swap: IDXGISwapChain1,
    /// Missing only after changing the size has failed; see `Gfx::fit`.
    target: Option<Target>,
    size: (u32, u32),
    _shown: IDCompositionTarget,
    visual: IDCompositionVisual,
}

#[derive(Clone, Copy, PartialEq)]
pub struct Font {
    pub size: f32,
    pub weight: i32,
    pub symbols: bool,
    /// Drawn for very large letters.
    pub large: bool,
}

const FORMAT: DXGI_FORMAT = DXGI_FORMAT_B8G8R8A8_UNORM;
const ONE_SAMPLE: DXGI_SAMPLE_DESC = DXGI_SAMPLE_DESC { Count: 1, Quality: 0 };

/// How often, and how long apart (in milliseconds), the graphics chip is asked again
/// after it failed.
const ASKS: u32 = 12;
const PAUSE: u64 = 500;
/// After this many failures in a row, the processor draws instead.
const TIRED: u32 = 3;

/// What Windows made. It is there whenever Windows said that it worked.
fn made<T>(it: Option<T>) -> Result<T> {
    it.ok_or_else(|| E_POINTER.into())
}

impl Gfx {
    /// Without a working graphics driver, Windows can draw on the processor.
    pub fn new() -> Result<Gfx> {
        Gfx::on(D3D_DRIVER_TYPE_HARDWARE).or_else(|_| Gfx::on(D3D_DRIVER_TYPE_WARP))
    }

    /// The same after the graphics chip has failed this many times in a row. While
    /// its driver is replaced or starts again, it is gone for some seconds.
    pub fn again(failures: u32) -> Result<Gfx> {
        for _ in 0..if failures < TIRED { ASKS } else { 0 } {
            if let Ok(gfx) = Gfx::on(D3D_DRIVER_TYPE_HARDWARE) {
                return Ok(gfx);
            }
            std::thread::sleep(std::time::Duration::from_millis(PAUSE));
        }
        Gfx::on(D3D_DRIVER_TYPE_WARP)
    }

    fn on(kind: D3D_DRIVER_TYPE) -> Result<Gfx> {
        unsafe {
            let flags = D3D11_CREATE_DEVICE_BGRA_SUPPORT
                | D3D11_CREATE_DEVICE_SINGLETHREADED
                | D3D11_CREATE_DEVICE_PREVENT_INTERNAL_THREADING_OPTIMIZATIONS;
            let (mut device, mut ctx) = (None, None);
            D3D11CreateDevice(
                None, kind, HMODULE::default(), flags, Some(&[D3D_FEATURE_LEVEL_11_0, D3D_FEATURE_LEVEL_10_0]),
                D3D11_SDK_VERSION, Some(&mut device), None, Some(&mut ctx),
            )?;
            let (device, ctx): (ID3D11Device, ID3D11DeviceContext) = (made(device)?, made(ctx)?);
            let dxgi: IDXGIDevice3 = device.cast()?;
            dxgi.SetMaximumFrameLatency(1)?;
            let factory: IDXGIFactory2 = dxgi.GetAdapter()?.GetParent()?;
            let comp: IDCompositionDevice = DCompositionCreateDevice(&dxgi)?;
            let d2d = D2D1CreateDevice(&dxgi, None)?.CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE)?;
            d2d.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            let dwrite: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;

            let vertex = |code: &[u8]| {
                let mut s = None;
                device.CreateVertexShader(code, None, Some(&mut s)).and_then(|_| made(s))
            };
            let pixel = |code: &[u8]| {
                let mut s = None;
                device.CreatePixelShader(code, None, Some(&mut s)).and_then(|_| made(s))
            };
            let sampler = |address, border| {
                let desc = D3D11_SAMPLER_DESC {
                    Filter: D3D11_FILTER_MIN_MAG_MIP_LINEAR,
                    AddressU: address,
                    AddressV: address,
                    AddressW: address,
                    BorderColor: border,
                    ComparisonFunc: D3D11_COMPARISON_NEVER,
                    MaxLOD: f32::MAX,
                    ..Default::default()
                };
                let mut s = None;
                device.CreateSamplerState(&desc, Some(&mut s)).map(|_| s)
            };
            let samplers = [
                sampler(D3D11_TEXTURE_ADDRESS_CLAMP, [0.0; 4])?,
                sampler(D3D11_TEXTURE_ADDRESS_BORDER, [0.0; 4])?,
            ];

            let desc = D3D11_BUFFER_DESC {
                ByteWidth: size_of::<Quad>() as u32,
                Usage: D3D11_USAGE_DYNAMIC,
                BindFlags: D3D11_BIND_CONSTANT_BUFFER.0 as u32,
                CPUAccessFlags: D3D11_CPU_ACCESS_WRITE.0 as u32,
                ..Default::default()
            };
            let mut constants = None;
            device.CreateBuffer(&desc, None, Some(&mut constants))?;

            let mut blend = D3D11_BLEND_DESC::default();
            blend.RenderTarget[0] = D3D11_RENDER_TARGET_BLEND_DESC {
                BlendEnable: true.into(),
                SrcBlend: D3D11_BLEND_ONE,
                DestBlend: D3D11_BLEND_INV_SRC_ALPHA,
                BlendOp: D3D11_BLEND_OP_ADD,
                SrcBlendAlpha: D3D11_BLEND_ONE,
                DestBlendAlpha: D3D11_BLEND_INV_SRC_ALPHA,
                BlendOpAlpha: D3D11_BLEND_OP_ADD,
                RenderTargetWriteMask: D3D11_COLOR_WRITE_ENABLE_ALL.0 as u8,
            };
            let mut state = None;
            device.CreateBlendState(&blend, Some(&mut state))?;

            // These never change, so they are set once.
            ctx.VSSetConstantBuffers(0, Some(&[constants.clone()]));
            ctx.PSSetConstantBuffers(0, Some(&[constants.clone()]));
            ctx.PSSetSamplers(0, Some(&samplers));
            ctx.OMSetBlendState(state.as_ref(), None, u32::MAX);
            ctx.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLESTRIP);
            let mut raster = None;
            let no_cull = D3D11_RASTERIZER_DESC {
                FillMode: D3D11_FILL_SOLID,
                CullMode: D3D11_CULL_NONE,
                DepthClipEnable: true.into(),
                ScissorEnable: true.into(),
                ..Default::default()
            };
            device.CreateRasterizerState(&no_cull, Some(&mut raster))?;
            ctx.RSSetState(raster.as_ref());

            Ok(Gfx {
                quad: vertex(shader!("quad"))?,
                pour: vertex(shader!("pour"))?,
                glass: pixel(shader!("glass"))?,
                sprite: pixel(shader!("sprite"))?,
                plain: pixel(shader!("plain"))?,
                poured: pixel(shader!("poured"))?,
                constants: made(constants)?,
                device,
                ctx,
                dxgi,
                factory,
                comp,
                d2d,
                dwrite,
                fonts: Fonts::choose(),
            })
        }
    }

    /// The graphics chip or its driver is gone, for example after an update. Nothing
    /// made with it works any more.
    pub fn lost(&self) -> bool {
        unsafe { self.device.GetDeviceRemovedReason() }.is_err()
    }

    /// Gives a window contents of this size, or changes the size of what it has. If
    /// that fails, it has none.
    pub fn fit(&self, surface: &mut Option<Surface>, window: HWND, w: u32, h: u32) -> Result<()> {
        if surface.as_mut().is_some_and(|s| self.resize(s, w, h).is_ok()) {
            return Ok(());
        }
        *surface = None; // a window has room for only one
        *surface = Some(self.surface(window, w, h)?);
        Ok(())
    }

    /// Gives a window see-through contents of this size.
    pub fn surface(&self, window: HWND, w: u32, h: u32) -> Result<Surface> {
        unsafe {
            let desc = DXGI_SWAP_CHAIN_DESC1 {
                Width: w.max(1),
                Height: h.max(1),
                Format: FORMAT,
                SampleDesc: ONE_SAMPLE,
                BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
                BufferCount: 2,
                Scaling: DXGI_SCALING_STRETCH,
                SwapEffect: DXGI_SWAP_EFFECT_FLIP_DISCARD,
                AlphaMode: DXGI_ALPHA_MODE_PREMULTIPLIED,
                ..Default::default()
            };
            let swap = self.factory.CreateSwapChainForComposition(&self.device, &desc, None)?;
            // A window that lets clicks through can stay invisible without this. For
            // all others it does nothing.
            let _ = SetLayeredWindowAttributes(window, COLORREF(0), 255, LWA_ALPHA);
            let shown = self.comp.CreateTargetForHwnd(window, true)?;
            let visual = self.comp.CreateVisual()?;
            visual.SetContent(&swap)?;
            shown.SetRoot(&visual)?;
            self.comp.Commit()?;
            let target = self.back_buffer(&swap, desc.Width, desc.Height)?;
            Ok(Surface { swap, target: Some(target), size: (desc.Width, desc.Height), _shown: shown, visual })
        }
    }

    /// Rounds the corners of a whole window, where Windows does not do that.
    pub fn round(&self, surface: &Surface, radius: f32) -> Result<()> {
        unsafe {
            let (w, h) = (surface.size.0 as f32, surface.size.1 as f32);
            let clip = self.comp.CreateRectangleClip()?;
            clip.SetLeft2(0.0)?;
            clip.SetTop2(0.0)?;
            clip.SetRight2(w)?;
            clip.SetBottom2(h)?;
            clip.SetTopLeftRadiusX2(radius)?;
            clip.SetTopLeftRadiusY2(radius)?;
            clip.SetTopRightRadiusX2(radius)?;
            clip.SetTopRightRadiusY2(radius)?;
            clip.SetBottomLeftRadiusX2(radius)?;
            clip.SetBottomLeftRadiusY2(radius)?;
            clip.SetBottomRightRadiusX2(radius)?;
            clip.SetBottomRightRadiusY2(radius)?;
            surface.visual.SetBorderMode(DCOMPOSITION_BORDER_MODE_SOFT)?;
            surface.visual.SetClip(&clip)?;
            self.comp.Commit()
        }
    }

    fn resize(&self, surface: &mut Surface, w: u32, h: u32) -> Result<()> {
        let (w, h) = (w.max(1), h.max(1));
        if surface.target.is_some() && surface.size == (w, h) {
            return Ok(());
        }
        unsafe {
            surface.target = None;
            self.ctx.OMSetRenderTargets(None, None);
            self.ctx.Flush();
            surface.swap.ResizeBuffers(0, w, h, DXGI_FORMAT_UNKNOWN, DXGI_SWAP_CHAIN_FLAG(0))?;
            surface.target = Some(self.back_buffer(&surface.swap, w, h)?);
            surface.size = (w, h);
        }
        Ok(())
    }

    unsafe fn back_buffer(&self, swap: &IDXGISwapChain1, w: u32, h: u32) -> Result<Target> {
        let texture: ID3D11Texture2D = swap.GetBuffer(0)?;
        let mut rtv = None;
        self.device.CreateRenderTargetView(&texture, None, Some(&mut rtv))?;
        Ok(Target { rtv: made(rtv)?, w, h })
    }

    unsafe fn texture(&self, w: u32, h: u32, mips: u32, bind: D3D11_BIND_FLAG, extra: D3D11_RESOURCE_MISC_FLAG) -> Result<ID3D11Texture2D> {
        let desc = D3D11_TEXTURE2D_DESC {
            Width: w,
            Height: h,
            MipLevels: mips,
            ArraySize: 1,
            Format: FORMAT,
            SampleDesc: ONE_SAMPLE,
            Usage: D3D11_USAGE_DEFAULT,
            BindFlags: bind.0 as u32,
            CPUAccessFlags: 0,
            MiscFlags: extra.0 as u32,
        };
        let mut texture = None;
        self.device.CreateTexture2D(&desc, None, Some(&mut texture))?;
        made(texture)
    }

    unsafe fn view(&self, texture: &ID3D11Texture2D, w: u32, h: u32) -> Result<Picture> {
        let mut view = None;
        self.device.CreateShaderResourceView(texture, None, Some(&mut view))?;
        Ok(Picture { view: made(view)?, w: w as f32, h: h as f32 })
    }

    /// Uploads a picture (B, G, R, A, multiplied by alpha). `scales` keeps smaller
    /// copies too, so that it stays smooth at any size.
    pub fn picture(&self, w: u32, h: u32, px: &[u8], scales: bool) -> Result<Picture> {
        if px.is_empty() || px.len() != w as usize * h as usize * 4 {
            return Err(E_INVALIDARG.into());
        }
        unsafe {
            let texture = if scales {
                self.texture(w, h, 0, D3D11_BIND_SHADER_RESOURCE | D3D11_BIND_RENDER_TARGET, D3D11_RESOURCE_MISC_GENERATE_MIPS)?
            } else {
                self.texture(w, h, 1, D3D11_BIND_SHADER_RESOURCE, D3D11_RESOURCE_MISC_FLAG(0))?
            };
            self.ctx.UpdateSubresource(&texture, 0, None, px.as_ptr() as _, w * 4, 0);
            let picture = self.view(&texture, w, h)?;
            if scales {
                self.ctx.GenerateMips(&picture.view);
            }
            Ok(picture)
        }
    }

    /// Makes what lies behind the glass ready. `at` is its place on the surface.
    pub fn backdrop(&self, strip: &crate::wallpaper::Strip, at: (f32, f32)) -> Result<Backdrop> {
        Ok(Backdrop {
            clean: self.picture(strip.area.w as u32, strip.area.h as u32, &strip.clean, false)?,
            soft: self.picture(strip.soft_size.0, strip.soft_size.1, &strip.soft, false)?,
            at,
            step: 1.0,
        })
    }

    /// Makes a picture with Direct2D.
    pub fn paint(&self, w: u32, h: u32, scales: bool, draw: impl FnOnce(&ID2D1DeviceContext) -> Result<()>) -> Result<Picture> {
        unsafe {
            let (mips, extra) = if scales { (0, D3D11_RESOURCE_MISC_GENERATE_MIPS) } else { (1, D3D11_RESOURCE_MISC_FLAG(0)) };
            let texture = self.texture(w, h, mips, D3D11_BIND_SHADER_RESOURCE | D3D11_BIND_RENDER_TARGET, extra)?;
            // Direct2D wants a texture without smaller copies, so it gets its own.
            let canvas = if scales { self.texture(w, h, 1, D3D11_BIND_RENDER_TARGET, D3D11_RESOURCE_MISC_FLAG(0))? } else { texture.clone() };
            let bitmap = self.d2d.CreateBitmapFromDxgiSurface(&canvas.cast::<IDXGISurface>()?, None)?;
            self.d2d.SetTarget(&bitmap);
            self.d2d.BeginDraw();
            self.d2d.Clear(None);
            let drawn = draw(&self.d2d);
            let ended = self.d2d.EndDraw(None, None);
            self.d2d.SetTarget(None);
            drawn.and(ended)?;
            if scales {
                self.ctx.CopySubresourceRegion(&texture, 0, 0, 0, 0, &canvas, 0, None);
            }
            let picture = self.view(&texture, w, h)?;
            if scales {
                self.ctx.GenerateMips(&picture.view);
            }
            Ok(picture)
        }
    }

    fn layout(&self, text: &str, font: Font, max: f32, lines: u32) -> Result<(IDWriteTextLayout, u32, u32)> {
        unsafe {
            let family: PCWSTR = match font {
                Font { symbols: true, .. } => self.fonts.symbols,
                Font { large: true, .. } => self.fonts.large,
                _ => self.fonts.text,
            };
            let format = self.dwrite.CreateTextFormat(
                family, None, DWRITE_FONT_WEIGHT(font.weight), DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL, font.size, w!(""),
            )?;
            format.SetWordWrapping(if lines > 1 { DWRITE_WORD_WRAPPING_WRAP } else { DWRITE_WORD_WRAPPING_NO_WRAP })?;
            let dots = self.dwrite.CreateEllipsisTrimmingSign(&format)?;
            let trim = DWRITE_TRIMMING { granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER, ..Default::default() };
            format.SetTrimming(&trim, &dots)?;
            let mut text = text.to_string();
            let mut layout = self.dwrite.CreateTextLayout(HSTRING::from(&text).as_wide(), &format, max, 4000.0)?;
            // Too many lines: end with dots where the last one that fits ends.
            let mut rows = vec![DWRITE_LINE_METRICS::default(); 64];
            let mut count = 0;
            if lines > 1 && layout.GetLineMetrics(Some(&mut rows), &mut count).is_ok() && count > lines {
                let end: u32 = rows[..lines as usize].iter().map(|r| r.length).sum();
                let wide: Vec<u16> = text.encode_utf16().take(end.saturating_sub(3) as usize).collect();
                text = format!("{}…", String::from_utf16_lossy(&wide).trim_end());
                layout = self.dwrite.CreateTextLayout(HSTRING::from(&text).as_wide(), &format, max, 4000.0)?;
            }
            let mut size = DWRITE_TEXT_METRICS::default();
            layout.GetMetrics(&mut size)?;
            let (w, h) = (size.width.min(max).ceil() as u32 + 2, size.height.ceil() as u32);
            Ok((layout, w.max(1), h.max(1)))
        }
    }

    /// White text on nothing, cut off with dots beyond `max` pixels. The colour is
    /// chosen when it is drawn.
    pub fn text(&self, text: &str, font: Font, max: f32) -> Result<Picture> {
        self.lines(text, font, max, 1)
    }

    /// The same with up to this many lines.
    pub fn lines(&self, text: &str, font: Font, max: f32, lines: u32) -> Result<Picture> {
        let (layout, w, h) = self.layout(text, font, max, lines)?;
        self.paint(w, h, false, |d| unsafe {
            let brush = d.CreateSolidColorBrush(&D2D1_COLOR_F { r: 1.0, g: 1.0, b: 1.0, a: 1.0 }, None)?;
            d.DrawTextLayout(D2D_POINT_2F { x: 1.0, y: 0.0 }, &layout, &brush, D2D1_DRAW_TEXT_OPTIONS_NONE);
            Ok(())
        })
    }

    /// Something to draw on that is not shown, and what was drawn there.
    pub fn hidden(&self, w: u32, h: u32) -> Result<(Target, impl Fn(&Gfx) -> Result<Vec<u8>>)> {
        unsafe {
            let texture = self.texture(w, h, 1, D3D11_BIND_RENDER_TARGET, D3D11_RESOURCE_MISC_FLAG(0))?;
            let mut rtv = None;
            self.device.CreateRenderTargetView(&texture, None, Some(&mut rtv))?;
            let read = move |gfx: &Gfx| {
                let mut desc = D3D11_TEXTURE2D_DESC::default();
                texture.GetDesc(&mut desc);
                (desc.Usage, desc.BindFlags, desc.CPUAccessFlags) = (D3D11_USAGE_STAGING, 0, D3D11_CPU_ACCESS_READ.0 as u32);
                let mut copy = None;
                gfx.device.CreateTexture2D(&desc, None, Some(&mut copy))?;
                let copy: ID3D11Texture2D = made(copy)?;
                gfx.ctx.CopyResource(&copy, &texture);
                let mut map = D3D11_MAPPED_SUBRESOURCE::default();
                gfx.ctx.Map(&copy, 0, D3D11_MAP_READ, 0, Some(&mut map))?;
                let mut px = Vec::with_capacity((w * h * 4) as usize);
                for y in 0..h as usize {
                    let row = (map.pData as *const u8).add(y * map.RowPitch as usize);
                    px.extend_from_slice(std::slice::from_raw_parts(row, w as usize * 4));
                }
                gfx.ctx.Unmap(&copy, 0);
                Ok(px)
            };
            Ok((Target { rtv: made(rtv)?, w, h }, read))
        }
    }

    /// Hands back memory that is only needed while drawing.
    pub fn trim(&self) {
        unsafe {
            self.ctx.OMSetRenderTargets(None, None);
            self.ctx.Flush();
            self.dxgi.Trim();
        }
    }

    /// Starts a new image. `unit` is the number of pixels per unit of length.
    pub fn frame<'a>(&'a self, target: &Target, unit: f32) -> Frame<'a> {
        unsafe {
            self.ctx.OMSetRenderTargets(Some(&[Some(target.rtv.clone())]), None);
            let port = D3D11_VIEWPORT { Width: target.w as f32, Height: target.h as f32, MaxDepth: 1.0, ..Default::default() };
            self.ctx.RSSetViewports(Some(&[port]));
            self.ctx.ClearRenderTargetView(&target.rtv, &[0.0; 4]);
        }
        let frame = Frame { gfx: self, unit, lift: 0.0, slide: 0.0, zoom: 1.0, about: (0.0, 0.0), fade: 1.0, view: [2.0 / target.w as f32, 2.0 / target.h as f32, unit, 0.0], size: (target.w, target.h) };
        frame.only(None);
        frame
    }
}

impl Surface {
    /// What to draw on. `None` if it cannot be used any more.
    pub fn target(&self) -> Option<&Target> {
        self.target.as_ref()
    }

    /// Shows what was drawn: with `wait` at the screen's next refresh, and without
    /// for a window that is shown together with another. `false` if that failed, for
    /// example because the graphics device is gone after a driver update.
    pub fn present(&self, wait: bool) -> bool {
        unsafe { self.swap.Present(wait as u32, DXGI_PRESENT(0)) }.is_ok()
    }
}

/// The wallpaper or a photograph of the screen, ready for the glass.
#[derive(Clone)]
pub struct Backdrop {
    pub clean: Picture,
    pub soft: Picture,
    /// Where its top left corner lies on the surface.
    pub at: (f32, f32),
    /// How much screen one of its pixels covers.
    pub step: f32,
}

#[derive(Clone, Copy)]
pub struct GlassLook {
    pub radius: f32,
    pub opacity: f32,
    pub tint: Color,
    pub rim: f32,
    pub shadow: f32,
    /// Cursor position and how brightly the glass answers to it.
    pub glow: (f32, f32, f32),
}

#[derive(Clone, Copy)]
pub struct SpriteLook {
    pub opacity: f32,
    pub color: Color,
    pub bright: f32,
    pub shadow: f32,
    /// Rounds the corners off.
    pub radius: f32,
}

/// How strong the tint of glass is, if the user wants it `glass` percent frosted.
/// Up to the middle it grows from `clear` to `usual`, and then until it is frosted.
pub fn frosted(glass: u32, clear: f32, usual: f32) -> f32 {
    let frost = glass as f32 / 50.0;
    if frost <= 1.0 { clear + (usual - clear) * frost } else { usual + (0.82 - usual) * (frost - 1.0) }
}

impl Default for SpriteLook {
    fn default() -> SpriteLook {
        SpriteLook { opacity: 1.0, color: WHITE, bright: 1.0, shadow: 0.0, radius: 0.0 }
    }
}

/// One image being drawn, back to front.
pub struct Frame<'a> {
    gfx: &'a Gfx,
    pub unit: f32,
    /// Everything is drawn this much lower, and further to the right.
    pub lift: f32,
    pub slide: f32,
    /// Everything is drawn larger or smaller around this point.
    pub zoom: f32,
    pub about: (f32, f32),
    /// How visible everything is.
    pub fade: f32,
    view: [f32; 4],
    size: (u32, u32),
}

impl Frame<'_> {
    /// From now on, only what lies in this part of the surface is drawn.
    pub fn only(&self, part: Option<Rect>) {
        use windows::Win32::Foundation::RECT;
        let whole = RECT { left: 0, top: 0, right: self.size.0 as i32, bottom: self.size.1 as i32 };
        let part = part.map_or(whole, |r| RECT { left: r.l as i32, top: r.t as i32, right: r.r as i32, bottom: r.b as i32 });
        unsafe { self.gfx.ctx.RSSetScissorRects(Some(&[part])) };
    }

    fn put(&self, on: Rect) -> Rect {
        let moved = on.moved(self.slide, self.lift);
        if self.zoom == 1.0 {
            return moved; // exactly, so that text stays sharp
        }
        let (x, y) = (self.about.0 + self.slide, self.about.1 + self.lift);
        let z = |v: f32, a: f32| a + (v - a) * self.zoom;
        Rect { l: z(moved.l, x), t: z(moved.t, y), r: z(moved.r, x), b: z(moved.b, y) }
    }

    fn draw(&self, vertex: &ID3D11VertexShader, count: u32, pixel: &ID3D11PixelShader, pictures: [Option<&Picture>; 2], mut quad: Quad) {
        quad.view = self.view;
        let ctx = &self.gfx.ctx;
        unsafe {
            let mut map = D3D11_MAPPED_SUBRESOURCE::default();
            if ctx.Map(&self.gfx.constants, 0, D3D11_MAP_WRITE_DISCARD, 0, Some(&mut map)).is_err() {
                return; // the device is gone; `present` will notice
            }
            *(map.pData as *mut Quad) = quad;
            ctx.Unmap(&self.gfx.constants, 0);
            ctx.VSSetShader(vertex, None);
            ctx.PSSetShader(pixel, None);
            ctx.PSSetShaderResources(0, Some(&pictures.map(|p| p.map(|p| p.view.clone()))));
            ctx.Draw(count, 0);
        }
    }

    pub fn glass(&self, on: Rect, look: &GlassLook, back: &Backdrop) {
        let on = self.put(on);
        let around = on.grow(30.0 * self.unit);
        let quad = Quad {
            rect: [around.l, around.t, around.w(), around.h()],
            color: look.tint,
            shape: on.shape(),
            a: [look.radius * self.zoom, look.opacity * self.fade, look.rim, look.shadow],
            b: [look.glow.0, look.glow.1, look.glow.2, 0.0],
            scene: [back.at.0, back.at.1, 1.0 / (back.clean.w * back.step), 1.0 / (back.clean.h * back.step)],
            ..Default::default()
        };
        self.draw(&self.gfx.quad, 4, &self.gfx.glass, [Some(&back.clean), Some(&back.soft)], quad);
    }

    pub fn sprite(&self, on: Rect, picture: &Picture, look: &SpriteLook) {
        let on = self.put(on);
        // Room for the shadow, which reaches past the picture.
        let pad = if look.shadow > 0.0 { 0.12 } else { 0.0 };
        let around = on.grow(on.w() * pad);
        let blur = (picture.w / 14.0).log2().max(0.0);
        let quad = Quad {
            rect: [around.l, around.t, around.w(), around.h()],
            uv: [-pad, -pad * on.w() / on.h(), 1.0 + pad, 1.0 + pad * on.w() / on.h()],
            color: look.color,
            shape: on.shape(),
            a: [look.opacity * self.fade, look.bright, look.shadow, blur],
            b: [if on.w() == picture.w { 0.0 } else { 1.0 }, look.radius * self.zoom, 0.0, 0.0],
            ..Default::default()
        };
        self.draw(&self.gfx.quad, 4, &self.gfx.sprite, [Some(picture), None], quad);
    }

    /// Text or a symbol at its natural size, on whole pixels.
    pub fn text(&self, x: f32, y: f32, picture: &Picture, color: Color) {
        let look = SpriteLook { color, ..Default::default() };
        self.sprite(Rect::new(x.round(), y.round(), picture.w, picture.h), picture, &look);
    }

    pub fn plain(&self, on: Rect, radius: f32, color: Color, rim: f32) {
        self.outline(on, radius, color, rim, 0.0);
    }

    /// Only the outline of a rounded box, or all of it if `thick` is 0.
    pub fn outline(&self, on: Rect, radius: f32, color: Color, rim: f32, thick: f32) {
        let on = self.put(on);
        let around = on.grow(1.0);
        let quad = Quad {
            rect: [around.l, around.t, around.w(), around.h()],
            color,
            shape: on.shape(),
            a: [(radius * self.zoom).min(on.w() / 2.0).min(on.h() / 2.0), self.fade, rim, thick * self.zoom],
            ..Default::default()
        };
        self.draw(&self.gfx.quad, 4, &self.gfx.plain, [None, None], quad);
    }

    /// A window's picture on its way into the dock. `into` = left, right and top
    /// of the icon; `bend` and `slide` go from 0 to 1.
    pub fn pour(&self, from: Rect, into: (f32, f32, f32), bend: f32, slide: f32, opacity: f32, picture: &Picture) {
        const ROWS: u32 = 96; // as in dock.hlsl
        let quad = Quad {
            rect: [from.l, from.t, from.w(), from.h()],
            shape: [into.0, into.1, into.2, 0.0],
            a: [opacity, bend, slide, 0.0],
            ..Default::default()
        };
        self.draw(&self.gfx.pour, 2 * (ROWS + 1), &self.gfx.poured, [Some(picture), None], quad);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_wrong_picture_is_an_error_and_not_the_end() {
        let gfx = Gfx::new().unwrap();
        assert!(gfx.picture(2, 2, &[0; 16], true).is_ok());
        assert!(gfx.picture(2, 2, &[0; 15], true).is_err());
        assert!(gfx.picture(0, 0, &[], true).is_err());
        assert!(!gfx.lost());
    }

    /// Without a graphics driver, or when it has failed several times.
    #[test]
    fn the_processor_can_draw_too() {
        let gfx = Gfx::again(TIRED).unwrap();
        assert!(gfx.picture(1, 1, &[1, 2, 3, 4], true).is_ok());
    }
}
