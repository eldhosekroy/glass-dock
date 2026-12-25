//! Turns pixels (B, G, R, A, multiplied by alpha) into a PNG file. Shared by the
//! other examples.


use windows::core::{Interface, Result};
use windows::Win32::Foundation::HGLOBAL;
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::System::Com::StructuredStorage::{CreateStreamOnHGlobal, GetHGlobalFromStream};
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_ALL};
use windows::Win32::System::Memory::{GlobalLock, GlobalUnlock};

pub fn encode(px: &[u8], w: u32, h: u32) -> Result<Vec<u8>> {
    let mut px = px.to_vec();
    for p in px.chunks_exact_mut(4) {
        for c in 0..3 {
            p[c] = (p[c] as u32 * 255 / p[3].max(1) as u32).min(255) as u8;
        }
    }
    unsafe {
        let factory: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_ALL)?;
        let stream = CreateStreamOnHGlobal(HGLOBAL::default(), true)?;
        let encoder = factory.CreateEncoder(&GUID_ContainerFormatPng, std::ptr::null())?;
        encoder.Initialize(&stream, WICBitmapEncoderNoCache)?;
        let mut frame = None;
        encoder.CreateNewFrame(&mut frame, std::ptr::null_mut())?;
        let frame = frame.unwrap();
        frame.Initialize(None)?;
        frame.SetSize(w, h)?;
        let mut format = GUID_WICPixelFormat32bppBGRA;
        frame.SetPixelFormat(&mut format)?;
        frame.WritePixels(h, w * 4, &px)?;
        frame.Commit()?;
        encoder.Commit()?;
        let mut size = 0u64;
        stream.Seek(0, windows::Win32::System::Com::STREAM_SEEK_END, Some(&mut size))?;
        let memory = GetHGlobalFromStream(&stream)?;
        let data = std::slice::from_raw_parts(GlobalLock(memory) as *const u8, size as usize).to_vec();
        let _ = GlobalUnlock(memory);
        let _ = stream.as_raw();
        Ok(data)
    }
}

