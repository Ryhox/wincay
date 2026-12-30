//! Updates: asks the update program once after a start to look for a new version, and later to swap it in, at a moment
//! when nobody misses the cards for a second. All the work is done by that program, so nothing of it stays in ours.
use std::os::windows::process::CommandExt;
use std::process::{Command, Stdio};
use update::swap::has_settings;
use update::told::{Told, Why};
use windows::Win32::Foundation::{HWND, LPARAM, POINT, WPARAM};
use windows::Win32::System::Threading::{BELOW_NORMAL_PRIORITY_CLASS, CREATE_NO_WINDOW};
use windows::Win32::UI::WindowsAndMessaging::*;

/// After a start, so that signing in stays fast and the network is there. Milliseconds.
pub const FIRST: u32 = 20_000;
/// Without a network. After a few tries it waits for the next start.
pub const AGAIN: u32 = 10 * 60_000;
const TRIES: u32 = 3;

#[derive(Default)]
pub struct Renew {
    tries: u32,
    /// A new version is here and has proved that it runs.
    pub ready: bool,
}

/// None: this copy was not made by the setup, so nothing is swapped here.
fn program(what: &str) -> Option<Command> {
    let home = update::home().filter(|h| update::is_installed(h))?;
    let mut c = Command::new(home.join(update::PROGRAM));
    c.arg(what).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).creation_flags(CREATE_NO_WINDOW.0 | BELOW_NORMAL_PRIORITY_CLASS.0);
    Some(c)
}

impl Renew {
    /// Looks for a new version. Afterwards `message` comes to the window with what the program ended with.
    pub fn search(&mut self, window: HWND, message: u32) {
        let Some(mut c) = program("search") else { return };
        self.tries += 1;
        let window = window.0 as usize;
        std::thread::spawn(move || {
            let code = c.status().ok().and_then(|s| s.code()).unwrap_or(-1);
            unsafe { let _ = PostMessageW(Some(HWND(window as _)), message, WPARAM(code as usize), LPARAM(0)); }
        });
    }

    /// Takes the answer. True: it should be tried again later.
    pub fn heard(&mut self, code: WPARAM) -> bool {
        let is = |t: Told| code.0 as i32 == t.code();
        self.ready = is(Told::Ready(Default::default()));
        is(Told::Failed(Why::Offline)) && self.tries < TRIES
    }

    /// Swaps. The program asks us to close, like the uninstaller and `wincay.exe quit` do.
    pub fn swap(&mut self) {
        self.ready = false;
        if let Some(mut c) = program("swap") { std::thread::spawn(move || { let _ = c.spawn(); }); }
    }
}

/// Whether the user is at one of these windows right now, or has the settings open.
pub fn is_near(windows: &[HWND]) -> bool {
    let mut at = POINT::default();
    unsafe { let _ = GetCursorPos(&mut at); }
    windows.contains(&unsafe { WindowFromPoint(at) }) || update::home().is_some_and(|h| has_settings(&h))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_without_a_network_it_is_tried_again() {
        let mut r = Renew { tries: 1, ready: false };
        let code = |t: Told| WPARAM(t.code() as usize);
        assert!(r.heard(code(Told::Failed(Why::Offline))) && !r.ready);
        assert!(!r.heard(code(Told::Ready(Default::default()))) && r.ready);
        for t in [Told::Newest, Told::Refused(Default::default()), Told::Failed(Why::Foreign)] { assert!(!r.heard(code(t)) && !r.ready); }
        assert!(!r.heard(WPARAM(-1i32 as usize)) && !r.ready, "it could not be started");
        r.tries = TRIES;
        assert!(!r.heard(code(Told::Failed(Why::Offline))));
    }
}
