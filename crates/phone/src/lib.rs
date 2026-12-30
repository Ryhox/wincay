//! Files from a phone to this PC and back. A phone scans a code, which opens our app on it and tells it where this PC is. The app
//! comes from the internet, the files go straight from one to the other.
mod arriving;
mod braid;
mod crypto;
mod direct;
mod gate;
mod http;
mod hub;
mod line;
mod names;
mod stun;
mod web;
mod zip;

pub use arriving::is_part;
pub use hub::{Board, Gate, Known, Moving, News, Offer, What};
pub use zip::inside;
use journal::{Noted, Result};
use hub::Hub;
use std::net::{Ipv4Addr, TcpListener, TcpStream, UdpSocket};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use windows::Win32::System::Com::{COINIT, COINIT_APARTMENTTHREADED, COINIT_MULTITHREADED, CoInitializeEx, CoUninitialize};
use windows::Win32::System::SystemInformation::{ComputerNamePhysicalDnsHostname, GetComputerNameExW};
use windows::core::PWSTR;

/// Where the app is.
const APP: &str = "https://wincay.ryhox.dev/transfer";
/// We are always at the same place, so that a phone finds us again. If another program has taken it, one of the next.
const PORT: u16 = 47321;
const TRIES: u16 = 10;
/// Whoever was there before us may need a moment to go, for example we ourselves before an update.
const LEAVES: Duration = Duration::from_millis(100);
/// After a change of the network more of them follow.
const SETTLES: Duration = Duration::from_millis(500);
/// More phones at the same time would be somebody who wants to do harm.
const LINES: usize = 48;
/// Enough for a thread that only reads and writes. All that is large lies on the heap.
const STACK: usize = 256 << 10;

pub struct Setup {
    /// Where files from phones go.
    pub folder: PathBuf,
    /// Where the phones are remembered.
    pub phones: PathBuf,
    /// A file in small, as a JPEG picture. Called on a thread with COM.
    pub small: fn(&Path) -> Option<Vec<u8>>,
    /// Only for this PC itself, for tests, with this port or any one (0). Then the firewall has nothing to say.
    pub alone: Option<u16>,
}

/// Everything about phones, for as long as it lives. No call here ever waits.
#[derive(Clone)]
struct Inside { hub: Arc<Hub>, at: At, keep: PathBuf, open: Arc<Mutex<Open>>, looks: Arc<Mutex<()>>, alone: Option<u16> }
pub struct Phones { inside: Inside, _changes: Option<gate::Changes> }

/// What listens. None: nobody can get in yet.
#[derive(Default)]
struct Open { plain: Option<Door>, direct: Option<direct::Direct> }
/// The number of this PC in the network, which may change.
type At = Arc<Mutex<Option<Ipv4Addr>>>;

/// Phones can come in here until it is dropped.
struct Door { port: u16, shut: Arc<AtomicBool> }

impl Drop for Door {
    fn drop(&mut self) {
        self.shut.store(true, Ordering::SeqCst);
        // Whoever waits there for the next phone only notices when one comes, so we call ourselves.
        let _ = TcpStream::connect_timeout(&(Ipv4Addr::LOCALHOST, self.port).into(), Duration::from_secs(1));
    }
}

pub fn pc() -> String {
    let (mut name, mut n) = ([0; 256], 256);
    unsafe { if GetComputerNameExW(ComputerNamePhysicalDnsHostname, Some(PWSTR(name.as_mut_ptr())), &mut n).is_err() { return "PC".into() } }
    String::from_utf16_lossy(&name[..n as usize])
}

/// What our program with the cards is started with as an administrator, because only they may change the firewall.
const LET_IN: &str = "let-phones-in";
const KEEP_OUT: &str = "keep-phones-out";

/// COM on this thread, until this is dropped.
struct Com(bool);
impl Com { fn new(kind: COINIT) -> Self { Self(unsafe { CoInitializeEx(None, kind) }.is_ok()) } }
impl Drop for Com { fn drop(&mut self) { if self.0 { unsafe { CoUninitialize() } } } }

/// What the firewall does with phones that want to reach this program. If Windows cannot say it, our own rule counts.
fn ask_firewall(program: &Path) -> Gate {
    let _com = Com::new(COINIT_APARTMENTTHREADED);
    let rule = gate::has_rule(program);
    match gate::is_open(program, PORT).noted("Windows does not say whether its firewall lets phones in").unwrap_or(rule) { true => Gate::Open, _ if rule => Gate::Blocked, _ => Gate::Shut }
}

/// Asks the user, through Windows, whether phones in the same network may reach this program. False: they have said no. Waits
/// for the answer, so call it on a thread of its own.
pub fn let_in(program: &Path) -> Result<bool> { let _com = Com::new(COINIT_APARTMENTTHREADED); gate::raise(program, LET_IN) }

