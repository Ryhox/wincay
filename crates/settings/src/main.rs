#![cfg_attr(not(feature = "probe"), windows_subsystem = "windows")]
//! The settings app: every setting in one place, shown at once on the real thing.
mod access;
mod app;
mod autostart;
mod faces;
mod folder;
mod log;
mod model;
mod picture;
#[cfg(feature = "probe")]
mod probe;
mod release;
mod rows;
mod search;
mod sheet;
mod small;
mod spot;
mod theme;
mod ui;
mod welcome;

use journal::{Noted, Result, step};
use app::{App, LEAST};
use kit::store::Store;
use spot::Page;
use std::cell::RefCell;
use theme::Theme;
use windows::System::DispatcherQueueController;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::WinRT::*;
use windows::Win32::UI::Accessibility::UiaRootObjectId;
use windows::Win32::UI::Controls::{MARGINS, SetWindowThemeAttribute, WTA_NONCLIENT, WTA_OPTIONS, WTNCA_NODRAWICON, WTNCA_NOSYSMENU};
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::Input::KeyboardAndMouse::{TME_LEAVE, TRACKMOUSEEVENT, TrackMouseEvent};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::*;

const CLASS: PCWSTR = w!("Wincay.Settings");
/// Size of the content when the window opens, in DIP.
const SIZE: (f32, f32) = (1040.0, 700.0);

thread_local!(static APP: RefCell<Option<App>> = const { RefCell::new(None) });

fn with<T>(f: impl FnOnce(&mut App) -> T) -> Option<T> { APP.with(|a| a.try_borrow_mut().ok()?.as_mut().map(f)) }

fn scale(h: HWND) -> f32 { unsafe { GetDpiForWindow(h) as f32 / 96.0 } }

fn content(h: HWND) -> (f32, f32) {
    let mut r = RECT::default();
    unsafe { let _ = GetClientRect(h, &mut r); }
    (r.right as f32 / scale(h), r.bottom as f32 / scale(h))
}

/// Windows' own material behind the window, and a title bar in the right brightness.
fn dress(h: HWND, light: bool) {
    let set = |what, v: i32| unsafe { let _ = DwmSetWindowAttribute(h, what, (&raw const v).cast(), 4); };
    set(DWMWA_USE_IMMERSIVE_DARK_MODE, !light as i32);
    set(DWMWA_SYSTEMBACKDROP_TYPE, DWMSBT_MAINWINDOW.0);
    // No icon until the program has one of its own.
    let bare = WTA_OPTIONS { dwFlags: WTNCA_NODRAWICON | WTNCA_NOSYSMENU, dwMask: WTNCA_NODRAWICON | WTNCA_NOSYSMENU };
    unsafe {
        let _ = SetWindowThemeAttribute(h, WTA_NONCLIENT, (&raw const bare).cast(), size_of::<WTA_OPTIONS>() as u32);
        let _ = DwmExtendFrameIntoClientArea(h, &MARGINS { cxLeftWidth: -1, cxRightWidth: -1, cyTopHeight: -1, cyBottomHeight: -1 });
    }
}

fn outer(content: (f32, f32), dpi: u32) -> (i32, i32) {
    let s = dpi as f32 / 96.0;
    let mut r = RECT { left: 0, top: 0, right: (content.0 * s).round() as i32, bottom: (content.1 * s).round() as i32 };
    unsafe { let _ = AdjustWindowRectExForDpi(&mut r, WS_OVERLAPPEDWINDOW, false, WS_EX_NOREDIRECTIONBITMAP, dpi); }
    (r.right - r.left, r.bottom - r.top)
}

extern "system" fn window_proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match m {
        WM_DESTROY => { APP.set(None); unsafe { PostQuitMessage(0) }; return LRESULT(0) }
        WM_GETMINMAXINFO => {
            let (w, h) = outer(LEAST, unsafe { GetDpiForWindow(h) }.max(96));
            // Safe: Windows passes a valid MINMAXINFO with this message.
            unsafe { (*(l.0 as *mut MINMAXINFO)).ptMinTrackSize = POINT { x: w, y: h }; }
            return LRESULT(0)
        }
        WM_CTLCOLOREDIT => return kit::edit::colors(HDC(w.0 as _)),
        WM_SIZE if w.0 as u32 != SIZE_MINIMIZED => { with(|a| a.resize(content(h), scale(h))); }
        WM_DPICHANGED => {
            // Safe: Windows passes the rectangle it suggests.
            let r = unsafe { *(l.0 as *const RECT) };
            unsafe { let _ = SetWindowPos(h, None, r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOZORDER | SWP_NOACTIVATE); }
            with(|a| a.resize(content(h), scale(h)));
        }
        WM_MOUSEMOVE => {
            let mut t = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: h, dwHoverTime: 0 };
            unsafe { let _ = TrackMouseEvent(&mut t); }
            with(|a| a.message(m, w, l));
        }
        // The window has no menu, so Alt with a letter would only make a sound. Alt+Space still opens the window's own one.
        WM_SYSCHAR if w.0 != 0x20 => return LRESULT(0),
        _ => {
            if m == WM_GETOBJECT && l.0 as i32 == UiaRootObjectId { return access::answer(h, w, l) }
            match m { WM_LBUTTONDOWN => step("a click in the settings"), WM_KEYDOWN => step("a key in the settings"), _ => {} }
            let done = with(|a| a.message(m, w, l));
            if let Some(done) = done { done.noted("The settings window could not do what was asked"); }
            if m == WM_SETTINGCHANGE && let Some(light) = with(|a| a.light()) { dress(h, light); }
        }
    }
    // Only what comes from the user or from us can bring news.
    if matches!(m, WM_MOUSEFIRST..=WM_MOUSELAST | WM_KEYDOWN | WM_SYSKEYDOWN | WM_COMMAND | WM_APP..) { access::tell(h); }
    unsafe { DefWindowProcW(h, m, w, l) }
}

