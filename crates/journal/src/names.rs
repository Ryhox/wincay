//! Turns an address into the name of a function. The names lie at the end of our program files, where Windows never
//! loads them, so they cost no memory. Reads the file without asking for any.
use crate::crash::module_at;
use crate::entry::Entry;
use std::fmt::Write;
use windows::Win32::Foundation::*;
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Memory::*;
use windows::core::PCWSTR;

pub struct Place { module: Option<([u16; 260], usize)>, offset: u64, pub name: Option<&'static str> }

pub fn module(at: u64) -> Place {
    let Some((m, path, n)) = module_at(at) else { return Place { module: None, offset: at, name: None } };
    let offset = at - m.0 as u64;
    let ours = unsafe { GetModuleHandleW(None) }.is_ok_and(|o| o == m);
    let name = if ours { program(&path).and_then(|p| function(p, offset as u32)) } else { None };
    Place { module: Some((path, n)), offset, name }
}

impl Place {
    /// The way from the mistake to the log, and what every program does before it begins.
    pub fn says_nothing(&self) -> bool { self.name.is_some_and(|n| ["journal", "panicking", "panic_fmt", "rust_panic", "rust_begin_unwind", "CRTStartup"].iter().any(|w| n.contains(w))) }

    pub fn write(&self, e: &mut Entry) {
        if let Some(n) = self.name { let _ = match rustc_demangle::try_demangle(n) { Ok(n) => write!(e, "{n:#}  "), Err(_) => write!(e, "{n}  ") }; }
        let Some((path, n)) = &self.module else { let _ = write!(e, "nowhere, 0x{:x}", self.offset); return };
        let file = path[..*n].rsplit(|c| *c == b'\\' as u16).next().unwrap_or_default();
        for c in char::decode_utf16(file.iter().copied()).flatten() { let _ = e.write_char(c); }
        let _ = write!(e, " + 0x{:x}", self.offset);
    }
}

/// Our own file, as it lies on the drive. Stays until the program ends, which is soon.
fn program(path: &[u16; 260]) -> Option<&'static [u8]> {
    unsafe {
        let f = CreateFileW(PCWSTR(path.as_ptr()), FILE_GENERIC_READ.0, FILE_SHARE_READ | FILE_SHARE_DELETE, None, OPEN_EXISTING, FILE_ATTRIBUTE_NORMAL, None).ok()?;
        let mut size = 0;
        let map = GetFileSizeEx(f, &mut size).and_then(|_| CreateFileMappingW(f, None, PAGE_READONLY, 0, 0, None));
        let _ = CloseHandle(f);
        let map = map.ok()?;
        let view = MapViewOfFile(map, FILE_MAP_READ, 0, 0, 0);
        let _ = CloseHandle(map);
        (!view.Value.is_null()).then(|| std::slice::from_raw_parts(view.Value.cast(), size as usize))
    }
}

fn number(file: &[u8], at: usize, bytes: usize) -> Option<usize> { Some(file.get(at..at + bytes)?.iter().rev().fold(0, |n, b| n << 8 | *b as usize)) }

/// The function that begins last before this place. The list is the one every linker writes ("COFF symbol table").
fn function(file: &'static [u8], offset: u32) -> Option<&'static str> {
    let head = number(file, 0x3c, 4)? + 4;
    let (sections, symbols, count) = (number(file, head + 2, 2)?, number(file, head + 8, 4)?, number(file, head + 12, 4)?);
    let first = head + 20 + number(file, head + 16, 2)?;
    // Where in memory each part of the program begins, and how long it is.
    let part = |i: usize| Some((number(file, first + 40 * i + 12, 4)?, number(file, first + 40 * i + 8, 4)?));
    let (section, begin) = (0..sections).find_map(|i| part(i).filter(|(at, size)| (*at..at + size).contains(&(offset as usize))).map(|p| (i + 1, p.0)))?;
    if symbols == 0 { return None }
    let texts = symbols + 18 * count;
    let (mut i, mut best) = (0, None);
    while i < count {
        let at = symbols + 18 * i;
        let (value, of) = (number(file, at + 8, 4)?, number(file, at + 12, 2)?);
        if of == section && begin + value <= offset as usize && best.is_none_or(|(b, _)| value >= b) {
            let name = if number(file, at, 4)? == 0 { file.get(texts + number(file, at + 4, 4)?..)? } else { file.get(at..at + 8)? };
            let name = std::str::from_utf8(&name[..name.iter().position(|b| *b == 0).unwrap_or(name.len())]).unwrap_or("");
            if !name.is_empty() && !name.starts_with('.') { best = Some((value, name)); }
        }
        i += 1 + number(file, at + 17, 1)?;
    }
    best.map(|b| b.1)
}
