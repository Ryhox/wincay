//! The file. All our programs write into the same one, line after line. It never grows beyond its limit: old entries
//! go, but problems stay longer than everything else.
use crate::entry::Part;
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use windows::Win32::Foundation::*;
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::Threading::{CreateMutexW, ReleaseMutex, WaitForSingleObject};
use windows::core::{PCWSTR, w};

const LIMIT: usize = 256 * 1024;
/// What is left after tidying up: the newest entries, and the older problems.
const KEEP: usize = 128 * 1024;
const KEEP_PROBLEMS: usize = 48 * 1024;

pub struct Target { path: PathBuf, name: Vec<u16>, lock: isize }

impl Target {
    pub fn new(path: &Path) -> Self {
        // Now, because a program that crashes may not be able to.
        if let Some(folder) = path.parent() { let _ = std::fs::create_dir_all(folder); }
        let lock = unsafe { CreateMutexW(None, false, w!("Local\\Wincay.Log")) }.map_or(0, |h| h.0 as isize);
        Self { path: path.into(), name: path.as_os_str().encode_wide().chain([0]).collect(), lock }
    }

    /// `calm`: the program is well, so it may also tidy up.
    pub fn append(&self, text: &str, calm: bool) {
        let lock = HANDLE(self.lock as _);
        // Rather a line at the wrong moment than a program that waits.
        unsafe { WaitForSingleObject(lock, 50); }
        let size = self.write(text);
        if calm && size.is_some_and(|n| n > LIMIT as i64) { self.tidy(); }
        unsafe { let _ = ReleaseMutex(lock); }
    }

    /// How large the file is then.
    fn write(&self, text: &str) -> Option<i64> {
        unsafe {
            let f = CreateFileW(PCWSTR(self.name.as_ptr()), FILE_APPEND_DATA.0 | FILE_READ_ATTRIBUTES.0, FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE, None, OPEN_ALWAYS, FILE_ATTRIBUTE_NORMAL, None).ok()?;
            let mut size = 0;
            let done = WriteFile(f, Some(text.as_bytes()), None, None).and_then(|_| GetFileSizeEx(f, &mut size));
            let _ = CloseHandle(f);
            done.ok().map(|_| size)
        }
    }

    /// A new file is written first and then swapped in, so there is never half a log.
    fn tidy(&self) {
        let new = self.path.with_extension("new");
        let done = std::fs::read(&self.path).and_then(|old| std::fs::write(&new, tidied(&String::from_utf8_lossy(&old)))).and_then(|_| std::fs::rename(&new, &self.path));
        // Nobody could tidy it up. Better no old entries than a file without a limit.
        if done.is_err() && std::fs::metadata(&self.path).is_ok_and(|m| m.len() > 4 * LIMIT as u64) { let _ = std::fs::remove_file(&self.path); }
    }
}

/// An entry begins with its date, everything below it is indented.
pub fn entries(all: &str) -> Vec<&str> {
    let mut starts: Vec<usize> = std::iter::once(0).chain(all.match_indices('\n').map(|(i, _)| i + 1)).filter(|&i| begins(&all.as_bytes()[i..])).collect();
    starts.push(all.len());
    starts.windows(2).map(|w| &all[w[0]..w[1]]).collect()
}

/// Is this the first line of an entry? Somebody may have changed the file by hand.
fn begins(line: &[u8]) -> bool {
    const LIKE: &[u8] = b"0000-00-00 00:00:00 ? ";
    line.len() >= LIKE.len() && LIKE.iter().zip(line).all(|(l, b)| match l { b'0' => b.is_ascii_digit(), b'?' => b" !".contains(b), _ => b == l })
}

/// "2026-12-30 14:52:10 ! Cards: ..."
pub fn is_problem(entry: &str) -> bool { entry.as_bytes().get(20) == Some(&b'!') }

