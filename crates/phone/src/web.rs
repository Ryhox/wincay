//! What the app on a phone asks this PC for, over either way (see line.rs). Every request is signed with the key from the code,
//! and the key itself never goes over the network. The app comes from the internet, what it does here does not.
use journal::{Error, Result};
use crate::arriving::{Arriving, fits, folder};
use crate::http::{self, Request, answer, head};
use crate::line::Line;
use crate::braid::{Braid, Pen};
use crate::hub::{Claim, Hub, Lot, Offer, What};
use crate::{At, names, zip};
use serde_json::json;
use std::collections::HashMap;
use std::fs::File;
use std::io::{Read, Write};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

/// For the first request, and while something arrives or goes. Somebody may look at Safari's question for a while.
const ASKS: Duration = Duration::from_secs(15);
pub const MOVES: Duration = Duration::from_secs(120);
/// So often an open page hears something even if nothing happens, so that we notice when a phone has left the network.
const PULSE: Duration = Duration::from_secs(10);
/// So long at least between two messages to a page. A bar that moves ten times a second looks smooth.
const PACE: Duration = Duration::from_millis(100);
const BUFFER: usize = 256 << 10;
/// No page of ours uses more connections for one file.
const LANES: u64 = 16;
/// A file that comes over several connections is dealt out in stripes of this size, one after the other. The page has the same number.
const STRIPE: u64 = 1 << 20;
/// All connections for one answer come within moments.
const JOINS: Duration = Duration::from_secs(5);

/// Files that a page is sending together. `home`: where they go, `into`: the folders that were made for them, and `open`:
/// what comes over several connections, with those that are not done.
struct Batch { left: usize, home: PathBuf, into: HashMap<String, PathBuf>, open: HashMap<String, (Arc<Arriving>, u64)>, done: Vec<PathBuf>, phone: String }

/// One of the connections a file comes over.
#[derive(Clone, Copy)]
struct Lane { n: u64, of: u64 }
impl Lane {
    /// Which one this is, if there are several.
    fn of(r: &Request) -> Option<Self> { let l = Self { n: r.number("lane")?, of: r.number("lanes")? }; (l.of <= LANES && l.n < l.of).then_some(l) }
    /// Where a byte of this connection belongs in the file, and how many behind it belong together.
    fn place(self, at: u64) -> (u64, u64) { ((at / STRIPE * self.of + self.n) * STRIPE + at % STRIPE, if self.of == 1 { u64::MAX } else { STRIPE - at % STRIPE }) }
}

pub struct Web { hub: Arc<Hub>, batches: Mutex<HashMap<u64, Batch>>, braids: Mutex<HashMap<String, Arc<Braid>>>, begun: Condvar, home: String, port: u16, at: At, told: Mutex<[Option<Instant>; 3]> }

/// What the problem log hears about, each at most once a minute, because anybody in the network can ask.
#[derive(Clone, Copy)]
enum Tried { Nothing, Looks, Refused }

fn say(line: &mut dyn Line, v: serde_json::Value, more: &str) -> Result<()> { answer(line, "200 OK", "application/json", v.to_string().as_bytes(), more) }
fn no(line: &mut dyn Line, code: &str) -> Result<()> { answer(line, code, "text/plain", code.as_bytes(), "") }

impl Web {
    /// `port`: for the address with this PC's name, which stays the same when its number in the network changes.
    pub fn new(hub: Arc<Hub>, port: u16, at: At) -> Self { let home = format!("http://{}.local:{port}", hub.pc.to_lowercase()); Self { hub, batches: Mutex::default(), braids: Mutex::default(), begun: Condvar::new(), home, port, at, told: Mutex::default() } }

    /// Without this nobody could say why a phone does not get through.
    fn log(&self, what: Tried, way: &'static str) {
        let Ok(mut told) = self.told.lock() else { return };
        let last = &mut told[what as usize];
        if last.is_some_and(|t| t.elapsed() < Duration::from_secs(60)) { return }
        *last = Some(Instant::now());
        match what {
            Tried::Nothing => journal::note!("A phone opened a connection and asked for nothing, ", way),
            Tried::Looks => journal::note!("A phone is looking for this PC, ", way),
            Tried::Refused => journal::note!("A phone was turned away, because its code is not known here, ", way),
        }
    }

