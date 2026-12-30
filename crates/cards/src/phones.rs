//! The program's side of the phone card: the server that phones talk to, the list of everything that goes back and forth, and
//! what the user does with it.
use crate::stock::{Found, Stock};
use crate::*;
use kit::exchange::{Cmd as Do, Exchange, Kept, Side, Way};
use kit::settings;
use kit::{icon, picture};
use phone::{Gate, Phones, Setup};
use std::path::Path;

/// Told by the thread that has asked Windows to let phones in.
const LET_IN: usize = 1;
/// Pixels of a picture in the list on a phone, where every point has up to three of them.
const PREVIEW: u32 = 480;

pub struct Post {
    pub all: Exchange,
    /// Where the list of it is kept, and what was last written there. None: the old list has not been read yet, so nothing may be written.
    file: Keep,
    text: Option<String>,
    /// Where the phones are remembered.
    known: PathBuf,
    /// Looks at the files. Only since the card was first switched on.
    stock: Option<Stock>,
    /// Only while the card is on.
    phones: Option<Phones>,
    side: Side,
    /// The phones that already had the page open when the code came up. One more means that somebody has scanned it.
    here: Vec<String>,
    /// Windows asks the user whether phones may come in, and what the window showed until then. After a yes it comes back.
    asked: Option<Side>,
    back: bool,
    /// Whether the window is open.
    open: bool,
}

/// A picture in small, for the page.
fn small(file: &Path) -> Option<Vec<u8>> { picture::jpeg(&icon::photo(file, std::fs::metadata(file).ok()?.len())?, PREVIEW).ok() }

impl Post {
    pub fn new(store: &Store) -> Self {
        Self { all: Exchange::default(), file: Keep::new(store.file("phone.json")), text: None, known: store.file("phones.json"), stock: None, phones: None, side: Side::Files, here: vec![], asked: None, back: false, open: false }
    }

    /// Starts or ends everything, and passes changed settings on. `tell` is called on other threads whenever there is something new.
    pub fn run(&mut self, on: bool, s: &settings::Phone, tell: impl Fn() + Send + Sync + Copy + 'static) {
        if !on { if self.phones.take().is_some() { self.all.set_board(Default::default(), now()); } return }
        if self.stock.is_none() {
            let stock = Stock::new(tell);
            stock.load(Kept::read(&self.file.read()));
            self.stock = Some(stock);
        }
        let Some(folder) = s.folder.clone().or_else(inbox::downloads) else { return };
        match &self.phones {
            Some(p) => p.set_folder(folder),
            None => self.phones = Phones::start(Setup { folder, phones: self.known.clone(), small, alone: ALONE }, tell).noted("Phones cannot reach this PC"),
        }
    }

    /// What has happened since the last time.
    fn hear(&mut self) {
        let now = now();
        if let Some(p) = &self.phones {
            let (mut sent, news) = (0, p.news());
            for n in news {
                match n {
                    phone::News::Came { phone, files } => { diary::came(files.len()); if let Some(s) = &self.stock { s.came(phone, files); } }
                    phone::News::Sent { id, phone } => { sent += 1; self.all.sent(id, &phone, now); }
                    phone::News::Broke { .. } => note!("A transfer from a phone ended before everything was there"),
                }
            }
            if sent > 0 { diary::sent(sent); }
            self.all.set_board(p.board(), now);
        }
        for f in self.stock.as_ref().map(Stock::take).unwrap_or_default() {
            match f {
                Found::Kept(files) => { self.text = Some(self.file.read()); self.all.restore(files) }
                Found::Gone(files) => self.all.gone(&files),
                Found::Came(phone, files) => self.all.came(&phone, files, now),
            }
        }
        if self.side == Side::Code && self.phones_here().iter().any(|p| !self.here.contains(p)) { self.turn(Side::Files); }
        // Without a phone and without files there is only one thing to do.
        if self.open && self.side == Side::Files && self.all.board().gate == Gate::Open && self.all.is_idle() { self.turn(Side::Code); }
    }

    fn phones_here(&self) -> Vec<String> { self.all.board().phones.iter().filter(|p| p.here).map(|p| p.id.clone()).collect() }

    /// Turns the window to its other side. The code only counts while somebody can see it.
    fn turn(&mut self, to: Side) {
        self.side = to;
        self.here = self.phones_here();
        let Some(p) = &self.phones else { return };
        if to != Side::Code { p.end_code(); } else if p.code().is_none() { p.new_code(); }
    }

    /// The window opens.
    pub fn open(&mut self) {
        self.open = true;
        self.turn(Side::Files);
        self.hear();
        // Whoever has never scanned the code needs it first, also when files are waiting.
        if self.side == Side::Files && self.all.board().gate == Gate::Open && self.all.board().phones.is_empty() { self.turn(Side::Code); }
        // Somebody may have deleted files, or changed something about the firewall.
        self.check();
        if let Some(p) = &self.phones { p.look(); }
    }
    pub fn close(&mut self) { self.open = false; self.turn(Side::Files); }

    /// What the window shows.
    pub fn view(&self) -> (Side, Option<String>) { (self.side, self.phones.as_ref().filter(|_| self.side == Side::Code).and_then(Phones::code)) }

