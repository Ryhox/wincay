#![cfg_attr(not(feature = "probe"), windows_subsystem = "windows")]
//! Cards on Windows' taskbar. A separate program with its own windows.
mod again;
mod bell;
mod buttons;
mod card;
mod carry;
mod diary;
mod folder;
mod front;
mod fronts;
mod guard;
mod hand;
mod inbox;
mod keep;
mod landing;
mod mouse;
mod phones;
mod popup;
#[cfg(feature = "probe")]
mod probe;
mod renew;
mod stock;
mod taskbar;
mod traffic;
mod tray;
mod writer;

use journal::{Noted, Result, note};
use bell::Bell;
use diary::{At, Diary};
use buttons::Buttons;
use card::Card;
use claude::line::{self, Desk};
use claude::{connect, running};
use fronts::Fronts;
use guard::Busy;
use hand::{Hand, Next as Goes, Taken};
use kit::hotkey::Hotkey;
use keep::Keep;
use kit::arrivals::Of;
use kit::attention::Attention;
use kit::clock::{Clock, Cmd as Count, MINUTE, State, now};
use inbox::Inbox;
use traffic::Traffic;
use kit::downloads::{Cmd as Do, Downloads, Landed, News};
use kit::draw::Painter;
use kit::edit;
use kit::media::{Cmd, Media};
use kit::place::{self, Screen};
use kit::screens;
use kit::settings::{Badge, Settings};
use kit::stack::{Act, Which};
use kit::store::{self, Store};
use kit::words;
use phones::Post;
use popup::{Next, Popup, With};
use renew::Renew;
use kit::held::Origin;
use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;
use taskbar::Watch;
use tray::{Choice, Tray};
use windows::System::DispatcherQueueController;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::HDC;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Registry::*;
use windows::Win32::System::Threading::{CreateMutexW, WaitForSingleObject};
use windows::Win32::System::WinRT::*;
use windows::Win32::UI::Shell::NIN_SELECT;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::*;

const M_SONG: u32 = WM_APP + 1;
const M_BAR: u32 = WM_APP + 2;
const M_TRAY: u32 = WM_APP + 3;
const M_CLAUDE: u32 = WM_APP + 4;
const M_FILES: u32 = WM_APP + 5;
const M_BUTTONS: u32 = WM_APP + 6;
const M_HAND: u32 = WM_APP + 7;
const M_UPDATE: u32 = WM_APP + 8;
const M_PHONE: u32 = WM_APP + 9;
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
const TRY_MS: u32 = 250;
const TRIES: u32 = 240;
/// A timer is over.
const T_CLOCK: usize = 7;
/// A download has been on its card for long enough.
const T_FILES: usize = 8;
/// Time to look for a new version.
const T_UPDATE: usize = 9;
/// The phone card has said for long enough that everything was sent.
const T_PHONE: usize = 10;
/// Longest time Windows' timers can wait. A longer timer is looked at again on the way.
const LONG_MS: u64 = 24 * 60 * MINUTE;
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
    fronts: Fronts,
    paint: Rc<Painter>,
    cards: Vec<Card>,
    /// The window above a card, while it is open.
    popup: Option<Popup>,
    /// The card with the sign it was opened from, if it asks which card to show.
    above: Option<HWND>,
    clock: Clock,
    /// Where the timer is kept, so that it goes on after a restart.
    clock_file: Keep,
    /// While it rings.
    bell: Option<Bell>,
    hotkey: Hotkey,
    /// Only while the downloads card is on.
    inbox: Option<Inbox>,
    /// Only if the card also shows screenshots.
    shots: Option<Inbox>,
    /// Only if the card also shows what is downloading right now.
    traffic: Option<Traffic>,
    downloads: Downloads,
    post: Post,
    /// Files the user is dragging, or has just dropped. Large ones take their time.
    hands: Vec<Hand>,
    watch: Option<Watch>,
    watched: Vec<HWND>,
    /// Where exactly the icons on them are.
    buttons: Buttons,
    light: bool,
    /// Something covers a whole monitor, so nothing may come up by itself.
    full: bool,
    paused: bool,
    /// How often showing the cards has failed at the start.
    failed: u32,
    tray: Tray,
    renew: Renew,
    diary: Diary,
}

thread_local!(static APP: RefCell<Option<App>> = const { RefCell::new(None) });

fn light_taskbar() -> bool {
    let (mut v, mut n) = (0u32, 4u32);
    let path = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize");
    unsafe { RegGetValueW(HKEY_CURRENT_USER, path, w!("SystemUsesLightTheme"), RRF_RT_REG_DWORD, None, Some((&raw mut v).cast()), Some(&mut n)).is_ok() && v == 1 }
}

impl App {
    fn song(&self) -> Option<kit::song::Song> { self.media.as_ref()?.song() }

    /// Shows other settings on the cards that are there, without starting them anew.
    fn change(&mut self, new: Settings) -> Result<()> {
        self.settings = new;
        if self.popup.as_ref().is_some_and(|p| !p.fits(&self.settings, self.light)) { self.end_popup()?; }
        for c in &mut self.cards { c.set_style(&self.settings, self.light)?; }
        self.arrange()?;
        // A timer that was switched off must not go on ringing.
        self.show_clock()
    }