fn tidied(all: &str) -> String {
    let all = entries(all);
    let last = |from: &[&str], most: usize| { let mut n = 0; from.len() - from.iter().rev().take_while(|e| { n += e.len(); n <= most }).count() };
    let cut = last(&all, KEEP);
    let problems: Vec<_> = all[..cut].iter().copied().filter(|e| is_problem(e)).collect();
    problems[last(&problems, KEEP_PROBLEMS)..].iter().chain(&all[cut..]).copied().collect()
}

/// The words a program begins and ends with.
pub const STARTED: &str = "Started";
pub const ENDED: &str = "Ended";
pub const CRASHED: &str = "Crashed";


/// When the last run of a program wrote its last line, if it never said why it ended.
pub fn cut_short(all: &str, program: &str) -> Option<Part> {
    let of = |e: &&str| e.get(22..).and_then(|e| e.strip_prefix(program)).and_then(|e| e.strip_prefix(": ")).is_some();
    let all: Vec<_> = entries(all).into_iter().filter(of).collect();
    let says = |e: &&&str, word: &str| e[22 + program.len() + 2..].starts_with(word);
    let begin = all.iter().rposition(|e| says(&e, STARTED))?;
    if all[begin..].iter().any(|e| says(&e, ENDED) || says(&e, CRASHED)) { return None }
    Some(Part::Time(time(all.last()?)?))
}

pub fn time(entry: &str) -> Option<SYSTEMTIME> {
    let n = |r: std::ops::Range<usize>| entry.get(r)?.parse::<u16>().ok();
    Some(SYSTEMTIME { wYear: n(0..4)?, wMonth: n(5..7)?, wDay: n(8..10)?, wHour: n(11..13)?, wMinute: n(14..16)?, wSecond: n(17..19)?, ..Default::default() })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(i: usize, kind: char, what: &str) -> String { format!("2026-12-{:02} 10:{:02}:00 {kind} Cards: {what}\n", 1 + i / 60 % 28, i % 60) }

    #[test]
    fn never_grows_beyond_its_limit_and_keeps_problems_longer() {
        let dir = std::env::temp_dir().join(format!("wincay-journal-{}", std::process::id()));
        let t = Target::new(&dir.join("log.txt"));
        t.append(&format!("{}    Why: the oldest one\n", line(0, '!', "A problem")), true);
        for i in 1..5000 { t.append(&line(i, ' ', "The same thing, long enough to fill the file at some point"), true); }
        let all = std::fs::read_to_string(dir.join("log.txt")).unwrap();
        assert!(all.len() <= LIMIT + 200, "{}", all.len());
        assert!(all.starts_with(&line(0, '!', "A problem")) && all.contains("the oldest one"));
        assert!(all.ends_with(&line(4999, ' ', "The same thing, long enough to fill the file at some point")));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn many_programs_write_at_once_and_no_line_is_lost() {
        let dir = std::env::temp_dir().join(format!("wincay-journal-many-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let all: Vec<_> = (0..4).map(|n| { let p = dir.join("log.txt"); std::thread::spawn(move || { let t = Target::new(&p); for i in 0..50 { t.append(&line(n * 50 + i, ' ', "x"), true); } }) }).collect();
        for t in all { t.join().unwrap(); }
        assert_eq!(entries(&std::fs::read_to_string(dir.join("log.txt")).unwrap()).len(), 200);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_run_that_never_said_goodbye() {
        let (a, b, c) = (line(0, ' ', "Started, version 1"), line(5, ' ', "Cards are shown"), line(6, ' ', "Ended: Quit was clicked"));
        assert!(matches!(cut_short(&format!("{a}{b}"), "Cards"), Some(Part::Time(t)) if t.wMinute == 5));
        assert!(cut_short(&format!("{a}{b}{c}"), "Cards").is_none());
        assert!(cut_short(&format!("{a}{b}{c}{a}"), "Cards").is_some());
        assert!(cut_short(&format!("{a}{b}"), "Settings").is_none() && cut_short("", "Cards").is_none() && cut_short("nonsense\n1", "Cards").is_none());
    }
}