    pub fn serve(&self, line: &mut dyn Line) -> Result<()> {
        line.patience(Some(ASKS))?;
        let (r, body) = http::read(line).inspect_err(|_| self.log(Tried::Nothing, line.way()))?;
        let out = self.route(line, &r, body);
        // Whatever the browser still sends has to be read, otherwise it never sees our answer.
        let _ = line.end();
        let _ = line.patience(Some(Duration::from_secs(2)));
        let mut rest = [0; 4096];
        for _ in 0..64 { if !line.read(&mut rest).is_ok_and(|n| n > 0) { break } }
        out
    }

    fn route(&self, line: &mut dyn Line, r: &Request, body: Vec<u8>) -> Result<()> {
        match (r.kind.as_str(), r.path.as_str()) {
            // Before anything else the app asks who we are, so anybody may read this. It says nothing private.
            // `at`: it looks there first the next time.
            ("GET", "/hello") => { self.log(Tried::Looks, line.way()); let at = self.at.lock().ok().and_then(|a| *a).map(|a| format!("{a}:{}", self.port)); return say(line, json!({ "pc": self.hub.pc, "round": self.hub.round, "home": self.home, "at": at }), "") }
            ("OPTIONS", _) => return http::head(line, "204 No Content", "text/plain", None, http::MAY),
            _ => {}
        }
        let whose = r.signed.as_ref().and_then(|(who, n, s)| Some((who, self.hub.whose(&Claim { who, number: *n, signature: s, request: &format!("{} {} {}", r.kind, r.address, self.hub.round), once: r.kind == "POST", name: http::phone(&r.agent), was: r.get("was") })?)));
        let Some((who, phone)) = whose else { self.log(Tried::Refused, line.way()); return no(line, "403 Forbidden") };
        let path: Vec<_> = r.path.split('/').skip(1).collect();
        let offer = || { let id: u64 = path.get(1)?.parse().ok()?; self.hub.offers().into_iter().find(|o| o.id == id) };
        match (r.kind.as_str(), path[0]) {
            ("GET", "live") => { if r.get("home").is_some() { self.hub.at_home(who); } self.hub.line(who, 1); journal::note!("A phone has the app open, ", line.way()); let out = self.live(line, who, &phone); self.hub.line(who, -1); out }
            ("GET", "small") => match offer().and_then(|o| (self.hub.small)(&o.path)) { Some(p) => answer(line, "200 OK", "image/jpeg", &p, ""), None => no(line, "404 Not Found") },
            // The photo itself, for the page. Only kinds that can do nothing but be looked at.
            ("GET", "show") => match offer().and_then(|o| Some((photo(&o)?, File::open(&o.path).ok()?))) {
                Some((kind, f)) => { let size = f.metadata()?.len(); self.woven(line, who, r, |l| { head(l, "200 OK", kind, Some(size), "")?; std::io::copy(&mut f.take(size), l)?; Ok(()) }) }
                None => no(line, "404 Not Found"),
            },
            ("GET", "get") => match offer() { Some(o) => self.woven(line, who, r, |l| self.give(l, &phone, o)), None => no(line, "404 Not Found") },
            ("GET", "all") => self.woven(line, who, r, |l| self.give_all(l, &phone, r)),
            ("POST", "begin") => self.begin(line, &phone, r),
            ("POST", "file") => self.take(line, r, body),
            ("POST", "bye") => { self.hub.leave(who); say(line, json!({}), "") }
            ("POST", "stop") => { if let Some(id) = r.number("to") { self.end(id, true); } say(line, json!({}), "") }
            _ => no(line, "404 Not Found"),
        }
    }

    // To the phone.

    /// Tells an open page what waits for it, for as long as it is open.
    /// The line an open page listens on. The page never says anything on it, so the only thing to hear is that it was closed.
    fn live(&self, line: &mut dyn Line, who: &str, phone: &str) -> Result<()> {
        let (gone, mut ear) = (AtomicBool::new(false), line.ear()?);
        line.patience(None)?;
        std::thread::scope(|s| {
            std::thread::Builder::new().stack_size(crate::STACK).spawn_scoped(s, || {
                while ear.read(&mut [0; 64]).is_ok_and(|n| n > 0) {}
                gone.store(true, Ordering::Relaxed);
                self.hub.wake();
            })?;
            let out = self.tell(line, who, phone, &gone);
            line.cut();
            out
        })
    }

