//! The window above a card: the small music player, the overview of Claude, the timer, the downloads, everything about phones, or the
//! list of all cards that have something to say. It is there only while it is open, and closes as soon as the user clicks somewhere else.
use journal::Result;
use crate::mouse::{Mouse, from_a_device, wheel};
use kit::choice::Choice;
use kit::clock::Clock;
use kit::deck::Deck;
use kit::downloads::Downloads;
use kit::draw::Painter;
use kit::edit::M_KEY;
use kit::exchange::{Exchange, Side};
use kit::list::Item;
use kit::mailbox::Mailbox;
use kit::overview::Overview;
use kit::panel::Panel;
use kit::recent::Recent;
use kit::settings::Settings;
use kit::slot::Bar;
use kit::song::Song;
use kit::stack::{Act, Which};
use kit::starter::Starter;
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
/// Between the window and the taskbar, and to the other edges of the monitor.
const AWAY: f32 = 8.0;
/// Until it has faded out.
const GONE: usize = 1;
const FIRST: usize = 2;

enum Inside { Music(Box<Deck>), Claude(Box<Overview>), Timer(Box<Starter>), Downloads(Box<Recent>), Phone(Box<Mailbox>), Choice(Box<Choice>) }

/// What it opens with.
pub enum With<'a> { Music(&'a Song), Claude(All, bool), Timer(&'a Clock), Downloads(&'a Downloads), Phone(&'a Exchange, Side, Option<String>), Choice(&'a [Item]) }

pub struct Popup {
    pub hwnd: HWND,
    inside: Inside,
    /// Left and lower edge in pixels.
    at: (i32, i32),
    scale: f32,
    mouse: Mouse,
    /// It is fading out.
    pub leaving: bool,
    _target: DesktopWindowTarget,
    _root: ContainerVisual,
}

/// What a message to the window leads to.
pub enum Next { Do(Act), Close, Gone, Nothing }

