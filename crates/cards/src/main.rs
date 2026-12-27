#![cfg_attr(not(feature = "probe"), windows_subsystem = "windows")]
//! Cards on the left of Windows' taskbar. A separate program with its own windows.
mod card;
mod ending;
mod front;
mod guard;
mod mouse;
mod popup;
#[cfg(feature = "probe")]
mod probe;
mod taskbar;
mod tray;

use card::Card;
use claude::line::{self, Desk};
use claude::{connect, running};
use guard::Busy;
use kit::attention::Attention;
use kit::draw::Painter;
use kit::media::Media;
use kit::place::{self, Screen};
use kit::screens;
use kit::settings::{Id, Settings};
use kit::stack::{Act, Which};
use kit::store::{self, Store};
use kit::words;
use popup::{Next, Popup};
use std::cell::RefCell;
use std::rc::Rc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use taskbar::Watch;
use tray::{Choice, Tray};
use windows::System::DispatcherQueueController;
use windows::Win32::Foundation::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Registry::*;
use windows::Win32::System::Threading::{CreateMutexW, WaitForSingleObject};
use windows::Win32::System::WinRT::*;
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::Shell::NIN_SELECT;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::*;

const M_SONG: u32 = WM_APP + 1;
const M_BAR: u32 = WM_APP + 2;
const M_TRAY: u32 = WM_APP + 3;
const M_CLAUDE: u32 = WM_APP + 4;
/// NIN_SELECT | NINF_KEY: the tray icon was opened with the keyboard. Missing in the bindings.
const NIN_KEYSELECT: u32 = NIN_SELECT | 1;
/// Foreground changes settle in steps; look again after these times.
const T_SOON: usize = 1;
const T_LATER: usize = 2;
/// The plan can also be used on the web and on a phone, and nobody tells us about that. So this is the one thing we
/// have to ask for from time to time.
const T_USAGE: usize = 3;
const USAGE_MS: u32 = 15 * 60_000;
/// A limit starts over.
const T_RESET: usize = 4;
/// "in 52 min" has to become "in 51 min".
const T_MINUTE: usize = 5;
/// Tries again if the cards could not be shown at the start, because at sign-in the taskbar may not be ready.
const T_START: usize = 6;
const TRIES: u32 = 30;
/// Numbers younger than this are not asked for again: after a click on the button, and when the mouse comes.
const FRESH: Duration = Duration::from_secs(5);
const RECENT: Duration = Duration::from_secs(5 * 60);

struct App {
    control: HWND,
    created: u32,
    settings: Settings,
    /// Only while there is a music card.
    media: Option<Media>,
    /// Only while the Claude card is on.
    desk: Option<Desk>,
    attention: Attention,
    paint: Rc<Painter>,
    cards: Vec<Card>,
    /// The overview, while it is open.
    popup: Option<Popup>,
    watch: Option<Watch>,
    watched: Vec<HWND>,
    light: bool,
    paused: bool,
    /// How often showing the cards has failed at the start.
    failed: u32,
    tray: Tray,
}

thread_local!(static APP: RefCell<Option<App>> = const { RefCell::new(None) });

fn light_taskbar() -> bool {
    let (mut v, mut n) = (0u32, 4u32);
    let path = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize");
    unsafe { RegGetValueW(HKEY_CURRENT_USER, path, w!("SystemUsesLightTheme"), RRF_RT_REG_DWORD, None, Some((&raw mut v).cast()), Some(&mut n)).is_ok() && v == 1 }
}

/// Milliseconds since 1970.
fn now() -> u64 { SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64) }

impl App {
    fn song(&self) -> Option<kit::song::Song> { self.media.as_ref()?.song() }

    /// Shows other settings on the cards that are there, without starting them anew.
    fn change(&mut self, new: Settings) -> Result<()> {
        self.settings = new;
        if self.popup.as_ref().is_some_and(|p| !p.fits(&self.settings, self.light)) { self.popup = None; }
        for c in &mut self.cards { c.set_style(&self.settings, self.light)?; }
        self.arrange()
    }

