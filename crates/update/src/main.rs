#![windows_subsystem = "windows"]
//! Looks for a new version, downloads it and swaps it in. The cards start it once after every start, the settings when
//! the user asks for it. It has no window: what it finds goes to whoever started it, see `Told`.
//!
//! `search`: look, download and try out. `search again`: also a version that did not run here before.
//! `close`: closes our programs in this folder, for the setup and the uninstaller.
//! `swap`: put the version that waits in its place. `swap settings`: the settings asked for it and come back afterwards.
use journal::{note, problem};
use std::io::Write;
use update::list::List;
use update::stage::Stage;
use update::swap::{Swapped, close_all, list_version, swap};
use update::told::{Told, Why};
use update::web::{self, Lost};
use update::{RELEASES, home, is_installed, key, own};
use windows::Win32::Foundation::{ERROR_ALREADY_EXISTS, GetLastError};
use windows::Win32::System::Threading::CreateMutexW;
use windows::core::w;

fn tell(t: Told) { let mut out = std::io::stdout(); let _ = writeln!(out, "{t}").and_then(|_| out.flush()); }

fn releases() -> String {
    #[cfg(feature = "probe")]
    if let Ok(at) = std::env::var("WINCAY_TEST_RELEASES") { return at }
    RELEASES.into()
}

fn search(again: bool) -> Option<Told> {
    let home = home()?;
    let stage = Stage::new(&home);
    // It was downloaded earlier and could not be swapped in yet.
    if let Some(l) = stage.ready() { return Some(Told::Ready(l.version)) }
    let lost = |l| Told::Failed(match l { Lost::Offline => Why::Offline, _ => Why::Foreign });
    let text = match web::get(&format!("{}/latest/download/update.txt", releases()), 16 << 10, |_| {}) {
        Ok(t) => t,
        // Nothing has been released yet.
        Err(Lost::Missing) => return Some(Told::Newest),
        Err(l) => return Some(lost(l)),
    };
    let Some((text, list)) = String::from_utf8(text).ok().and_then(|t| { let l = List::read(&t, &key::ours()?)?; Some((t, l)) }) else { return Some(Told::Failed(Why::Foreign)) };
    let v = list.version;
    if v <= own() { stage.clean(); return Some(Told::Newest) }
    if !is_installed(&home) { return Some(Told::Apart(v)) }
    if stage.refused() == Some(v) && !again { return Some(Told::Refused(v)) }
    tell(Told::Loading(v, 0));
    let mut last = 0;
    let all = web::get(&format!("{}/download/v{v}/update.bin", releases()), list.size() as usize, |n| {
        let share = (n as u64 * 100 / list.size().max(1)) as u8;
        if share != last { last = share; tell(Told::Loading(v, share)); }
    });
    let all = match all { Ok(a) => a, Err(l) => return Some(lost(l)) };
    let Some(files) = list.split(&all) else { return Some(Told::Failed(Why::Foreign)) };
    if stage.fill(&text, &files).is_err() { stage.clean(); return Some(Told::Failed(Why::Disk)) }
    if !stage.runs(&list) { stage.clean(); stage.refuse(v); return Some(Told::Refused(v)) }
    Some(Told::Ready(v))
}

fn put(settings: bool) -> Option<Told> {
    let home = home()?;
    let stage = Stage::new(&home);
    let list = stage.ready().filter(|_| is_installed(&home))?;
    Some(match swap(&home, &stage, &list, settings) {
        Swapped::Done => { list_version(list.version); stage.clean(); Told::Newest }
        Swapped::Back => { stage.clean(); stage.refuse(list.version); Told::Refused(list.version) }
        Swapped::Stuck => Told::Failed(Why::Disk),
    })
}

/// How it ended, for the log.
fn write_down(end: Told, swapped: bool) {
    match end {
        Told::Newest if swapped => note!("The new version is in its place"),
        Told::Newest => note!("Looked for a new version: this is the newest one"),
        Told::Ready(v) => note!("Version ", v, " is downloaded, checked, and runs on this PC. It waits for a quiet moment"),
        Told::Apart(v) => note!("Version ", v, " is out, but this copy was not made by the setup, so it cannot replace itself"),
        Told::Refused(v) => problem!("Version ", v, " did not start on this PC, so the old one stays. Windows or a virus scanner may have stopped it"),
        Told::Failed(Why::Offline) => note!("Looked for a new version, but GitHub did not answer"),
        Told::Failed(Why::Foreign) => problem!("The new version was damaged on the way or is not from us, so it was thrown away"),
        Told::Failed(Why::Disk) => problem!("The files of the new version could not be written or swapped. Nothing has changed"),
        Told::Failed(Why::Busy) | Told::Loading(..) => {}
    }
}

fn main() {
    update::answer_if_asked();
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args == ["close"] { std::process::exit(!home().is_some_and(|h| close_all(&h)) as i32) }
    journal::open("Update");
    let has = |i: usize, what: &str| args.get(i).is_some_and(|a| a == what);
    // Two at once would get into each other's way. The mutex goes with the program.
    let alone = unsafe { CreateMutexW(None, true, w!("Local\\Wincay.Update")).is_ok() && GetLastError() != ERROR_ALREADY_EXISTS };
    let end = if !alone { Told::Failed(Why::Busy) }
        else if has(0, "search") { search(has(1, "again")).unwrap_or(Told::Failed(Why::Disk)) }
        else if has(0, "swap") { put(has(1, "settings")).unwrap_or(Told::Failed(Why::Disk)) }
        else { return };
    write_down(end, has(0, "swap"));
    tell(end);
    std::process::exit(end.code());
}
