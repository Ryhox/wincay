//! What is going on between the phones and this PC. The threads that talk to phones write it down here, the window thread
//! reads it, and open pages are woken when something changes.
use crate::crypto::{hmac, random, same, sha256};
use journal::{Noted, Result};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

/// So often at most the window thread hears that something has moved on.
const OFTEN: Duration = Duration::from_millis(100);
/// Our own numbers begin here. Below are those of the files that wait for a phone, which somebody else gives out.
const OWN: u64 = 1 << 32;
/// The numbers that a phone has used for its last requests.
const USED: usize = 512;
/// So many phones are remembered.
const PHONES: usize = 20;
/// So long a code can still be used after it has left the screen, because a phone may just have scanned it.
const GRACE: Duration = Duration::from_secs(60);

/// Whether phones can reach this PC.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Gate {
    #[default]
    Unknown,
    /// Windows' firewall keeps them out.
    Shut,
    /// The user has let them in, and something else in Windows still keeps them out.
    Blocked,
    /// There is no network that a phone could be in as well.
    NoNetwork,
    Open,
}

/// Files that travel together. `name`: the first one.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct What { pub name: String, pub count: usize, pub size: u64 }

/// Files on their way, in either direction. `id` of one that goes to a phone is the one of its offer.
#[derive(Clone, Debug, PartialEq)]
pub struct Moving { pub id: u64, pub phone: String, pub what: What, pub done: u64 }

/// A file as one phone sees it: how far it is (0 to 1) while it is on its way, and whether the phone has it already.
pub struct Lot { pub offer: Offer, pub done: Option<f64>, pub sent: bool }

#[derive(Clone, Debug, PartialEq)]
pub struct Known { pub id: String, pub name: String,
    /// It has the page open right now.
    pub here: bool,
    /// It has the app, or the page on its home screen.
    pub home: bool }

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Board { pub gate: Gate, pub coming: Vec<Moving>, pub going: Vec<Moving>, pub phones: Vec<Known> }

#[derive(Clone, Debug, PartialEq)]
pub enum News {
    Came { phone: String, files: Vec<PathBuf> },
    Sent { id: u64, phone: String },
    /// It ended before everything was there.
    Broke { phone: String },
}

/// A file or folder that waits for a phone. `folder`: how many files are in it.
#[derive(Clone, Debug, PartialEq)]
pub struct Offer { pub id: u64, pub path: PathBuf, pub name: String, pub size: u64, pub folder: Option<u32> }

/// A phone that has scanned the code. `key`: what was in it.
#[derive(Clone, Serialize, Deserialize)]
pub struct Phone {
    key: String,
    /// What it is, as far as its browser tells.
    kind: String,
    /// The page lies on its home screen, or the app does.
    #[serde(default)]
    home: bool,
    #[serde(skip)]
    lines: usize,
    #[serde(skip)]
    used: BTreeSet<u64>,
    /// What it has already taken.
    #[serde(skip)]
    got: BTreeSet<u64>,
}
impl Phone { fn is(&self, who: &str) -> bool { id(&self.key).is_ok_and(|i| i == who) } }

/// What one of them is called. The same kind twice gets a number, so that they can be told apart.
fn name(all: &[Phone], n: usize) -> String {
    let kind = &all[n].kind;
    match all[..=n].iter().filter(|p| p.kind == *kind).count() { 1 => kind.clone(), i => format!("{kind} {i}") }
}
fn named<'a>(all: &'a mut [Phone], phone: &str) -> Option<&'a mut Phone> { let n = (0..all.len()).find(|n| name(all, *n) == phone)?; all.get_mut(n) }

/// The key in a code. `ends`: when it is worth nothing any more. None: the code is on the screen.
struct Fresh { key: String, ends: Option<Instant> }

/// What a phone says about itself with a request. `request`: the kind, the address and our round, as it has signed them.
/// `once`: it must not be made twice. `was`: how it called itself before it scanned a code again.
pub struct Claim<'a> { pub who: &'a str, pub number: u64, pub signature: &'a str, pub request: &'a str, pub once: bool, pub name: &'a str, pub was: Option<&'a str> }

