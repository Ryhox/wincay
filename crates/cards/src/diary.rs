//! What the cards tell the log, in words for people. Only what changes is written, so it says the same thing once.
use crate::*;
use journal::{Part, note, problem, step};
use kit::settings::Moment;

/// This much memory is expected. Above it the log says so, and again after every further step. In MB.
const EXPECTED: u32 = 30;
const STEP: u32 = 10;

#[derive(Default)]
pub struct Diary { cards: Option<Shown>, monitors: Vec<(i32, i32, bool)>, full: bool, claude: Option<Moment>, lost: bool, memory: u32 }

#[derive(Clone, Copy, PartialEq)]
enum Shown { On(usize, [bool; NAMES.len()]), Nowhere(&'static str) }

const NAMES: [&str; Which::ALL.len()] = ["Music", "Claude", "Timer", "Downloads", "Phone"];

pub fn started() {
    let mut line = vec![Part::Text("Started, version "), env!("CARGO_PKG_VERSION").into(), " on ".into()];
    line.extend(journal::windows());
    journal::started(&line);
}

/// "Music, Claude"
fn names(on: [bool; NAMES.len()]) -> Vec<&'static str> { NAMES.into_iter().zip(on).filter(|n| n.1).map(|n| n.0).collect() }

impl Diary {
    /// `shown`: which cards there are on any monitor. `on`: which ones the settings want. `bars`: number of taskbars.
    pub fn cards(&mut self, cards: usize, shown: [bool; NAMES.len()], on: [bool; NAMES.len()], bars: usize, paused: bool, full: bool) {
        let all = screens::all();
        let sizes: Vec<_> = all.iter().map(|m| (m.rect.right - m.rect.left, m.rect.bottom - m.rect.top, m.main)).collect();
        if sizes != self.monitors {
            let mut line = vec![Part::Text("Monitors: ")];
            line.extend(screens::words(&all));
            journal::note(&line);
            self.monitors = sizes;
        }
        if full != self.full { note!(if full { "A full-screen app covers a monitor" } else { "Full screen is over" }); self.full = full; }
        let now = if cards > 0 { Shown::On(cards, shown) } else {
            Shown::Nowhere(if paused { "they were hidden in the tray menu" } else if !on.contains(&true) { "all of them are switched off in the settings" } else if bars == 0 { "Windows has no taskbar right now" }
                else if full { "a full-screen app covers their monitor" } else { "the monitor they belong to is not connected" })
        };
        if self.cards == Some(now) { return }
        match now {
            Shown::On(n, shown) => note!("Cards are shown on ", n, if n == 1 { " taskbar: " } else { " taskbars: " }, names(shown)),
            Shown::Nowhere(why) => note!("No cards are shown, because ", why),
        }
        self.cards = Some(now);
    }

    pub fn claude(&mut self, now: Option<Moment>) {
        if self.claude == now { return }
        self.claude = now;
        match now {
            Some(Moment::Command) => note!("Claude asks whether it may do something"),
            Some(Moment::Question) => note!("Claude has a question"),
            Some(Moment::Account) => note!("Claude has a problem with the sign-in or the payment"),
            Some(Moment::Finished) => note!("Claude is finished"),
            Some(Moment::Failed) => note!("Claude stopped with an error"),
            Some(Moment::Tight) => note!("Claude is almost at its limit"),
            Some(Moment::Reached) => note!("Claude has reached its limit"),
            Some(Moment::Reset) => note!("A limit of Claude has started over"),
            Some(Moment::Working | Moment::Idle) | None => {}
        }
    }

    pub fn files(&mut self, new: &News, shot: bool) {
        match new {
            News::New(_) => note!(if shot { "A new screenshot" } else { "A download is finished" }),
            News::Begun(_) => step("a file began to grow in the download folder"),
            News::Gone(_) | News::Moved(..) => step("a downloaded file was moved or deleted"),
        }
    }

    /// The folder is on a drive that is gone, for example.
    pub fn folder(&mut self, lost: bool) {
        if lost && !self.lost { problem!("The folder for downloads cannot be watched any more"); }
        if !lost && self.lost { note!("The folder for downloads is back"); }
        self.lost = lost;
    }

    /// Asked only when something happens anyway, so it costs no timer.
    pub fn memory(&mut self) {
        let (now, _) = journal::memory();
        if now < EXPECTED.max(self.memory + STEP) { return }
        self.memory = now;
        problem!("The cards need more memory than they should: ", now, " MB");
    }
}

/// Files from a phone, and how many a phone has got.
pub fn came(n: usize) { note!("A phone has sent ", n, if n == 1 { " file" } else { " files" }) }
pub fn sent(n: usize) { note!("A phone has got ", n, if n == 1 { " file" } else { " files" }) }

/// The update program writes down itself what it found. This is only for when it could not.
pub fn update(code: i32) { if code == -1 { problem!("The update program could not be started") } }

/// Which window a message was for.
#[derive(Clone, Copy, PartialEq)]
pub enum At { Program, Card, Above, Hand }

/// What a message means to people. Only what may explain a problem, so nothing that comes all the time.
pub fn happening(at: At, m: u32, w: WPARAM) -> Option<&'static str> {
    Some(match (at, m) {
        (At::Program, M_SONG) => "the music changed",
        (At::Program, M_BAR) => "the taskbar or the window in front changed",
        (At::Program, M_CLAUDE) => "news from Claude",
        (At::Program, M_FILES) => "news about downloads",
        (At::Program, M_HAND) => "news about the files in the hand",
        (At::Program, M_PHONE) => "news about phones",
        (At::Program, M_UPDATE) => "the search for a new version ended",
        (At::Program, WM_HOTKEY) => "the shortcut of the timer",
        (At::Program, WM_DEVICECHANGE) => "a device was plugged in or out",
        (At::Program, WM_DISPLAYCHANGE) => "the monitors changed",
        (At::Program, WM_SETTINGCHANGE) => "a setting of Windows changed",
        (At::Program, WM_TIMER) if w.0 == T_CLOCK => "the end of a timer",
        (At::Card, WM_LBUTTONDOWN) => "a click on the card",
        (At::Card, WM_MOUSEWHEEL) => "the mouse wheel on the card",
        (At::Above, WM_LBUTTONDOWN) => "a click in the window above the card",
        (At::Above, WM_MOUSEWHEEL) => "the mouse wheel in the window above the card",
        (At::Above, WM_KEYDOWN) => "a key in the window above the card",
        (At::Hand, WM_LBUTTONUP) => "the file was let go",
        _ => return None,
    })
}

/// What to say when it did not work.
pub fn failed(at: At) -> &'static str {
    match at { At::Program => "The cards could not show what has changed", At::Card => "The card could not do what was asked", At::Above => "The window above the card could not do what was asked", At::Hand => "Dragging the file did not work" }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_only_the_cards_that_are_there() {
        assert_eq!(names([true, false, true, false, false]), ["Music", "Timer"]);
    }
}