    /// Reads the taskbars again and puts a card on each one that should have one.
    fn arrange(&mut self) -> Result<()> {
        if let Some(w) = &self.watch { w.handled(); }
        let mut bars = taskbar::all();
        let window = self.control.0 as usize;
        self.buttons.look(&bars, move || unsafe { let _ = PostMessageW(Some(HWND(window as _)), M_BUTTONS, WPARAM(0), LPARAM(0)); });
        for b in &mut bars { if let Some(p) = self.buttons.on(b.hwnd) { b.bar.pieces = p; } }
        self.full = bars.iter().any(|b| b.covered);
        let handles: Vec<_> = bars.iter().map(|b| b.hwnd).collect();
        if handles != self.watched || self.watch.is_none() {
            self.watch = None;
            self.watch = Some(Watch::start(&bars, self.control, M_BAR));
            self.watched = handles;
        }
        let s = &self.settings;
        let [music, claude, timer, downloads, phone] = [s.music.on, s.claude.on, s.timer.on, s.downloads.on, s.phone.on].map(|on| on && !self.paused);
        self.hotkey.set(self.settings.timer.keys.filter(|_| timer && !self.full));
        if !music { self.media = None; } else if self.media.is_none() { self.media = Some(Media::start(self.control, M_SONG)); }
        if let Some(m) = &self.media { m.send(Cmd::Icon(self.settings.music.badge == Badge::Always)); }
        self.listen(claude);
        self.watch_folder(downloads);
        self.post.run(phone, &self.settings.phone, self.teller(M_PHONE));
        let main = screens::all().into_iter().find(|m| m.main).map(|m| m.id);
        let screens: Vec<_> = bars.iter().map(|b| Screen { id: b.monitor, covered: b.covered, main: Some(b.monitor) == main }).collect();
        let on = |wanted: bool, place| if wanted { place::monitors(place, &screens) } else { vec![] };
        // In the order of `Which::ALL`.
        let places = [on(music, &self.settings.music.place), on(claude, &self.settings.claude.place), on(timer, &self.settings.timer.place), on(downloads, &self.settings.downloads.place), on(phone, &self.settings.phone.place)];
        let wanted: Vec<_> = bars.iter().filter(|b| places.iter().any(|p| p.contains(&b.monitor))).collect();
        self.cards.retain(|c| unsafe { IsWindow(Some(c.hwnd)).as_bool() });
        self.remember();
        // Cards stay on their taskbar if they can. The others move, with everything they show.
        let (mut kept, mut free): (Vec<_>, Vec<_>) = self.cards.drain(..).partition(|c| wanted.iter().any(|b| b.hwnd == c.taskbar.hwnd));
        for b in wanted {
            let (main, chosen) = (main == Some(b.monitor), self.fronts.get(b.monitor));
            if let Some(c) = kept.iter_mut().find(|c| c.taskbar.hwnd == b.hwnd) {
                if c.taskbar != *b { c.follow(*b, main, chosen)?; } else { taskbar::attach(c.hwnd, b.hwnd); }
            } else if let Some(mut c) = free.pop() {
                c.follow(*b, main, chosen)?;
                kept.push(c);
            } else {
                let c = Card::new(self.paint.clone(), &self.settings, self.light, *b, main, chosen)?;
                #[cfg(feature = "probe")]
                probe::prepare(c.hwnd);
                kept.push(c);
            }
        }
        self.cards = kept;
        let s = &self.settings;
        self.diary.cards(self.cards.len(), places.each_ref().map(|p| !p.is_empty()), [s.music.on, s.claude.on, s.timer.on, s.downloads.on, s.phone.on], bars.len(), self.paused, self.full);
        if self.cards.is_empty() { self.popup = None; }
        let (song, view, tell) = (self.song(), self.view(), self.teller(M_PHONE));
        for c in &mut self.cards {
            let on: Vec<_> = Which::ALL.into_iter().filter(|w| places[*w as usize].contains(&c.taskbar.monitor)).collect();
            c.set_cards(&on)?;
            c.take_files(on.contains(&Which::Phone), tell);
            if on.contains(&Which::Music) { c.set_song(song.clone())?; }
            c.set_clock(&self.clock)?;
        }
        if let Some(v) = view { self.give(&v)?; }
        self.show_phone()?;
        self.show_downloads()
    }

