//! Finds Windows' taskbars and tells us when something about them changes.
//! We only look; nothing of Explorer is changed.
use kit::slot::{Bar, Pieces};
use kit::screens::{self, Monitor};
use kit::settings::Id;
use std::cell::{Cell, RefCell};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::{DWMWA_CLOAKED, DwmGetWindowAttribute};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::Accessibility::*;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::*;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Taskbar {
    pub hwnd: HWND,
    pub bar: Bar,
    pub monitor: Id,
    /// A full-screen app hides this taskbar. Explorer's own idea of that is not reliable: it keeps the
    /// taskbar in the background as long as NVIDIA's invisible overlay exists. So we look for ourselves.
    pub covered: bool,
}

pub fn all() -> Vec<Taskbar> {
    let mut list: Vec<Taskbar> = vec![];
    let monitors = screens::all();
    for class in [w!("Shell_TrayWnd"), w!("Shell_SecondaryTrayWnd")] {
        let mut after = None;
        while let Ok(h) = unsafe { FindWindowExW(None, after, class, None) } {
            after = Some(h);
            list.extend(read(h, &monitors));
        }
    }
    // Only the main taskbar has a window for what is beside the clock. On the others it is never wider.
    if let Some(tray) = list.iter().find_map(|t| Some((t.bar.right - t.bar.pieces.tray?) as f32 / t.bar.scale)) {
        for b in list.iter_mut().map(|t| &mut t.bar) { b.pieces.tray.get_or_insert(b.right - (tray * b.scale).ceil() as i32); }
    }
    list
}

fn rect(h: HWND) -> Option<RECT> {
    let mut r = RECT::default();
    unsafe { GetWindowRect(h, &mut r).ok().filter(|_| r.right > r.left).map(|_| r) }
}

fn child(of: HWND, class: PCWSTR) -> Option<HWND> { unsafe { FindWindowExW(Some(of), None, class, None).ok() } }

/// Windows from older Windows versions that Explorer still keeps in the right place, although nobody sees them.
fn start(bar: HWND) -> Option<HWND> { child(bar, w!("Start")) }
fn list(bar: HWND) -> Option<HWND> { child(bar, w!("ReBarWindow32")).and_then(|r| child(r, w!("MSTaskSwWClass"))).or_else(|| child(bar, w!("WorkerW"))) }
fn tray(bar: HWND) -> Option<HWND> { child(bar, w!("TrayNotifyWnd")) }

/// Begins where the first program begins, but is only about half as wide as all of them.
pub fn programs(bar: HWND) -> Option<RECT> { rect(list(bar)?) }

fn read(hwnd: HWND, monitors: &[Monitor]) -> Option<Taskbar> {
    unsafe {
        let r = rect(hwnd)?;
        // Asking these for their position is instant; asking Explorer through UI Automation can hang (MF-074).
        let start = start(hwnd).and_then(rect).map(|r| r.left);
        // Never too small, and at most one icon too large.
        let pieces = Pieces { before: None, icons: programs(hwnd).map(|r| r.left + 2 * (r.right - r.left)), tray: tray(hwnd).and_then(rect).map(|r| r.left) };
        let mut m = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        if !GetMonitorInfoW(MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST), &mut m).as_bool() { return None }
        let monitor = monitors.iter().find(|o| o.rect == m.rcMonitor)?.id;
        Some(Taskbar {
            hwnd,
            bar: Bar { left: r.left, top: r.top, right: r.right, bottom: r.bottom, start, pieces, scale: GetDpiForWindow(hwnd) as f32 / 96.0 },
            monitor,
            covered: covered(hwnd, &m.rcMonitor),
        })
    }
}

fn style(h: HWND) -> WINDOW_EX_STYLE { WINDOW_EX_STYLE(unsafe { GetWindowLongPtrW(h, GWL_EXSTYLE) } as u32) }

/// Is there a real window in front of the taskbar that fills the whole screen?
fn covered(bar: HWND, screen: &RECT) -> bool {
    unsafe {
        let mut next = GetTopWindow(None);
        while let Ok(h) = next {
            if h == bar { return false }
            if fills(h, screen) { return true }
            next = GetWindow(h, GW_HWNDNEXT);
        }
        false
    }
}

fn fills(h: HWND, screen: &RECT) -> bool {
    unsafe {
        if !IsWindowVisible(h).as_bool() || IsIconic(h).as_bool() { return false }
        let mut r = RECT::default();
        if GetWindowRect(h, &mut r).is_err() || r.left > screen.left || r.top > screen.top || r.right < screen.right || r.bottom < screen.bottom { return false }
        // Overlays lie over everything without being "the" full-screen app.
        let s = style(h);
        let has = |f: WINDOW_EX_STYLE| s.contains(f);
        let overlay = has(WS_EX_TRANSPARENT) || has(WS_EX_TOOLWINDOW) && has(WS_EX_NOACTIVATE) || has(WS_EX_TOPMOST) && !has(WS_EX_APPWINDOW) && (has(WS_EX_TOOLWINDOW) || has(WS_EX_LAYERED));
        let mut cloaked = 0u32;
        let _ = DwmGetWindowAttribute(h, DWMWA_CLOAKED, (&raw mut cloaked).cast(), 4);
        let mut name = [0u16; 16];
        let n = GetClassNameW(h, &mut name) as usize;
        let desktop = ["Progman", "WorkerW"].iter().any(|d| d.encode_utf16().eq(name[..n].iter().copied()));
        !overlay && cloaked == 0 && !desktop
    }
}