    fn tell(&self, line: &mut dyn Line, who: &str, phone: &str, gone: &AtomicBool) -> Result<()> {
        head(line, "200 OK", "text/event-stream", None, "")?;
        // Safari keeps the first few hundred letters for itself until more have come.
        line.write_all(format!(":{}\n\n", " ".repeat(1024)).as_bytes())?;
        let (mut seen, mut last) = (u64::MAX, String::new());
        while let Some((now, offers)) = self.hub.wait(seen, PULSE, phone, gone) {
            if !self.hub.knows(who) { return Ok(()) }
            seen = now;
            let files: Vec<_> = offers.iter().map(|Lot { offer: o, done, sent }| json!({ "id": o.id, "name": o.name, "size": o.size, "folder": o.folder, "photo": photo(o).is_some(), "get": http::address(o.id, &shown(o)), "done": done, "sent": sent })).collect();
            let text = json!({ "files": files, "home": self.hub.is_home(who) }).to_string();
            // An empty line with a colon is only a sign of life.
            line.write_all(if text == last { ":\n\n".into() } else { format!("data: {text}\n\n") }.as_bytes())?;
            last = text;
            std::thread::sleep(PACE);
        }
        Ok(())
    }

    /// Gives an answer over one connection, or over several if the page has asked for that. Then `answer` runs with the first of them.
    fn woven(&self, line: &mut dyn Line, who: &str, r: &Request, answer: impl FnOnce(&mut dyn Line) -> Result<()> + Send) -> Result<()> {
        let (Some(name), Some(lane)) = (r.get("as").map(|a| format!("{who} {a}")), Lane::of(r)) else { return answer(line) };
        let lock = || self.braids.lock().unwrap_or_else(|e| e.into_inner());
        let start = |line: &mut dyn Line| head(line, "200 OK", "application/octet-stream", None, "");
        if lane.n > 0 {
            let braid = self.begun.wait_timeout_while(lock(), JOINS, |b| !b.contains_key(&name)).ok().and_then(|(b, _)| b.get(&name).cloned());
            let Some(braid) = braid else { return no(line, "404 Not Found") };
            braid.join();
            return start(line).and_then(|_| braid.carry(line)).inspect_err(|_| line.cut())
        }
        let braid = Arc::new(Braid::new(MOVES));
        if lock().insert(name.clone(), braid.clone()).is_some() { return no(line, "409 Conflict") }
        self.begun.notify_all();
        let out = std::thread::scope(|s| {
            let made = std::thread::Builder::new().stack_size(crate::STACK).spawn_scoped(s, || { let mut pen = Pen::new(&braid); let out = answer(&mut pen); let end = pen.end(); out.and(end.map_err(Into::into)) });
            let sent = start(line).and_then(|_| braid.carry(line)).inspect_err(|_| line.cut());
            made.map(|m| m.join().unwrap_or(Ok(()))).map_err(Error::from).and_then(|m| m).and(sent)
        });
        lock().remove(&name);
        out
    }

    fn give(&self, line: &mut dyn Line, phone: &str, o: Offer) -> Result<()> {
        let more = format!("Content-Disposition: {}\r\n", names::for_browser(&shown(&o)));
        if o.folder.is_some() { let all = zip::folder(&o.path, &o.name)?; return self.give_zip(line, phone, &[o.id], &o.name, &all, &more) }
        let f = File::open(&o.path)?;
        let size = f.metadata()?.len();
        head(line, "200 OK", "application/octet-stream", Some(size), &more)?;
        self.hub.goes(o.id, phone, What { name: o.name.clone(), count: 1, size });
        let mut out = Counted { line, hub: &self.hub, ids: &[o.id] };
        let sent = std::io::copy(&mut std::io::BufReader::with_capacity(BUFFER, f.take(size)), &mut out).map_err(Into::into);
        self.gone(line, phone, &[o.id], sent.and_then(|n| if n == size { Ok(()) } else { Err(Error::new("A file became shorter while it was sent")) }))
    }

