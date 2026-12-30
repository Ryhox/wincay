//! Puts a new version in the place of the old one, and the old one back if the new one does not work. A program that is
//! running cannot be overwritten, but it can be moved, so this also works for the program that does it.
use crate::list::List;
use crate::stage::Stage;
use crate::{CARDS, SETTINGS};
use std::fs;
use std::io::Result;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};
use windows::Win32::Foundation::*;
use windows::Win32::System::Registry::*;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::*;

/// The windows by which our programs are found.
const CARDS_WINDOW: PCWSTR = w!("Wincay.Cards");
const SETTINGS_WINDOW: PCWSTR = w!("Wincay.Settings");
/// So long a program may take to close or to show up, and so long the new one has to last.
const PATIENCE: Duration = Duration::from_secs(10);
const LASTS: Duration = Duration::from_secs(4);

/// The window of a program from this folder, and the program. Another copy of us is none of our business.
fn running(class: PCWSTR, home: &Path) -> Option<(HWND, u32)> {
    let mut last = None;
    unsafe {
        while let Ok(h) = FindWindowExW(None, last, class, None) {
            let mut id = 0;
            GetWindowThreadProcessId(h, Some(&mut id));
            if program(id).is_some_and(|p| p.parent() == Some(home)) { return Some((h, id)) }
            last = Some(h);
        }
    }
    None
}

fn program(id: u32) -> Option<PathBuf> {
    unsafe {
        let p = Owned::new(OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, id).ok()?);
        let (mut name, mut n) = ([0u16; 1024], 1024);
        QueryFullProcessImageNameW(*p, PROCESS_NAME_WIN32, PWSTR(name.as_mut_ptr()), &mut n).ok()?;
        Some(String::from_utf16_lossy(&name[..n as usize]).into())
    }
}

/// Asks a program to close and waits until it has. False: it is still there.
fn close(class: PCWSTR, home: &Path) -> bool {
    let Some((h, id)) = running(class, home) else { return true };
    unsafe {
        let Ok(p) = OpenProcess(PROCESS_SYNCHRONIZE, false, id) else { return false };
        let p = Owned::new(p);
        let _ = PostMessageW(Some(h), WM_CLOSE, WPARAM(0), LPARAM(0));
        WaitForSingleObject(*p, PATIENCE.as_millis() as u32) == WAIT_OBJECT_0
    }
}

/// A virus scanner may be looking at a file it has not seen before, so this has a little patience.
fn shift(from: &Path, to: &Path) -> Result<()> {
    for _ in 0..20 { if fs::rename(from, to).is_ok() { return Ok(()) } std::thread::sleep(Duration::from_millis(50)); }
    fs::rename(from, to)
}

/// Whether the settings of this copy are open.
pub fn has_settings(home: &Path) -> bool { running(SETTINGS_WINDOW, home).is_some() }

/// Closes our programs in this folder, for the setup and the uninstaller.
pub fn close_all(home: &Path) -> bool { close(SETTINGS_WINDOW, home) & close(CARDS_WINDOW, home) }

/// Windows' list of apps should name the version that is really there.
pub fn list_version(v: crate::version::Version) {
    let mut key = HKEY::default();
    unsafe {
        if RegOpenKeyExW(HKEY_CURRENT_USER, &HSTRING::from(crate::LISTED), None, KEY_SET_VALUE, &mut key).is_err() { return }
        let text: Vec<u8> = v.to_string().encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect();
        let _ = RegSetValueExW(key, w!("DisplayVersion"), None, REG_SZ, Some(&text));
        let _ = RegCloseKey(key);
    }
}

/// Moves every file of the new version to its place. If one of them cannot be moved, all of them go back.
fn change(home: &Path, stage: &Stage, list: &List) -> Result<()> {
    fs::create_dir_all(stage.old_file("").as_path())?;
    for (i, f) in list.files.iter().enumerate() {
        let (now, new, old) = (home.join(&f.name), stage.new_file(&f.name), stage.old_file(&f.name));
        let had = now.exists();
        let done = if had { shift(&now, &old) } else { Ok(()) }.and_then(|_| shift(&new, &now).inspect_err(|_| if had { let _ = shift(&old, &now); }));
        if let Err(e) = done { change_back(home, stage, &list.files[..i]); return Err(e) }
    }
    Ok(())
}

