//! Notes why the program ended, in `ended.txt` beside the settings, and starts it again after a hang. Without that,
//! a card that is simply gone could not be explained afterwards.
use std::io::Write;
use std::os::windows::ffi::OsStrExt;
use std::path::Path;
use std::sync::OnceLock;
use std::time::{Duration, Instant};
use windows::Win32::Foundation::CloseHandle;
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::SystemInformation::GetLocalTime;
use windows::Win32::System::Threading::{CREATE_NO_WINDOW, CreateProcessW, PROCESS_INFORMATION, STARTUPINFOW};
use windows::core::*;

/// The file starts over when it has grown to this size.
const LIMIT: u64 = 8 * 1024;
/// Whoever hangs sooner than this after the start would only hang again.
pub const SETTLED: Duration = Duration::from_secs(60);

/// Everything is worked out at the start, because a program that hangs may not be able to ask for memory.
struct Ready { file: Vec<u16>, again: Vec<u16>, since: Instant, settled: Duration }

static READY: OnceLock<Ready> = OnceLock::new();

/// `argument` is what the program is started with after a hang.
pub fn prepare(folder: &Path, argument: &str, settled: Duration) {
    let file = folder.join("ended.txt");
    if std::fs::metadata(&file).is_ok_and(|m| m.len() > LIMIT) { let _ = std::fs::remove_file(&file); }
    let again = std::env::current_exe().map(|p| format!("\"{}\" {argument}", p.display())).unwrap_or_default();
    let _ = READY.set(Ready { file: file.as_os_str().encode_wide().chain([0]).collect(), again: again.encode_utf16().chain([0]).collect(), since: Instant::now(), settled });
}

pub fn note(why: &str) {
    let Some(r) = READY.get() else { return };
    let mut line = [0u8; 300];
    let mut to = &mut line[..];
    let t = unsafe { GetLocalTime() };
    // Cut off if it is too long.
    let _ = write!(to, "{}-{:02}-{:02} {:02}:{:02}:{:02} after {} min: {why}\r\n", t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond, r.since.elapsed().as_secs() / 60);
    let left = to.len();
    let n = line.len() - left;
    unsafe {
        let Ok(f) = CreateFileW(PCWSTR(r.file.as_ptr()), FILE_APPEND_DATA.0, FILE_SHARE_READ, None, OPEN_ALWAYS, FILE_ATTRIBUTE_NORMAL, None) else { return };
        let _ = WriteFile(f, Some(&line[..n]), None, None);
        let _ = CloseHandle(f);
    }
}

/// After a hang. The new program waits until this one is gone.
pub fn start_again() -> bool {
    let Some(r) = READY.get().filter(|r| r.since.elapsed() >= r.settled) else { return false };
    let start = STARTUPINFOW { cb: size_of::<STARTUPINFOW>() as u32, ..Default::default() };
    let mut new = PROCESS_INFORMATION::default();
    // Windows writes into the command line, so it gets a copy.
    let mut line = [0u16; 1024];
    if r.again.len() > line.len() { return false }
    line[..r.again.len()].copy_from_slice(&r.again);
    unsafe {
        if CreateProcessW(None, Some(PWSTR(line.as_mut_ptr())), None, None, false, CREATE_NO_WINDOW, None, None, &start, &mut new).is_err() { return false }
        let _ = CloseHandle(new.hThread);
        let _ = CloseHandle(new.hProcess);
    }
    true
}
