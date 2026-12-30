//! Reads picture files: the square in their middle, small and upright, and writes such squares as JPEG. Call it on a thread
//! with COM.
use journal::Result;
use crate::song::Picture;
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::System::Com::StructuredStorage::{CreateStreamOnHGlobal, GetHGlobalFromStream, PROPVARIANT};
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, STATFLAG_NONAME, STATSTG};
use windows::Win32::System::Memory::{GlobalLock, GlobalUnlock};
use windows::core::*;

/// Covers are kept at one small size: as large as in the small player at up to 300% scale. Never the original (MF-022).
pub const COVER: u32 = 216;
/// All other pictures are only shown as large as an icon.
const SMALL: u32 = 96;

/// A cover that is not from an app.
pub fn cover(file: &[u8]) -> Result<Picture> { Ok(Picture::new(COVER, decode(file, COVER)?)) }

/// A picture file in small.
pub fn small(file: &[u8]) -> Result<Picture> { Ok(Picture::new(SMALL, decode(file, SMALL)?)) }

/// Centre square of a picture file, scaled to this many pixels.
pub fn decode(file: &[u8], side: u32) -> Result<Vec<u8>> {
    unsafe {
        let wic: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
        let stream = wic.CreateStream()?;
        stream.InitializeFromMemory(file)?;
        let frame = wic.CreateDecoderFromStream(&stream, std::ptr::null(), WICDecodeMetadataCacheOnDemand)?.GetFrame(0)?;
        let (mut w, mut h) = (0, 0);
        frame.GetSize(&mut w, &mut h)?;
        let s = w.min(h);
        let square = wic.CreateBitmapClipper()?;
        square.Initialize(&frame, &WICRect { X: ((w - s) / 2) as i32, Y: ((h - s) / 2) as i32, Width: s as i32, Height: s as i32 })?;
        let small = wic.CreateBitmapScaler()?;
        small.Initialize(&square, side, side, WICBitmapInterpolationModeFant)?;
        let out = wic.CreateFormatConverter()?;
        out.Initialize(&small, &GUID_WICPixelFormat32bppPBGRA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom)?;
        let mut pixels = vec![0; (side * side * 4) as usize];
        out.CopyPixels(std::ptr::null(), side * 4, &mut pixels)?;
        Ok(upright(pixels, side as usize, turned(&frame)))
    }
}

/// How the camera was held, as photos say it: 1 to 8. Phones save the picture as the sensor sees it and only note this.
fn turned(frame: &IWICBitmapFrameDecode) -> u16 {
    let read = || -> windows::core::Result<u16> {
        let mut v = PROPVARIANT::default();
        unsafe { frame.GetMetadataQueryReader()?.GetMetadataByName(w!("System.Photo.Orientation"), &mut v)?; }
        u16::try_from(&v)
    };
    read().unwrap_or(1)
}

/// Turns a square of pixels so that its upper edge is above.
fn upright(pixels: Vec<u8>, side: usize, turned: u16) -> Vec<u8> {
    if !(2..=8).contains(&turned) { return pixels }
    let last = side - 1;
    let mut out = Vec::with_capacity(pixels.len());
    for i in 0..side * side {
        let (x, y) = (i % side, i / side);
        let (x, y) = match turned { 2 => (last - x, y), 3 => (last - x, last - y), 4 => (x, last - y), 5 => (y, x), 6 => (y, last - x), 7 => (last - y, last - x), _ => (last - y, x) };
        out.extend_from_slice(&pixels[(y * side + x) * 4..][..4]);
    }
    out
}

/// The centre square of a picture file as a JPEG of its own, on white where nothing is.
pub fn jpeg(file: &[u8], side: u32) -> Result<Vec<u8>> {
    let px: Vec<u8> = decode(file, side)?.as_chunks::<4>().0.iter().flat_map(|p| { let rest = 255 - p[3]; [p[0].saturating_add(rest), p[1].saturating_add(rest), p[2].saturating_add(rest)] }).collect();
    unsafe {
        let wic: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
        let out = CreateStreamOnHGlobal(Default::default(), true)?;
        let encoder = wic.CreateEncoder(&GUID_ContainerFormatJpeg, std::ptr::null())?;
        encoder.Initialize(&out, WICBitmapEncoderNoCache)?;
        let mut frame = None;
        encoder.CreateNewFrame(&mut frame, std::ptr::null_mut())?;
        let frame = frame.ok_or(journal::Error::new("Windows cannot write this picture"))?;
        frame.Initialize(None)?;
        frame.SetSize(side, side)?;
        let mut format = GUID_WICPixelFormat24bppBGR;
        frame.SetPixelFormat(&mut format)?;
        frame.WritePixels(side, side * 3, &px)?;
        frame.Commit()?;
        encoder.Commit()?;
        let mut about = STATSTG::default();
        out.Stat(&mut about, STATFLAG_NONAME)?;
        let memory = GetHGlobalFromStream(&out)?;
        let first = GlobalLock(memory).cast::<u8>();
        if first.is_null() { return Err(windows::core::Error::from_thread().into()) }
        // Safe: the stream has written so many bytes there, and nobody else has it.
        let all = std::slice::from_raw_parts(first, about.cbSize as usize).to_vec();
        let _ = GlobalUnlock(memory);
        Ok(all)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx};

    /// Four pixels in a square, by their number.
    fn turn(how: u16) -> Vec<u8> { upright([1u8, 2, 3, 4].iter().flat_map(|n| [*n; 4]).collect(), 2, how).chunks(4).map(|p| p[0]).collect() }

    #[test]
    fn photos_stand_upright() {
        assert_eq!(turn(1), [1, 2, 3, 4]);
        assert_eq!(turn(3), [4, 3, 2, 1]);
        // A phone that was held upright: what is at the left below has to come to the left above.
        assert_eq!(turn(6), [3, 1, 4, 2]);
        assert_eq!(turn(8), [2, 4, 1, 3]);
        assert_eq!((turn(2), turn(4), turn(5), turn(7)), (vec![2, 1, 4, 3], vec![3, 4, 1, 2], vec![1, 3, 2, 4], vec![4, 2, 3, 1]));
        assert_eq!(turn(99), [1, 2, 3, 4]);
    }

    #[test]
    fn a_small_picture_can_be_read_again() {
        unsafe { let _ = CoInitializeEx(None, COINIT_MULTITHREADED); }
        let photo = include_bytes!("../photos/holiday.jpg");
        let out = jpeg(photo, 64).unwrap();
        assert!(out.starts_with(&[0xff, 0xd8]) && out.len() < 20_000, "{} bytes", out.len());
        let (a, b) = (decode(photo, 64).unwrap(), decode(&out, 64).unwrap());
        let off = a.iter().zip(&b).map(|(a, b)| a.abs_diff(*b) as u64).sum::<u64>() / a.len() as u64;
        assert!(off < 8, "{off} off on average");
        // The same photo, but it says that the phone was held upright.
        let mut held = photo.to_vec();
        let exif = [&[0xff, 0xe1, 0, 34][..], b"Exif\0\0MM\0\x2a\0\0\0\x08\0\x01", &[1, 0x12, 0, 3, 0, 0, 0, 1, 0, 6, 0, 0, 0, 0, 0, 0]].concat();
        held.splice(2..2, exif);
        assert_eq!(decode(&held, 64).unwrap(), upright(a, 64, 6));
        assert!(jpeg(b"no picture", 64).is_err());
    }
}
