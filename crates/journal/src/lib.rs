//! The problem log. People read it, so it says in plain sentences what happened; the details for whoever repairs it
//! stand below. Nothing private can get in: a line is made only of words from our code and of numbers, and the
//! compiler refuses everything else. Nothing is ever sent.
mod crash;
mod entry;
mod error;
mod file;
mod names;
mod steps;
mod view;
mod windows_says;

pub use crash::hung;
pub use entry::Part;
pub use error::{Error, Result};
pub use steps::step;
pub use view::view;

use entry::Entry;
use std::panic::Location;
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};
use std::time::Instant;
use ::windows::Win32::System::ProcessStatus::*;
use ::windows::Win32::System::Registry::{HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ, RegGetValueW};
use ::windows::Win32::Foundation::{CloseHandle, FILETIME, HANDLE};
use ::windows::Win32::System::SystemInformation::GetSystemTimeAsFileTime;
use ::windows::Win32::System::Threading::{GetCurrentProcess, GetProcessTimes, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION};
use ::windows::core::w;

/// Everything is worked out at the start, because a program that crashes may not be able to ask for memory.
struct Log { program: &'static str, file: file::Target, since: Instant }

static LOG: OnceLock<Log> = OnceLock::new();

/// Beside the settings.
pub fn path() -> PathBuf { std::env::var_os("APPDATA").map(PathBuf::from).unwrap_or_default().join("Wincay").join("log.txt") }

/// From now on this program writes into the log, also when it crashes. Without this call nothing is ever written,
/// so tests and developer modes leave the user's log alone.
pub fn open(program: &'static str) {
    if LOG.set(Log { program, file: file::Target::new(&path()), since: Instant::now() }).is_ok() { crash::watch(); }
}

/// The first line of a program that people see. Also tells what could not be written when it ended.
pub fn started(what: &[Part]) {
    let Some(l) = LOG.get() else { return };
    let old = std::fs::read_to_string(path()).unwrap_or_default();
    if let Some(last) = file::cut_short(&old, l.program) { note(&[Part::Text("The time before, it ended without a word. The last thing it wrote was at "), last, Part::Text(". Either it was ended from outside, or the PC went off")]); }
    note(what);
    std::thread::spawn(move || for e in windows_says::crashes(&old) { l.file.append(&e, true); });
}

/// Something that happened and may explain a problem later.
pub fn note(what: &[Part]) { write(' ', what, |_| {}); }

/// Something went wrong.
#[track_caller]
pub fn problem(what: &[Part]) { let at = Location::caller(); if let Some(n) = again(at, 0) { write('!', what, |e| { e.place(at); e.times(n); e.state(); steps::before(e); }) } }

fn failed(what: &'static str, error: &Error) {
    if let Some(n) = again(error.at, error.code.0) { write('!', &[Part::Text(what)], |e| { e.error(error); e.place(error.at); e.times(n); e.state(); steps::before(e); }) }
}

fn write(kind: char, what: &[Part], details: impl FnOnce(&mut Entry)) {
    let log = LOG.get();
    if log.is_none() && !cfg!(feature = "probe") { return }
    let mut e = Entry::new(kind, log.map_or("Test", |l| l.program));
    for p in what { e.part(p); }
    details(&mut e);
    match log { Some(l) => l.file.append(e.text(), true), None => eprint!("{}", e.text()) }
}

/// How often this has happened, if that is worth a line: the first time, the tenth, the hundredth. Counted for each
/// place, because two problems that take turns would fool whoever only looks at the last line.
fn again(at: &'static Location<'static>, code: i32) -> Option<u32> {
    static SEEN: Mutex<Vec<(usize, u32, i32, u32)>> = Mutex::new(vec![]);
    let mut seen = SEEN.lock().ok()?;
    let key = (at.file().as_ptr() as usize, at.line(), code);
    let n = match seen.iter_mut().find(|s| (s.0, s.1, s.2) == key) {
        Some(s) => { s.3 = s.3.saturating_add(1); s.3 }
        None => { if seen.len() == 100 { seen.remove(0); } seen.push((key.0, key.1, key.2, 1)); 1 }
    };
    (n == 10u32.pow(n.ilog10())).then_some(n)
}

/// Private memory and its peak, in MB.
pub fn memory() -> (u32, u32) { used(unsafe { GetCurrentProcess() }) }

fn used(process: HANDLE) -> (u32, u32) {
    let mut m = PROCESS_MEMORY_COUNTERS_EX::default();
    let size = size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32;
    unsafe { let _ = K32GetProcessMemoryInfo(process, (&raw mut m).cast(), size); }
    ((m.PrivateUsage >> 20) as u32, (m.PeakPagefileUsage >> 20) as u32)
}

/// For another program of ours: whole minutes since its start, its memory and the peak of that.
pub fn process(pid: u32) -> Option<(u32, u32, u32)> {
    let ticks = |f: FILETIME| (f.dwHighDateTime as u64) << 32 | f.dwLowDateTime as u64;
    unsafe {
        let p = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let (mut begun, mut other) = (FILETIME::default(), [FILETIME::default(); 3]);
        let [a, b, c] = &mut other;
        let found = GetProcessTimes(p, &mut begun, a, b, c);
        let (now, most) = used(p);
        let _ = CloseHandle(p);
        found.ok()?;
        Some((((ticks(GetSystemTimeAsFileTime()) - ticks(begun)) / 600_000_000) as u32, now, most))
    }
}

/// "Windows 11, build 26300"
pub fn windows() -> Vec<Part> {
    let mut text = [0u16; 16];
    let mut n = size_of_val(&text) as u32;
    let found = unsafe { RegGetValueW(HKEY_LOCAL_MACHINE, w!("SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion"), w!("CurrentBuildNumber"), RRF_RT_REG_SZ, None, Some(text.as_mut_ptr().cast()), Some(&mut n)) };
    let build: u32 = if found.is_ok() { String::from_utf16_lossy(&text).trim_end_matches('\0').parse().unwrap_or(0) } else { 0 };
    vec![Part::Text(if build >= 22000 { "Windows 11, build " } else { "Windows 10, build " }), build.into()]
}

/// Whole minutes since the start.
pub fn minutes() -> u32 { LOG.get().map_or(0, |l| (l.since.elapsed().as_secs() / 60) as u32) }

/// For everything that can fail and where we go on anyway: writes the problem down and gives back what there is.
pub trait Noted<T> {
    /// `what`: a whole sentence for people, like "The timer window could not be opened".
    fn noted(self, what: &'static str) -> Option<T>;
}

impl<T, E> Noted<T> for std::result::Result<T, E> where Error: From<E> {
    #[track_caller]
    fn noted(self, what: &'static str) -> Option<T> {
        match self { Ok(t) => Some(t), Err(e) => { failed(what, &Error::from(e)); None } }
    }
}

/// `note!("Cards on ", 2, " taskbars")`
#[macro_export]
macro_rules! note { ($($part:expr),+ $(,)?) => { $crate::note(&[$($crate::Part::from($part)),+]) } }
/// The same for something that went wrong.
#[macro_export]
macro_rules! problem { ($($part:expr),+ $(,)?) => { $crate::problem(&[$($crate::Part::from($part)),+]) } }

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_flood_becomes_a_few_lines() {
        let at = Location::caller();
        let told: Vec<_> = (0..5000).flat_map(|_| [again(at, 1), again(at, 2)]).flatten().collect();
        assert_eq!(told, [1, 1, 10, 10, 100, 100, 1000, 1000], "also when two problems take turns");
    }
}
