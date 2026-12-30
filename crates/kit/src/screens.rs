//! The monitors that are connected, and how to recognise one again after it was unplugged.
use journal::Part;
use crate::settings::Id;
use windows::Win32::Devices::Display::*;
use windows::Win32::Foundation::{ERROR_SUCCESS, LPARAM, RECT};
use windows::Win32::Graphics::Gdi::*;
use windows::core::*;

#[derive(Clone, Debug, PartialEq)]
pub struct Monitor {
    pub id: Id,
    /// Windows' number for it.
    pub number: u32,
    /// The maker's name, for example "LG ULTRAGEAR". Can be empty.
    pub name: String,
    pub rect: RECT,
    pub main: bool,
}

fn text(w: &[u16]) -> String { String::from_utf16_lossy(&w[..w.iter().position(|&c| c == 0).unwrap_or(w.len())]) }

/// Windows' name for the output, such as "\\.\DISPLAY1", with what is connected to it.
fn connected() -> Vec<(String, String, String)> {
    unsafe {
        let (mut paths, mut modes) = (0, 0);
        if GetDisplayConfigBufferSizes(QDC_ONLY_ACTIVE_PATHS, &mut paths, &mut modes) != ERROR_SUCCESS { return vec![] }
        let (mut p, mut m) = (vec![DISPLAYCONFIG_PATH_INFO::default(); paths as usize], vec![DISPLAYCONFIG_MODE_INFO::default(); modes as usize]);
        if QueryDisplayConfig(QDC_ONLY_ACTIVE_PATHS, &mut paths, p.as_mut_ptr(), &mut modes, m.as_mut_ptr(), None) != ERROR_SUCCESS { return vec![] }
        p[..paths as usize].iter().filter_map(|p| {
            let header = |kind, size: usize, adapter, id| DISPLAYCONFIG_DEVICE_INFO_HEADER { r#type: kind, size: size as u32, adapterId: adapter, id };
            let mut from = DISPLAYCONFIG_SOURCE_DEVICE_NAME { header: header(DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME, size_of::<DISPLAYCONFIG_SOURCE_DEVICE_NAME>(), p.sourceInfo.adapterId, p.sourceInfo.id), ..Default::default() };
            let mut to = DISPLAYCONFIG_TARGET_DEVICE_NAME { header: header(DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_NAME, size_of::<DISPLAYCONFIG_TARGET_DEVICE_NAME>(), p.targetInfo.adapterId, p.targetInfo.id), ..Default::default() };
            (DisplayConfigGetDeviceInfo(&mut from.header) == 0 && DisplayConfigGetDeviceInfo(&mut to.header) == 0)
                .then(|| (text(&from.viewGdiDeviceName), text(&to.monitorDevicePath), text(&to.monitorFriendlyDeviceName)))
        }).collect()
    }
}

/// From left to right.
pub fn all() -> Vec<Monitor> {
    unsafe extern "system" fn each(m: HMONITOR, _: HDC, _: *mut RECT, list: LPARAM) -> BOOL {
        unsafe { (*(list.0 as *mut Vec<HMONITOR>)).push(m); }
        true.into()
    }
    let mut handles: Vec<HMONITOR> = vec![];
    unsafe { let _ = EnumDisplayMonitors(None, None, Some(each), LPARAM(&raw mut handles as isize)); }
    let names = connected();
    let mut list: Vec<_> = handles.into_iter().filter_map(|h| read(h, &names)).collect();
    list.sort_by_key(|m| (m.rect.left, m.rect.top));
    list
}

/// "1920 x 1080 (main), 1080 x 1920", for the log.
pub fn words(all: &[Monitor]) -> Vec<Part> {
    let one = |(i, m): (usize, &Monitor)| [Part::Text(if i > 0 { ", " } else { "" }), Part::Size(m.rect.right - m.rect.left, m.rect.bottom - m.rect.top), Part::Text(if m.main { " (main)" } else { "" })];
    all.iter().enumerate().flat_map(one).collect()
}

fn read(h: HMONITOR, names: &[(String, String, String)]) -> Option<Monitor> {
    let mut i = MONITORINFOEXW::default();
    i.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
    if !unsafe { GetMonitorInfoW(h, (&raw mut i).cast()).as_bool() } { return None }
    let output = text(&i.szDevice);
    let number = output.chars().filter(char::is_ascii_digit).collect::<String>().parse().unwrap_or(0);
    let (path, name) = names.iter().find(|n| n.0 == output).map_or((output.clone(), String::new()), |n| (n.1.clone(), n.2.clone()));
    // MONITORINFOF_PRIMARY
    Some(Monitor { id: Id::of(&path), number, name, rect: i.monitorInfo.rcMonitor, main: i.monitorInfo.dwFlags & 1 != 0 })
}