#[derive(Default)]
struct Inner {
    gate: Gate,
    coming: Vec<Moving>,
    going: Vec<Moving>,
    phones: Vec<Phone>,
    fresh: Option<Fresh>,
    offers: Vec<Offer>,
    /// Which phone has got which of them.
    news: Vec<News>,
    version: u64,
    told: Option<Instant>,
    last: u64,
}

pub struct Hub {
    inner: Mutex<Inner>,
    changed: Condvar,
    tell: Box<dyn Fn() + Send + Sync>,
    pub stopped: AtomicBool,
    /// Where files from phones go.
    folder: Mutex<PathBuf>,
    file: PathBuf,
    /// How often the list of phones was to be saved, and the newest one that is on the drive.
    saves: AtomicU64,
    saved: Arc<Mutex<u64>>,
    pub pc: String,
    /// Another one after every start, so that nothing somebody has overheard can be used again.
    pub round: String,
    pub small: fn(&Path) -> Option<Vec<u8>>,
}

pub fn hex(b: &[u8]) -> String { b.iter().map(|b| format!("{b:02x}")).collect() }
/// How a phone calls itself, without telling its key.
pub fn id(key: &str) -> Result<String> { Ok(hex(&sha256(format!("id {key}").as_bytes())?[..8])) }
/// What a phone writes below a request.
pub fn sign(key: &str, request: &str) -> Result<String> { Ok(hex(&hmac(key.as_bytes(), request.as_bytes())?[..16])) }

impl Hub {
    pub fn new(folder: PathBuf, file: PathBuf, pc: String, small: fn(&Path) -> Option<Vec<u8>>, tell: Box<dyn Fn() + Send + Sync>) -> Result<Arc<Self>> {
        let phones = std::fs::read_to_string(&file).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
        Ok(Arc::new(Self { inner: Mutex::new(Inner { phones, last: OWN, ..Default::default() }), changed: Condvar::new(), tell, stopped: false.into(), folder: Mutex::new(folder), file, saves: 0.into(), saved: Arc::default(), pc, round: hex(&random::<8>()?), small }))
    }

    /// A thread that has failed must not take the others with it.
    fn lock(&self) -> MutexGuard<'_, Inner> { self.inner.lock().unwrap_or_else(|e| e.into_inner()) }

    /// It may have been deleted since the last time.
    pub fn folder(&self) -> PathBuf {
        let f = self.folder.lock().unwrap_or_else(|e| e.into_inner()).clone();
        let _ = std::fs::create_dir_all(&f);
        f
    }
    /// What is already on its way still goes to the old one.
    pub fn set_folder(&self, new: PathBuf) { *self.folder.lock().unwrap_or_else(|e| e.into_inner()) = new; }

    /// Changes something, and tells everybody. `moved`: only a number went on, so it need not be told every time.
    fn change<T>(&self, moved: bool, f: impl FnOnce(&mut Inner) -> T) -> T {
        let mut i = self.lock();
        let out = f(&mut i);
        i.version += 1;
        let tell = !moved || i.told.is_none_or(|t| t.elapsed() >= OFTEN);
        if tell { i.told = Some(Instant::now()); }
        drop(i);
        self.changed.notify_all();
        if tell { (self.tell)(); }
        out
    }

    pub fn board(&self) -> Board {
        let i = self.lock();
        let known = i.phones.iter().enumerate().filter_map(|(n, p)| Some(Known { id: id(&p.key).ok()?, name: name(&i.phones, n), here: p.lines > 0, home: p.home })).collect();
        Board { gate: i.gate, coming: i.coming.clone(), going: i.going.clone(), phones: known }
    }
    pub fn news(&self) -> Vec<News> { std::mem::take(&mut self.lock().news) }
    pub fn set_gate(&self, gate: Gate) { if self.lock().gate != gate { self.change(false, |i| i.gate = gate); } }

    // Things that come from a phone.

    /// Files that somebody we know sends.
    pub fn comes(&self, phone: &str, what: What) -> u64 {
        self.change(false, |i| { i.last += 1; i.coming.push(Moving { id: i.last, phone: phone.into(), what, done: 0 }); i.last })
    }
    pub fn is_coming(&self, id: u64) -> bool { self.lock().coming.iter().any(|m| m.id == id) }
    pub fn more(&self, id: u64, bytes: u64) { self.change(true, |i| if let Some(m) = i.coming.iter_mut().chain(&mut i.going).find(|m| m.id == id) { m.done += bytes; }) }

