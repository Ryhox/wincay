//! Files in the user's hand: a window over all monitors that shows their picture at the mouse for as long as the button is
//! down. Clicks and other programs' drops go right through it. What happens at the drop is Windows' business (see carry.rs).
use journal::Result;
use crate::carry::{Carry, Over};
use kit::downloads::{File, Landed};
use kit::draw::Painter;
use kit::held::{Held, Origin};
use kit::settings::Settings;
use kit::exchange;
use kit::stack::Which;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Instant;
use windows::UI::Composition::Desktop::DesktopWindowTarget;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::{MONITOR_DEFAULTTONEAREST, MonitorFromPoint};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::WinRT::Composition::ICompositorDesktopInterop;
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::*;

pub const CLASS: PCWSTR = w!("Wincay.Hand");

/// Looks from time to time what the mouse does not say: that it stands still, the Esc key, a button that is up without a word.
const TICK: usize = 1;
const TICK_MS: u32 = 50;
/// It has reached its place, or can no longer be seen.
const DONE: usize = 2;
const FLIES_MS: u32 = 330;
const FADES_MS: u32 = 220;
/// Nobody has said yet what has become of it.
const LATE: usize = 3;
const LATE_MS: u32 = 400;
/// So far it has to be moved before other programs hear of it, in DIP. Until then it can be put back like a click.
const BEGINS: f32 = 4.0;
/// Over its own place, and so far around it, it is put back.
const AROUND: f32 = 6.0;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Now { Held, Dropped, Flies, Lands, Fades }

/// What a message to the window leads to.
#[derive(Debug, PartialEq)]
pub enum Next { Nothing,
    /// It is a card again. It was never moved: then it was a slow click, here on the screen.
    Back(Option<POINT>),
    /// Nothing of it can be seen any more.
    Gone }

pub struct Hand {
    pub hwnd: HWND,
    /// Where the files were when they were taken, the card they lay on, and the window they were taken from.
    pub files: Vec<PathBuf>,
    pub of: Which,
    pub from: HWND,
    name: String,
    held: Held,
    carry: Carry,
    now: Now,
    /// Other programs know of it.
    begun: bool,
    /// The place it was taken from, and its scale.
    home: RECT,
    scale: f32,
    /// Where the mouse went down, where it is, when that was, and how fast it moves sideways.
    start: POINT,
    at: POINT,
    since: Instant,
    speed: f32,
    /// The upper left corner of all monitors.
    corner: POINT,
    over: Over,
    gone: bool,
    ended: bool,
    _target: DesktopWindowTarget,
}

/// Everything about the place where files are taken.
pub struct Taken<'a> { pub files: &'a [File], pub of: Which, pub from: HWND, pub place: Origin, pub home: RECT, pub scale: f32, pub at: POINT }

impl Hand {
    /// `tell` is called on another thread whenever there is something new for `hear`.
    pub fn new(paint: Rc<Painter>, settings: &Settings, light: bool, t: Taken, tell: impl Fn() + Send + Sync + Clone + 'static) -> Result<Self> {
        let grab = ((t.at.x - t.home.left) as f32 / t.scale, (t.at.y - t.home.top) as f32 / t.scale);
        let mut held = Held::new(paint.clone(), settings, light, t.scale, (t.files, t.of), t.place, grab)?;
        let files: Vec<_> = t.files.iter().map(|f| f.path.clone()).collect();
        unsafe {
            let [x, y, w, h] = [SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN].map(|m| GetSystemMetrics(m));
            let style = WS_EX_NOREDIRECTIONBITMAP | WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE;
            let hwnd = CreateWindowExW(style, CLASS, w!("Wincay file"), WS_POPUP, x, y, w, h, None, None, Some(GetModuleHandleW(None)?.into()), None)?;
            // Windows would take it for a program in full screen and put the taskbar away.
            let _ = SetPropW(hwnd, w!("NonRudeHWND"), Some(HANDLE(1 as _)));
            let target = paint.c.cast::<ICompositorDesktopInterop>()?.CreateDesktopWindowTarget(hwnd, true)?;
            target.SetRoot(&held.visual)?;
            held.follow(((t.at.x - x) as f32, (t.at.y - y) as f32))?;
            held.lift()?;
            let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
            // The button is already down, and from here on this window hears what the mouse does.
            SetCapture(hwnd);
            SetTimer(Some(hwnd), TICK, TICK_MS, None);
            Ok(Self {
                hwnd, files: files.clone(), of: t.of, from: t.from, name: exchange::title(t.files), held, carry: Carry::new(files, tell), now: Now::Held, begun: false, home: t.home, scale: t.scale,
                start: t.at, at: t.at, since: Instant::now(), speed: 0.0, corner: POINT { x, y }, over: Over::default(), gone: false, ended: false, _target: target,
            })
        }
    }