pub fn prepare_thread() -> Result<DispatcherQueueController> {
    unsafe {
        // So that screen readers are answered on this thread. Everything here belongs to it.
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;
        let program = GetModuleHandleW(None)?.into();
        // Number 1 is the icon of the program itself, for the title bar, the taskbar and Alt+Tab.
        let icon = LoadIconW(Some(program), PCWSTR(1 as _)).unwrap_or_default();
        RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(window_proc), hInstance: program, hIcon: icon, lpszClassName: CLASS, hCursor: LoadCursorW(None, IDC_ARROW)?, ..Default::default() });
        Ok(CreateDispatcherQueueController(DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_NONE })?)
    }
}

/// A window in the middle of the monitor with the mouse. It is not shown yet.
pub fn create(content: (f32, f32)) -> Result<HWND> {
    unsafe {
        let mut at = POINT::default();
        let _ = GetCursorPos(&mut at);
        let mut m = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        let _ = GetMonitorInfoW(MonitorFromPoint(at, MONITOR_DEFAULTTOPRIMARY), &mut m);
        let area = m.rcWork;
        // Created on that monitor first, so that Windows knows the right scale.
        let h = CreateWindowExW(WS_EX_NOREDIRECTIONBITMAP, CLASS, w!("Wincay"), WS_OVERLAPPEDWINDOW, area.left, area.top, 100, 100, None, None, Some(GetModuleHandleW(None)?.into()), None)?;
        let (w, tall) = outer(content, GetDpiForWindow(h));
        let (w, tall) = (w.min(area.right - area.left), tall.min(area.bottom - area.top));
        SetWindowPos(h, None, area.left + (area.right - area.left - w) / 2, area.top + (area.bottom - area.top - tall) / 2, w, tall, SWP_NOZORDER | SWP_NOACTIVATE)?;
        Ok(h)
    }
}

/// Fills the window with a page. None: the welcome screen or the overview.
pub fn fill(h: HWND, theme: Theme, store: Option<Store>, page: Option<Page>) -> Result<()> {
    let app = App::new(h, scale(h), content(h), theme, store, page)?;
    dress(h, app.light());
    APP.set(Some(app));
    Ok(())
}

/// For the uninstaller: takes back what Windows and Claude Code know about this copy. Another copy keeps its own.
fn leave() {
    let Some(home) = update::home() else { return };
    let (cards, hook) = (home.join(update::CARDS), home.join("claude-hook.exe"));
    unsafe { let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED); }
    if autostart::program().is_some_and(|p| p.as_os_str().eq_ignore_ascii_case(&cards)) { let _ = autostart::set(false, &cards); }
    // Windows asks for this one. Whoever says no keeps a rule for a program that is no longer there.
    phone::keep_out(&cards).noted("The way through the firewall for phones could not be closed again");
    if claude::connect::is_with(&hook) { let _ = claude::connect::set(None, &hook, &Store::new().file("claude-settings-backup.json")); }
}

fn main() -> Result<()> {
    update::answer_if_asked();
    if std::env::args().nth(1).as_deref() == Some("leave") { leave(); return Ok(()) }
    #[cfg(feature = "probe")]
    if let Some(r) = probe::run(&std::env::args().skip(1).collect::<Vec<_>>()) { return r }
    unsafe {
        if let Ok(h) = FindWindowW(CLASS, None) {
            if IsIconic(h).as_bool() { let _ = ShowWindow(h, SW_RESTORE); }
            let _ = SetForegroundWindow(h);
            return Ok(())
        }
        journal::open("Settings");
        journal::started(&["Started".into()]);
        let _queue = prepare_thread()?;
        let h = create(SIZE)?;
        // After an update the user is back where they clicked.
        let page = std::env::args().nth(1).filter(|a| a == "general").map(|_| Page::General);
        fill(h, Theme::read(), Some(Store::new()), page)?;
        let _ = ShowWindow(h, SW_SHOWNORMAL);
        let _ = SetForegroundWindow(h);
        let mut m = MSG::default();
        while GetMessageW(&mut m, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&m);
            DispatchMessageW(&m);
        }
    }
    Ok(())
}