/// Takes it back, if it was ever allowed. Waits as well.
pub fn keep_out(program: &Path) -> Result<bool> { let _com = Com::new(COINIT_APARTMENTTHREADED); if gate::has_rule(program) { gate::raise(program, KEEP_OUT) } else { Ok(true) } }

/// If this is the program that was started for one of the two, it does that and ends.
pub fn answer_if_asked() {
    let change: fn(&Path) -> Result<()> = match std::env::args().nth(1).as_deref() { Some(LET_IN) => gate::open, Some(KEEP_OUT) => gate::close, _ => return };
    let com = Com::new(COINIT_APARTMENTTHREADED);
    let done = std::env::current_exe().is_ok_and(|p| change(&p).is_ok());
    drop(com);
    std::process::exit(if done { 0 } else { 1 })
}

impl Phones {
    /// `tell` is called on another thread whenever the board or the news have changed.
    pub fn start(s: Setup, tell: impl Fn() + Send + Sync + 'static) -> Result<Self> {
        let keep = s.phones.with_file_name("phone.key");
        let hub = Hub::new(s.folder, s.phones, pc(), s.small, Box::new(tell))?;
        let inside = Inside { hub, at: At::default(), keep, open: Arc::default(), looks: Arc::default(), alone: s.alone };
        let (me, waits) = (inside.clone(), Arc::new(AtomicBool::new(false)));
        // Several of them come at once when the PC changes to another network.
        let changes = gate::Changes::new(move || {
            if waits.swap(true, Ordering::SeqCst) { return }
            let (me, waits) = (me.clone(), waits.clone());
            std::thread::spawn(move || { std::thread::sleep(SETTLES); waits.store(false, Ordering::SeqCst); me.look(); });
        });
        let me = Self { inside, _changes: changes.noted("A change of the network will not be noticed") };
        me.look();
        Ok(me)
    }

    /// Looks whether phones can get in, and opens the doors if so. Again whenever the network or the firewall may have changed.
    pub fn look(&self) { let me = self.inside.clone(); std::thread::spawn(move || me.look()); }

    pub fn board(&self) -> Board { self.inside.hub.board() }
    pub fn news(&self) -> Vec<News> { self.inside.hub.news() }
    pub fn stop(&self, id: u64) { self.inside.hub.stop(id) }
    /// Everything that waits for a phone.
    pub fn offer(&self, all: Vec<Offer>) { self.inside.hub.offer(all) }
    pub fn forget(&self) { self.inside.hub.forget() }
    /// Only this one has to scan a new code.
    pub fn leave(&self, phone: &str) { self.inside.hub.leave(phone) }
    /// Where files from phones go from now on.
    pub fn set_folder(&self, folder: PathBuf) { self.inside.hub.set_folder(folder) }

    /// A new code. The phone that scans it is remembered.
    pub fn new_code(&self) { self.inside.hub.new_key().noted("There is no code for phones"); }
    /// Nobody looks at the code any more. A phone that has just scanned it still has a minute.
    pub fn end_code(&self) { self.inside.hub.end_key() }
    /// What is in the code: the app, the key, where this PC is, and how to recognise it. None: phones cannot get in, or one of
    /// them has used it already.
    pub fn code(&self) -> Option<String> {
        let (key, at, o) = (self.inside.hub.fresh()?, (*self.inside.at.lock().ok()?)?, self.inside.open.lock().ok()?);
        Some(format!("{APP}#{key}@{at}:{}{}", o.plain.as_ref()?.port, o.direct.as_ref().map_or(String::new(), |d| format!(".{}", d.print))))
    }
}

impl Drop for Phones {
    fn drop(&mut self) {
        self.inside.hub.stopped.store(true, Ordering::SeqCst);
        self.inside.hub.wake();
        let me = self.inside.clone();
        // This one says goodbye to the phones, also when the program ends right after this.
        drop(me.open.lock().map(|mut o| o.direct.take()));
        // Closing the other door takes a moment.
        std::thread::spawn(move || {
            let Ok(_only) = me.looks.lock() else { return };
            let all = me.open.lock().map(|mut o| std::mem::take(&mut *o));
            drop(all);
        });
    }
}

impl Inside {
    fn look(&self) {
        // One after the other. The other lock is only held for a moment, because the window thread needs it as well.
        let Ok(_only) = self.looks.lock() else { return };
        let (hub, alone) = (&self.hub, self.alone);
        let at = if alone.is_some() { Some(Ipv4Addr::LOCALHOST) } else { gate::address() };
        // Without permission nothing listens at all, because then Windows would ask the user by itself, and most would not know why.
        let gate = if alone.is_some() { Gate::Open } else { std::env::current_exe().map_or(Gate::Shut, |p| ask_firewall(&p)) };
        let free = gate == Gate::Open;
        if let Ok(mut a) = self.at.lock() { *a = at; }
        let Ok(open) = self.open.lock().map(|o| o.plain.is_some()) else { return };
        if hub.stopped.load(Ordering::Relaxed) { return }
        if free && !open && let Some((plain, direct)) = doors(hub, alone, &self.at, &self.keep) && let Ok(mut o) = self.open.lock() { *o = Open { plain: Some(plain), direct }; }
        hub.set_gate(if free && at.is_none() { Gate::NoNetwork } else { gate });
        // The address in the code may be another one now.
        hub.touch();
    }
}

