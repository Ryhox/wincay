//! A folder, or several files, as one zip that is written while it is sent. Nothing is made smaller, because photos and
//! videos already are, and so its length is known from the beginning.
use journal::{Error, Result};
use std::fs::File;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

/// `name`: with folders, separated by "/". A folder ends with one and has no file.
#[derive(Clone, Debug, PartialEq)]
pub struct Entry { pub name: String, pub file: Option<PathBuf>, pub size: u64 }

/// So many things at most, so that nobody sends a whole drive by accident.
const MOST: usize = 50_000;
const BIG: u64 = u32::MAX as u64;
/// 1 January 1980, the first day this format knows. Phones show the day it arrived anyway.
const DAY: u16 = 0x21;

/// Everything in a folder. Links are left out, because they may lead anywhere, also back to where we came from.
pub fn folder(path: &Path, name: &str) -> Result<Vec<Entry>> {
    let (mut all, mut open) = (vec![Entry { name: format!("{name}/"), file: None, size: 0 }], vec![(path.to_path_buf(), format!("{name}/"))]);
    while let Some((dir, before)) = open.pop() {
        for e in std::fs::read_dir(dir)?.flatten() {
            let (kind, name) = (e.file_type()?, format!("{before}{}", e.file_name().to_string_lossy()));
            if kind.is_symlink() { continue }
            if all.len() == MOST { return Err(Error::new("There are too many files in this folder")) }
            if kind.is_dir() { all.push(Entry { name: format!("{name}/"), file: None, size: 0 }); open.push((e.path(), format!("{name}/"))); }
            else { all.push(Entry { name, size: e.metadata()?.len(), file: Some(e.path()) }); }
        }
    }
    Ok(all)
}

/// How many files are in a folder, and how large they are together.
pub fn inside(path: &Path) -> Result<(u32, u64)> {
    let all = folder(path, "")?;
    Ok((all.iter().filter(|e| e.file.is_some()).count() as u32, all.iter().map(|e| e.size).sum()))
}

/// Whether this one needs the longer numbers for files above 4 GB.
fn long(size: u64, at: u64) -> bool { size >= BIG || at >= BIG }
fn local(e: &Entry) -> u64 { 30 + e.name.len() as u64 + if e.size >= BIG { 20 } else { 0 } }
fn after(e: &Entry) -> u64 { if e.file.is_none() { 0 } else if e.size >= BIG { 24 } else { 16 } }
fn central(e: &Entry, at: u64) -> u64 { 46 + e.name.len() as u64 + if long(e.size, at) { 28 } else { 0 } }

/// How long the whole zip will be.
pub fn length(all: &[Entry]) -> u64 {
    let (mut at, mut list) = (0, 0);
    for e in all { list += central(e, at); at += local(e) + e.size + after(e); }
    at + list + 22 + if at + list >= BIG || all.len() >= 0xffff { 76 } else { 0 }
}

/// Writes all of it. `buffer`: how the files are read.
pub fn write(all: &[Entry], out: &mut dyn Write, buffer: &mut [u8]) -> Result<()> {
    let (mut at, mut sums) = (0u64, vec![]);
    for e in all {
        let big = e.size >= BIG;
        let size = if big { u32::MAX } else { e.size as u32 };
        let mut h = Bytes::default();
        // The sum is only known at the end, so it comes after the file. Folders have none.
        h.four(0x0403_4b50).two(if big { 45 } else { 20 }).two(if e.file.is_some() { 0x808 } else { 0x800 }).two(0).two(0).two(DAY).four(0).four(size).four(size).two(e.name.len() as u16).two(if big { 20 } else { 0 }).all(e.name.as_bytes());
        if big { h.two(1).two(16).eight(e.size).eight(e.size); }
        out.write_all(&h.0)?;
        let mut sum = 0;
        if let Some(f) = &e.file {
            sum = copy(f, e.size, out, buffer)?;
            let mut h = Bytes::default();
            h.four(0x0807_4b50).four(sum);
            if big { h.eight(e.size).eight(e.size); } else { h.four(size).four(size); }
            out.write_all(&h.0)?;
        }
        sums.push((sum, at));
        at += local(e) + e.size + after(e);
    }
    let start = at;
    for (e, (sum, at)) in all.iter().zip(sums) {
        let big = long(e.size, at);
        let size = if big { u32::MAX } else { e.size as u32 };
        let mut h = Bytes::default();
        h.four(0x0201_4b50).two(45).two(if big { 45 } else { 20 }).two(if e.file.is_some() { 0x808 } else { 0x800 }).two(0).two(0).two(DAY).four(sum).four(size).four(size).two(e.name.len() as u16).two(if big { 28 } else { 0 })
            .two(0).two(0).two(0).four(if e.file.is_none() { 0x10 } else { 0 }).four(if big { u32::MAX } else { at as u32 }).all(e.name.as_bytes());
        if big { h.two(1).two(24).eight(e.size).eight(e.size).eight(at); }
        out.write_all(&h.0)?;
    }
    let list: u64 = length(all) - start - 22 - if length_is_long(all, start) { 76 } else { 0 };
    let mut h = Bytes::default();
    let n = all.len() as u64;
    if length_is_long(all, start) {
        h.four(0x0606_4b50).eight(44).two(45).two(45).four(0).four(0).eight(n).eight(n).eight(list).eight(start);
        h.four(0x0706_4b50).four(0).eight(start + list).four(1);
        h.four(0x0605_4b50).two(0).two(0).two(0xffff).two(0xffff).four(u32::MAX).four(u32::MAX).two(0);
    } else { h.four(0x0605_4b50).two(0).two(0).two(n as u16).two(n as u16).four(list as u32).four(start as u32).two(0); }
    Ok(out.write_all(&h.0)?)
}