    /// Tells the program from another thread that there is something new.
    fn teller(&self, m: u32) -> impl Fn() + Send + Sync + Copy + 'static + use<> {
        let window = self.control.0 as usize;
        move || unsafe { let _ = PostMessageW(Some(HWND(window as _)), m, WPARAM(0), LPARAM(0)); }
    }

    /// Looks for downloads, or stops. Without the card nothing of it runs.
    fn watch_folder(&mut self, on: bool) {
        let (folder, tell) = (&self.settings.downloads.folder, self.teller(M_FILES));
        let running = on && self.settings.downloads.running;
        if self.traffic.as_ref().is_some_and(|t| !running || t.folder != *folder) { self.traffic = None; self.downloads.set_loads(Default::default(), now()); }
        if running && self.traffic.is_none() { self.traffic = Traffic::start(folder.clone(), tell).noted("Running downloads cannot be shown"); }
        if !on || !self.settings.downloads.screenshots { self.shots = None; } else if self.shots.as_ref().is_none_or(Inbox::is_lost) { self.shots = Inbox::start(Of::Screenshots, None, tell).noted("New screenshots cannot be shown"); }
        if on && self.inbox.as_ref().is_some_and(|i| i.folder == *folder && !i.is_lost()) || !on && self.inbox.is_none() { return }
        if self.inbox.take().is_none_or(|i| i.folder != *folder) { self.downloads.clear(); }
        if on { self.inbox = Inbox::start(Of::Downloads, folder.clone(), tell).noted("Finished downloads cannot be shown"); }
    }

    fn show_downloads(&mut self) -> Result<()> {
        let now = now();
        let next = self.downloads.tidy(self.settings.downloads.stay, now);
        unsafe { match next { Some(ms) => { SetTimer(Some(self.control), T_FILES, ms.min(LONG_MS) as u32 + 1, None); } None => { let _ = KillTimer(Some(self.control), T_FILES); } } }
        // Whoever has the card in front on one monitor sees them there.
        if self.cards.iter().any(|c| c.has_shown(Which::Downloads)) { self.downloads.look(now); }
        let mut shown = self.downloads.shown(now);
        if self.full { (shown.news, shown.begun) = (None, None); }
        if let Some(p) = self.popup.as_mut().filter(|p| !p.leaving && p.of() == Some(Which::Downloads)) { if self.downloads.is_empty() { p.close()?; } else { p.set_downloads(&self.downloads)?; } }
        self.tell(|c| c.set_downloads(&shown))
    }

    /// The user did something with a download.
    fn file(&mut self, c: Do) -> Result<()> {
        match c {
            Do::Open(f) => { front::open(f); return Ok(()) }
            Do::Show(f) => { front::in_folder(f); return Ok(()) }
            Do::Visit(h) => { front::download(h); return Ok(()) }
            Do::Folder => { inbox::show(self.settings.downloads.folder.clone()); return Ok(()) }
            Do::Remove(f) => self.downloads.remove(&f),
            Do::Clear => self.downloads.clear(),
            Do::Hide => self.downloads.hide(),
            Do::Seen(until) => self.downloads.seen(until),
        }
        self.show_downloads()
    }

    /// The user takes files of a card into the hand. `place`: where they are shown in the window `from`.
    fn lift(&mut self, of: Which, paths: &[PathBuf], place: [f32; 4], from: HWND) -> Result<()> {
        if self.hands.iter().any(Hand::is_held) { return Ok(()) }
        let all: Vec<_> = if of == Which::Phone { self.post.all.all().iter().map(|i| &i.file).collect() } else { self.downloads.all().iter().collect() };
        let files: Vec<_> = all.into_iter().filter(|f| paths.contains(&f.path)).cloned().collect();
        if files.is_empty() { return Ok(()) }
        let (home, scale, kind) = if let Some(c) = self.cards.iter_mut().find(|c| c.hwnd == from) { c.lose_mouse(); let (r, s) = c.on_screen(place); (r, s, Origin::Card(place[2])) }
            else if let Some(p) = self.popup.as_mut().filter(|p| p.hwnd == from) { p.lose_mouse(); let (r, s) = p.on_screen(place); (r, s, Origin::Line(place[2])) }
            else { return Ok(()) };
        let mut at = POINT::default();
        unsafe { GetCursorPos(&mut at)?; }
        self.hands.push(Hand::new(self.paint.clone(), &self.settings, self.light, Taken { files: &files, of, from, place: kind, home, scale, at }, self.teller(M_HAND))?);
        #[cfg(feature = "probe")]
        if let Some(h) = self.hands.last() { probe::prepare(h.hwnd); }
        // They come from the phone card, or are still over the card they were taken from.
        for c in &self.cards { c.close(of == Which::Phone || c.hwnd == from); }
        if of == Which::Phone { self.post.all.lift(paths); return self.show_phone() }
        for p in paths { self.downloads.lift(p); }
        self.show_downloads()
    }

    /// The files are no longer in the hand.
    fn put(&mut self, of: Which, ends: Vec<(PathBuf, Landed)>, from: HWND, click: Option<POINT>) -> Result<()> {
        let back = ends.iter().all(|e| e.1 == Landed::Back);
        if click.is_none() {
            let moved = ends.iter().any(|(from, e)| matches!(e, Landed::Away) || matches!(e, Landed::At(to) if to != from));
            note!("A file was dragged off a card. ", if back { "Nobody took it" } else if moved { "It is somewhere else now" } else { "A program has read it" });
        }
        if of == Which::Phone { self.post.all.land(&ends, now()); self.show_phone()?; } else {
            for (path, how) in ends { self.downloads.land(&path, how, now()); }
            self.show_downloads()?;
        }
        let Some(c) = self.cards.iter_mut().find(|c| c.hwnd == from).filter(|_| back) else { return Ok(()) };
        let act = c.put_back(of, click)?;
        self.remember();
        act.map_or(Ok(()), |a| self.act(a, from))
    }

    fn hand_message(&mut self, m: u32, w: WPARAM, l: LPARAM, h: HWND) -> Result<()> {
        let Some(i) = self.hands.iter().position(|x| x.hwnd == h) else { return Ok(()) };
        let hand = &mut self.hands[i];
        match hand.message(m, w, l)? {
            Goes::Nothing => Ok(()),
            Goes::Back(click) => { let (of, from, all) = (hand.of, hand.from, hand.files.iter().map(|f| (f.clone(), Landed::Back)).collect()); self.open_cards(); self.put(of, all, from, click) }
            Goes::Gone => { self.hands.remove(i); self.open_cards(); Ok(()) }
        }
    }

    /// The cards take files again, unless some of them are still on their way from here.
    fn open_cards(&self) { if !self.hands.iter().any(Hand::is_held) { for c in &self.cards { c.close(false); } } }

    /// Another program has said something about the files in the hand.
    fn hear(&mut self) -> Result<()> {
        let mut done = vec![];
        for h in &mut self.hands { if let Some(end) = h.hear()? { done.push((h.of, end, h.from)); } }
        for (of, ends, from) in done { self.put(of, ends, from, None)?; }
        self.hands.retain(|h| !h.is_gone());
        self.open_cards();
        Ok(())
    }

    /// Opens or closes the line to Claude Code. Without the Claude card nothing of it runs.
    fn listen(&mut self, on: bool) {
        let control = self.control;
        if on == self.desk.is_some() { return }
        let window = control.0 as usize;
        self.desk = if on { Desk::open(&line::name(), move || unsafe { let _ = PostMessageW(Some(HWND(window as _)), M_CLAUDE, WPARAM(0), LPARAM(0)); }).noted("The line to Claude Code could not be opened") } else { None };
        unsafe {
            if let Some(d) = &self.desk { d.ask_usage(Duration::ZERO); SetTimer(Some(control), T_USAGE, USAGE_MS, None); }
            else { for t in [T_USAGE, T_RESET, T_MINUTE] { let _ = KillTimer(Some(control), t); } }
        }
    }

    /// What the Claude card shows now.
    fn view(&mut self) -> Option<words::View> {
        let mut view = self.desk.as_ref()?.sessions(|s| words::view(s, &mut self.attention, &self.settings.claude, now()));
        if self.full { view.brief = None; }
        Some(view)
    }

    /// Whoever has Claude in front on one monitor sees the news there, so the other monitors need not tell them.
    fn give(&mut self, view: &words::View) -> Result<()> {
        let told = self.cards.iter().any(|c| c.front() == Which::Claude && c.chosen() == Which::Claude);
        let (brief, edge) = if told { (None, None) } else { (view.brief, view.edge) };
        for c in &mut self.cards { c.set_view(words::View { brief, edge, ..view.clone() })?; }
        self.show_choice()
    }

    /// Which card the user wants to see on each monitor.
    fn remember(&mut self) { for c in &self.cards { if !c.chosen().is_passing() { self.fronts.set(c.taskbar.monitor, c.chosen()); } } }

    fn show_song(&mut self) -> Result<()> {
        let song = self.song();
        self.tell(|c| c.set_song(song.clone()))?;
        let Some(p) = self.popup.as_mut().filter(|p| p.of() == Some(Which::Music) && !p.leaving) else { return Ok(()) };
        match &song { Some(s) => p.set_song(s), None => p.close() }
    }

    /// Shows something new on every card. Another card may come to the front because of it.
    fn tell(&mut self, new: impl Fn(&mut Card) -> Result<()>) -> Result<()> {
        let fronts = |all: &[Card]| all.iter().map(Card::front).collect::<Vec<_>>();
        let before = fronts(&self.cards);
        for c in &mut self.cards { new(c)?; }
        self.show_choice()?;
        let after = fronts(&self.cards);
        if after == before { return Ok(()) }
        self.remember();
        if !after.contains(&Which::Claude) { self.attention.left(now()); }
        self.show_claude()
    }

    /// The user did something with the timer.
    fn count(&mut self, c: Count) -> Result<()> {
        self.clock.apply(c, now());
        self.clock_file.write(self.clock.text());
        self.show_clock()
    }

    /// Shows the timer everywhere, and rings if it has just come to its end.
    fn show_clock(&mut self) -> Result<()> {
        let now = now();
        let over = self.settings.timer.on && self.clock.state(now) == State::Over;
        if !over { self.bell = None; }
        unsafe {
            match self.clock.end().filter(|end| *end > now) { Some(end) => { SetTimer(Some(self.control), T_CLOCK, (end - now).min(LONG_MS) as u32 + 1, None); } None => { let _ = KillTimer(Some(self.control), T_CLOCK); } }
        }
        let clock = self.clock.clone();
        if let Some(p) = &mut self.popup { p.set_clock(&clock)?; }
        self.tell(|c| c.set_clock(&clock))
    }

    /// The end of a timer has come, or time has jumped: the PC woke up, or somebody set the clock.
    fn check_clock(&mut self) -> Result<()> {
        // After a long sleep it is too late to ring. The card tells it anyway.
        let fresh = self.clock.end().is_some_and(|end| (end..end + MINUTE).contains(&now()));
        if fresh && self.settings.timer.on && self.bell.is_none() { self.bell = Bell::ring(self.settings.timer.ring); }
        self.show_clock()
    }

    fn show_claude(&mut self) -> Result<()> {
        let Some(view) = self.view() else { return Ok(()) };
        self.diary.claude(view.front.or(view.news).or(view.edge));
        self.give(&view)?;
        if self.popup.as_ref().is_some_and(|p| !p.leaving && p.of() == Some(Which::Claude)) && let Some((all, asking)) = self.overview() && let Some(p) = &mut self.popup { p.show(all, asking)?; }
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

    /// Opens the window that belongs to `what` above these cards, or closes the one that is open.
    fn toggle(&mut self, what: Which, card: HWND) -> Result<()> {
        if let Some(p) = self.popup.as_mut().filter(|p| !p.leaving) { return p.close() }
        self.end_popup()?;
        let Some((bar, left)) = self.cards.iter().find(|c| c.hwnd == card).map(|c| (c.taskbar.bar, c.ends().0)) else { return Ok(()) };
        let song = self.song();
        let with = match what {
            Which::Music => { let (Some(song), Some(m)) = (&song, &self.media) else { return Ok(()) }; m.send(Cmd::Watch(true)); With::Music(song) }
            Which::Claude => { let Some((all, asking)) = self.overview() else { return Ok(()) }; With::Claude(all, asking) }
            Which::Timer => With::Timer(&self.clock),
            Which::Downloads => With::Downloads(&self.downloads),
            Which::Phone => { self.post.open(); let (side, code) = self.post.view(); With::Phone(&self.post.all, side, code) }
        };
        let mut p = Popup::new(self.paint.clone(), &self.settings, self.light, left, &bar, with)?;
        p.arrive()?;
        self.popup = Some(p);
        if let Some(c) = self.cards.iter_mut().find(|c| c.hwnd == card) { c.hold(true)?; }
        if what != Which::Claude { return Ok(()) }
        // Whoever opens it sees all the news.
        self.attention.read(now());
        self.show_claude()
    }

    /// Asks which of the cards with news the user wants to see.
    fn pick(&mut self, card: HWND) -> Result<()> {
        if let Some(p) = self.popup.as_mut().filter(|p| !p.leaving) { return p.close() }
        self.end_popup()?;
        let Some(c) = self.cards.iter_mut().find(|c| c.hwnd == card) else { return Ok(()) };
        // Its icons are above the one in the sign.
        let (bar, left) = (c.taskbar.bar, c.ends().1);
        let mut p = Popup::new(self.paint.clone(), &self.settings, self.light, left, &bar, With::Choice(&c.told()))?;
        p.arrive()?;
        c.hold(true)?;
        (self.popup, self.above) = (Some(p), Some(card));
        Ok(())
    }

    /// The list of cards with news says what is the case now.
    fn show_choice(&mut self) -> Result<()> {
        let Some(p) = self.popup.as_mut().filter(|p| !p.leaving && p.of().is_none()) else { return Ok(()) };
        match self.cards.iter().find(|c| Some(c.hwnd) == self.above).map(|c| c.told()).filter(|all| !all.is_empty()) { Some(all) => p.set_choice(&all), None => p.close() }
    }

    /// Opens the window of a card that may not be there right now, above the cards of the main monitor if there are any.
    fn open_window(&mut self, of: Which) -> Result<()> {
        if self.paused { return Ok(()) }
        // Whoever asks for it wants its card back as well.
        if of == Which::Phone { self.post.all.unhide(); self.show_phone()?; }
        let main = screens::all().into_iter().find(|m| m.main).map(|m| m.id);
        let Some(card) = self.cards.iter().filter(|c| !c.taskbar.covered).max_by_key(|c| Some(c.taskbar.monitor) == main).map(|c| c.hwnd) else { return Ok(()) };
        self.toggle(of, card)
    }

    /// The windows the tray menu offers, because their card is not there all the time.
    fn offers(&self) -> Vec<Which> {
        let s = &self.settings;
        [(Which::Timer, s.timer.on), (Which::Downloads, s.downloads.on && !self.downloads.is_empty()), (Which::Phone, s.phone.on)].into_iter().filter(|o| o.1 && !self.paused).map(|o| o.0).collect()
    }

    fn end_popup(&mut self) -> Result<()> {
        match self.popup.take().and_then(|p| p.of()) { Some(Which::Music) => if let Some(m) = &self.media { m.send(Cmd::Watch(false)); }, Some(Which::Phone) => self.post.close(), _ => {} }
        for c in &mut self.cards { c.hold(false)?; }
        Ok(())
    }

    fn popup_message(&mut self, m: u32, w: WPARAM, l: LPARAM) -> Result<()> {
        let Some(p) = &mut self.popup else { return Ok(()) };
        let hwnd = p.hwnd;
        match p.message(m, w, l)? {
            Next::Nothing => Ok(()),
            Next::Close => p.close(),
            Next::Gone => self.end_popup(),
            Next::Do(a) => {
                // What was started counts on the card. After the end there is nothing left to do here either.
                let done = match &a { Act::Fetch(_) | Act::Open(_) | Act::Source { .. } | Act::Settings | Act::File(Do::Open(_) | Do::Show(_) | Do::Folder | Do::Visit(_)) | Act::Phone(kit::exchange::Cmd::Open(_) | kit::exchange::Cmd::Show(_)) | Act::Timer(Count::Start { .. } | Count::Stopwatch) => true, Act::Timer(Count::Stop) => self.clock.state(now()) == State::Over, _ => false };
                if done { p.close()?; }
                self.act(a, hwnd)
            }
        }
    }

    /// Does what the window `from` asked for.
    fn act(&mut self, a: Act, from: HWND) -> Result<()> {
        let ask = |age| if let Some(d) = &self.desk { d.ask_usage(age) };
        match a {
            Act::Music(c) => if let Some(m) = &self.media { m.send(c) },
            Act::Source { app, title } => front::player(app, title),
            Act::Answer(id, a) => if let Some(d) = &self.desk { d.answer(id, a) },
            Act::Look(Which::Downloads) => { self.downloads.look(now()); return self.show_downloads() }
            Act::Look(Which::Phone) => { self.post.check(); return self.show_phone() }
            Act::Look(_) => ask(RECENT),
            Act::Refresh => ask(FRESH),
            Act::Timer(c) => return self.count(c),
            Act::File(c) => return self.file(c),
            Act::Phone(c) => return self.send(c),
            Act::Lift(of, files, place) => return self.lift(of, &files, place, from),
            Act::Above(w) => return self.toggle(w, from),
            Act::Open(pid) => front::terminal(pid),
            Act::Settings => open_settings(),
            Act::Pick => return self.pick(from),
            Act::Fetch(w) => {
                if let Some(c) = self.cards.iter_mut().find(|c| Some(c.hwnd) == self.above) { c.fetch(w)?; }
                return self.act(Act::Chosen(w), from)
            }
            Act::Chosen(w) => {
                // Whoever puts it aside has noticed that the time is over.
                if w != Which::Timer && self.settings.timer.on && self.clock.state(now()) == State::Over { self.count(Count::Stop)?; }
                if w == Which::Claude { self.attention.taken() } else { self.attention.put_aside(now()) }
                self.remember();
                // Whatever was in front until now has been seen, on every monitor.
                self.show_downloads()?;
                self.show_phone()?;
                return self.show_claude()
            }
        }
        Ok(())
    }

    /// Nobody would miss the cards for a second, and nothing would be lost that is only in our memory.
    fn is_calm(&self) -> bool {
        let cards: Vec<_> = self.cards.iter().map(|c| c.hwnd).collect();
        !self.full && self.popup.is_none() && self.hands.is_empty() && self.bell.is_none() && self.downloads.is_empty() && self.post.is_calm()
            && self.cards.iter().all(|c| c.told().is_empty()) && self.desk.as_ref().is_none_or(|d| d.sessions(|s| !s.busy())) && !renew::is_near(&cards)
    }

    fn start(&mut self) {
        let Err(e) = self.arrange() else { return };
        if self.failed == 0 { Err::<(), _>(e).noted("The cards could not be shown yet, trying again"); }
        self.failed += 1;
        if self.failed < TRIES { unsafe { SetTimer(Some(self.control), T_START, TRY_MS, None); } } else { journal::problem!("The cards could not be shown for a minute, so this was given up"); }
    }

    fn control_message(&mut self, m: u32, w: WPARAM) -> Result<()> {
        let control = self.control;
        let timer = |id, ms| unsafe { SetTimer(Some(control), id, ms, None); };
        match m {
            M_SONG => self.show_song()?,
            M_BAR => {
                self.arrange()?;
                // Also after a change of full screen: Explorer moves its taskbar a moment later.
                if matches!(w.0 as u32, EVENT_SYSTEM_FOREGROUND | EVENT_OBJECT_LOCATIONCHANGE) { timer(T_SOON, 200); timer(T_LATER, 2000); }
            }
            M_BUTTONS => self.arrange()?,
            M_HAND => self.hear()?,
            M_CLAUDE => self.show_claude()?,
            M_UPDATE => { diary::update(w.0 as i32); if self.renew.heard(w) { timer(T_UPDATE, renew::AGAIN) } }
            M_FILES => {
                for (n, shot) in [(&self.inbox, false), (&self.shots, true)].into_iter().filter_map(|(i, shot)| Some((i.as_ref()?, shot))).flat_map(|(i, shot)| i.take().into_iter().map(move |n| (n, shot))) { self.diary.files(&n, shot); if let (News::Begun(f), Some(t)) = (&n, &self.traffic) { t.begin(f.clone()); } self.downloads.take(n); }
                if let Some((loads, news)) = self.traffic.as_ref().map(Traffic::take) {
                    for n in news { self.diary.files(&n, false); self.downloads.take(n); }
                    self.downloads.set_loads(loads, now());
                }
                self.diary.folder(self.inbox.as_ref().is_some_and(Inbox::is_lost));
                self.show_downloads()?
            }
            M_PHONE => self.hear_phones(w)?,
            store::CODE => self.show_code()?,
            store::FORGET => self.send(kit::exchange::Cmd::Forget)?,
            // A disk or a stick was plugged in. The folder may be on it.
            WM_DEVICECHANGE if [&self.inbox, &self.shots].into_iter().flatten().any(Inbox::is_lost) => self.arrange()?,
            WM_HOTKEY => self.open_window(Which::Timer)?,
            WM_TIMECHANGE => self.check_clock()?,
            WM_POWERBROADCAST if w.0 as u32 == PBT_APMSUSPEND => note!("The PC goes to sleep"),
            WM_POWERBROADCAST if w.0 as u32 == PBT_APMRESUMEAUTOMATIC => { note!("The PC woke up"); self.check_clock()? }
            // Not while somebody plays: it would cost them a moment, and they do not look at it anyway.
            WM_TIMER if w.0 == T_USAGE => { self.diary.memory(); if let Some(d) = &self.desk && !self.full { d.ask_usage(RECENT) } }
            WM_TIMER => {
                unsafe { let _ = KillTimer(Some(self.control), w.0); }
                match w.0 {
                    T_RESET => { self.show_claude()?; if let Some(d) = &self.desk { d.ask_usage(FRESH) } }
                    T_MINUTE => self.show_claude()?,
                    T_CLOCK => self.check_clock()?,
                    T_FILES => self.show_downloads()?,
                    T_PHONE => self.show_phone()?,
                    T_START => self.start(),
                    T_UPDATE => if self.settings.updates.by_itself { self.renew.search(control, M_UPDATE) },
                    _ => self.arrange()?,
                }
            }
            WM_DISPLAYCHANGE => timer(T_SOON, 500),
            WM_SETTINGCHANGE => {
                self.paint.motion.read();
                let light = light_taskbar();
                if light != self.light {
                    self.light = light;
                    self.change(self.settings.clone())?;
                }
                timer(T_SOON, 200)
            }
            _ if m == self.created => { note!("Windows started its taskbar again"); self.watched.clear(); self.tray.add(); self.arrange()? }
            _ => {}
        }
        // Whatever has changed, now may be a good moment.
        if self.renew.ready && self.settings.updates.by_itself && self.is_calm() { note!("Nobody needs the cards right now, so the new version is swapped in"); self.renew.swap(); }
        Ok(())
    }
}

