//! The window of a stack of cards: a part of one taskbar, exactly as large as what it shows.
use journal::{Noted, Result};
use crate::mouse::{Mouse, from_a_device, wheel};
use crate::taskbar::{self, Taskbar};
use kit::clock::Clock;
use crate::landing::{Drag, Landing};
use crate::stock;
use kit::downloads::{File, Shown};
use kit::exchange;
use kit::draw::Painter;
use kit::list::Item;
use kit::place::EDGE;
use kit::settings::{Form, Settings};
use kit::shell::HEIGHT;
use kit::slot::Slot;
use kit::song::Song;
use kit::stack::{Act, Pointer, Stack, TIMERS, Which};
use kit::timers::Timers;
use kit::words::View;
use std::rc::Rc;
use windows::UI::Composition::ContainerVisual;
use windows::UI::Composition::Desktop::DesktopWindowTarget;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::{CreateRectRgn, SetWindowRgn};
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
    /// Where it may be, and how wide.
    form: Form,
    _target: DesktopWindowTarget,
    root: ContainerVisual,
    /// From where to where the window can be seen and clicked, and its height, in pixels. No width: hidden.
    size: (i32, i32, i32),
    mouse: Mouse,
    /// Only while the phone card is one of them: files can be dropped here, and so many are being held over it.
    landing: Option<Landing<File>>,
    over: Option<usize>,
}

impl Card {
    pub fn new(paint: Rc<Painter>, settings: &Settings, light: bool, taskbar: Taskbar, main: bool, chosen: Option<Which>) -> Result<Self> {
        let hwnd = unsafe {
            // Only the pictures of probe.rs are taken without a taskbar around the card.
            let (kind, parent) = if taskbar.hwnd.is_invalid() { (WS_POPUP, None) } else { (WS_CHILD, Some(taskbar.hwnd)) };
            CreateWindowExW(WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_NOPARENTNOTIFY, CLASS, w!("Wincay cards"), kind,
                0, 0, 1, 1, parent, None, Some(GetModuleHandleW(None)?.into()), None)?
        };
        let target = unsafe { paint.c.cast::<ICompositorDesktopInterop>()?.CreateDesktopWindowTarget(hwnd, false)? };
        let root = paint.c.CreateContainerVisual()?;
        target.SetRoot(&root)?;
        let mut stack = Stack::new(paint, Timers { window: hwnd, first: 1 }, settings, light, taskbar.bar.scale)?;
        stack.set_monitor(main, chosen);
        root.Children()?.InsertAtTop(&stack.visual)?;
        let mut card = Self { hwnd, taskbar, stack, form: settings.form.clone(), _target: target, root, size: (0, 0, 0), mouse: Mouse::default(), landing: None, over: None };
        if !taskbar.hwnd.is_invalid() { taskbar::attach(hwnd, taskbar.hwnd); }
        card.settle_in(false)?;
        Ok(card)
    }

    /// The taskbar changed, or the cards move to the taskbar of another monitor. They stay the same ones, so the
    /// song, the scrolling text and everything else just go on. For `main` and `chosen` see `Stack::set_monitor`.
    pub fn follow(&mut self, t: Taskbar, main: bool, chosen: Option<Which>) -> Result<()> {
        let moved = t.hwnd != self.taskbar.hwnd;
        self.stack.set_monitor(main, chosen.filter(|_| moved));
        self.taskbar = t;
        if moved { taskbar::attach(self.hwnd, t.hwnd); }
        self.settle_in(moved)
    }

    /// Fits the cards into their taskbar.
    fn settle_in(&mut self, soft: bool) -> Result<()> {
        let b = self.taskbar.bar;
        self.root.SetScale(Vector3 { x: b.scale, y: b.scale, z: 1.0 })?;
        // Sideways the cards move by themselves.
        self.root.SetOffset(Vector3 { x: 0.0, y: self.top() * b.scale, z: 0.0 })?;
        let slot = if self.taskbar.covered { None } else { Slot::on(&b, self.form.side_on(self.taskbar.monitor)) };
        self.stack.set_place(slot.unwrap_or(Slot::NONE), self.form.width, b.scale, soft)?;
        self.fit()
    }

    /// Between the upper edge of the taskbar and the cards, in DIP.
    fn top(&self) -> f32 { let b = self.taskbar.bar; ((b.bottom - b.top) as f32 / b.scale - HEIGHT) / 2.0 }

    pub fn set_cards(&mut self, on: &[Which]) -> Result<()> { self.stack.set_cards(on)?; self.fit() }

    pub fn set_style(&mut self, settings: &Settings, light: bool) -> Result<()> {
        self.form.clone_from(&settings.form);
        self.stack.set_style(settings, light)?;
        self.settle_in(false)
    }

    pub fn set_song(&mut self, song: Option<Song>) -> Result<()> { self.stack.set_song(song)?; self.fit() }

    pub fn set_view(&mut self, view: View) -> Result<()> { self.stack.set_view(view)?; self.fit() }

    pub fn set_clock(&mut self, clock: &Clock) -> Result<()> { self.stack.set_clock(clock, None)?; self.fit() }

    pub fn set_downloads(&mut self, s: &Shown) -> Result<()> { self.stack.set_downloads(s)?; self.fit() }

    pub fn set_phone(&mut self, s: &exchange::Shown) -> Result<()> { self.stack.set_phone(&if self.over.is_some() { s.clone().with(self.over) } else { s.clone() })?; self.fit() }