    /// Several at once as one zip, so that Safari asks only one time.
    fn give_all(&self, line: &mut dyn Line, phone: &str, r: &Request) -> Result<()> {
        let ids: Vec<u64> = r.get("ids").unwrap_or_default().split('-').filter_map(|i| i.parse().ok()).collect();
        let (mut all, mut taken) = (vec![], vec![]);
        for o in self.hub.offers().into_iter().filter(|o| ids.contains(&o.id)) {
            let name = (0..).map(|n| names::numbered(&o.name, n)).find(|n| !taken.contains(n)).unwrap_or_default();
            if o.folder.is_some() { all.extend(zip::folder(&o.path, &name)?); } else { all.push(zip::Entry { name: name.clone(), size: std::fs::metadata(&o.path)?.len(), file: Some(o.path) }); }
            taken.push(name);
        }
        if all.is_empty() { return no(line, "404 Not Found") }
        let name = format!("Files from {}", names::safe(&self.hub.pc));
        self.give_zip(line, phone, &ids, &name, &all, &format!("Content-Disposition: {}\r\n", names::for_browser(&format!("{name}.zip"))))
    }

    fn give_zip(&self, line: &mut dyn Line, phone: &str, ids: &[u64], name: &str, all: &[zip::Entry], more: &str) -> Result<()> {
        let size = zip::length(all);
        head(line, "200 OK", "application/zip", Some(size), more)?;
        for id in ids { self.hub.goes(*id, phone, What { name: name.into(), count: ids.len(), size }); }
        let mut out = Counted { line, hub: &self.hub, ids };
        let sent = zip::write(all, &mut out, &mut vec![0; BUFFER]);
        self.gone(line, phone, ids, sent)
    }

    /// Only once the browser has closed the line everything has really arrived.
    fn gone(&self, line: &mut dyn Line, phone: &str, ids: &[u64], sent: Result<()>) -> Result<()> {
        let there = sent.is_ok() && line.end().is_ok() && { let _ = line.patience(Some(MOVES)); matches!(line.read(&mut [0; 16]), Ok(0)) };
        for id in ids { self.hub.went(*id, phone, there); }
        sent
    }

    // From the phone.

