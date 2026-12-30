//! One entry: a line for people, and details below it. Written into a fixed buffer, so it needs no memory.
use crate::{Error, steps};
use std::fmt::Write;
use std::panic::Location;
use windows::Win32::Foundation::SYSTEMTIME;
use windows::Win32::System::Diagnostics::Debug::*;
use windows::Win32::System::SystemInformation::GetLocalTime;
use windows::core::{HRESULT, PWSTR};

/// Everything a line can be made of. There is no way to make one from a text that came up while running.
#[derive(Clone, Debug)]
pub enum Part {
    Text(&'static str), Number(i64),
    Size(i32, i32), Version([u16; 3]),
    /// "Music, Claude, Timer"
    List(Vec<&'static str>),
    Time(SYSTEMTIME),
    /// The file name of a program or a part of one, like "dwmcore.dll". Only what Windows wrote about a crash has it.
    Module(Module),
    Code(u32),
}

/// Letters, digits and a few signs, never a folder.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Module { bytes: [u8; 32], n: usize }

impl Module {
    pub fn new(name: impl Iterator<Item = char>) -> Self {
        let mut m = Self { bytes: [0; 32], n: 0 };
        for c in name.filter(|c| c.is_ascii_alphanumeric() || "._-".contains(*c)).take(32) { m.bytes[m.n] = c as u8; m.n += 1; }
        m
    }
    pub fn as_str(&self) -> &str { std::str::from_utf8(&self.bytes[..self.n]).unwrap_or("") }
}

impl From<&'static str> for Part { fn from(t: &'static str) -> Self { Self::Text(t) } }
impl From<Vec<&'static str>> for Part { fn from(t: Vec<&'static str>) -> Self { Self::List(t) } }
macro_rules! numbers { ($($t:ty)+) => { $(impl From<$t> for Part { fn from(n: $t) -> Self { Self::Number(n as i64) } })+ } }
numbers!(i32 u32 i64 u64 usize);

pub const MONTHS: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];

pub struct Entry { bytes: [u8; 3000], n: usize }

impl Write for Entry {
    fn write_str(&mut self, s: &str) -> std::fmt::Result {
        // Cut off if it is too long, but keep room for the end of the line.
        let s = &s[..s.floor_char_boundary(self.bytes.len() - 2 - self.n)];
        self.bytes[self.n..self.n + s.len()].copy_from_slice(s.as_bytes());
        self.n += s.len();
        Ok(())
    }
}

impl Entry {
    /// `kind`: '!' for a problem, otherwise a space.
    pub fn new(kind: char, program: &str) -> Self { Self::at(&unsafe { GetLocalTime() }, kind, program) }

    /// For something that is only written down later.
    pub fn at(t: &SYSTEMTIME, kind: char, program: &str) -> Self {
        let mut e = Self::empty();
        let _ = write!(e, "{:04}-{:02}-{:02} {:02}:{:02}:{:02} {kind} {program}: ", t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond);
        e
    }

    /// Without a date, for a part of a longer text.
    pub fn empty() -> Self { Self { bytes: [0; 3000], n: 0 } }

    pub fn text(&mut self) -> &str {
        // The room for this was kept.
        if self.n > 0 && self.bytes[self.n - 1] != b'\n' { self.bytes[self.n] = b'\n'; self.n += 1; }
        std::str::from_utf8(&self.bytes[..self.n]).unwrap_or("")
    }

