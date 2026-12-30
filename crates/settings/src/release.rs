//! Which version this is and whether there is a newer one. The update program does the work and tells us line by line.
use std::io::{BufRead, BufReader};
use std::os::windows::process::CommandExt;
use std::process::{Command, Stdio};
use std::sync::mpsc::{Receiver, Sender, channel};
use update::stage::Stage;
use update::told::{Told, Why};
use update::version::Version;
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::System::Threading::CREATE_NO_WINDOW;
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Release {
    /// Nobody has asked yet.
    #[default]
    Quiet,
    Searching,
    /// Our window is about to close and comes back.
    Swapping,
    Told(Told),
}

impl Release {
    /// Something is being done, so a second click changes nothing.
    pub fn is_busy(self) -> bool { matches!(self, Self::Searching | Self::Swapping | Self::Told(Told::Loading(..))) }

    /// What stands below the version.
    pub fn says(self) -> String {
        match self {
            Self::Quiet => "Looks on GitHub whether there is a newer one".into(),
            Self::Searching => "Asking GitHub".into(),
            Self::Swapping => "Updating. This window comes back in a moment".into(),
            Self::Told(t) => match t {
                Told::Newest => "This is the newest one".into(),
                // In steps, so that the page is not drawn anew all the time.
                Told::Loading(v, n) => format!("Downloading {v}, {}%", n / 5 * 5),
                Told::Ready(v) | Told::Apart(v) => format!("Version {v} is out"),
                Told::Refused(v) => format!("{v} does not start on this PC, so this one stays. Windows or a virus scanner may have stopped it"),
                Told::Failed(Why::Offline) => "GitHub does not answer. Is this PC online?".into(),
                Told::Failed(Why::Foreign) => "What came was damaged or is not from us, so it was thrown away".into(),
                Told::Failed(Why::Disk) => "The files could not be replaced. Nothing has changed".into(),
                Told::Failed(Why::Busy) => "It is already being updated. Try again in a moment".into(),
            },
        }
    }

    /// The version that can be put in, and whether we can do that ourselves.
    pub fn newer(self) -> Option<(Version, bool)> { match self { Self::Told(Told::Ready(v)) => Some((v, true)), Self::Told(Told::Apart(v)) => Some((v, false)), _ => None } }
}

/// Everything that is told comes here, and `message` to the window each time.
fn listen(window: HWND, message: u32, work: impl FnOnce(&dyn Fn(Told)) + Send + 'static) -> Receiver<Told> {
    let (tx, rx): (Sender<Told>, _) = channel();
    let window = window.0 as usize;
    std::thread::spawn(move || work(&|t| { let _ = tx.send(t); unsafe { let _ = PostMessageW(Some(HWND(window as _)), message, WPARAM(0), LPARAM(0)); } }));
    rx
}

/// Whether a new version has already been downloaded. Asks nobody.
pub fn waiting(window: HWND, message: u32) -> Receiver<Told> {
    listen(window, message, |tell| if let Some(l) = update::home().filter(|h| update::is_installed(h)).and_then(|h| Stage::new(&h).ready()) { tell(Told::Ready(l.version)) })
}

pub fn search(window: HWND, message: u32) -> Receiver<Told> { run(window, message, &["search", "again"]) }

/// Our window closes meanwhile and comes back with the new version.
pub fn swap(window: HWND, message: u32) -> Receiver<Told> { run(window, message, &["swap", "settings"]) }

fn run(window: HWND, message: u32, args: &'static [&'static str]) -> Receiver<Told> {
    listen(window, message, move |tell| {
        let done = || -> Option<()> {
            let mut p = Command::new(update::home()?.join(update::PROGRAM)).args(args).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).creation_flags(CREATE_NO_WINDOW.0).spawn().ok()?;
            let mut last = None;
            for line in BufReader::new(p.stdout.take()?).lines().map_while(Result::ok) { if let Ok(t) = line.parse() { tell(t); last = Some(t); } }
            let _ = p.wait();
            last.filter(|t| !matches!(t, Told::Loading(..))).map(|_| ())
        };
        if done().is_none() { tell(Told::Failed(Why::Disk)); }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_button_only_comes_with_a_newer_version() {
        let v: Version = "0.2.0".parse().unwrap();
        assert_eq!(Release::Told(Told::Ready(v)).newer(), Some((v, true)));
        assert_eq!(Release::Told(Told::Apart(v)).newer(), Some((v, false)));
        for r in [Release::Quiet, Release::Searching, Release::Told(Told::Newest), Release::Told(Told::Loading(v, 100)), Release::Told(Told::Refused(v))] { assert_eq!(r.newer(), None); }
        assert_eq!(Release::Told(Told::Loading(v, 43)).says(), Release::Told(Told::Loading(v, 40)).says());
    }
}