    pub fn check(&self) { if let Some(s) = &self.stock { s.check(self.all.paths()); } }

    /// Nothing is on its way, and nothing is only in our memory.
    pub fn is_calm(&self) -> bool {
        let b = self.all.board();
        b.coming.is_empty() && b.going.is_empty() && !b.phones.iter().any(|p| p.here) && self.all.all().iter().all(|i| i.way == Way::Waits)
    }
}

/// The tests never open a door for others, and they are always at the same place.
const ALONE: Option<u16> = if cfg!(feature = "probe") { Some(47421) } else { None };

impl App {
    /// Something is new: with a phone, with files that are held over a card, or with those we have looked at.
    pub fn hear_phones(&mut self, what: WPARAM) -> Result<()> {
        if what.0 == LET_IN { self.post.back = true; if let Some(p) = &self.post.phones { p.look(); } }
        self.post.hear();
        let mut given = vec![];
        for c in &mut self.cards { if let Some(files) = c.listen() { self.post.all.put(files); given.push(c.hwnd); } }
        #[cfg(feature = "probe")]
        if probe::wants("open") { self.open_window(Which::Phone)?; }
        #[cfg(feature = "probe")]
        if probe::wants("leave") { for id in self.post.phones_here() { self.send(Do::Leave(id))?; } }
        #[cfg(feature = "probe")]
        for f in probe::given() { self.post.all.put(stock::read(vec![f])); }
        self.show_phone()?;
        for c in self.cards.iter_mut().filter(|c| given.contains(&c.hwnd)) { c.given()?; }
        self.remember();
        if self.post.back && matches!(self.post.all.board().gate, Gate::Open | Gate::NoNetwork | Gate::Blocked) {
            self.post.back = false;
            // It closes when Windows asks, because then another window is in front.
            if self.popup.as_ref().is_none_or(|p| p.leaving) { self.open_window(Which::Phone)?; }
            if self.post.asked.take() == Some(Side::Code) { return self.send(Do::Turn(Side::Code)) }
        }
        Ok(())
    }

    pub fn show_phone(&mut self) -> Result<()> {
        let now = now();
        let next = self.post.all.tidy(now);
        unsafe { match next { Some(ms) => { SetTimer(Some(self.control), T_PHONE, ms as u32 + 1, None); } None => { let _ = KillTimer(Some(self.control), T_PHONE); } } }
        let text = self.post.all.text();
        if let Some(old) = self.post.text.as_mut().filter(|old| **old != text) { self.post.file.write(text.clone()); *old = text; }
        if let Some(p) = &self.post.phones { p.offer(self.post.all.offers()); }
        // Whoever has the card in front on one monitor sees them there.
        if self.cards.iter().any(|c| c.has_shown(Which::Phone)) { self.post.all.look(now); }
        let mut shown = self.post.all.shown(now);
        #[cfg(feature = "probe")]
        probe::phone(&self.post.all, &shown, self.downloads.all().len(), self.post.view());
        if self.full { (shown.news, shown.begun) = (None, None); }
        if let Some(p) = self.popup.as_mut().filter(|p| !p.leaving && p.of() == Some(Which::Phone)) { let (side, code) = self.post.view(); p.set_phone(&self.post.all, side, code.as_deref())?; }
        self.tell(|c| c.set_phone(&shown))
    }

    /// Somebody wants to connect a phone, and has said so in the settings.
    pub fn show_code(&mut self) -> Result<()> {
        if self.popup.as_ref().is_none_or(|p| p.leaving || p.of() != Some(Which::Phone)) { self.open_window(Which::Phone)?; }
        self.send(Do::Turn(Side::Code))
    }

    /// The user did something with the phone card or its window.
    pub fn send(&mut self, c: Do) -> Result<()> {
        let phones = self.post.phones.as_ref();
        match c {
            Do::Open(f) => { front::open(f); return Ok(()) }
            Do::Show(f) => { front::in_folder(f); return Ok(()) }
            Do::Allow => { self.post.asked = Some(self.post.side); let_in(self.control); return Ok(()) }
            Do::Remove(f) => self.post.all.remove(&f),
            Do::Clear => self.post.all.clear(),
            Do::Hide => self.post.all.hide(),
            Do::Seen(until) => self.post.all.seen(until),
            Do::Stop(id) => if let Some(p) = phones { p.stop(id) },
            Do::Leave(id) => if let Some(p) = phones { p.leave(&id) },
            Do::Forget => if let Some(p) = phones { p.forget() },
            Do::Turn(side) => self.post.turn(side),
        }
        // What the server has changed is already on its board.
        self.post.hear();
        self.show_phone()
    }
}

/// Windows asks the user whether phones may reach this PC. That takes as long as they need.
fn let_in(control: HWND) {
    let control = control.0 as usize;
    std::thread::spawn(move || {
        match std::env::current_exe().map_err(journal::Error::from).and_then(|p| phone::let_in(&p)).noted("Windows' firewall could not be opened for phones") {
            Some(true) => { note!("Phones in the same network may reach this PC now"); unsafe { let _ = PostMessageW(Some(HWND(control as _)), M_PHONE, WPARAM(LET_IN), LPARAM(0)); } }
            Some(false) => note!("The user did not want to let phones in"),
            None => {}
        }
    });
}