    fn begin(&self, line: &mut dyn Line, phone: &str, r: &Request) -> Result<()> {
        let (Some(count), Some(size)) = (r.number("count").filter(|n| (1..=50_000).contains(n)), r.number("size")) else { return no(line, "400 Bad Request") };
        let home = self.hub.folder();
        if !fits(&home, size) { return no(line, "507 Insufficient Storage") }
        let id = self.hub.comes(phone, What { name: names::safe(r.get("name").unwrap_or_default()), count: r.number("items").unwrap_or(count) as usize, size });
        self.lock().insert(id, Batch { left: count as usize, home, into: HashMap::new(), open: HashMap::new(), done: vec![], phone: phone.into() });
        say(line, json!({ "to": id }), "")
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<u64, Batch>> { self.batches.lock().unwrap_or_else(|e| e.into_inner()) }

    fn take(&self, line: &mut dyn Line, r: &Request, body: Vec<u8>) -> Result<()> {
        let (Some(id), Some(length), Some(name)) = (r.number("to"), r.length, r.get("name")) else { return no(line, "400 Bad Request") };
        let lane = Lane::of(r).unwrap_or(Lane { n: 0, of: 1 });
        let Some(file) = self.open(id, name, r.get("as").unwrap_or_default(), lane.of, r.number("size").unwrap_or(length))? else { return no(line, "404 Not Found") };
        line.patience(Some(MOVES))?;
        self.save(line, id, &file, lane, length, &body).inspect_err(|_| self.end(id, false))?;
        // The last connection closes the file. The others have let go of it before they said so.
        let whole = if lane.of == 1 { Some(file) } else {
            drop(file);
            let mut all = self.lock();
            let Some(b) = all.get_mut(&id) else { return no(line, "404 Not Found") };
            let key = r.get("as").unwrap_or_default();
            b.open.get_mut(key).is_some_and(|(_, left)| { *left -= 1; *left == 0 }).then(|| b.open.remove(key)).flatten().map(|(f, _)| f)
        };
        let Some(file) = whole.and_then(Arc::into_inner) else { return say(line, json!({}), "") };
        let to = file.to.clone();
        let there = file.finish().inspect_err(|_| self.end(id, false))?;
        let over = {
            let mut all = self.lock();
            let Some(b) = all.get_mut(&id) else { return no(line, "404 Not Found") };
            // A folder counts once, and not every file in it.
            if to == b.home { b.done.push(there); }
            b.left -= 1;
            b.left == 0
        };
        if over { self.end(id, true); }
        say(line, json!({}), "")
    }

    /// The file a connection writes to. The first of several makes it.
    fn open(&self, id: u64, name: &str, key: &str, lanes: u64, size: u64) -> Result<Option<Arc<Arriving>>> {
        if lanes > 1 && let Some((f, _)) = self.lock().get(&id).and_then(|b| b.open.get(key)) { return Ok(Some(f.clone())) }
        let Some((to, name)) = self.place(id, name)? else { return Ok(None) };
        if lanes == 1 { return Ok(Some(Arc::new(Arriving::new(&to, &name, size)?))) }
        let mut all = self.lock();
        let Some(b) = all.get_mut(&id) else { return Ok(None) };
        // Another one may have been quicker meanwhile.
        if !b.open.contains_key(key) { b.open.insert(key.into(), (Arc::new(Arriving::new(&to, &name, size)?), lanes)); }
        Ok(b.open.get(key).map(|(f, _)| f.clone()))
    }

    fn save(&self, line: &mut dyn Line, id: u64, f: &Arriving, lane: Lane, length: u64, first: &[u8]) -> Result<()> {
        let mut done = 0;
        let mut write = |mut d: &[u8]| -> Result<()> {
            if !self.hub.is_coming(id) { return Err(Error::new("The user has stopped it")) }
            self.hub.more(id, d.len() as u64);
            while !d.is_empty() {
                let (at, row) = lane.place(done);
                let (now, later) = d.split_at(d.len().min(usize::try_from(row).unwrap_or(usize::MAX)));
                f.write(at, now)?;
                done += now.len() as u64;
                d = later;
            }
            Ok(())
        };
        write(first)?;
        let (mut left, mut buffer) = (length.saturating_sub(first.len() as u64), vec![0; BUFFER]);
        while left > 0 {
            let most = buffer.len().min(usize::try_from(left).unwrap_or(usize::MAX));
            let n = line.read(&mut buffer[..most])?;
            if n == 0 { return Err(Error::new("The phone went away while it was sending")) }
            write(&buffer[..n])?;
            left -= n as u64;
        }
        Ok(())
    }

    /// Where a file belongs, and its name. Folders are made when the first file for them comes.
    fn place(&self, id: u64, path: &str) -> Result<Option<(PathBuf, String)>> {
        let mut all = self.lock();
        let Some(b) = all.get_mut(&id) else { return Ok(None) };
        let mut parts = names::path(path);
        let Some(name) = parts.pop() else { return Ok(None) };
        let Some((top, deeper)) = parts.split_first() else { return Ok(Some((b.home.clone(), name))) };
        if !b.into.contains_key(top) { let made = folder(&b.home, top)?; b.done.push(made.clone()); b.into.insert(top.clone(), made); }
        let to = deeper.iter().fold(b.into[top].clone(), |p, d| p.join(d));
        std::fs::create_dir_all(&to)?;
        Ok(Some((to, name)))
    }

    /// A batch is over. `whole`: nobody expects more of it.
    fn end(&self, id: u64, whole: bool) {
        let Some(b) = self.lock().remove(&id) else { return };
        // What has arrived stays, also when the user has stopped the rest.
        self.hub.came(id, &b.phone, b.done, whole);
    }
}

/// What it is called on the phone.
fn shown(o: &Offer) -> String { if o.folder.is_some() { format!("{}.zip", o.name) } else { o.name.clone() } }

/// The kind of a photo that browsers can show, for them.
fn photo(o: &Offer) -> Option<&'static str> {
    if o.folder.is_some() { return None }
    Some(match std::path::Path::new(&o.name).extension()?.to_str()?.to_ascii_lowercase().as_str() { "jpg" | "jpeg" => "image/jpeg", "png" => "image/png", "gif" => "image/gif", "webp" => "image/webp", "heic" => "image/heic", "heif" => "image/heif", "avif" => "image/avif", _ => return None })
}

