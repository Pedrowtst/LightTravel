// LightTravel. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! Pictures as files, made by Windows (WIC).

use lighttravel_sight::Picture;
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::System::Com::StructuredStorage::{CreateStreamOnHGlobal, PROPBAG2};
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, STREAM_SEEK_CUR, STREAM_SEEK_SET};
use windows::Win32::System::Variant::VARIANT;
use windows::core::{GUID, HSTRING, PWSTR, Result};

use crate::win::keep_com;

/// Empty when Windows cannot make one, which has never been seen.
pub fn jpeg(image: Picture, quality: u8) -> Vec<u8> {
    packed(image, &GUID_ContainerFormatJpeg, Some(quality)).unwrap_or_default()
}

pub fn png(image: Picture) -> Vec<u8> {
    packed(image, &GUID_ContainerFormatPng, None).unwrap_or_default()
}

fn packed(image: Picture, kind: &GUID, quality: Option<u8>) -> Result<Vec<u8>> {
    keep_com();
    let mut colors = vec![[0; 3]; image.width * image.height];
    for (to, from) in colors.chunks_exact_mut(image.width.max(1)).zip(image.rows()) {
        to.iter_mut().zip(from).for_each(|(to, [b, g, r, _])| *to = [*b, *g, *r]);
    }
    // Safe: every pointer lives until its call is over.
    unsafe {
        let wic: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
        let file = CreateStreamOnHGlobal(Default::default(), true)?;
        let encoder = wic.CreateEncoder(kind, &GUID::zeroed())?;
        encoder.Initialize(&file, WICBitmapEncoderNoCache)?;
        let (mut frame, mut options) = (None, None);
        encoder.CreateNewFrame(&mut frame, &mut options)?;
        let (Some(frame), Some(options)) = (frame, options) else { return Err(windows::core::Error::empty()) };
        if let Some(quality) = quality {
            let mut name = HSTRING::from("ImageQuality").to_vec();
            name.push(0);
            let option = PROPBAG2 { pstrName: PWSTR(name.as_mut_ptr()), ..Default::default() };
            options.Write(1, &option, &VARIANT::from(f32::from(quality) / 100.0))?;
        }
        frame.Initialize(&options)?;
        frame.SetSize(image.width as u32, image.height as u32)?;
        frame.SetPixelFormat(&mut GUID_WICPixelFormat24bppBGR.clone())?;
        frame.WritePixels(image.height as u32, image.width as u32 * 3, colors.as_flattened())?;
        frame.Commit()?;
        encoder.Commit()?;
        let mut size = 0;
        file.Seek(0, STREAM_SEEK_CUR, Some(&mut size))?;
        file.Seek(0, STREAM_SEEK_SET, None)?;
        let mut bytes = vec![0; size as usize];
        file.Read(bytes.as_mut_ptr().cast(), size as u32, None).ok()?;
        Ok(bytes)
    }
}
