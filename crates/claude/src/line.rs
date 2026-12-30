//! The line between the hook program and the cards: a named pipe, one message per call. A request stays on the
//! line until it is answered. If Claude Code gives up on it, the hook program ends and we notice at once.
use journal::Noted;
use crate::report::{Event, Report};
use crate::sessions::Sessions;
use crate::usage;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use windows::Win32::Foundation::*;
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::Diagnostics::ToolHelp::*;
use windows::Win32::System::IO::*;
use windows::Win32::System::Pipes::*;
use windows::Win32::System::RemoteDesktop::ProcessIdToSessionId;
use windows::Win32::System::Threading::*;
use windows::core::*;

/// More than any report needs (see `report::LONGEST`).
const LARGEST: usize = 16 * 1024;
/// Whoever calls and says nothing is cut off after this time. Nobody tries longer than this to get through.
const PATIENCE: Duration = Duration::from_secs(2);
/// Windows can wait for this many things at once: two of ours, the calls, and the processes.
const MOST: usize = 64;
const MOST_CALLS: usize = 30;
/// After a turn the usage is asked for if nobody told us for this long. Every question starts Claude Code for a
/// second, so not after every turn.
const OLD: Duration = Duration::from_secs(600);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answer { Allow, Deny,
    /// Let Claude Code ask in the terminal.
    Terminal }

impl Answer {
    fn byte(self) -> u8 { match self { Self::Allow => b'a', Self::Deny => b'd', Self::Terminal => b't' } }
}

/// The name of the line. Everybody who is signed in to this PC has their own.
pub fn name() -> String {
    let mut n = 0;
    unsafe { let _ = ProcessIdToSessionId(GetCurrentProcessId(), &mut n); }
    format!(r"\\.\pipe\Wincay.Claude.{n}")
}

/// A handle that is closed with its owner.
struct Owned(HANDLE);
unsafe impl Send for Owned {}
unsafe impl Sync for Owned {}
impl Drop for Owned { fn drop(&mut self) { unsafe { let _ = CloseHandle(self.0); } } }

fn event() -> Result<Owned> { unsafe { Ok(Owned(CreateEventW(None, true, false, None)?)) } }

// ---- the side of the hook program ----

/// Passes a report on. If it is a request, waits for the answer as long as it takes.
/// `cards`: the only program we talk to. Another one could have taken the name to press Allow for the user.
pub fn call(name: &str, cards: &Path, report: &Report, wait: bool) -> Option<Answer> {
    unsafe {
        let name = HSTRING::from(name);
        let open = || CreateFileW(&name, GENERIC_READ.0 | GENERIC_WRITE.0, FILE_SHARE_NONE, None, OPEN_EXISTING, SECURITY_SQOS_PRESENT | SECURITY_IDENTIFICATION, None);
        let began = Instant::now();
        let line = loop {
            match open() {
                Ok(h) => break Owned(h),
                // Somebody else was faster. When a line is free again, everybody who waits tries at once, so once is not enough.
                Err(e) if e.code() == ERROR_PIPE_BUSY.to_hresult() && began.elapsed() < PATIENCE => { let _ = WaitNamedPipeW(&name, 100); }
                // No line: the cards are not running, and Claude Code goes on as if we did not exist.
                Err(_) => return None,
            }
        };
        let mut pid = 0;
        GetNamedPipeServerProcessId(line.0, &mut pid).ok()?;
        if !same_file(&program(pid)?, cards) { return None }
        let message = serde_json::to_vec(report).ok()?;
        WriteFile(line.0, Some(&message), None, None).ok()?;
        if !wait { return None }
        let (mut b, mut n) = ([0u8; 1], 0);
        ReadFile(line.0, Some(&mut b), Some(&mut n), None).ok()?;
        [Answer::Allow, Answer::Deny].into_iter().find(|a| n == 1 && a.byte() == b[0])
    }
}