thread_local! {
    static NOTIFY: Cell<(HWND, u32)> = const { Cell::new((HWND(std::ptr::null_mut()), 0)) };
    /// The hook on the front window's thread, and whether that window fills its screen.
    static FRONT: Cell<(HWINEVENTHOOK, bool)> = const { Cell::new((HWINEVENTHOOK(std::ptr::null_mut()), false)) };
    static PENDING: Cell<bool> = const { Cell::new(false) };
    static WATCHED: RefCell<Vec<HWND>> = const { RefCell::new(vec![]) };
}

/// Window events for the taskbars only. They arrive on this thread's message loop.
pub struct Watch(Vec<HWINEVENTHOOK>);

impl Watch {
    pub fn start(bars: &[Taskbar], window: HWND, message: u32) -> Self {
        NOTIFY.set((window, message));
        PENDING.set(false);
        let mut windows = vec![];
        let mut threads = vec![];
        for b in bars {
            windows.push(b.hwnd);
            unsafe {
                windows.extend([start(b.hwnd), list(b.hwnd), tray(b.hwnd)].into_iter().flatten());
                let mut pid = 0;
                let id = (GetWindowThreadProcessId(b.hwnd, Some(&mut pid)), pid);
                if !threads.contains(&id) { threads.push(id); }
            }
        }
        WATCHED.set(windows);
        // Limited to the taskbar's own thread, so mouse and window movement elsewhere costs nothing (MF-006).
        let mut hooks: Vec<_> = threads.iter()
            .flat_map(|&(thread, pid)| [(EVENT_OBJECT_SHOW, EVENT_OBJECT_HIDE), (EVENT_OBJECT_LOCATIONCHANGE, EVENT_OBJECT_LOCATIONCHANGE)].map(|r| (r, pid, thread)))
            .map(|((from, to), pid, thread)| unsafe { SetWinEventHook(from, to, None, Some(on_event), pid, thread, WINEVENT_OUTOFCONTEXT) })
            .collect();
        hooks.push(unsafe { SetWinEventHook(EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND, None, Some(on_event), 0, 0, WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS) });
        follow_front();
        Self(hooks)
    }

    /// Call when the message has been handled, before reading the taskbars.
    pub fn handled(&self) { PENDING.set(false); }
}

impl Drop for Watch {
    fn drop(&mut self) {
        let (front, _) = FRONT.take();
        for h in self.0.iter().chain((!front.is_invalid()).then_some(&front)) { unsafe { let _ = UnhookWinEvent(*h); } }
    }
}

/// A video that leaves full screen stays the same window, so no other window comes to the front and only
/// its size changes. We listen for that on the front window's thread alone.
fn follow_front() {
    unsafe {
        let front = GetForegroundWindow();
        let mut pid = 0;
        let thread = GetWindowThreadProcessId(front, Some(&mut pid));
        let hook = if thread == 0 { HWINEVENTHOOK::default() } else { SetWinEventHook(EVENT_OBJECT_LOCATIONCHANGE, EVENT_OBJECT_LOCATIONCHANGE, None, Some(on_resize), pid, thread, WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS) };
        let (old, _) = FRONT.replace((hook, fills_its_screen(front)));
        if !old.is_invalid() { let _ = UnhookWinEvent(old); }
    }
}

fn fills_its_screen(h: HWND) -> bool {
    let mut m = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    unsafe { GetMonitorInfoW(MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST), &mut m).as_bool() && fills(h, &m.rcMonitor) }
}

unsafe extern "system" fn on_resize(_: HWINEVENTHOOK, event: u32, hwnd: HWND, object: i32, child: i32, _: u32, _: u32) {
    if object != OBJID_WINDOW.0 || child != 0 || hwnd != unsafe { GetForegroundWindow() } { return }
    let ((hook, before), now) = (FRONT.get(), fills_its_screen(hwnd));
    if now != before { FRONT.set((hook, now)); notify(event, hwnd); }
}

unsafe extern "system" fn on_event(_: HWINEVENTHOOK, event: u32, hwnd: HWND, object: i32, _: i32, _: u32, _: u32) {
    let ours = event == EVENT_SYSTEM_FOREGROUND || object == OBJID_WINDOW.0 && WATCHED.with_borrow(|w| w.contains(&hwnd));
    if event == EVENT_SYSTEM_FOREGROUND { follow_front(); }
    if ours { notify(event, hwnd); }
}

fn notify(event: u32, _from: HWND) {
    #[cfg(feature = "probe")]
    crate::probe::log_event(event, _from);
    if PENDING.replace(true) { return }
    let (window, message) = NOTIFY.get();
    unsafe { if PostMessageW(Some(window), message, WPARAM(event as usize), LPARAM(0)).is_err() { PENDING.set(false); } }
}

/// Puts a card into a taskbar as its child window, in front of what Explorer draws there. From then on the
/// two are one thing for Windows: the same layer, behind the same windows, moved and hidden together.
/// Weaker bonds are not enough: a card that follows events stays covered for up to 200 ms after a click on
/// the taskbar, and one that the taskbar only owns is still left behind for 15 ms now and then.
/// The price is that Windows links our input with Explorer's, see guard.rs.
pub fn attach(card: HWND, bar: HWND) {
    unsafe {
        if GetParent(card).ok() != Some(bar) { let _ = SetParent(card, Some(bar)); }
        if GetWindow(card, GW_HWNDFIRST).ok() != Some(card) { let _ = SetWindowPos(card, Some(HWND_TOP), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE); }
    }
}