impl Popup {
    /// `left`: of the card, in pixels.
    pub fn new(paint: Rc<Painter>, settings: &Settings, light: bool, left: i32, bar: &Bar, with: With) -> Result<Self> {
        let (wide, name) = match with { With::Music(_) => (kit::deck::WIDE, w!("Music player")), With::Claude(..) => (kit::overview::WIDE, w!("Claude overview")), With::Timer(_) => (kit::starter::WIDE, w!("Timer")), With::Downloads(_) => (kit::recent::WIDE, w!("Downloads")), With::Phone(..) => (kit::mailbox::WIDE, w!("Phone")), With::Choice(_) => (kit::choice::WIDE, w!("Cards with news")) };
        let hwnd = unsafe { CreateWindowExW(WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOOLWINDOW | WS_EX_TOPMOST, CLASS, name, WS_POPUP, 0, 0, 1, 1, None, None, Some(GetModuleHandleW(None)?.into()), None)? };
        // Not topmost, because Windows' own text field has to lie above it.
        let target = unsafe { paint.c.cast::<ICompositorDesktopInterop>()?.CreateDesktopWindowTarget(hwnd, false)? };
        let root = paint.c.CreateContainerVisual()?;
        root.SetScale(Vector3 { x: bar.scale, y: bar.scale, z: 1.0 })?;
        target.SetRoot(&root)?;
        let away = (AWAY * bar.scale) as i32;
        let screen = unsafe { let mut i = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() }; let _ = GetMonitorInfoW(MonitorFromPoint(POINT { x: left, y: bar.top }, MONITOR_DEFAULTTONEAREST), &mut i); i.rcMonitor };
        let at = (left.min(screen.right - (wide * bar.scale) as i32 - away).max(screen.left + away), bar.top - away);
        let most = ((at.1 - screen.top - away) as f32 / bar.scale).min(640.0);
        let timers = Timers { window: hwnd, first: FIRST };
        let inside = match with {
            With::Music(song) => Inside::Music(Box::new(Deck::new(paint, timers, settings, light, bar.scale, song)?)),
            With::Claude(all, asking) => { let mut o = Overview::new(paint, timers, settings, light, bar.scale, most)?; o.set(all, asking)?; Inside::Claude(Box::new(o)) }
            With::Timer(clock) => Inside::Timer(Box::new(Starter::new(paint, timers, settings, light, bar.scale, clock)?)),
            With::Downloads(d) => { let mut r = Recent::new(paint, settings, light, bar.scale, most)?; r.set(d.all(), d.loads())?; Inside::Downloads(Box::new(r)) }
            With::Phone(all, side, code) => Inside::Phone(Box::new(Mailbox::new(paint, settings, light, bar.scale, most, (all, side, code.as_deref()))?)),
            With::Choice(all) => Inside::Choice(Box::new(Choice::new(paint, settings, light, bar.scale, all)?)),
        };
        let p = Self { hwnd, inside, at, scale: bar.scale, mouse: Mouse::default(), leaving: false, _target: target, _root: root };
        p._root.Children()?.InsertAtTop(&p.panel().visual)?;
        p.fit()?;
        Ok(p)
    }

    /// Takes the keyboard too, so that Esc and a click somewhere else close it.
    pub fn arrive(&mut self) -> Result<()> {
        self.panel().open()?;
        unsafe { let _ = ShowWindow(self.hwnd, SW_SHOWNOACTIVATE); let _ = SetForegroundWindow(self.hwnd); }
        if let Inside::Timer(s) = &mut self.inside { s.arrive()?; }
        Ok(())
    }

    /// The card it belongs to. None: it is about all of them.
    pub fn of(&self) -> Option<Which> { match self.inside { Inside::Music(_) => Some(Which::Music), Inside::Claude(_) => Some(Which::Claude), Inside::Timer(_) => Some(Which::Timer), Inside::Downloads(_) => Some(Which::Downloads), Inside::Phone(_) => Some(Which::Phone), Inside::Choice(_) => None } }
    fn panel(&self) -> &Panel { match &self.inside { Inside::Music(d) => &d.panel, Inside::Claude(o) => &o.panel, Inside::Timer(s) => &s.panel, Inside::Downloads(r) => &r.panel, Inside::Phone(m) => &m.panel, Inside::Choice(c) => &c.panel } }

    pub fn show(&mut self, all: All, asking: bool) -> Result<()> { if let Inside::Claude(o) = &mut self.inside { o.set(all, asking)?; } self.fit() }
    pub fn set_song(&mut self, s: &Song) -> Result<()> { if let Inside::Music(d) = &mut self.inside { d.set_song(s)?; } self.fit() }
    pub fn set_clock(&mut self, clock: &Clock) -> Result<()> { if let Inside::Timer(s) = &mut self.inside { s.set_clock(clock)?; } self.fit() }

    pub fn set_downloads(&mut self, d: &Downloads) -> Result<()> { if let Inside::Downloads(r) = &mut self.inside { r.set(d.all(), d.loads())?; } self.fit() }

    pub fn set_phone(&mut self, all: &Exchange, side: Side, code: Option<&str>) -> Result<()> { if let Inside::Phone(m) = &mut self.inside { m.set(all, side, code)?; } self.fit() }

    pub fn set_choice(&mut self, all: &[Item]) -> Result<()> { if let Inside::Choice(c) = &mut self.inside { c.set(all)?; } self.fit() }

    /// Where a part of it is on the screen, in pixels, and the scale there.
    pub fn on_screen(&self, [x, y, w, h]: [f32; 4]) -> (RECT, f32) {
        let mut r = RECT::default();
        unsafe { let _ = GetWindowRect(self.hwnd, &mut r); }
        let at = |o: i32, v: f32| o + (v * self.scale).round() as i32;
        (RECT { left: at(r.left, x), top: at(r.top, y), right: at(r.left, x + w), bottom: at(r.top, y + h) }, self.scale)
    }

    /// The mouse belongs to another window now, so this one may hear nothing more of it.
    pub fn lose_mouse(&mut self) { self.mouse = Mouse::default(); }

    /// The lower edge stays where it is when it gets higher or lower.
    fn fit(&self) -> Result<()> {
        let high = match &self.inside { Inside::Music(d) => d.height(), Inside::Claude(o) => o.height(), Inside::Timer(s) => s.height(), Inside::Downloads(r) => r.height(), Inside::Phone(m) => m.height(), Inside::Choice(c) => c.height() };
        let (w, h) = ((self.panel().wide * self.scale).ceil() as i32, (high * self.scale).ceil() as i32);
        unsafe { Ok(SetWindowPos(self.hwnd, None, self.at.0, self.at.1 - h, w, h, SWP_NOACTIVATE | SWP_NOZORDER | SWP_NOREDRAW)?) }
    }

    /// Types into the field as if somebody did.
    #[cfg(feature = "probe")]
    pub fn type_in(&mut self, text: &str) -> Result<()> { if let Inside::Timer(s) = &mut self.inside { s.arrive()?; s.type_in(text)?; } Ok(()) }

    pub fn close(&mut self) -> Result<()> {
        if std::mem::replace(&mut self.leaving, true) { return Ok(()) }
        unsafe { SetTimer(Some(self.hwnd), GONE, 160, None); }
        if let Inside::Timer(s) = &mut self.inside { s.leave(); }
        self.panel().close()
    }

    pub fn fits(&self, s: &Settings, light: bool) -> bool { match &self.inside { Inside::Music(d) => d.is_for(s, light), Inside::Claude(o) => o.is_for(s, light), Inside::Timer(t) => t.is_for(s, light), Inside::Downloads(r) => r.is_for(s, light), Inside::Phone(m) => m.is_for(s, light), Inside::Choice(c) => c.is_for(s, light) } }

    pub fn message(&mut self, m: u32, w: WPARAM, l: LPARAM) -> Result<Next> {
        match m {
            WM_TIMER if w.0 == GONE => return Ok(Next::Gone),
            WM_ACTIVATE if w.0 as u32 & 0xffff == WA_INACTIVE => return Ok(Next::Close),
            WM_KEYDOWN | M_KEY if w.0 as u16 == VK_ESCAPE.0 => return Ok(Next::Close),
            _ if self.leaving => return Ok(Next::Nothing),
            // No program may press Allow for the user.
            WM_LBUTTONDOWN | WM_LBUTTONUP if matches!(&self.inside, Inside::Claude(o) if o.asks()) && !from_a_device() => return Ok(Next::Nothing),
            _ => {}
        }
        let p = self.mouse.read(self.hwnd, m, l, self.scale, (0.0, 0.0));
        let act = match &mut self.inside {
            Inside::Music(d) => match (m, p) { (WM_TIMER, _) => { d.timer(w.0 - FIRST)?; None } (WM_KEYDOWN, _) => d.key(w.0 as u16)?, (_, Some(p)) => d.pointer(p)?, _ => None },
            Inside::Claude(o) => match (m, p) { (WM_MOUSEWHEEL, _) => { o.wheel(wheel(w))?; None } (WM_TIMER, _) => o.timer(w.0 - FIRST)?, (_, Some(p)) => o.pointer(p)?, _ => None },
            Inside::Timer(s) => match (m, p) {
                (WM_TIMER, _) => { s.timer(w.0 - FIRST)?; None }
                (WM_COMMAND, _) if (w.0 >> 16) as u32 == EN_CHANGE => { s.typed()?; None }
                (M_KEY, _) if w.0 as u16 == VK_RETURN.0 => s.enter(),
                (_, Some(p)) => s.pointer(p)?,
                _ => None,
            },
            Inside::Choice(c) => match p { Some(p) => c.pointer(p)?, None => None },
            Inside::Downloads(r) => match (m, p) { (WM_MOUSEWHEEL, _) => { r.wheel(wheel(w))?; None } (_, Some(p)) => r.pointer(p)?, _ => None },
            Inside::Phone(b) => match (m, p) { (WM_MOUSEWHEEL, _) => { b.wheel(wheel(w))?; None } (_, Some(p)) => b.pointer(p)?, _ => None },
        };
        if m == WM_TIMER { self.fit()?; }
        if m == WM_LBUTTONUP { unsafe { let _ = ReleaseCapture(); } }
        Ok(act.map_or(Next::Nothing, Next::Do))
    }
}

impl Drop for Popup {
    fn drop(&mut self) {
        if let Inside::Timer(s) = &mut self.inside { s.leave(); }
        unsafe { let _ = DestroyWindow(self.hwnd); }
    }
}