    /// Whether files can be dropped here. `tell` is called whenever there is something new for `listen`.
    pub fn take_files(&mut self, on: bool, tell: impl Fn() + Send + Sync + 'static) {
        if on == self.landing.is_some() { return }
        self.over = None;
        self.landing = if on { Landing::new(self.hwnd, stock::read, tell).noted("Files for a phone cannot be dropped on the cards") } else { None };
    }

    /// Takes nothing for now, because the files come from here.
    pub fn close(&self, on: bool) { if let Some(l) = &self.landing { l.close(on); } }

    /// Looks what the user does with files of other programs. Some: they have dropped these here.
    pub fn listen(&mut self) -> Option<Vec<File>> {
        let drag = self.landing.as_ref().map_or(Drag::None, Landing::drag);
        self.over = if let Drag::Over(n) = drag { Some(n) } else { None };
        if let Drag::Dropped(files) = drag { Some(files) } else { None }
    }

    /// See `Stack::given`.
    pub fn given(&mut self) -> Result<()> { self.stack.given()?; self.fit() }

    /// What the cards behind the front one have to tell, in words.
    pub fn told(&self) -> Vec<Item> { self.stack.told() }
    /// Brings the card the sign speaks of to the front.
    pub fn fetch(&mut self, w: Which) -> Result<()> { self.stack.fetch(w)?; self.fit() }
    /// Left and right end of the front card on the screen, in pixels.
    pub fn ends(&self) -> (i32, i32) { let (b, x) = (self.taskbar.bar, self.stack.x()); let at = |x: f32| b.left + (x * b.scale).round() as i32; (at(x), at(x + self.stack.wide())) }

    /// Where a part of the cards is on the screen, in pixels, and the scale there.
    pub fn on_screen(&self, [x, y, w, h]: [f32; 4]) -> (RECT, f32) {
        let b = self.taskbar.bar;
        let at = |o: i32, v: f32| o + (v * b.scale).round() as i32;
        let (x, y) = (x + self.stack.x(), y + self.top());
        (RECT { left: at(b.left, x), top: at(b.top, y), right: at(b.left, x + w), bottom: at(b.top, y + h) }, b.scale)
    }

    /// The mouse belongs to another window now, so this one may hear nothing more of it.
    pub fn lose_mouse(&mut self) { self.mouse = Mouse::default(); }

    /// See `Stack::put_back`. `click`: the user only pressed for a long time, here on the screen.
    pub fn put_back(&mut self, w: Which, click: Option<POINT>) -> Result<Option<Act>> {
        self.stack.put_back(w)?;
        let mut act = None;
        if let Some(p) = click {
            let (b, top) = (self.taskbar.bar, self.top());
            let (x, y) = ((p.x - b.left) as f32 / b.scale - self.stack.x(), (p.y - b.top) as f32 / b.scale - top);
            self.stack.pointer(Pointer::Down(x, y))?;
            act = self.stack.pointer(Pointer::Up(x, y))?;
            // The next movement tells us whether the mouse is still here.
            self.stack.pointer(Pointer::Leave)?;
        }
        self.fit()?;
        Ok(act)
    }

    /// See `Stack::hold`.
    pub fn hold(&mut self, on: bool) -> Result<()> { self.stack.hold(on)?; self.fit() }

    pub fn front(&self) -> Which { self.stack.front() }
    /// The user has seen what is on this card, or has just asked for it.
    pub fn has_shown(&self, w: Which) -> bool { self.stack.is_known(w) || self.front() == w && self.chosen() == w }
    /// See `Stack::chosen`.
    pub fn chosen(&self) -> Which { self.stack.chosen() }

    /// The window ends where the cards end, so it never swallows clicks beside them (MF-079). It always begins at the end of the
    /// taskbar, because a window that moves together with its content trembles. Where the cards begin further to the right, a
    /// region leaves out what is before them. Right at the edge of the screen a click hits the card as well.
    /// It changes size once per change, not per frame; the visible motion happens inside.
    fn fit(&mut self) -> Result<()> {
        let b = self.taskbar.bar;
        let size = self.stack.span().map_or((0, 0, 0), |(from, to)| (if from <= EDGE { 0 } else { (from * b.scale).floor() as i32 }, (to * b.scale).ceil() as i32, b.bottom - b.top));
        if size == self.size { return Ok(()) }
        let was = std::mem::replace(&mut self.size, size);
        unsafe {
            if size.1 == 0 { let _ = ShowWindow(self.hwnd, SW_HIDE); return Ok(()) }
            // From here on Windows owns the region.
            if size.0 != 0 { SetWindowRgn(self.hwnd, Some(CreateRectRgn(size.0, 0, size.1, size.2)), false); } else if was.0 != 0 { SetWindowRgn(self.hwnd, None, false); }
            SetWindowPos(self.hwnd, None, 0, 0, size.1, size.2, SWP_NOACTIVATE | SWP_NOZORDER | SWP_NOOWNERZORDER | SWP_NOREDRAW)?;
            if was.1 == 0 { let _ = ShowWindow(self.hwnd, SW_SHOWNOACTIVATE); }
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
            _ => match self.mouse.read(self.hwnd, m, l, scale, (self.stack.x(), top)) { Some(p) => self.stack.pointer(p)?, None => return Ok(None) },
        };
        if m == WM_LBUTTONUP { unsafe { let _ = ReleaseCapture(); } }
        self.fit()?;
        Ok(act)
    }
}

impl Drop for Card {
    fn drop(&mut self) { self.landing = None; unsafe { let _ = DestroyWindow(self.hwnd); } }
}