/// Opens both ways to this PC: ordinary connections, which are faster, and the direct way for browsers that refuse those to a page
/// with a secure address. Both have the same number, so that the code only has to say one.
fn doors(hub: &Arc<Hub>, alone: Option<u16>, at: &At, keep: &Path) -> Option<(Door, Option<direct::Direct>)> {
    let from = if alone.is_some() { Ipv4Addr::LOCALHOST } else { Ipv4Addr::UNSPECIFIED };
    let bind = |port| { let l = TcpListener::bind((from, port)).ok()?; let port = l.local_addr().ok()?.port(); Some((l, UdpSocket::bind((from, port)).ok()?, port)) };
    let first = |port| (0..TRIES).find_map(|_| bind(port).or_else(|| { std::thread::sleep(LEAVES); None }));
    let free = first(alone.unwrap_or(PORT)).or_else(|| (1..TRIES).find_map(|n| bind(PORT + n)).filter(|_| alone.is_none()));
    let (plain, direct, port) = free.ok_or(journal::Error::new("No port is free")).noted("Phones cannot reach this PC")?;
    let web = Arc::new(web::Web::new(hub.clone(), port, at.clone()));
    let by_wire = web.clone();
    let direct = direct::open(direct, keep, move |mut wire| { let _com = Com::new(COINIT_MULTITHREADED); let _ = by_wire.serve(&mut wire); }).noted("Phones that refuse ordinary connections cannot reach this PC");
    let door = listen(plain, move |mut line| { let _ = line.set_write_timeout(Some(web::MOVES)); let _ = line.set_nodelay(true); let _ = web.serve(&mut line); })?;
    Some((door, direct))
}

/// Waits for phones on a thread that sleeps until one comes. Each one gets a thread of its own.
fn listen(l: TcpListener, serve: impl Fn(TcpStream) + Send + Sync + 'static) -> Option<Door> {
    let small = || std::thread::Builder::new().stack_size(STACK);
    let (door, serve, one) = (Door { port: l.local_addr().ok()?.port(), shut: Arc::default() }, Arc::new(serve), Arc::new(()));
    let shut = door.shut.clone();
    small().spawn(move || {
        // As long as this thread has it, the others do not have to set everything up again for each question.
        let _com = Com::new(COINIT_MULTITHREADED);
        for line in l.incoming() {
            if shut.load(Ordering::SeqCst) { return }
            let Ok(line) = line else { std::thread::sleep(LEAVES); continue };
            if Arc::strong_count(&one) > LINES { continue }
            let (serve, one) = (serve.clone(), one.clone());
            let _ = small().spawn(move || { let (_one, _com) = (one, Com::new(COINIT_MULTITHREADED)); serve(line); });
        }
    }).ok()?;
    Some(door)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    fn soon<T>(what: &str, f: impl Fn() -> Option<T>) -> T {
        let t = Instant::now();
        loop { if let Some(v) = f() { return v } assert!(t.elapsed() < Duration::from_secs(10), "{what}"); std::thread::sleep(Duration::from_millis(5)); }
    }

    #[test]
    fn a_code_leads_in_until_it_is_closed_and_nobody_listens_afterwards() {
        let dir = std::env::temp_dir().join(format!("wincay-doors-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = Phones::start(Setup { folder: dir.clone(), phones: dir.join("phones.json"), small: |_| None, alone: Some(0) }, || {}).unwrap();
        soon("the door opens", || (p.board().gate == Gate::Open).then_some(()));
        assert_eq!(p.code(), None, "nobody has asked for a code yet");
        p.new_code();
        let code = p.code().unwrap();
        let (app, way) = code.split_once('#').unwrap();
        let (key, place) = way.split_once('@').unwrap();
        let (place, print) = place.rsplit_once('.').unwrap();
        assert!(app == APP && key.len() == 22 && print.len() == 43, "{code}");
        let port: u16 = place.strip_prefix("127.0.0.1:").unwrap().parse().unwrap();
        assert!(TcpStream::connect(("127.0.0.1", port)).is_ok());
        p.end_code();
        assert_eq!(p.code(), None, "it is not shown any more");
        p.set_folder(dir.join("another"));
        assert!(TcpStream::connect(("127.0.0.1", port)).is_ok(), "another folder does not close the door");
        drop(p);
        soon("the door closes", || TcpStream::connect(("127.0.0.1", port)).is_err().then_some(()));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
