//! The problem log for people: shows it as a text file, or copies it for a bug report. Nothing is ever sent.
use journal::{Noted, Part, Result, note};
use kit::screens;
use kit::settings::Settings;
use kit::store;
use std::path::PathBuf;
use windows::Win32::Foundation::{GlobalFree, HANDLE, HWND};
use windows::Win32::System::DataExchange::*;
use windows::Win32::System::Memory::*;
use windows::Win32::System::Ole::CF_UNICODETEXT;
use windows::Win32::UI::WindowsAndMessaging::{FindWindowW, GetWindowThreadProcessId};

/// A comment on GitHub takes 65,536 characters.
const REPORT: usize = 60_000;

/// "Music, Claude"
fn cards(s: &Settings) -> Vec<&'static str> { [("Music", s.music.on), ("Claude", s.claude.on), ("Timer", s.timer.on), ("Downloads", s.downloads.on), ("Phone", s.phone.on)].into_iter().filter(|c| c.1).map(|c| c.0).collect() }

/// How long the cards have been running, and what they need.
fn running() -> Vec<Part> {
    let mut pid = 0;
    if let Ok(h) = unsafe { FindWindowW(store::CARDS, None) } { unsafe { GetWindowThreadProcessId(h, Some(&mut pid)); } }
    let Some((minutes, now, most)) = journal::process(pid) else { return vec!["not running".into()] };
    vec![(minutes / 60).into(), " h ".into(), (minutes % 60).into(), " min, ".into(), now.into(), " MB of memory, ".into(), most.into(), " at most".into()]
}

fn text(s: &Settings, most: usize) -> String {
    let on = cards(s);
    let now = [("Version", vec![update::own().into()]), ("Windows", journal::windows()), ("Monitors", screens::words(&screens::all())), ("Cards on", vec![if on.is_empty() { "none".into() } else { on.into() }]), ("Running", running())];
    journal::view(&std::fs::read_to_string(journal::path()).unwrap_or_default(), &now, most)
}

/// Writes it as a text file beside the log itself, easier to read than that one.
pub fn write(s: &Settings) -> Option<PathBuf> {
    let file = journal::path().with_file_name("Problem log.txt");
    std::fs::write(&file, text(s, usize::MAX)).noted("The problem log could not be shown").map(|_| file)
}

/// Into the clipboard, framed so that a bug report shows it as it is.
pub fn copy(window: HWND, s: &Settings) -> bool { put(window, &format!("```\n{}```\n", text(s, REPORT))).noted("The problem log could not be copied").is_some() }

fn put(window: HWND, text: &str) -> Result<()> {
    let all: Vec<u16> = text.encode_utf16().chain([0]).collect();
    unsafe {
        OpenClipboard(Some(window))?;
        let done = (|| {
            EmptyClipboard()?;
            let m = GlobalAlloc(GMEM_MOVEABLE, size_of_val(&all[..]))?;
            std::ptr::copy_nonoverlapping(all.as_ptr(), GlobalLock(m).cast(), all.len());
            let _ = GlobalUnlock(m);
            // Now it belongs to Windows, unless it was refused.
            SetClipboardData(CF_UNICODETEXT.0 as u32, Some(HANDLE(m.0))).inspect_err(|_| { let _ = GlobalFree(Some(m)); })
        })();
        let _ = CloseClipboard();
        done?;
    }
    Ok(())
}

/// The window closes. Which pages were changed, never to what.
pub fn closed(before: &Settings, after: &Settings) {
    let pages: Vec<_> = [("Cards", before.form != after.form), ("Music", before.music != after.music), ("Claude", before.claude != after.claude), ("Timer", before.timer != after.timer), ("Downloads", before.downloads != after.downloads), ("Phone", before.phone != after.phone), ("General", before.updates != after.updates)]
        .into_iter().filter(|p| p.1).map(|p| p.0).collect();
    if pages.is_empty() { note!("Ended, nothing was changed") } else { note!("Ended, changed on the pages: ", pages) }
}