/// Starts the settings app, or brings it to the front. On its own thread, because starting a program can take
/// a moment and our window thread must never wait (see guard.rs).
fn open_settings() {
    std::thread::spawn(|| {
        let started = std::env::current_exe().and_then(|here| std::process::Command::new(here.with_file_name("wincay-settings.exe")).spawn());
        started.noted("The settings could not be opened");
    });
}

fn open_menu(at: POINT) {
    let Some((control, paused, offers)) = APP.with(|a| a.try_borrow().ok()?.as_ref().map(|a| (a.control, a.paused, a.offers()))) else { return };
    match tray::menu(control, at, paused, &offers) {
        Some(Choice::Settings) => open_settings(),
        Some(Choice::Open(w)) => APP.with(|a| if let Ok(mut a) = a.try_borrow_mut() && let Some(a) = a.as_mut() { a.open_window(w).noted("The window of a card could not be opened"); }),
        Some(Choice::Quit) => { note!("Ended: Quit was clicked in the tray menu"); unsafe { let _ = DestroyWindow(control); } }
        Some(Choice::Pause) => APP.with(|a| if let Ok(mut a) = a.try_borrow_mut() && let Some(a) = a.as_mut() { a.paused = !paused; a.arrange().noted("The cards could not be shown or hidden"); }),
        None => {}
    }
}