/// The program that started us.
pub fn parent() -> Option<u32> {
    unsafe {
        let all = Owned(CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0).ok()?);
        let mut p = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut more = Process32FirstW(all.0, &mut p).is_ok();
        while more {
            if p.th32ProcessID == GetCurrentProcessId() { return Some(p.th32ParentProcessID) }
            more = Process32NextW(all.0, &mut p).is_ok();
        }
        None
    }
}

/// The file a running program was started from.
fn program(pid: u32) -> Option<PathBuf> {
    unsafe {
        let p = Owned(OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?);
        let (mut path, mut n) = ([0u16; 1024], 1024);
        QueryFullProcessImageNameW(p.0, PROCESS_NAME_WIN32, PWSTR(path.as_mut_ptr()), &mut n).ok()?;
        Some(String::from_utf16_lossy(&path[..n as usize]).into())
    }
}

fn same_file(a: &Path, b: &Path) -> bool { matches!((a.canonicalize(), b.canonicalize()), (Ok(a), Ok(b)) if a == b) }

// ---- the side of the cards ----

/// Tells the owner that something changed. Can be called on any thread.
type Changed = Arc<dyn Fn() + Send + Sync>;

/// Asks for the plan usage, on a thread that only lives as long as the question.
#[derive(Clone)]
struct Asker { sessions: Arc<Mutex<Sessions>>, changed: Changed, last: Arc<Mutex<Option<Instant>>>, busy: Arc<AtomicBool> }

impl Asker {
    /// Does nothing if the last question is younger than `age`.
    fn ask(&self, age: Duration) {
        let mut last = self.last.lock().unwrap();
        if self.busy.load(Relaxed) || last.is_some_and(|l| l.elapsed() < age) { return }
        *last = Some(Instant::now());
        let me = self.clone();
        self.busy.store(true, Relaxed);
        (self.changed)();
        let started = std::thread::Builder::new().name("usage".into()).stack_size(256 * 1024).spawn(move || {
            let known = me.sessions.lock().unwrap().pids().find_map(program).filter(|p| p.file_stem().is_some_and(|n| n.eq_ignore_ascii_case("claude")));
            let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
            // The numbers belong to the plan, not to a project. In the temporary folder no project is read by accident.
            if let Some(u) = usage::ask(known, &std::env::temp_dir(), now) { me.sessions.lock().unwrap().usage.renew(u); } else { journal::problem!("Claude Code did not say how much of the plan is used. It is not installed or not signed in, or there is no internet"); }
            me.busy.store(false, Relaxed);
            (me.changed)();
        });
        if started.is_err() { self.busy.store(false, Relaxed); }
    }

    /// Somebody else just told us.
    fn known(&self) { *self.last.lock().unwrap() = Some(Instant::now()); }
}

/// Answers calls on its own thread and keeps the list of sessions.
pub struct Desk { asker: Asker, sessions: Arc<Mutex<Sessions>>, orders: Arc<Mutex<Orders>>, wake: Arc<Owned>, thread: Option<std::thread::JoinHandle<()>> }

#[derive(Default)]
struct Orders { answers: Vec<(u64, Answer)>, stop: bool }

impl Desk {
    /// `changed` is called on another thread whenever a session or the plan usage changes.
    pub fn open(name: &str, changed: impl Fn() + Send + Sync + 'static) -> Result<Self> {
        let (sessions, orders, wake) = (Arc::<Mutex<Sessions>>::default(), Arc::<Mutex<Orders>>::default(), Arc::new(event()?));
        let changed: Changed = Arc::new(changed);
        let asker = Asker { sessions: sessions.clone(), changed: changed.clone(), last: Arc::default(), busy: Arc::default() };
        let mut w = Worker { name: HSTRING::from(name), sessions: sessions.clone(), orders: orders.clone(), wake: wake.clone(), changed, asker: asker.clone(), calls: vec![], watched: vec![], free: Call::listen(&HSTRING::from(name), true)? };
        let thread = std::thread::Builder::new().name("claude".into()).stack_size(256 * 1024).spawn(move || { w.run().noted("The line to Claude Code broke, so the Claude card hears nothing any more"); }).map_err(|_| Error::from(E_OUTOFMEMORY))?;
        Ok(Self { asker, sessions, orders, wake, thread: Some(thread) })
    }