    /// It is over. `files`: what is complete, and `whole`: whether that is all.
    pub fn came(&self, id: u64, phone: &str, files: Vec<PathBuf>, whole: bool) {
        self.change(false, |i| {
            let was = i.coming.len();
            i.coming.retain(|m| m.id != id);
            // If the user has stopped it, they know.
            if !whole && was > i.coming.len() { i.news.push(News::Broke { phone: phone.into() }); }
            if !files.is_empty() { i.news.push(News::Came { phone: phone.into(), files }); }
        });
    }

    /// The user does not want it any more. Whoever takes it notices that with the next piece.
    pub fn stop(&self, id: u64) { self.change(false, |i| i.coming.retain(|m| m.id != id)); }

    // Things that go to a phone.

    pub fn offer(&self, all: Vec<Offer>) { if self.lock().offers != all { self.change(false, |i| { for p in &mut i.phones { p.got.retain(|g| all.iter().any(|o| o.id == *g)); } i.offers = all }); } }
    pub fn offers(&self) -> Vec<Offer> { self.lock().offers.clone() }
    pub fn goes(&self, id: u64, phone: &str, what: What) {
        self.change(false, |i| { i.going.retain(|m| m.id != id); i.going.push(Moving { id, phone: phone.into(), what, done: 0 }) });
    }
    pub fn went(&self, id: u64, phone: &str, whole: bool) {
        self.change(false, |i| { i.going.retain(|m| m.id != id); if whole { if let Some(p) = named(&mut i.phones, phone) { p.got.insert(id); } i.news.push(News::Sent { id, phone: phone.into() }); } });
    }

    /// Waits until something has changed since `seen`, or for a while. Returns the number of the change and what this phone can
    /// get. None: the program ends, the card was switched off, or the phone has `gone`.
    pub fn wait(&self, seen: u64, most: Duration, phone: &str, gone: &AtomicBool) -> Option<(u64, Vec<Lot>)> {
        let over = || self.stopped.load(Ordering::Relaxed) || gone.load(Ordering::Relaxed);
        let (i, _) = self.changed.wait_timeout_while(self.lock(), most, |i| i.version == seen && !over()).unwrap_or_else(|e| e.into_inner());
        (!over()).then(|| {
            let far = |id| i.going.iter().find(|m| m.id == id && m.phone == phone).map(|m| (m.done as f64 / m.what.size.max(1) as f64).min(1.));
            let got = (0..i.phones.len()).find(|n| name(&i.phones, *n) == phone).map(|n| &i.phones[n].got);
            (i.version, i.offers.iter().map(|o| Lot { offer: o.clone(), done: far(o.id), sent: got.is_some_and(|g| g.contains(&o.id)) }).collect())
        })
    }
    /// The lock makes sure that nobody has just looked and is only about to wait.
    pub fn wake(&self) { drop(self.lock()); self.changed.notify_all(); }
    /// Something that is not on the board has changed.
    pub fn touch(&self) { self.change(false, |_| {}); }

    // Who is who.

    /// A new key for the next code. The old one is worth nothing any more, unless a phone has used it.
    pub fn new_key(&self) -> Result<String> {
        let key = base64(&random::<16>()?);
        self.lock().fresh = Some(Fresh { key: key.clone(), ends: None });
        Ok(key)
    }
    /// The code is no longer on the screen.
    pub fn end_key(&self) { if let Some(f) = &mut self.lock().fresh { f.ends = Some(Instant::now() + GRACE); } }
    /// The key in the code, as long as it is shown and no phone has used it.
    pub fn fresh(&self) -> Option<String> { self.lock().fresh.as_ref().filter(|f| f.ends.is_none()).map(|f| f.key.clone()) }