    /// Reads the taskbars again and puts a card on each one that should have one.
    fn arrange(&mut self) -> Result<()> {
        if let Some(w) = &self.watch { w.handled(); }
        let bars = taskbar::all();
        let handles: Vec<_> = bars.iter().map(|b| b.hwnd).collect();
        if handles != self.watched || self.watch.is_none() {
            self.watch = None;
            self.watch = Some(Watch::start(&bars, self.control, M_BAR));
            self.watched = handles;
        }
        let (music, claude) = (self.settings.music.on && !self.paused, self.settings.claude.on && !self.paused);
        if !music { self.media = None; } else if self.media.is_none() { self.media = Some(Media::start(self.control, M_SONG)); }
        self.listen(claude);
        let main = screens::all().into_iter().find(|m| m.main).map(|m| m.id);
        let screens: Vec<_> = bars.iter().map(|b| Screen { id: b.monitor, covered: b.covered, main: Some(b.monitor) == main }).collect();
        let on = |wanted: bool, place| if wanted { place::monitors(place, &screens) } else { vec![] };
        let (on_music, on_claude) = (on(music, &self.settings.music.place), on(claude, &self.settings.claude.place));
        let wanted: Vec<_> = bars.iter().filter(|b| on_music.contains(&b.monitor) || on_claude.contains(&b.monitor)).collect();
        self.cards.retain(|c| unsafe { IsWindow(Some(c.hwnd)).as_bool() });
        // Cards stay on their taskbar if they can. The others move, with everything they show.
        let (mut kept, mut free): (Vec<_>, Vec<_>) = self.cards.drain(..).partition(|c| wanted.iter().any(|b| b.hwnd == c.taskbar.hwnd));
        for b in wanted {
            if let Some(c) = kept.iter_mut().find(|c| c.taskbar.hwnd == b.hwnd) {
                if c.taskbar != *b { c.follow(*b)?; } else { taskbar::attach(c.hwnd, b.hwnd); }
            } else if let Some(mut c) = free.pop() {
                c.follow(*b)?;
                kept.push(c);
            } else {
                let c = Card::new(self.paint.clone(), &self.settings, self.light, *b)?;
                #[cfg(feature = "probe")]
                probe::prepare(c.hwnd);
                kept.push(c);
            }
        }
        self.cards = kept;
        if self.cards.is_empty() { self.popup = None; }
        let (song, view) = (self.song(), self.view());
        let has = |all: &[Id], c: &Card| all.contains(&c.taskbar.monitor);
        for c in &mut self.cards {
            let (music, claude) = (has(&on_music, c), has(&on_claude, c));
            c.set_cards(music, claude)?;
            if music { c.set_song(song.clone())?; }
            if let (true, Some(v)) = (claude, view.clone()) { c.set_view(v)?; }
        }
        Ok(())
    }

    /// Opens or closes the line to Claude Code. Without the Claude card nothing of it runs.
    fn listen(&mut self, on: bool) {
        let control = self.control;
        if on == self.desk.is_some() { return }
        let window = control.0 as usize;
        self.desk = if on { Desk::open(&line::name(), move || unsafe { let _ = PostMessageW(Some(HWND(window as _)), M_CLAUDE, WPARAM(0), LPARAM(0)); }).ok() } else { None };
        unsafe {
            if let Some(d) = &self.desk { d.ask_usage(Duration::ZERO); SetTimer(Some(control), T_USAGE, USAGE_MS, None); }
            else { for t in [T_USAGE, T_RESET, T_MINUTE] { let _ = KillTimer(Some(control), t); } }
        }
    }

    /// What the Claude card shows now.
    fn view(&mut self) -> Option<words::View> { Some(self.desk.as_ref()?.sessions(|s| words::view(s, &mut self.attention, &self.settings.claude, now()))) }