fn change_back(home: &Path, stage: &Stage, files: &[crate::list::File]) {
    for f in files.iter().rev() {
        let (now, new, old) = (home.join(&f.name), stage.new_file(&f.name), stage.old_file(&f.name));
        let _ = shift(&now, &new);
        if old.exists() { let _ = shift(&old, &now); }
    }
}

/// Starts the cards and watches whether they come and stay.
fn start(home: &Path) -> bool {
    let Ok(mut p) = Command::new(home.join(CARDS)).current_dir(home).spawn() else { return false };
    let (begin, mut came) = (Instant::now(), None);
    loop {
        if !matches!(p.try_wait(), Ok(None)) { return false }
        if came.is_none() && running(CARDS_WINDOW, home).is_some_and(|r| r.1 == p.id()) { came = Some(Instant::now()); }
        match came {
            Some(c) if c.elapsed() > LASTS => return true,
            None if begin.elapsed() > PATIENCE => { let _ = p.kill(); let _ = p.wait(); return false }
            _ => std::thread::sleep(Duration::from_millis(50)),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Swapped { Done,
    /// The old version is back.
    Back,
    /// A program did not close, or a file could not be moved. Nothing has changed.
    Stuck }

/// `settings`: the settings asked for it. They come back as well.
pub fn swap(home: &Path, stage: &Stage, list: &List, settings: bool) -> Swapped {
    let cards = running(CARDS_WINDOW, home).is_some();
    let closed = (!settings || close(SETTINGS_WINDOW, home)) && close(CARDS_WINDOW, home);
    let mut how = if closed && change(home, stage, list).is_ok() { Swapped::Done } else { Swapped::Stuck };
    if cards {
        if how == Swapped::Done && !start(home) { change_back(home, stage, &list.files); how = Swapped::Back; }
        if how != Swapped::Done && running(CARDS_WINDOW, home).is_none() { let _ = Command::new(home.join(CARDS)).current_dir(home).spawn(); }
    }
    if settings { let _ = Command::new(home.join(SETTINGS)).arg("general").current_dir(home).spawn(); }
    how
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::list::File;

    /// A folder with an old version and a new one that waits.
    fn folder(name: &str) -> (PathBuf, Stage, List) {
        let home = std::env::temp_dir().join(format!("wincay-swap-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&home);
        let stage = Stage::new(&home);
        fs::create_dir_all(stage.new_file("")).unwrap();
        for f in ["wincay.exe", "LICENSE.txt"] { fs::write(home.join(f), "old").unwrap(); }
        let files = ["wincay.exe", "LICENSE.txt", "more.exe"].map(|f| { fs::write(stage.new_file(f), "new").unwrap(); File::new(f, b"new").unwrap() });
        (home, stage, List { version: "9.0.0".parse().unwrap(), files: files.into() })
    }
    fn is(home: &Path, name: &str) -> Option<String> { fs::read_to_string(home.join(name)).ok() }

    #[test]
    fn every_file_changes_and_can_come_back() {
        let (home, stage, list) = folder("whole");
        change(&home, &stage, &list).unwrap();
        assert_eq!(["wincay.exe", "LICENSE.txt", "more.exe"].map(|f| is(&home, f).unwrap()), ["new"; 3]);
        change_back(&home, &stage, &list.files);
        assert_eq!((is(&home, "wincay.exe").unwrap(), is(&home, "LICENSE.txt").unwrap(), is(&home, "more.exe")), ("old".into(), "old".into(), None));
        assert_eq!(is(&home, "update\\new\\more.exe").unwrap(), "new");
        fs::remove_dir_all(&home).unwrap();
    }

    #[test]
    fn if_one_file_is_stuck_nothing_changes() {
        let (home, stage, list) = folder("stuck");
        // Somebody has it open and does not let it be moved.
        let held = { use std::os::windows::fs::OpenOptionsExt; fs::OpenOptions::new().read(true).share_mode(1).open(home.join("LICENSE.txt")).unwrap() };
        assert!(change(&home, &stage, &list).is_err());
        drop(held);
        assert_eq!((is(&home, "wincay.exe").unwrap(), is(&home, "LICENSE.txt").unwrap(), is(&home, "more.exe")), ("old".into(), "old".into(), None));
        fs::remove_dir_all(&home).unwrap();
    }
}