    pub fn sessions<T>(&self, look: impl FnOnce(&Sessions) -> T) -> T { look(&self.sessions.lock().unwrap()) }

    /// Asks for the plan usage unless the numbers are younger than this.
    pub fn ask_usage(&self, age: Duration) { self.asker.ask(age); }

    /// A question for the plan usage is on its way.
    pub fn asking(&self) -> bool { self.asker.busy.load(Relaxed) }

    pub fn answer(&self, request: u64, a: Answer) {
        self.orders.lock().unwrap().answers.push((request, a));
        unsafe { let _ = SetEvent(self.wake.0); }
    }
}

impl Drop for Desk {
    /// Open requests go back to the terminal, because their line breaks.
    fn drop(&mut self) {
        self.orders.lock().unwrap().stop = true;
        unsafe { let _ = SetEvent(self.wake.0); }
        if let Some(t) = self.thread.take() { let _ = t.join(); }
    }
}

/// One end of the line. Windows writes into it while we do something else, so it must not move in memory.
struct Call { pipe: Owned, ready: Owned, io: OVERLAPPED, text: [u8; LARGEST], since: Instant, request: Option<u64>, heard: bool }

impl Call {
    fn listen(name: &HSTRING, first: bool) -> Result<Box<Self>> {
        unsafe {
            // The very first one fails if another program already took the name.
            let open = PIPE_ACCESS_DUPLEX | FILE_FLAG_OVERLAPPED | if first { FILE_FLAG_FIRST_PIPE_INSTANCE } else { FILE_FLAGS_AND_ATTRIBUTES(0) };
            let h = CreateNamedPipeW(name, open, PIPE_TYPE_MESSAGE | PIPE_READMODE_MESSAGE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS, PIPE_UNLIMITED_INSTANCES, 64, LARGEST as u32, 0, None);
            if h.is_invalid() { return Err(Error::from_thread()) }
            let mut c = Box::new(Self { pipe: Owned(h), ready: event()?, io: OVERLAPPED::default(), text: [0; LARGEST], since: Instant::now(), request: None, heard: false });
            c.io.hEvent = c.ready.0;
            match ConnectNamedPipe(c.pipe.0, Some(&mut c.io)) {
                Err(e) if e.code() == ERROR_PIPE_CONNECTED.to_hresult() => SetEvent(c.ready.0)?,
                Err(e) if e.code() != ERROR_IO_PENDING.to_hresult() => return Err(e),
                _ => {}
            }
            Ok(c)
        }
    }

    /// Asks for the next message, or for the news that the other side is gone.
    fn hear(&mut self) -> Result<()> {
        unsafe {
            ResetEvent(self.ready.0)?;
            self.io = OVERLAPPED { hEvent: self.ready.0, ..Default::default() };
            match ReadFile(self.pipe.0, Some(&mut self.text), None, Some(&mut self.io)) { Err(e) if e.code() != ERROR_IO_PENDING.to_hresult() => Err(e), _ => Ok(()) }
        }
    }

    fn heard(&self) -> Result<&[u8]> {
        let mut n = 0;
        unsafe { GetOverlappedResult(self.pipe.0, &self.io, &mut n, false)?; }
        Ok(&self.text[..n as usize])
    }

    fn say(&self, a: Answer) {
        unsafe {
            let Ok(done) = event() else { return };
            let (mut io, mut n) = (OVERLAPPED { hEvent: done.0, ..Default::default() }, 0);
            // One byte always fits into the line's buffer, so this does not wait for the other side.
            let _ = WriteFile(self.pipe.0, Some(&[a.byte()]), None, Some(&mut io));
            let _ = GetOverlappedResult(self.pipe.0, &io, &mut n, true);
        }
    }
}

