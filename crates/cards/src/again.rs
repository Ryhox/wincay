//! Starts the program again after a hang.
use std::sync::OnceLock;
use std::time::{Duration, Instant};
use windows::Win32::Foundation::CloseHandle;
use windows::Win32::System::Threading::{CREATE_NO_WINDOW, CreateProcessW, PROCESS_INFORMATION, STARTUPINFOW};
use windows::core::PWSTR;

/// Whoever hangs sooner than this after the start would only hang again.
pub const SETTLED: Duration = Duration::from_secs(60);

/// Everything is worked out at the start, because a program that hangs may not be able to ask for memory.
struct Ready { line: Vec<u16>, since: Instant, settled: Duration }

static READY: OnceLock<Ready> = OnceLock::new();

/// `argument` is what the program is started with after a hang.
pub fn prepare(argument: &str, settled: Duration) {
    let line = std::env::current_exe().map(|p| format!("\"{}\" {argument}", p.display())).unwrap_or_default();
    let _ = READY.set(Ready { line: line.encode_utf16().chain([0]).collect(), since: Instant::now(), settled });
}

/// The new program waits until this one is gone.
pub fn start() -> bool {
    let Some(r) = READY.get().filter(|r| r.since.elapsed() >= r.settled) else { return false };
    let start = STARTUPINFOW { cb: size_of::<STARTUPINFOW>() as u32, ..Default::default() };
    let mut new = PROCESS_INFORMATION::default();
    // Windows writes into the command line, so it gets a copy.
    let mut line = [0u16; 1024];
    if r.line.len() > line.len() { return false }
    line[..r.line.len()].copy_from_slice(&r.line);
    unsafe {
        if CreateProcessW(None, Some(PWSTR(line.as_mut_ptr())), None, None, false, CREATE_NO_WINDOW, None, None, &start, &mut new).is_err() { return false }
        let _ = CloseHandle(new.hThread);
        let _ = CloseHandle(new.hProcess);
    }
    true
}