    /// Whose request this is: the name of the phone. None: we do not know it.
    pub fn whose(&self, c: &Claim) -> Option<String> {
        let is = |key: &str| id(key).is_ok_and(|i| same(i.as_bytes(), c.who.as_bytes())) && sign(key, &format!("{} {}", c.request, c.number)).is_ok_and(|s| same(s.as_bytes(), c.signature.as_bytes()));
        let mut i = self.lock();
        let was = |p: &Phone| c.was.is_some_and(|w| p.is(w));
        if let Some(n) = i.phones.iter().position(|p| is(&p.key)) {
            let p = &mut i.phones[n];
            if c.once {
                if p.used.contains(&c.number) || p.used.len() == USED && p.used.first().is_some_and(|f| c.number < *f) { return None }
                p.used.insert(c.number);
                if p.used.len() > USED { p.used.pop_first(); }
            }
            let me = p.key.clone();
            // It says only now that it is one we already know. A phone can keep two keys, one in its browser and one in the app.
            if i.phones.iter().any(|p| p.key != me && was(p)) { i.phones.retain(|p| p.key == me || !was(p)); self.save(&i); }
            return i.phones.iter().position(|p| p.key == me).map(|n| name(&i.phones, n))
        }
        let f = i.fresh.take_if(|f| f.ends.is_none_or(|e| Instant::now() < e) && is(&f.key))?;
        let used = BTreeSet::from([c.number]);
        let n = if let Some(n) = i.phones.iter().position(was) {
            // We know it already, it has only scanned a code again.
            (i.phones[n].key, i.phones[n].used) = (f.key, used);
            n
        } else {
            // Nobody has so many. The one that has not been here for the longest time goes.
            if i.phones.len() >= PHONES && let Some(n) = i.phones.iter().position(|p| p.lines == 0) { i.phones.remove(n); }
            i.phones.push(Phone { key: f.key, kind: c.name.into(), home: false, lines: 0, used, got: BTreeSet::new() });
            i.phones.len() - 1
        };
        let name = name(&i.phones, n);
        self.save(&i);
        drop(i);
        self.touch();
        journal::note!("A phone was connected with the code");
        Some(name)
    }

    /// A page was opened (1) or closed (-1).
    pub fn line(&self, who: &str, by: isize) {
        self.change(false, |i| if let Some(p) = i.phones.iter_mut().find(|p| p.is(who)) { p.lines = p.lines.saturating_add_signed(by); })
    }

    /// From now on every phone has to scan a new code.
    pub fn forget(&self) {
        let mut i = self.lock();
        i.phones.clear();
        self.save(&i);
        drop(i);
        self.touch();
    }
    /// This one has to. Its page hears of it at once, and its key is worth nothing any more.
    pub fn leave(&self, who: &str) {
        let mut i = self.lock();
        i.phones.retain(|p| !p.is(who));
        self.save(&i);
        drop(i);
        self.touch();
        journal::note!("A phone was disconnected");
    }
    /// Opened from its home screen, so nobody has to tell it how to put us there any more.
    pub fn at_home(&self, who: &str) {
        let mut i = self.lock();
        let Some(p) = i.phones.iter_mut().find(|p| !p.home && p.is(who)) else { return };
        p.home = true;
        self.save(&i);
        drop(i);
        self.touch();
    }
    pub fn is_home(&self, who: &str) -> bool { self.lock().phones.iter().any(|p| p.home && p.is(who)) }
    pub fn knows(&self, who: &str) -> bool { self.lock().phones.iter().any(|p| p.is(who)) }

    fn save(&self, i: &Inner) {
        let text = serde_json::to_string(&i.phones).unwrap_or_default();
        let (file, last, mine) = (self.file.clone(), self.saved.clone(), self.saves.fetch_add(1, Ordering::Relaxed) + 1);
        std::thread::spawn(move || {
            // Threads may overtake each other, but an older list never replaces a newer one.
            let Ok(mut last) = last.lock() else { return };
            if *last < mine { *last = mine; std::fs::write(file, text).noted("The list of phones could not be saved"); }
        });
    }
}

/// Base64 for addresses, without padding.
pub fn base64(b: &[u8]) -> String {
    const LETTERS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    b.chunks(3).flat_map(|c| {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        (0..=c.len()).map(move |i| LETTERS[(n >> (18 - 6 * i) & 63) as usize] as char)
    }).collect()
}

#[cfg(test)]
pub mod tests {
    use super::*;

