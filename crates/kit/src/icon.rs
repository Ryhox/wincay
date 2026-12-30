//! What a downloaded file looks like: the picture itself in small, or the icon Windows has for files of its kind. And the
//! icon of a program. Nothing of other programs is loaded for that, only what Windows brings along. Call it on a thread with COM.
use journal::Result;
use crate::picture;
use crate::programs;
use crate::song::Picture;
use std::path::Path;
use std::sync::Arc;
use windows::Win32::Foundation::SIZE;
use windows::Win32::Graphics::Gdi::{DeleteObject, HBITMAP, HPALETTE};
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::Storage::FileSystem::{FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_NORMAL, FILE_FLAGS_AND_ATTRIBUTES};
use windows::Win32::System::Com::*;
use windows::Win32::UI::Controls::{IImageList, ILD_TRANSPARENT};
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::*;

/// Pictures up to this size are read. A larger one gets an icon.
const LARGEST: u64 = 40 << 20;
const PHOTOS: [&str; 9] = ["png", "jpg", "jpeg", "gif", "bmp", "webp", "tif", "tiff", "heic"];
const SIDE: i32 = 48;

/// The icon, and the file itself in small if it is a picture.
pub fn of(file: &Path, size: u64) -> [Option<Arc<Picture>>; 2] {
    let photo = photo(file, size).and_then(|f| picture::small(&f).ok());
    // A program has its own icon. For all other files their kind decides, and the file is not even opened.
    let own = if kind(file) == "exe" { own(file) } else { None };
    [own.or_else(|| by_kind(file, FILE_ATTRIBUTE_NORMAL)).and_then(|i| pixels(i).ok()), photo].map(|p| p.map(Arc::new))
}

fn kind(file: &Path) -> String { file.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default() }

/// What is in this file, if it is a picture and not too large.
pub fn photo(file: &Path, size: u64) -> Option<Vec<u8>> { if PHOTOS.contains(&kind(file).as_str()) && size <= LARGEST { std::fs::read(file).ok() } else { None } }

/// The icon Windows has for folders.
pub fn folder(path: &Path) -> Option<Arc<Picture>> { by_kind(path, FILE_ATTRIBUTE_DIRECTORY).and_then(|i| pixels(i).ok()).map(Arc::new) }

/// The icon of an app by the name Windows knows it under, which is also what a music app calls itself.
pub fn app(name: &str) -> Option<Picture> {
    let shown = || -> Result<Picture> {
        unsafe {
            let item: IShellItemImageFactory = SHCreateItemFromParsingName(&HSTRING::from(format!("shell:AppsFolder\\{name}")), None)?;
            let bitmap = Bitmap(item.GetImage(SIZE { cx: SIDE, cy: SIDE }, SIIGBF_ICONONLY)?);
            let wic: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
            read(&wic, &wic.CreateBitmapFromHBITMAP(bitmap.0, HPALETTE::default(), WICBitmapUsePremultipliedAlpha)?)
        }
    };
    // Without an entry in the start menu it is only the name of a file.
    let file = || {
        let last = name.rsplit(['\\', '/']).next()?;
        let is = |n: &str| n.eq_ignore_ascii_case(last) || n.rsplit_once('.').is_some_and(|n| n.0.eq_ignore_ascii_case(last));
        let p = programs::running().into_iter().find(|p| is(&p.name))?;
        pixels(own(&programs::file(&programs::open(p.pid)?)?)?).ok()
    };
    if name.is_empty() { None } else { shown().ok().or_else(file) }
}

/// Deletes the picture in the end.
struct Bitmap(HBITMAP);
impl Drop for Bitmap { fn drop(&mut self) { unsafe { let _ = DeleteObject(self.0.into()); } } }

/// Destroys the icon in the end.
struct Icon(HICON);
impl Drop for Icon { fn drop(&mut self) { unsafe { let _ = DestroyIcon(self.0); } } }

fn own(file: &Path) -> Option<Icon> {
    let (mut path, name) = ([0u16; 260], HSTRING::from(file));
    path.get_mut(..name.len())?.copy_from_slice(&name);
    if name.len() == path.len() { return None }
    let mut icon = [HICON::default()];
    let n = unsafe { PrivateExtractIconsW(&path, 0, SIDE, SIDE, Some(&mut icon), None, 0) };
    (n == 1 && !icon[0].is_invalid()).then_some(Icon(icon[0]))
}

fn by_kind(file: &Path, what: FILE_FLAGS_AND_ATTRIBUTES) -> Option<Icon> {
    let mut i = SHFILEINFOW::default();
    unsafe {
        let found = SHGetFileInfoW(&HSTRING::from(file), what, Some(&mut i), size_of::<SHFILEINFOW>() as u32, SHGFI_SYSICONINDEX | SHGFI_USEFILEATTRIBUTES);
        if found == 0 { return None }
        SHGetImageList::<IImageList>(SHIL_EXTRALARGE as i32).ok()?.GetIcon(i.iIcon, ILD_TRANSPARENT.0).ok().map(Icon)
    }
}

fn pixels(icon: Icon) -> Result<Picture> {
    unsafe {
        let wic: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
        read(&wic, &wic.CreateBitmapFromHICON(icon.0)?)
    }
}

fn read(wic: &IWICImagingFactory, bitmap: &IWICBitmap) -> Result<Picture> {
    unsafe {
        let out = wic.CreateFormatConverter()?;
        out.Initialize(bitmap, &GUID_WICPixelFormat32bppPBGRA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom)?;
        let (mut w, mut h) = (0, 0);
        out.GetSize(&mut w, &mut h)?;
        let side = w.min(h);
        let mut pixels = vec![0; (side * side * 4) as usize];
        out.CopyPixels(&WICRect { X: 0, Y: 0, Width: side as i32, Height: side as i32 }, side * 4, &mut pixels)?;
        Ok(Picture::new(side, pixels))
    }
}