    fn show_claude(&mut self) -> Result<()> {
        let Some(view) = self.view() else { return Ok(()) };
        for c in &mut self.cards { c.set_view(view.clone())?; }
        if self.popup.as_ref().is_some_and(|p| !p.leaving) && let Some((all, asking)) = self.overview() && let Some(p) = &mut self.popup { p.show(all, asking)?; }
        // The numbers change by themselves when a limit starts over.
        let secs = now() / 1000;
        let reset = self.desk.as_ref().and_then(|d| d.sessions(|s| s.usage.next_reset(secs)));
        unsafe {
            if let Some(at) = reset { SetTimer(Some(self.control), T_RESET, ((at - secs).min(86_400) * 1000 + 1500) as u32, None); }
            if self.popup.is_some() { SetTimer(Some(self.control), T_MINUTE, 60_000, None); }
        }
        Ok(())
    }

    /// What the overview shows now, and whether the plan usage is being asked for.
    fn overview(&self) -> Option<(words::All, bool)> {
        let (d, others, linked) = (self.desk.as_ref()?, running::all(), connect::is_on());
        Some((d.sessions(|s| words::overview(s, &others, linked, &self.settings, now())), d.asking()))
    }

    /// Opens the overview above this card, or closes it.
    fn toggle(&mut self, card: HWND) -> Result<()> {
        if let Some(p) = self.popup.as_mut().filter(|p| !p.leaving) { return p.close() }
        let Some(bar) = self.cards.iter().find(|c| c.hwnd == card).map(|c| c.taskbar.bar) else { return Ok(()) };
        let mut r = RECT::default();
        unsafe { GetWindowRect(card, &mut r)?; }
        let Some((all, asking)) = self.overview() else { return Ok(()) };
        let p = Popup::new(self.paint.clone(), &self.settings, self.light, r.left, &bar, all, asking)?;
        p.arrive()?;
        self.popup = Some(p);
        // Whoever opens it sees all the news.
        self.attention.read(now());
        self.show_claude()
    }

    fn popup_message(&mut self, m: u32, w: WPARAM, l: LPARAM) -> Result<()> {
        let Some(p) = &mut self.popup else { return Ok(()) };
        let hwnd = p.hwnd;
        match p.message(m, w, l)? {
            Next::Nothing => Ok(()),
            Next::Close => p.close(),
            Next::Gone => { self.popup = None; Ok(()) }
            Next::Do(a) => { if matches!(a, Act::Open(_) | Act::Settings) { p.close()?; } self.act(a, hwnd) }
        }
    }

    /// Does what the window `from` asked for.
    fn act(&mut self, a: Act, from: HWND) -> Result<()> {
        let ask = |age| if let Some(d) = &self.desk { d.ask_usage(age) };
        match a {
            Act::Music(c) => if let Some(m) = &self.media { m.send(c) },
            Act::Source { app, title } => front::player(app, title),
            Act::Answer(id, a) => if let Some(d) = &self.desk { d.answer(id, a) },
            Act::Look => ask(RECENT),
            Act::Refresh => ask(FRESH),
            Act::Overview => return self.toggle(from),
            Act::Open(pid) => front::terminal(pid),
            Act::Settings => open_settings(),
            Act::Chosen(w) => { if w == Which::Claude { self.attention.taken() } else { self.attention.put_aside(now()) } return self.show_claude() }
        }
        Ok(())
    }

    fn start(&mut self) {
        let Err(e) = self.arrange() else { return };
        if self.failed == 0 { ending::note(&format!("the cards could not be shown yet: {e}")); }
        self.failed += 1;
        if self.failed < TRIES { unsafe { SetTimer(Some(self.control), T_START, 2000, None); } }
    }