impl Drop for Call {
    /// Windows must be done with our memory before it is freed.
    fn drop(&mut self) { unsafe { let mut n = 0; if CancelIoEx(self.pipe.0, Some(&self.io)).is_ok() { let _ = GetOverlappedResult(self.pipe.0, &self.io, &mut n, true); } } }
}

struct Worker {
    name: HSTRING,
    sessions: Arc<Mutex<Sessions>>,
    orders: Arc<Mutex<Orders>>,
    wake: Arc<Owned>,
    changed: Changed,
    asker: Asker,
    /// The end that waits for the next caller.
    free: Box<Call>,
    calls: Vec<Box<Call>>,
    /// Claude Code processes, to notice when one ends without a word.
    watched: Vec<(u32, Owned)>,
}

// The parts Windows writes into are only used on the worker's own thread.
unsafe impl Send for Worker {}

impl Worker {
    fn run(&mut self) -> Result<()> {
        loop {
            let mut all = vec![self.wake.0, self.free.ready.0];
            all.extend(self.calls.iter().map(|c| c.ready.0));
            let first_process = all.len();
            all.extend(self.watched.iter().map(|w| w.1.0).take(MOST - first_process));
            // Only somebody who has not said anything yet needs a clock.
            let patience = self.calls.iter().filter(|c| !c.heard).map(|c| PATIENCE.saturating_sub(c.since.elapsed()).as_millis() as u32 + 1).min().unwrap_or(INFINITE);
            let r = unsafe { WaitForMultipleObjects(&all, false, patience) };
            let i = r.0.wrapping_sub(WAIT_OBJECT_0.0) as usize;
            if r == WAIT_FAILED { return Err(Error::from_thread()) }
            match i {
                0 => { unsafe { ResetEvent(self.wake.0)?; } if self.orders()? { return Ok(()) } }
                1 => self.welcome()?,
                i if i < first_process => self.listen(i - 2),
                i if i < all.len() => { let (pid, _) = self.watched.remove(i - first_process); self.sessions.lock().unwrap().gone(pid); (self.changed)(); }
                _ => {}
            }
            self.calls.retain(|c| c.heard || c.since.elapsed() < PATIENCE);
            self.let_go();
        }
    }

    /// Requests that no longer count, because their session went on without them. Nobody may wait for us in vain.
    fn let_go(&mut self) {
        let s = self.sessions.lock().unwrap();
        for c in &mut self.calls { if c.request.is_some_and(|id| !s.is_open(id)) { c.say(Answer::Terminal); c.request = None; } }
    }

    /// Carries out what the user decided. True: stop.
    fn orders(&mut self) -> Result<bool> {
        let o = std::mem::take(&mut *self.orders.lock().unwrap());
        for (id, a) in &o.answers {
            // The line stays until the other side has read the answer and hangs up.
            if let Some(c) = self.calls.iter_mut().find(|c| c.request == Some(*id)) { c.say(*a); c.request = None; }
            self.sessions.lock().unwrap().close(*id);
        }
        if !o.answers.is_empty() { (self.changed)(); }
        Ok(o.stop)
    }

    fn welcome(&mut self) -> Result<()> {
        let mut c = std::mem::replace(&mut self.free, Call::listen(&self.name, false)?);
        c.since = Instant::now();
        // Too many at once: the newest caller has to ask in the terminal.
        if self.calls.len() < MOST_CALLS && c.hear().is_ok() { self.calls.push(c); }
        Ok(())
    }

