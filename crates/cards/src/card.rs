//! The window of a stack of cards: a part of one taskbar, exactly as large as what it shows.
use crate::mouse::{Mouse, from_a_device, wheel};
use crate::taskbar::{self, Taskbar};
use kit::draw::Painter;
use kit::place::{self, EDGE};
use kit::settings::Settings;
use kit::shell::HEIGHT;
use kit::song::Song;
use kit::stack::{Act, Stack, TIMERS};
use kit::timers::Timers;
use kit::words::View;
use std::rc::Rc;
use windows::UI::Composition::ContainerVisual;
use windows::UI::Composition::Desktop::DesktopWindowTarget;
use windows::Win32::Foundation::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::WinRT::Composition::ICompositorDesktopInterop;
use windows::Win32::UI::Input::KeyboardAndMouse::ReleaseCapture;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::*;
use windows_numerics::Vector3;

pub const CLASS: PCWSTR = w!("Wincay.Card");

pub struct Card {
    pub hwnd: HWND,
    pub taskbar: Taskbar,
    stack: Stack,
    /// The widest the settings allow.
    most: f32,
    _target: DesktopWindowTarget,
    root: ContainerVisual,
    /// Width and height of the window in pixels. No width: hidden.
    size: (i32, i32),
    mouse: Mouse,
}

impl Card {
    pub fn new(paint: Rc<Painter>, settings: &Settings, light: bool, taskbar: Taskbar) -> Result<Self> {
        let hwnd = unsafe {
            // Only the pictures of probe.rs are taken without a taskbar around the card.
            let (kind, parent) = if taskbar.hwnd.is_invalid() { (WS_POPUP, None) } else { (WS_CHILD, Some(taskbar.hwnd)) };
            CreateWindowExW(WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_NOPARENTNOTIFY, CLASS, w!("Wincay cards"), kind,
                0, 0, 1, 1, parent, None, Some(GetModuleHandleW(None)?.into()), None)?
        };
        let target = unsafe { paint.c.cast::<ICompositorDesktopInterop>()?.CreateDesktopWindowTarget(hwnd, false)? };
        let root = paint.c.CreateContainerVisual()?;
        target.SetRoot(&root)?;
        let stack = Stack::new(paint, Timers { window: hwnd, first: 1 }, settings, light, taskbar.bar.scale)?;
        root.Children()?.InsertAtTop(&stack.visual)?;
        let mut card = Self { hwnd, taskbar, stack, most: settings.form.width, _target: target, root, size: (0, 0), mouse: Mouse::default() };
        if !taskbar.hwnd.is_invalid() { taskbar::attach(hwnd, taskbar.hwnd); }
        card.settle_in(false)?;
        Ok(card)
    }

    /// The taskbar changed, or the cards move to the taskbar of another monitor. They stay the same ones, so the
    /// song, the scrolling text and everything else just go on.
    pub fn follow(&mut self, t: Taskbar) -> Result<()> {
        let moved = t.hwnd != self.taskbar.hwnd;
        self.taskbar = t;
        if moved { taskbar::attach(self.hwnd, t.hwnd); }
        self.settle_in(moved)
    }

    /// Fits the cards into their taskbar.
    fn settle_in(&mut self, soft: bool) -> Result<()> {
        let b = self.taskbar.bar;
        self.root.SetScale(Vector3 { x: b.scale, y: b.scale, z: 1.0 })?;
        self.stack.visual.SetOffset(Vector3 { x: 0.0, y: self.top(), z: 0.0 })?;
        let room = if self.taskbar.covered { 0.0 } else { place::room(&b, self.most) };
        self.stack.set_place(room, b.scale, soft)?;
        self.fit()
    }

    /// Between the upper edge of the taskbar and the cards, in DIP.
    fn top(&self) -> f32 { let b = self.taskbar.bar; ((b.bottom - b.top) as f32 / b.scale - HEIGHT) / 2.0 }

    pub fn set_cards(&mut self, music: bool, claude: bool) -> Result<()> { self.stack.set_cards(music, claude)?; self.fit() }

    pub fn set_style(&mut self, settings: &Settings, light: bool) -> Result<()> {
        self.most = settings.form.width;
        self.stack.set_style(settings, light)?;
        self.settle_in(false)
    }

    pub fn set_song(&mut self, song: Option<Song>) -> Result<()> { self.stack.set_song(song)?; self.fit() }

    pub fn set_view(&mut self, view: View) -> Result<()> { self.stack.set_view(view)?; self.fit() }

    /// The window is exactly as wide as the cards, so it never swallows clicks beside them (MF-079).
    /// It changes size once per change, not per frame; the visible motion happens inside.
    fn fit(&mut self) -> Result<()> {
        let b = self.taskbar.bar;
        let size = ((self.stack.extent() * b.scale).ceil() as i32, b.bottom - b.top);
        if size == self.size { return Ok(()) }
        let was = std::mem::replace(&mut self.size, size);
        unsafe {
            if size.0 == 0 { let _ = ShowWindow(self.hwnd, SW_HIDE); return Ok(()) }
            SetWindowPos(self.hwnd, None, (EDGE * b.scale).round() as i32, 0, size.0, size.1, SWP_NOACTIVATE | SWP_NOZORDER | SWP_NOOWNERZORDER | SWP_NOREDRAW)?;
            if was.0 == 0 { let _ = ShowWindow(self.hwnd, SW_SHOWNOACTIVATE); }
        }
        Ok(())
    }

    /// Handles a window message. Returns what the cards want to have done, if anything.
    pub fn message(&mut self, m: u32, w: WPARAM, l: LPARAM) -> Result<Option<Act>> {
        // No program may press Allow for the user.
        if matches!(m, WM_LBUTTONDOWN | WM_LBUTTONUP) && self.stack.asks() && !from_a_device() { return Ok(None) }
        let (scale, top) = (self.taskbar.bar.scale, self.top());
        let act = match m {
            WM_TIMER if (1..=TIMERS).contains(&w.0) => self.stack.timer(w.0 - 1)?,
            WM_MOUSEWHEEL => self.stack.wheel(wheel(w))?,
            _ => match self.mouse.read(self.hwnd, m, l, scale, top) { Some(p) => self.stack.pointer(p)?, None => return Ok(None) },
        };
        if m == WM_LBUTTONUP { unsafe { let _ = ReleaseCapture(); } }
        self.fit()?;
        Ok(act)
    }
}

impl Drop for Card {
    fn drop(&mut self) { unsafe { let _ = DestroyWindow(self.hwnd); } }
}