    fn control_message(&mut self, m: u32, w: WPARAM) -> Result<()> {
        let control = self.control;
        let timer = |id, ms| unsafe { SetTimer(Some(control), id, ms, None); };
        match m {
            M_SONG => { let s = self.song(); for c in &mut self.cards { c.set_song(s.clone())?; } }
            M_BAR => {
                self.arrange()?;
                // Also after a change of full screen: Explorer moves its taskbar a moment later.
                if matches!(w.0 as u32, EVENT_SYSTEM_FOREGROUND | EVENT_OBJECT_LOCATIONCHANGE) { timer(T_SOON, 200); timer(T_LATER, 2000); }
            }
            M_CLAUDE => self.show_claude()?,
            // Not while somebody plays: it would cost them a moment, and they do not look at it anyway.
            WM_TIMER if w.0 == T_USAGE => if let Some(d) = &self.desk && !taskbar::all().iter().any(|b| b.covered) { d.ask_usage(RECENT) },
            WM_TIMER => {
                unsafe { let _ = KillTimer(Some(self.control), w.0); }
                match w.0 {
                    T_RESET => { self.show_claude()?; if let Some(d) = &self.desk { d.ask_usage(FRESH) } }
                    T_MINUTE => self.show_claude()?,
                    T_START => self.start(),
                    _ => self.arrange()?,
                }
            }
            WM_DISPLAYCHANGE => timer(T_SOON, 500),
            WM_SETTINGCHANGE => {
                self.paint.motion.read();
                let light = light_taskbar();
                if light != self.light {
                    self.light = light;
                    self.tray.color(light);
                    self.change(self.settings.clone())?;
                }
                timer(T_SOON, 200)
            }
            _ if m == self.created => { self.watched.clear(); self.tray.add(); self.arrange()? }
            _ => {}
        }
        Ok(())
    }
}

/// Starts the settings app, or brings it to the front. On its own thread, because starting a program can take
/// a moment and our window thread must never wait (see guard.rs).
fn open_settings() {
    std::thread::spawn(|| {
        let Ok(here) = std::env::current_exe() else { return };
        let _ = std::process::Command::new(here.with_file_name("wincay-settings.exe")).spawn();
    });
}

fn open_menu(at: POINT) {
    let Some((control, paused)) = APP.with(|a| a.try_borrow().ok()?.as_ref().map(|a| (a.control, a.paused))) else { return };
    match tray::menu(control, at, paused) {
        Some(Choice::Settings) => open_settings(),
        Some(Choice::Quit) => { ending::note("quit in the tray icon"); unsafe { let _ = DestroyWindow(control); } }
        Some(Choice::Pause) => APP.with(|a| if let Ok(mut a) = a.try_borrow_mut() && let Some(a) = a.as_mut() { a.paused = !paused; let _ = a.arrange(); }),
        None => {}
    }
}

/// What the program is started with after a hang.
const AGAIN: &str = "again";

/// The hidden window that belongs to the program and not to one card.
fn main_window(h: HWND) -> bool { unsafe { GetClassLongPtrW(h, GCL_CBWNDEXTRA) == 8 } }

extern "system" fn window_proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match m {
        WM_CLOSE if main_window(h) => ending::note("another program asked it to quit"),
        WM_ENDSESSION if w.0 != 0 && main_window(h) => ending::note("Windows signed out or shut down"),
        WM_DESTROY if main_window(h) => { unsafe { PostQuitMessage(0) }; return LRESULT(0) }
        WM_MOUSEACTIVATE if unsafe { GetWindowLongPtrW(h, GWL_EXSTYLE) } as u32 & WS_EX_NOACTIVATE.0 != 0 => return LRESULT(MA_NOACTIVATE as isize),
        // Windows would pass these on to the taskbar, and we would wait for Explorer's answer.
        WM_SETCURSOR => { unsafe { SetCursor(LoadCursorW(None, IDC_ARROW).ok()); } return LRESULT(1) }
        WM_CONTEXTMENU | WM_RBUTTONUP | WM_MOUSEHWHEEL | WM_XBUTTONUP => return LRESULT(0),
        _ => {}
    }
    if m == M_TRAY {
        match l.0 as u32 & 0xffff {
            WM_CONTEXTMENU => open_menu(POINT { x: (w.0 & 0xffff) as i16 as i32, y: (w.0 >> 16 & 0xffff) as i16 as i32 }),
            NIN_SELECT | NIN_KEYSELECT => open_settings(),
            _ => {}
        }
        return LRESULT(0);
    }
    if m == WM_COPYDATA {
        // Safe: this is the message, and it is being handled right now.
        let Some(new) = (unsafe { store::received(l) }) else { return LRESULT(0) };
        let shown = APP.with(|a| a.try_borrow_mut().is_ok_and(|mut a| a.as_mut().is_some_and(|a| { let _busy = Busy::start(); a.change(new).is_ok() })));
        return LRESULT(shown as isize)
    }
    // Messages that Windows sends while we are already working (for example during a resize)
    // find the app borrowed and take the default path.
    APP.with(|a| {
        let Ok(mut a) = a.try_borrow_mut() else { return };
        let Some(app) = a.as_mut() else { return };
        let _busy = Busy::start();
        let done = if h == app.control { app.control_message(m, w) } else if app.popup.as_ref().is_some_and(|p| p.hwnd == h) { app.popup_message(m, w, l) } else {
            match app.cards.iter_mut().find(|c| c.hwnd == h).map(|c| c.message(m, w, l)) {
                Some(Ok(Some(a))) => {
                    // After a guess was checked, show the player's real state even if nothing changed.
                    let checked = m == WM_TIMER && matches!(a, Act::Music(_));
                    app.act(a, h).and_then(|_| if checked { app.control_message(M_SONG, WPARAM(0)) } else { Ok(()) })
                }
                Some(Err(e)) => Err(e),
                _ => Ok(()),
            }
        };
        #[cfg(feature = "probe")]
        if let Err(e) = done { eprintln!("message {m:#x}: {e}"); }
        #[cfg(not(feature = "probe"))]
        let _ = done;
    });
    // Windows would pass the wheel on to the taskbar, and we would wait for Explorer's answer.
    if m == WM_MOUSEWHEEL { return LRESULT(0) }
    unsafe { DefWindowProcW(h, m, w, l) }
}