    /// Still in the hand, so nothing else can be taken.
    pub fn is_held(&self) -> bool { self.now == Now::Held }

    fn in_window(&self, p: POINT) -> (f32, f32) { ((p.x - self.corner.x) as f32, (p.y - self.corner.y) as f32) }

    fn at_home(&self) -> bool {
        let (r, a) = (self.home, (AROUND * self.scale) as i32);
        (r.left - a..r.right + a).contains(&self.at.x) && (r.top - a..r.bottom + a).contains(&self.at.y)
    }

    pub fn message(&mut self, m: u32, w: WPARAM, l: LPARAM) -> Result<Next> {
        match m {
            WM_MOUSEMOVE if self.now == Now::Held => self.moved(POINT { x: (l.0 & 0xffff) as i16 as i32 + self.corner.x, y: (l.0 >> 16 & 0xffff) as i16 as i32 + self.corner.y })?,
            WM_LBUTTONUP if self.now == Now::Held => return self.release(),
            // Something else has taken the mouse away from us.
            WM_CAPTURECHANGED if self.now == Now::Held => self.back()?,
            WM_TIMER => {
                if w.0 != TICK { unsafe { let _ = KillTimer(Some(self.hwnd), w.0); } }
                match (w.0, self.now) {
                    (TICK, Now::Held) => return self.tick(),
                    (DONE, Now::Flies) => { self.fade()?; return Ok(Next::Back(None)) }
                    (DONE, _) => { self.gone = true; unsafe { let _ = ShowWindow(self.hwnd, SW_HIDE); } if self.ended { return Ok(Next::Gone) } }
                    (LATE, Now::Dropped) => self.land()?,
                    _ => {}
                }
            }
            _ => {}
        }
        Ok(Next::Nothing)
    }

    fn moved(&mut self, to: POINT) -> Result<()> {
        let (way, time) = ((to.x - self.at.x) as f32 / self.scale, self.since.elapsed().as_secs_f32());
        (self.at, self.since) = (to, Instant::now());
        self.held.follow(self.in_window(to))?;
        // The mouse reports in small steps, so a single one says little about the speed.
        self.speed = self.speed * 0.7 + way / time.max(0.004) * 0.3;
        if !self.begun {
            if ((to.x - self.start.x) as f32).hypot((to.y - self.start.y) as f32) < BEGINS * self.scale { return Ok(()) }
            self.begun = true;
            self.carry.begin();
        }
        self.carry.moved(to);
        self.held.lean(self.speed)?;
        self.held.turn(!self.at_home())?;
        self.held.set_scale(scale_at(to))?;
        self.speak()
    }

    fn tick(&mut self) -> Result<Next> {
        unsafe {
            if GetAsyncKeyState(VK_ESCAPE.0 as i32) < 0 { self.back()?; return Ok(Next::Nothing) }
            if !is_pressed() { return self.release() }
            let nobody = self.begun && !self.over.takes && !self.at_home();
            SetCursor(LoadCursorW(None, if nobody { IDC_NO } else { IDC_ARROW }).ok());
        }
        if self.since.elapsed().as_millis() > TICK_MS as u128 { self.speed = 0.0; self.held.lean(0.0)?; }
        Ok(Next::Nothing)
    }

    /// Says what would happen here, or how the file is called.
    fn speak(&mut self) -> Result<()> {
        let says = match &self.over.place { Some(p) if self.over.takes => format!("{} {p}", if self.over.moves { "Move to" } else { "Copy to" }), _ => self.name.clone() };
        self.held.say(&says)
    }