/// What the program is started with after a hang.
const AGAIN: &str = "again";

/// The hidden window that belongs to the program and not to one card.
fn main_window(h: HWND) -> bool { unsafe { GetClassLongPtrW(h, GCL_CBWNDEXTRA) == 8 } }

extern "system" fn window_proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match m {
        WM_CLOSE if main_window(h) => note!("Ended: another program asked for it, like the setup or an update"),
        WM_ENDSESSION if w.0 != 0 && main_window(h) => note!("Ended: Windows signed out or shut down"),
        WM_DESTROY if main_window(h) => { unsafe { PostQuitMessage(0) }; return LRESULT(0) }
        WM_MOUSEACTIVATE if unsafe { GetWindowLongPtrW(h, GWL_EXSTYLE) } as u32 & WS_EX_NOACTIVATE.0 != 0 => return LRESULT(MA_NOACTIVATE as isize),
        WM_CTLCOLOREDIT => return edit::colors(HDC(w.0 as _)),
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
        let shown = APP.with(|a| a.try_borrow_mut().is_ok_and(|mut a| a.as_mut().is_some_and(|a| { let _busy = Busy::start("the settings changed"); journal::step("the settings changed"); a.change(new).noted("The new settings could not be shown").is_some() })));
        return LRESULT(shown as isize)
    }
    // Messages that Windows sends while we are already working (for example during a resize)
    // find the app borrowed and take the default path.
    APP.with(|a| {
        let Ok(mut a) = a.try_borrow_mut() else { return };
        let Some(app) = a.as_mut() else { return };
        let at = if h == app.control { At::Program } else if app.popup.as_ref().is_some_and(|p| p.hwnd == h) { At::Above } else if app.hands.iter().any(|x| x.hwnd == h) { At::Hand } else { At::Card };
        let what = diary::happening(at, m, w);
        if let Some(what) = what { journal::step(what); }
        let _busy = Busy::start(what.unwrap_or("something small"));
        let done = match at {
            At::Program => app.control_message(m, w),
            At::Above => app.popup_message(m, w, l),
            At::Hand => app.hand_message(m, w, l, h),
            At::Card => match app.cards.iter_mut().find(|c| c.hwnd == h).map(|c| c.message(m, w, l)) {
                Some(Ok(Some(a))) => {
                    // After a guess was checked, show the player's real state even if nothing changed.
                    let checked = m == WM_TIMER && matches!(a, Act::Music(_));
                    app.act(a, h).and_then(|_| if checked { app.control_message(M_SONG, WPARAM(0)) } else { Ok(()) })
                }
                Some(Err(e)) => Err(e),
                _ => Ok(()),
            }
        };
        done.noted(diary::failed(at));
    });
    // Windows would pass the wheel on to the taskbar, and we would wait for Explorer's answer.
    if m == WM_MOUSEWHEEL { return LRESULT(0) }
    unsafe { DefWindowProcW(h, m, w, l) }
}