    pub fn part(&mut self, p: &Part) {
        let _ = match p {
            Part::Text(t) => self.write_str(t),
            Part::Number(n) => write!(self, "{n}"),
            Part::Version([a, b, c]) => write!(self, "{a}.{b}.{c}"),
            Part::Size(w, h) => write!(self, "{w} x {h}"),
            Part::List(l) => l.iter().enumerate().try_for_each(|(i, t)| write!(self, "{}{t}", if i > 0 { ", " } else { "" })),
            Part::Time(t) => {
                let _ = write!(self, "{:02}:{:02}:{:02}", t.wHour, t.wMinute, t.wSecond);
                let now = unsafe { GetLocalTime() };
                if (now.wDay, now.wMonth, now.wYear) == (t.wDay, t.wMonth, t.wYear) { return }
                write!(self, " on {} {}", t.wDay, MONTHS.get(t.wMonth.wrapping_sub(1) as usize).unwrap_or(&"?"))
            }
            Part::Module(m) => self.write_str(m.as_str()),
            Part::Code(c) => write!(self, "0x{c:08X}"),
        };
    }

    /// Begins a detail below the sentence.
    pub fn detail(&mut self, name: &str) { let _ = write!(self, "\n    {name}: "); }

    pub fn error(&mut self, e: &Error) {
        if let Some(t) = e.says { self.detail("Why"); let _ = self.write_str(t); return }
        self.detail("Windows says");
        self.message(e.code);
        let _ = write!(self, "(0x{:08X})", e.code.0);
    }

    /// Windows' own words for a number. They come from the number alone, so there is nothing of the user in them.
    fn message(&mut self, code: HRESULT) {
        let mut text = [0u16; 200];
        let n = unsafe { FormatMessageW(FORMAT_MESSAGE_FROM_SYSTEM | FORMAT_MESSAGE_IGNORE_INSERTS, None, code.0 as u32, 0, PWSTR(text.as_mut_ptr()), text.len() as u32, None) } as usize;
        for c in char::decode_utf16(text[..n].iter().copied()).flatten() { let _ = self.write_char(if c.is_control() { ' ' } else { c }); }
        while self.n > 0 && self.bytes[self.n - 1] == b' ' { self.n -= 1; }
        let _ = self.write_char(' ');
    }

    pub fn place(&mut self, at: &Location) {
        self.detail("In the code");
        // Parts that are not ours lie in a long folder of the PC that built us.
        let file = at.file().rsplit_once("registry").map_or(at.file(), |f| f.1);
        let _ = write!(self, "{file}, line {}", at.line());
    }

    pub fn times(&mut self, n: u32) { if n > 1 { self.detail("How often"); let _ = write!(self, "{n} times since the start"); } }

    pub fn state(&mut self) {
        let (now, most) = crate::memory();
        self.detail("Running for");
        let _ = write!(self, "{} min, {now} MB of memory, {most} at most", crate::minutes());
    }

    pub fn step(&mut self, s: &steps::Step) {
        let _ = write!(self, "\n        {:02}:{:02}:{:02}  {}", s.at / 3600, s.at / 60 % 60, s.at % 60, s.what);
        if s.times > 1 { let _ = write!(self, " ({} times)", s.times); }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_for_people_and_the_details_below() {
        let mut e = Entry::new('!', "Cards");
        for p in [Part::Text("Monitor "), 2.into(), " is ".into(), Part::Size(1920, 1080), ", with ".into(), vec!["Music", "Claude"].into()] { e.part(&p); }
        e.error(&windows::Win32::Foundation::E_ACCESSDENIED.into());
        let text = e.text().to_string();
        assert!(text[19..].starts_with(" ! Cards: Monitor 2 is 1920 x 1080, with Music, Claude\n    Windows says: "), "{text}");
        assert!(text.ends_with("(0x80070005)\n"), "{text}");
    }

    #[test]
    fn too_much_is_cut_off_and_still_a_whole_entry() {
        let mut e = Entry::new(' ', "Cards");
        for _ in 0..2000 { let _ = e.write_str("ü€"); }
        assert!(e.text().ends_with('\n') && e.n <= e.bytes.len());
    }

    #[test]
    fn a_module_is_never_a_folder() { assert_eq!(Module::new(r"C:\Users\Me\dwm core.dll".chars()).as_str(), "CUsersMedwmcore.dll"); }
}