    fn let_go(&mut self, now: Now) {
        self.now = now;
        unsafe { let _ = KillTimer(Some(self.hwnd), TICK); let _ = ReleaseCapture(); }
    }

    fn release(&mut self) -> Result<Next> {
        if !self.begun { self.let_go(Now::Fades); self.fade()?; return Ok(Next::Back(Some(self.start))) }
        if self.at_home() { self.back()?; return Ok(Next::Nothing) }
        // Whoever is below decides, also if it has not answered yet.
        self.let_go(Now::Dropped);
        self.carry.drop_it(self.at);
        if self.over.takes { self.land()?; } else { unsafe { SetTimer(Some(self.hwnd), LATE, LATE_MS, None); } }
        Ok(Next::Nothing)
    }

    /// It flies back to its card.
    fn back(&mut self) -> Result<()> {
        self.let_go(Now::Flies);
        self.carry.cancel();
        let grab = (self.start.x - self.home.left, self.start.y - self.home.top);
        self.held.fly_home(self.in_window(POINT { x: self.home.left + grab.0, y: self.home.top + grab.1 }))?;
        unsafe { SetTimer(Some(self.hwnd), DONE, FLIES_MS, None); }
        Ok(())
    }

    fn land(&mut self) -> Result<()> { self.now = Now::Lands; self.held.land()?; unsafe { SetTimer(Some(self.hwnd), DONE, FADES_MS, None); } Ok(()) }
    fn fade(&mut self) -> Result<()> { (self.now, self.ended) = (Now::Fades, true); self.held.fade()?; unsafe { SetTimer(Some(self.hwnd), DONE, FADES_MS, None); } Ok(()) }

    /// Another program has answered. Some: this has become of each file.
    pub fn hear(&mut self) -> Result<Option<Vec<(PathBuf, Landed)>>> {
        let over = self.carry.over();
        if self.now == Now::Held && over != self.over { self.over = over; self.speak()?; }
        let Some(end) = self.carry.end() else { return Ok(None) };
        match (self.now, &end) {
            (Now::Dropped, all) if all.iter().all(|e| *e == Landed::Back) => { self.back()?; return Ok(None) }
            (Now::Dropped, _) => self.land()?,
            // Whoever holds the file has given up on the drag before the user has.
            (Now::Held, _) => { self.back()?; return Ok(None) }
            (Now::Flies | Now::Fades, _) => return Ok(None),
            (Now::Lands, _) => {}
        }
        self.ended = true;
        Ok(Some(self.files.iter().cloned().zip(end).collect()))
    }

    #[cfg(feature = "probe")]
    pub fn follow(&mut self, to: POINT) -> Result<()> { self.moved(to) }
    #[cfg(feature = "probe")]
    pub fn told(&self) -> String { format!("{:?} {:?}", self.now, self.over) }

    /// Nothing of it can be seen, and nothing will come any more.
    pub fn is_gone(&self) -> bool { self.gone && self.ended }
}

impl Drop for Hand { fn drop(&mut self) { self.carry.cancel(); unsafe { let _ = RemovePropW(self.hwnd, w!("NonRudeHWND")); let _ = DestroyWindow(self.hwnd); } } }

/// The button is still down. The test program has no hand on the mouse.
fn is_pressed() -> bool {
    // For somebody who has swapped the buttons the left one is the right one here.
    let button = if unsafe { GetSystemMetrics(SM_SWAPBUTTON) } != 0 { VK_RBUTTON } else { VK_LBUTTON };
    cfg!(feature = "probe") || unsafe { GetAsyncKeyState(button.0 as i32) } < 0
}

/// How large everything is on the monitor at this place.
fn scale_at(p: POINT) -> f32 {
    let (mut x, mut y) = (0, 0);
    unsafe { if GetDpiForMonitor(MonitorFromPoint(p, MONITOR_DEFAULTTONEAREST), MDT_EFFECTIVE_DPI, &mut x, &mut y).is_err() { x = 96; } }
    x as f32 / 96.0
}