    pub fn hub(name: &str) -> (Arc<Hub>, PathBuf) {
        let dir = std::env::temp_dir().join(format!("wincay-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("in")).unwrap();
        (Hub::new(dir.join("in"), dir.join("phones.json"), "My PC".into(), |_| Some(b"small".to_vec()), Box::new(|| {})).unwrap(), dir)
    }

    /// The list of phones may still be on its way to the drive.
    pub fn tidy(dir: &Path) { for _ in 0..50 { if std::fs::remove_dir_all(dir).is_ok() { return } std::thread::sleep(Duration::from_millis(20)); } }

    #[test]
    fn only_a_phone_that_knows_the_code_gets_in() {
        let (hub, dir) = hub("who");
        let key = hub.new_key().unwrap();
        let ask = |key: &str, number: u64, once| hub.whose(&Claim { who: &id(key).unwrap(), number, signature: &sign(key, &format!("GET /x {number}")).unwrap(), request: "GET /x", once, name: "iPhone", was: None });
        assert_eq!(ask("another", 1, true), None);
        assert_eq!(ask(&key, 5, true), Some("iPhone".into()));
        assert_eq!(ask(&key, 5, true), None, "the same request again");
        assert_eq!(ask(&key, 4, true), Some("iPhone".into()), "two at the same time may overtake each other");
        assert_eq!(ask(&key, 4, false), Some("iPhone".into()));
        assert_eq!(hub.whose(&Claim { who: &id(&key).unwrap(), number: 6, signature: &sign(&key, "GET /x 6").unwrap(), request: "GET /y", once: true, name: "iPhone", was: None }), None, "signed for something else");
        let second = hub.new_key().unwrap();
        assert_eq!(ask(&second, 1, true), Some("iPhone 2".into()));
        // After a restart both are known. The list is written by another thread.
        for _ in 0..100 { if std::fs::read_to_string(dir.join("phones.json")).is_ok_and(|t| t.matches("iPhone").count() == 2) { break } std::thread::sleep(Duration::from_millis(50)); }
        let again = Hub::new(dir.join("in"), dir.join("phones.json"), "My PC".into(), |_| None, Box::new(|| {})).unwrap();
        assert_eq!(again.board().phones.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(), ["iPhone", "iPhone 2"]);
        assert!(again.knows(&id(&key).unwrap()) && again.round != hub.round);
        again.leave(&id(&key).unwrap());
        assert!(!again.knows(&id(&key).unwrap()) && again.knows(&id(&second).unwrap()), "only this one is gone");
        assert_eq!(again.board().phones[0].name, "iPhone", "alone it needs no number");
        again.forget();
        assert!(again.board().phones.is_empty());
        std::thread::sleep(Duration::from_millis(200));
        tidy(&dir);
    }

    #[test]
    fn a_phone_that_scans_again_stays_the_same_phone() {
        let (hub, dir) = hub("again");
        let ask = |key: &str, was: Option<&str>| hub.whose(&Claim { who: &id(key).unwrap(), number: 1, signature: &sign(key, "GET /x 1").unwrap(), request: "GET /x", once: false, name: "iPhone", was });
        let first = hub.new_key().unwrap();
        assert_eq!(ask(&first, None).as_deref(), Some("iPhone"));
        let second = hub.new_key().unwrap();
        assert_eq!(ask(&second, Some(&id(&first).unwrap())).as_deref(), Some("iPhone"));
        let all = hub.board().phones;
        assert_eq!(all.len(), 1, "{all:?}");
        assert_eq!(ask(&first, None), None, "its old key is worth nothing any more");
        let third = hub.new_key().unwrap();
        assert_eq!(ask(&third, None).as_deref(), Some("iPhone 2"), "another one");
        // Its browser came by the other address of this PC, and only remembers there that it is the first one.
        assert_eq!(ask(&third, Some(&id(&second).unwrap())).as_deref(), Some("iPhone"));
        assert_eq!(hub.board().phones.len(), 1);
        // Once the code is off the screen, it only counts for a moment.
        let fourth = hub.new_key().unwrap();
        hub.end_key();
        assert_eq!(hub.fresh(), None);
        hub.lock().fresh.as_mut().unwrap().ends = Some(Instant::now());
        assert_eq!(ask(&fourth, None), None);
        tidy(&dir);
    }

    #[test]
    fn letters_for_addresses() {
        for (b, t) in [(&b""[..], ""), (b"f", "Zg"), (b"fo", "Zm8"), (b"foo", "Zm9v"), (&[251, 255], "-_8")] { assert_eq!(base64(b), t); }
    }
}
