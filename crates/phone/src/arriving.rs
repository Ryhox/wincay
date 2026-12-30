//! Files on their way from a phone. Until one is complete it has another name, and it never takes the place of one that is
//! already there.
use journal::{Error, Result};
use crate::crypto::random;
use crate::names;
use std::fs::File;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::fs::FileExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::UI::Shell::AssocIsDangerous;
use windows::core::*;

/// What a file is called while it is not complete. The ending says that it will not stay.
const PART: (&str, &str) = ("Wincay ", ".tmp");

/// Whether this is one of ours that is still on its way.
pub fn is_part(name: &str) -> bool { name.strip_prefix(PART.0).and_then(|n| n.strip_suffix(PART.1)).is_some_and(|n| n.len() == 8 && n.bytes().all(|b| b.is_ascii_hexdigit())) }

/// `to`: the folder it will be in.
pub struct Arriving { file: Option<File>, part: PathBuf, pub to: PathBuf, name: String, size: u64, done: AtomicU64 }

impl Arriving {
    /// `to`: a folder that is there. `name` comes from the phone and may be anything.
    pub fn new(to: &Path, name: &str, size: u64) -> Result<Self> {
        let part = to.join(format!("{}{:08x}{}", PART.0, u32::from_le_bytes(random()?), PART.1));
        let file = File::options().write(true).create_new(true).open(&part)?;
        Ok(Self { file: Some(file), part, to: to.into(), name: names::safe(name), size, done: 0.into() })
    }

    /// Several connections can write at once, each at its own places.
    pub fn write(&self, mut at: u64, mut data: &[u8]) -> Result<()> {
        let more = data.len() as u64;
        if at.saturating_add(more) > self.size || self.done.fetch_add(more, Ordering::Relaxed) + more > self.size { return Err(Error::new("The phone sent more than it had said")) }
        while let (Some(f), false) = (&self.file, data.is_empty()) {
            let n = f.seek_write(data, at)?;
            if n == 0 { return Err(Error::new("Windows did not write a file from the phone any further")) }
            (at, data) = (at + n as u64, &data[n..]);
        }
        Ok(())
    }

    /// It is all there: gives it its name. Returns where it lies now.
    pub fn finish(mut self) -> Result<PathBuf> {
        if *self.done.get_mut() != self.size { return Err(Error::new("The phone sent less than it had said")) }
        drop(self.file.take());
        for n in 0.. {
            let to = self.to.join(names::numbered(&self.name, n));
            // Without permission to replace anything this fails if the name is taken.
            match unsafe { MoveFileExW(&HSTRING::from(self.part.as_path()), &HSTRING::from(to.as_path()), MOVE_FILE_FLAGS(0)) } {
                Ok(()) => { mark(&to); return Ok(to) }
                Err(_) if to.exists() && n < 10_000 => {}
                Err(e) => return Err(e.into()),
            }
        }
        unreachable!()
    }
}

/// Nothing half stays behind.
impl Drop for Arriving { fn drop(&mut self) { if self.file.take().is_some() || self.part.exists() { let _ = std::fs::remove_file(&self.part); } } }

/// A program from a phone comes from somewhere else, so Windows should ask before it starts it, as after a download.
fn mark(file: &Path) {
    let Some(end) = file.extension() else { return };
    let end: Vec<u16> = ".".encode_utf16().chain(end.encode_wide()).chain([0]).collect();
    if unsafe { AssocIsDangerous(PCWSTR(end.as_ptr())) }.as_bool() {
        let mut stream = file.as_os_str().to_os_string();
        stream.push(":Zone.Identifier");
        let _ = std::fs::write(stream, "[ZoneTransfer]\r\nZoneId=3\r\n");
    }
}

/// A new folder with this name, or with a number behind it.
pub fn folder(to: &Path, name: &str) -> Result<PathBuf> {
    for n in 0..10_000 {
        let dir = to.join(names::numbered(&names::safe(name), n));
        match std::fs::create_dir(&dir) { Ok(()) => return Ok(dir), Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {} Err(e) => return Err(e.into()) }
    }
    Err(Error::new("There is no name left for a folder"))
}

/// Whether so many bytes fit on the drive, and a little more, so that it is not full afterwards.
pub fn fits(to: &Path, size: u64) -> bool {
    let mut free = 0;
    unsafe { GetDiskFreeSpaceExW(&HSTRING::from(to), Some(&mut free), None, None).is_err() || free >= size.saturating_add(100 << 20) }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(dir: &Path) -> Vec<String> { let mut all: Vec<_> = std::fs::read_dir(dir).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect(); all.sort(); all }

    #[test]
    fn nothing_is_replaced_and_nothing_half_stays() {
        let dir = std::env::temp_dir().join(format!("wincay-arriving-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir(&dir).unwrap();
        std::fs::write(dir.join("a.txt"), "mine").unwrap();
        let a = Arriving::new(&dir, "..\\a.txt", 5).unwrap();
        a.write(2, b"llo").unwrap();
        assert!(!dir.join("a (1).txt").exists());
        a.write(0, b"he").unwrap();
        assert_eq!(a.finish().unwrap(), dir.join("a (1).txt"));
        assert_eq!([dir.join("a.txt"), dir.join("a (1).txt")].map(|f| std::fs::read(f).unwrap()), [b"mine".to_vec(), b"hello".to_vec()]);
        let less = Arriving::new(&dir, "b.txt", 5).unwrap();
        less.write(0, b"he").unwrap();
        assert!(less.finish().is_err());
        for (at, much) in [(0, &b"too much"[..]), (1, b"x"), (u64::MAX, b"x")] { assert!(Arriving::new(&dir, "c.txt", 1).unwrap().write(at, much).is_err()); }
        assert_eq!(names(&dir), ["a (1).txt", "a.txt"]);
        // Windows asks before it starts a program that came from a phone, but not before it shows a picture.
        for (name, asks) in [("d.exe", true), ("d.jpg", false)] { let to = Arriving::new(&dir, name, 0).unwrap().finish().unwrap(); assert_eq!(std::fs::read(format!("{}:Zone.Identifier", to.display())).is_ok(), asks, "{name}"); }
        assert_eq!([folder(&dir, "Trip").unwrap(), folder(&dir, "Trip").unwrap()], [dir.join("Trip"), dir.join("Trip (1)")]);
        assert!(fits(&dir, 1) && !fits(&dir, u64::MAX));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