    fn listen(&mut self, i: usize) {
        let c = &mut self.calls[i];
        let report = c.heard().ok().filter(|_| !c.heard).and_then(|t| serde_json::from_slice::<Report>(t).ok());
        let Some(r) = report else {
            // Hung up: answered in the terminal, stopped, or simply finished.
            let c = self.calls.remove(i);
            if let Some(id) = c.request { self.sessions.lock().unwrap().close(id); (self.changed)(); }
            return
        };
        c.heard = true;
        if matches!(r.event, Event::Plan(_)) { self.asker.known(); }
        // Now the usage has certainly changed.
        let used = matches!(r.event, Event::Finished { .. } | Event::Failed(_));
        let pid = r.pid;
        let mut s = self.sessions.lock().unwrap();
        c.request = s.take(r);
        if c.hear().is_err() { let c = self.calls.remove(i); if let Some(id) = c.request { s.close(id); } }
        self.watched.retain(|(p, _)| s.pids().any(|q| q == *p));
        if s.pids().any(|p| p == pid) && !self.watched.iter().any(|(p, _)| *p == pid) {
            match unsafe { OpenProcess(PROCESS_SYNCHRONIZE, false, pid) } { Ok(h) => self.watched.push((pid, Owned(h))), Err(_) => s.gone(pid) }
        }
        drop(s);
        if used { self.asker.ask(OLD); }
        (self.changed)();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::report::{Action, Request};
    use crate::risk::Risk;
    use crate::sessions::{Front, State};
    use std::sync::mpsc::*;

    fn wants(session: &str) -> Report {
        let event = Event::Wants(Request { action: Action::Command, detail: "ls".into(), whole: true, risk: Risk::Plain });
        Report { session: session.into(), pid: std::process::id(), at: 1, folder: "C:/a".into(), title: None, helper: false, event }
    }
    fn us() -> PathBuf { std::env::current_exe().unwrap() }
    fn desk(name: &str) -> (String, Desk, Receiver<()>) {
        let (name, (tx, rx)) = (format!(r"\\.\pipe\Wincay.Test.{}.{name}", std::process::id()), channel());
        let d = Desk::open(&name, move || { let _ = tx.send(()); }).unwrap();
        (name, d, rx)
    }
    /// Waits until the sessions look like this.
    fn until(d: &Desk, rx: &Receiver<()>, what: impl Fn(&Sessions) -> bool) {
        while !d.sessions(&what) { rx.recv_timeout(Duration::from_secs(5)).expect("nothing changed"); }
    }
    fn open(s: &Sessions) -> Option<u64> { match s.front()?.1 { Front::Request(o) => Some(o.id), _ => None } }

    #[test]
    fn answers_reach_the_right_caller() {
        let (name, d, rx) = desk("answers");
        let callers: Vec<_> = ["a", "b", "c"].map(|s| { let n = name.clone(); std::thread::spawn(move || (s, call(&n, &us(), &wants(s), true))) }).into();
        until(&d, &rx, |s| s.count() == (3, 3));
        for a in [Answer::Allow, Answer::Deny, Answer::Terminal] {
            let (id, who) = d.sessions(|s| (open(s).unwrap(), s.front().unwrap().0.id.clone()));
            d.answer(id, a);
            until(&d, &rx, |s| !s.is_open(id));
            println!("{who}: {a:?}");
        }
        let mut got: Vec<_> = callers.into_iter().map(|c| c.join().unwrap().1).collect();
        got.sort_by_key(|a| a.map(|a| a.byte()));
        assert_eq!(got, [None, Some(Answer::Allow), Some(Answer::Deny)]);
    }

    #[test]
    fn nobody_is_lost_when_all_call_at_once() {
        let (name, d, rx) = desk("all-at-once");
        let callers: Vec<_> = (0..25).map(|i| { let n = name.clone(); std::thread::spawn(move || call(&n, &us(), &wants(&i.to_string()), true)) }).collect();
        until(&d, &rx, |s| s.count() == (25, 25));
        for _ in 0..25 { let id = d.sessions(open).unwrap(); d.answer(id, Answer::Allow); until(&d, &rx, |s| !s.is_open(id)); }
        for c in callers { assert_eq!(c.join().unwrap(), Some(Answer::Allow)); }
    }

    /// The user answered in the terminal, so Claude Code ends the hook program.
    #[test]
    fn a_caller_that_hangs_up_takes_its_request_along() {
        let (name, d, rx) = desk("hangs-up");
        unsafe {
            let line = CreateFileW(&HSTRING::from(&name), GENERIC_READ.0 | GENERIC_WRITE.0, FILE_SHARE_NONE, None, OPEN_EXISTING, FILE_FLAGS_AND_ATTRIBUTES(0), None).unwrap();
            WriteFile(line, Some(&serde_json::to_vec(&wants("a")).unwrap()), None, None).unwrap();
            until(&d, &rx, |s| open(s).is_some());
            CloseHandle(line).unwrap();
        }
        until(&d, &rx, |s| open(s).is_none());
        assert_eq!(d.sessions(|s| s.count()), (0, 1));
    }

    #[test]
    fn nobody_waits_for_a_request_that_no_longer_counts() {
        let (name, d, rx) = desk("no-longer");
        let n = name.clone();
        let caller = std::thread::spawn(move || call(&n, &us(), &wants("a"), true));
        until(&d, &rx, |s| open(s).is_some());
        call(&name, &us(), &Report { at: 2, event: Event::Interrupted, ..wants("a") }, false);
        assert_eq!(caller.join().unwrap(), None);
        until(&d, &rx, |s| s.all()[0].state == State::Ready);
    }

    #[test]
    fn a_process_that_ends_without_a_word_is_noticed() {
        let (name, d, rx) = desk("ends");
        let mut other = std::process::Command::new("ping").args(["-n", "30", "127.0.0.1"]).stdout(std::process::Stdio::null()).spawn().unwrap();
        call(&name, &us(), &Report { pid: other.id(), event: Event::Working, ..wants("a") }, false);
        until(&d, &rx, |s| s.count() == (0, 1));
        other.kill().unwrap();
        other.wait().unwrap();
        until(&d, &rx, |s| s.count() == (0, 0));
    }

    #[test]
    fn we_know_who_started_us() { assert!(program(parent().unwrap()).is_some()); }

    #[test]
    fn we_only_talk_to_our_own_cards() {
        let (name, d, _rx) = desk("impostor");
        let other = Path::new(r"C:\Windows\System32\notepad.exe");
        assert_eq!(call(&name, other, &wants("a"), true), None);
        std::thread::sleep(Duration::from_millis(100));
        assert_eq!(d.sessions(|s| s.count()), (0, 0));
        // And nobody can take the name while we have it.
        assert!(Desk::open(&name, || {}).is_err());
    }

    #[test]
    fn rubbish_and_silence_do_no_harm() {
        let (name, d, rx) = desk("rubbish");
        unsafe {
            let open = || CreateFileW(&HSTRING::from(&name), GENERIC_READ.0 | GENERIC_WRITE.0, FILE_SHARE_NONE, None, OPEN_EXISTING, FILE_FLAGS_AND_ATTRIBUTES(0), None).unwrap();
            let _silent = Owned(open());
            std::thread::sleep(Duration::from_millis(50));
            let loud = Owned(open());
            WriteFile(loud.0, Some(&vec![b'x'; LARGEST + 1]), None, None).unwrap();
        }
        call(&name, &us(), &Report { event: Event::Working, ..wants("a") }, false);
        until(&d, &rx, |s| s.count() == (0, 1));
    }

    #[test]
    fn without_cards_the_call_ends_at_once() {
        let began = Instant::now();
        assert_eq!(call(r"\\.\pipe\Wincay.Test.nobody", &us(), &wants("a"), true), None);
        assert!(began.elapsed() < Duration::from_millis(100));
    }

    #[test]
    fn closing_the_desk_sends_everybody_to_the_terminal() {
        let (name, d, rx) = desk("closing");
        let caller = std::thread::spawn(move || call(&name, &us(), &wants("a"), true));
        until(&d, &rx, |s| open(s).is_some());
        drop(d);
        assert_eq!(caller.join().unwrap(), None);
    }
}