pub fn prepare_thread() -> Result<DispatcherQueueController> {
    unsafe {
        let instance = GetModuleHandleW(None)?.into();
        for (class, extra) in [(store::CARDS, 8), (card::CLASS, 0), (popup::CLASS, 0), (hand::CLASS, 0)] {
            RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(window_proc), hInstance: instance, lpszClassName: class, cbWndExtra: extra, hCursor: LoadCursorW(None, IDC_ARROW)?, ..Default::default() });
        }
        Ok(CreateDispatcherQueueController(DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_STA })?)
    }
}

fn main() {
    update::answer_if_asked();
    phone::answer_if_asked();
    if run().noted("Ended: the cards could not start").is_none() { std::process::exit(1) }
}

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
        journal::open("Cards");
        diary::started();
        again::prepare(AGAIN, again::SETTLED);
        // A normal top-level window, because message-only windows miss "TaskbarCreated" and display changes.
        let control = CreateWindowExW(WS_EX_TOOLWINDOW, store::CARDS, w!("Wincay cards"), WS_POPUP, 0, 0, 0, 0, None, None, Some(GetModuleHandleW(None)?.into()), None)?;
        let clock_file = Keep::new(store.file("timer.json"));
        let mut app = App {
            control,
            created: RegisterWindowMessageW(w!("TaskbarCreated")),
            settings: store.load(),
            media: None,
            desk: None,
            attention: Attention::default(),
            fronts: Fronts::load(Keep::new(store.file("fronts.txt"))),
            paint: Rc::new(Painter::new()?),
            cards: vec![],
            popup: None,
            above: None,
            clock: Clock::parse(&clock_file.read()),
            clock_file,
            bell: None,
            hotkey: Hotkey::new(control),
            inbox: None, shots: None, traffic: None,
            downloads: Downloads::default(),
            post: Post::new(&store),
            hands: vec![],
            watch: None,
            watched: vec![],
            buttons: Buttons::default(),
            light: light_taskbar(),
            full: false,
            paused: false,
            failed: 0,
            tray: Tray::new(control, M_TRAY),
            renew: Renew::default(),
            diary: Diary::default(),
        };
        #[cfg(feature = "probe")]
        let tray = !probe::hidden();
        #[cfg(not(feature = "probe"))]
        let tray = true;
        if tray { app.tray.add(); }
        app.start();
        app.check_clock().noted("The timer could not be shown");
        SetTimer(Some(control), T_UPDATE, renew::FIRST, None);
        APP.set(Some(app));
        let mut m = MSG::default();
        while GetMessageW(&mut m, None, 0, 0).as_bool() {
            // Only the field of the timer needs letters.
            let _ = TranslateMessage(&m);
            DispatchMessageW(&m);
        }
        APP.set(None);
    }
    Ok(())
}
