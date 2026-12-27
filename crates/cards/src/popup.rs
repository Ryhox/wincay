//! The window of the overview above the Claude card. It is there only while it is open, and closes as soon as the
//! user clicks somewhere else.
use crate::mouse::{Mouse, from_a_device, wheel};
use kit::draw::Painter;
use kit::overview::{Overview, WIDE};
use kit::place::Bar;
use kit::settings::Settings;
use kit::stack::Act;
use kit::timers::Timers;
use kit::words::All;
use std::rc::Rc;
use windows::UI::Composition::ContainerVisual;
use windows::UI::Composition::Desktop::DesktopWindowTarget;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromPoint};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::WinRT::Composition::ICompositorDesktopInterop;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::*;
use windows_numerics::Vector3;

pub const CLASS: PCWSTR = w!("Wincay.Overview");
/// Between the overview and the taskbar, and to the other edges of the monitor.
const AWAY: f32 = 8.0;
/// Until it has faded out.
const GONE: usize = 1;
const FIRST: usize = 2;

pub struct Popup {
    pub hwnd: HWND,
    overview: Overview,
    /// Left and lower edge in pixels.
    at: (i32, i32),
    scale: f32,
    mouse: Mouse,
    /// It is fading out.
    pub leaving: bool,
    _target: DesktopWindowTarget,
    _root: ContainerVisual,
}

/// What a message to the overview leads to.
pub enum Next { Do(Act), Close, Gone, Nothing }

impl Popup {
    /// `left`: of the card, in pixels.
    pub fn new(paint: Rc<Painter>, settings: &Settings, light: bool, left: i32, bar: &Bar, all: All, asking: bool) -> Result<Self> {
        let hwnd = unsafe { CreateWindowExW(WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOOLWINDOW | WS_EX_TOPMOST, CLASS, w!("Claude overview"), WS_POPUP, 0, 0, 1, 1, None, None, Some(GetModuleHandleW(None)?.into()), None)? };
        let target = unsafe { paint.c.cast::<ICompositorDesktopInterop>()?.CreateDesktopWindowTarget(hwnd, true)? };
        let root = paint.c.CreateContainerVisual()?;
        root.SetScale(Vector3 { x: bar.scale, y: bar.scale, z: 1.0 })?;
        target.SetRoot(&root)?;
        let away = (AWAY * bar.scale) as i32;
        let screen = unsafe { let mut i = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() }; let _ = GetMonitorInfoW(MonitorFromPoint(POINT { x: left, y: bar.top }, MONITOR_DEFAULTTONEAREST), &mut i); i.rcMonitor };
        let at = (left.min(screen.right - (WIDE * bar.scale) as i32 - away).max(screen.left + away), bar.top - away);
        let most = (at.1 - screen.top - away) as f32 / bar.scale;
        let overview = Overview::new(paint, Timers { window: hwnd, first: FIRST }, settings, light, bar.scale, most.min(640.0))?;
        root.Children()?.InsertAtTop(&overview.visual)?;
        let mut p = Self { hwnd, overview, at, scale: bar.scale, mouse: Mouse::default(), leaving: false, _target: target, _root: root };
        p.show(all, asking)?;
        Ok(p)
    }

    /// Takes the keyboard too, so that Esc and a click somewhere else close it.
    pub fn arrive(&self) -> Result<()> {
        self.overview.open()?;
        unsafe { let _ = ShowWindow(self.hwnd, SW_SHOWNOACTIVATE); let _ = SetForegroundWindow(self.hwnd); }
        Ok(())
    }

    /// The lower edge stays where it is when the overview gets higher or lower.
    pub fn show(&mut self, all: All, asking: bool) -> Result<()> {
        self.overview.set(all, asking)?;
        let (w, h) = ((WIDE * self.scale).ceil() as i32, (self.overview.height() * self.scale).ceil() as i32);
        unsafe { SetWindowPos(self.hwnd, None, self.at.0, self.at.1 - h, w, h, SWP_NOACTIVATE | SWP_NOZORDER | SWP_NOREDRAW) }
    }

    pub fn close(&mut self) -> Result<()> {
        if std::mem::replace(&mut self.leaving, true) { return Ok(()) }
        unsafe { SetTimer(Some(self.hwnd), GONE, 160, None); }
        self.overview.close()
    }

    pub fn fits(&self, s: &Settings, light: bool) -> bool { self.overview.is_for(s, light) }

    pub fn message(&mut self, m: u32, w: WPARAM, l: LPARAM) -> Result<Next> {
        match m {
            WM_TIMER if w.0 == GONE => return Ok(Next::Gone),
            WM_ACTIVATE if w.0 as u32 & 0xffff == WA_INACTIVE => return Ok(Next::Close),
            WM_KEYDOWN if w.0 as u16 == VK_ESCAPE.0 => return Ok(Next::Close),
            _ if self.leaving => return Ok(Next::Nothing),
            // No program may press Allow for the user.
            WM_LBUTTONDOWN | WM_LBUTTONUP if self.overview.asks() && !from_a_device() => return Ok(Next::Nothing),
            WM_MOUSEWHEEL => { self.overview.wheel(wheel(w))?; return Ok(Next::Nothing) }
            _ => {}
        }
        let act = if m == WM_TIMER { self.overview.timer(w.0 - FIRST)? } else if let Some(p) = self.mouse.read(self.hwnd, m, l, self.scale, 0.0) { self.overview.pointer(p)? } else { None };
        if m == WM_LBUTTONUP { unsafe { let _ = ReleaseCapture(); } }
        Ok(act.map_or(Next::Nothing, Next::Do))
    }
}

impl Drop for Popup { fn drop(&mut self) { unsafe { let _ = DestroyWindow(self.hwnd); } } }