pub fn prepare_thread() -> Result<DispatcherQueueController> {
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let instance = GetModuleHandleW(None)?.into();
        for (class, extra) in [(store::CARDS, 8), (card::CLASS, 0), (popup::CLASS, 0)] {
            RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(window_proc), hInstance: instance, lpszClassName: class, cbWndExtra: extra, hCursor: LoadCursorW(None, IDC_ARROW)?, ..Default::default() });
        }
        CreateDispatcherQueueController(DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_STA })
    }
}

fn main() -> Result<()> { run().inspect_err(|e| ending::note(&format!("it could not start: {e}"))) }

fn run() -> Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let _queue = prepare_thread()?;
    #[cfg(feature = "probe")]
    if let Some(r) = probe::run(&args) { return r }
    unsafe {
        if args.iter().any(|a| a == "quit") {
            if let Ok(h) = FindWindowW(store::CARDS, None) { PostMessageW(Some(h), WM_CLOSE, WPARAM(0), LPARAM(0))?; }
            return Ok(());
        }
        let one = CreateMutexW(None, true, w!("Local\\Wincay.Cards"))?;
        // After a hang the old program may need a moment to go.
        if GetLastError() == ERROR_ALREADY_EXISTS && (!args.iter().any(|a| a == AGAIN) || WaitForSingleObject(one, 5000) == WAIT_TIMEOUT) { return Ok(()) }
        let store = Store::new();
        ending::prepare(&store.file(""), AGAIN, ending::SETTLED);
        // A normal top-level window, because message-only windows miss "TaskbarCreated" and display changes.
        let control = CreateWindowExW(WS_EX_TOOLWINDOW, store::CARDS, w!("Wincay cards"), WS_POPUP, 0, 0, 0, 0, None, None, Some(GetModuleHandleW(None)?.into()), None)?;
        let mut app = App {
            control,
            created: RegisterWindowMessageW(w!("TaskbarCreated")),
            settings: store.load(),
            media: None,
            desk: None,
            attention: Attention::default(),
            paint: Rc::new(Painter::new()?),
            cards: vec![],
            popup: None,
            watch: None,
            watched: vec![],
            light: light_taskbar(),
            paused: false,
            failed: 0,
            tray: Tray::new(control, M_TRAY, light_taskbar()),
        };
        #[cfg(feature = "probe")]
        let tray = !probe::hidden();
        #[cfg(not(feature = "probe"))]
        let tray = true;
        if tray { app.tray.add(); }
        app.start();
        APP.set(Some(app));
        let mut m = MSG::default();
        while GetMessageW(&mut m, None, 0, 0).as_bool() { DispatchMessageW(&m); }
        APP.set(None);
    }
    Ok(())
}