fn length_is_long(all: &[Entry], start: u64) -> bool {
    let mut at = 0;
    let list: u64 = all.iter().map(|e| { let c = central(e, at); at += local(e) + e.size + after(e); c }).sum();
    start + list >= BIG || all.len() >= 0xffff
}

/// Exactly as many bytes as were promised. If somebody has made the file shorter meanwhile, it cannot be sent.
fn copy(file: &Path, size: u64, out: &mut dyn Write, buffer: &mut [u8]) -> Result<u32> {
    let (mut f, mut left, mut sum) = (File::open(file)?, size, !0u32);
    while left > 0 {
        let most = buffer.len().min(usize::try_from(left).unwrap_or(usize::MAX));
        let n = f.read(&mut buffer[..most])?;
        if n == 0 { return Err(Error::new("A file became shorter while it was sent")) }
        for b in &buffer[..n] { sum = SUMS[((sum ^ *b as u32) & 255) as usize] ^ sum >> 8; }
        out.write_all(&buffer[..n])?;
        left -= n as u64;
    }
    Ok(!sum)
}

/// The sum that zips are checked with (CRC-32).
static SUMS: [u32; 256] = {
    let (mut t, mut i) = ([0; 256], 0);
    while i < 256 { let (mut c, mut k) = (i as u32, 0); while k < 8 { c = if c & 1 == 1 { 0xEDB8_8320 ^ c >> 1 } else { c >> 1 }; k += 1; } t[i] = c; i += 1; }
    t
};

#[derive(Default)]
struct Bytes(Vec<u8>);

impl Bytes {
    fn all(&mut self, b: &[u8]) -> &mut Self { self.0.extend_from_slice(b); self }
    fn two(&mut self, v: u16) -> &mut Self { self.all(&v.to_le_bytes()) }
    fn four(&mut self, v: u32) -> &mut Self { self.all(&v.to_le_bytes()) }
    fn eight(&mut self, v: u64) -> &mut Self { self.all(&v.to_le_bytes()) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_can_open_it_and_the_length_was_right() {
        let dir = std::env::temp_dir().join(format!("wincay-zip-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("Trip/Day 1/empty")).unwrap();
        std::fs::write(dir.join("Trip/ü 日本.txt"), "hello").unwrap();
        std::fs::write(dir.join("Trip/Day 1/a.bin"), vec![7u8; 300_000]).unwrap();
        std::fs::write(dir.join("Trip/nothing"), "").unwrap();
        let all = folder(&dir.join("Trip"), "Trip").unwrap();
        assert_eq!(all.len(), 6);
        let (mut out, mut buffer) = (vec![], vec![0; 70_000]);
        write(&all, &mut out, &mut buffer).unwrap();
        assert_eq!(out.len() as u64, length(&all));
        std::fs::write(dir.join("a.zip"), &out).unwrap();
        let open = "Add-Type -A System.IO.Compression.FileSystem; [IO.Compression.ZipFile]::ExtractToDirectory(\"$pwd\\a.zip\", \"$pwd\\out\")";
        let done = std::process::Command::new("powershell.exe").args(["-NoProfile", "-Command", open]).current_dir(&dir).output().unwrap();
        assert!(done.status.success(), "{}", String::from_utf8_lossy(&done.stderr));
        assert_eq!(std::fs::read(dir.join("out/Trip/Day 1/a.bin")).unwrap(), vec![7u8; 300_000]);
        assert_eq!(std::fs::read(dir.join("out/Trip/nothing")).unwrap(), b"");
        assert_eq!(std::fs::read(dir.join("out/Trip/ü 日本.txt")).unwrap(), b"hello");
        assert!(dir.join("out/Trip/Day 1/empty").is_dir());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn very_large_files_have_the_longer_numbers() {
        let big = |n: &str, size| Entry { name: n.into(), file: Some("x".into()), size };
        let small = length(&[big("a", 10)]);
        assert_eq!(small, 31 + 10 + 16 + 47 + 22);
        assert_eq!(length(&[big("a", BIG)]), 31 + 20 + BIG + 24 + 47 + 28 + 22 + 76);
        // The second one is small, but lies behind the first 4 GB.
        assert_eq!(length(&[big("a", BIG), big("b", 1)]), 51 + BIG + 24 + 31 + 1 + 16 + 2 * (47 + 28) + 98);
    }
}