/// Tells how much has gone out.
struct Counted<'a> { line: &'a mut dyn Line, hub: &'a Hub, ids: &'a [u64] }
impl Write for Counted<'_> {
    fn write(&mut self, d: &[u8]) -> std::io::Result<usize> { let n = self.line.write(d)?; for id in self.ids { self.hub.more(*id, n as u64); } Ok(n) }
    fn flush(&mut self) -> std::io::Result<()> { self.line.flush() }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hub::tests::{hub, tidy};
    use crate::hub::{News, id, sign};
    use std::net::{TcpListener, TcpStream};

    /// A stand-in for the page.
    struct Page { port: u16, key: String, round: String, n: u64 }
    impl Page {
        fn signed(&mut self, kind: &str, address: &str) -> String {
            self.n += 1;
            format!("{address}{}a={}.{}.{}", if address.contains('?') { "&" } else { "?" }, id(&self.key).unwrap(), self.n, sign(&self.key, &format!("{kind} {address} {} {}", self.round, self.n)).unwrap())
        }
        fn ask(&mut self, kind: &str, address: &str, body: &[u8], more: &str) -> (String, Vec<u8>) {
            let signed = self.signed(kind, address);
            self.raw(&format!("{kind} {signed} HTTP/1.1\r\nUser-Agent: iPhone\r\n{more}{}\r\n", if kind == "POST" { format!("Content-Length: {}\r\n", body.len()) } else { String::new() }), body)
        }
        fn raw(&self, head: &str, body: &[u8]) -> (String, Vec<u8>) {
            let mut s = TcpStream::connect(("127.0.0.1", self.port)).unwrap();
            s.write_all(head.as_bytes()).unwrap();
            let _ = s.write_all(body);
            let mut all = vec![];
            let _ = s.read_to_end(&mut all);
            let at = all.windows(4).position(|w| w == b"\r\n\r\n").expect("an answer");
            (String::from_utf8(all[..at].to_vec()).unwrap(), all.split_off(at + 4))
        }
    }

    fn page(name: &str) -> (Page, Arc<Hub>, PathBuf) {
        let (hub, dir) = hub(name);
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        let web = Arc::new(Web::new(hub.clone(), port, Arc::new(Mutex::new(Some(std::net::Ipv4Addr::LOCALHOST)))));
        std::thread::spawn(move || for line in l.incoming().flatten() { let web = web.clone(); std::thread::spawn(move || web.serve(&mut { line })); });
        (Page { port, key: hub.new_key().unwrap(), round: hub.round.clone(), n: 0 }, hub, dir)
    }
    fn settle(hub: &Hub) -> Vec<News> { for _ in 0..200 { let b = hub.board(); if b.coming.is_empty() && b.going.is_empty() { break } std::thread::sleep(Duration::from_millis(5)); } std::thread::sleep(Duration::from_millis(30)); hub.news() }

    #[test]
    fn strangers_get_nothing() {
        let (mut p, hub, dir) = page("strangers");
        for a in ["/", "/live", "/get/1/a", "/all?ids=1", "/small/1", "/get/1/a?a=00.1.00"] { assert!(p.raw(&format!("GET {a} HTTP/1.1\r\n\r\n"), b"").0.starts_with("HTTP/1.1 403"), "{a}"); }
        // The app comes from another address, and its browser asks first.
        assert!(p.raw("OPTIONS /file?to=1 HTTP/1.1\r\nOrigin: https://wincay.ryhox.dev\r\n\r\n", b"").0.contains("Allow-Origin: https://wincay.ryhox.dev\r\n"));
        let hello = p.raw("GET /hello HTTP/1.1\r\n\r\n", b"");
        assert!(hello.0.matches("Allow-Origin").count() == 1 && String::from_utf8_lossy(&hello.1).contains("\"at\":\"127.0.0.1:"), "{hello:?}");
        let real = std::mem::replace(&mut p.key, "guess".into());
        assert!(p.ask("GET", "/live", b"", "").0.starts_with("HTTP/1.1 403"));
        assert!(hub.board().phones.is_empty());
        p.key = real;
        assert!(p.ask("GET", "/small/1", b"", "").0.starts_with("HTTP/1.1 404"));
        assert_eq!(hub.board().phones.len(), 1);
        // A phone that disconnects itself is a stranger again.
        assert!(p.ask("POST", "/bye", b"", "").0.starts_with("HTTP/1.1 200"));
        assert!(hub.board().phones.is_empty() && p.ask("GET", "/small/1", b"", "").0.starts_with("HTTP/1.1 403"));
        tidy(&dir);
    }

    #[test]
    fn a_page_sends_files_and_a_folder() {
        let (mut p, hub, dir) = page("sends");
        let big: Vec<u8> = (0..700_001u32).map(|n| (n % 251) as u8).collect();
        let (_, to) = p.ask("POST", "/begin?count=4&items=3&size=700011&name=a.bin", b"", "");
        let to = serde_json::from_slice::<serde_json::Value>(&to).unwrap()["to"].as_u64().unwrap();
        for (n, b) in [("a.bin", &big[..]), ("Trip%2Fone.txt", b"one"), ("Trip%2Fdeep%2F..%2Ftwo.txt", b"two"), ("..%2F..%2Fout.txt", b"out!")] { assert!(p.ask("POST", &format!("/file?to={to}&name={n}"), b, "").0.starts_with("HTTP/1.1 200"), "{n}"); }
        let news = settle(&hub);
        assert!(matches!(&news[..], [News::Came { phone, files }] if phone == "iPhone" && files.len() == 3), "{news:?}");
        assert_eq!(std::fs::read(hub.folder().join("a.bin")).unwrap(), big);
        assert_eq!(std::fs::read(hub.folder().join("Trip/one.txt")).unwrap(), b"one");
        // Nothing gets out of the folder, whatever the name says.
        assert!(!dir.join("out.txt").exists() && std::fs::read_dir(&dir).unwrap().count() <= 2);
        assert!(p.ask("POST", &format!("/file?to={to}&name=late.txt"), b"x", "").0.starts_with("HTTP/1.1 404"));
        tidy(&dir);
    }

    #[test]
    fn one_file_comes_over_several_connections() {
        let (mut p, hub, dir) = page("lanes");
        let some = |n: u64| (0..n).map(|n| (n % 253) as u8).collect::<Vec<_>>();
        assert_eq!([0, STRIPE - 1, STRIPE, 2 * STRIPE + 5].map(|at| Lane { n: 1, of: 3 }.place(at)), [(STRIPE, STRIPE), (2 * STRIPE - 1, 1), (4 * STRIPE, STRIPE), (7 * STRIPE + 5, STRIPE - 5)]);
        // Longer than all stripes, exactly some of them, and so short that one connection has nothing to say.
        for (n, size) in [5 * STRIPE + 4321, 3 * STRIPE, STRIPE + 1].into_iter().enumerate() {
            let all = some(size);
            let to = p.ask("POST", &format!("/begin?count=1&items=1&size={size}&name=a"), b"", "").1;
            let to = serde_json::from_slice::<serde_json::Value>(&to).unwrap()["to"].as_u64().unwrap();
            let parts: Vec<Vec<u8>> = (0..3).map(|i| all.chunks(STRIPE as usize).skip(i).step_by(3).flatten().copied().collect()).collect();
            let asks: Vec<_> = (0..3).map(|i| p.signed("POST", &format!("/file?to={to}&name={n}.bin&size={size}&as=x&lanes=3&lane={i}"))).collect();
            std::thread::scope(|s| for (a, b) in asks.iter().zip(&parts) { let p = &p; s.spawn(move || assert!(p.raw(&format!("POST {a} HTTP/1.1\r\nUser-Agent: iPhone\r\nContent-Length: {}\r\n\r\n", b.len()), b).0.starts_with("HTTP/1.1 200"))); });
            assert!(matches!(settle(&hub).last(), Some(News::Came { files, .. }) if files.len() == 1));
            assert!(std::fs::read(hub.folder().join(format!("{n}.bin"))).unwrap() == all, "{size}");
        }
        tidy(&dir);
    }

    #[test]
    fn one_answer_goes_over_several_connections() {
        let (mut p, hub, dir) = page("braid");
        let all: Vec<u8> = (0..3_000_003u32).map(|n| (n % 249) as u8).collect();
        std::fs::write(dir.join("a.bin"), &all).unwrap();
        hub.offer(vec![Offer { id: 3, path: dir.join("a.bin"), name: "a.bin".into(), size: all.len() as u64, folder: None }]);
        let asks: Vec<_> = (0..4).map(|i| p.signed("GET", &format!("/get/3/a.bin?as=q&lanes=4&lane={i}"))).collect();
        // The first one comes last.
        let parts: Vec<_> = std::thread::scope(|s| { let p = &p; let run: Vec<_> = asks.iter().enumerate().map(|(i, a)| s.spawn(move || { if i == 0 { std::thread::sleep(Duration::from_millis(100)); } p.raw(&format!("GET {a} HTTP/1.1\r\nUser-Agent: iPhone\r\n\r\n"), b"") })).collect(); run.into_iter().map(|r| r.join().unwrap()).collect() });
        let mut pieces = std::collections::BTreeMap::new();
        for (head, mut b) in parts {
            assert!(head.starts_with("HTTP/1.1 200"), "{head}");
            while b.len() >= 8 { let [n, size] = [0, 4].map(|i| u32::from_le_bytes(b[i..i + 4].try_into().unwrap())); let rest = b.split_off(8 + size as usize); if n != u32::MAX { pieces.insert(n, b.split_off(8)); } b = rest; }
        }
        let text: Vec<u8> = pieces.into_values().flatten().collect();
        let at = text.windows(4).position(|w| w == b"\r\n\r\n").unwrap();
        assert!(String::from_utf8_lossy(&text[..at]).contains("Content-Length: 3000003") && text[at + 4..] == all);
        assert_eq!(settle(&hub), [News::Sent { id: 3, phone: "iPhone".into() }]);
        tidy(&dir);
    }

    #[test]
    fn a_broken_line_leaves_nothing_half() {
        let (mut p, hub, dir) = page("broken");
        let to = p.ask("POST", "/begin?count=1&items=1&size=100000&name=a", b"", "").1;
        let to = serde_json::from_slice::<serde_json::Value>(&to).unwrap()["to"].as_u64().unwrap();
        let address = format!("/file?to={to}&name=a");
        let n = 99;
        let mut s = TcpStream::connect(("127.0.0.1", p.port)).unwrap();
        s.write_all(format!("POST {address}&a={}.{n}.{} HTTP/1.1\r\nContent-Length: 100000\r\n\r\nhalf of it", id(&p.key).unwrap(), sign(&p.key, &format!("POST {address} {} {n}", p.round)).unwrap()).as_bytes()).unwrap();
        drop(s);
        assert_eq!(settle(&hub), [News::Broke { phone: "iPhone".into() }]);
        assert_eq!(std::fs::read_dir(hub.folder()).unwrap().count(), 0);
        tidy(&dir);
    }

    #[test]
    fn a_page_gets_files_folders_and_everything_at_once() {
        let (mut p, hub, dir) = page("gets");
        std::fs::create_dir_all(dir.join("Trip")).unwrap();
        std::fs::write(dir.join("Trip/one.txt"), "one").unwrap();
        std::fs::write(dir.join("ü.txt"), "0123456789").unwrap();
        hub.offer(vec![Offer { id: 7, path: dir.join("ü.txt"), name: "ü.txt".into(), size: 10, folder: None }, Offer { id: 8, path: dir.join("Trip"), name: "Trip".into(), size: 3, folder: Some(1) }]);
        let (head, body) = p.ask("GET", "/get/7/%C3%BC.txt", b"", "");
        assert!(head.contains("attachment") && body == b"0123456789", "{head}");
        assert_eq!(settle(&hub), [News::Sent { id: 7, phone: "iPhone".into() }]);
        for address in ["/get/8/Trip.zip", "/all?ids=7-8"] {
            let (head, body) = p.ask("GET", address, b"", "");
            assert!(head.contains(&format!("Content-Length: {}\r\n", body.len())) && body.starts_with(b"PK"), "{head}");
        }
        assert_eq!(settle(&hub).len(), 3);
        assert!(p.ask("GET", "/get/9/x", b"", "").0.starts_with("HTTP/1.1 404"));
        // A page that is closed is gone at once.
        let mut page = TcpStream::connect(("127.0.0.1", p.port)).unwrap();
        page.write_all(format!("GET {} HTTP/1.1\r\nUser-Agent: iPhone\r\n\r\n", p.signed("GET", "/live")).as_bytes()).unwrap();
        assert!(page.read(&mut [0; 16]).is_ok_and(|n| n > 0) && hub.board().phones[0].here);
        drop(page);
        std::thread::sleep(Duration::from_millis(150));
        assert!(!hub.board().phones[0].here);
        // An open page hears of everything, and what this phone has already.
        let live = std::thread::spawn(move || p.ask("GET", "/live", b"", ""));
        std::thread::sleep(Duration::from_millis(150));
        assert!(hub.board().phones[0].here);
        hub.offer(vec![Offer { id: 9, path: dir.join("ü.txt"), name: "new.jpg".into(), size: 10, folder: None }]);
        std::thread::sleep(Duration::from_millis(150));
        hub.stopped.store(true, Ordering::SeqCst);
        hub.wake();
        let text = String::from_utf8(live.join().unwrap().1).unwrap();
        assert!(text.contains(r#""sent":true"#) && text.contains(r#""photo":true"#), "{text}");
        tidy(&dir);
    }
}
