//! The last things that happened stay in memory and are written only together with a problem, like the flight
//! recorder of a plane. So the log stays short and still says how it came to a problem.
use crate::entry::Entry;
use std::fmt::Write;
use std::sync::Mutex;
use windows::Win32::System::SystemInformation::GetLocalTime;

/// `at`: seconds since midnight.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Step { pub at: u32, pub what: &'static str, pub times: u32 }

const MOST: usize = 10;

struct Steps { all: [Option<Step>; MOST], next: usize }

static STEPS: Mutex<Steps> = Mutex::new(Steps { all: [None; MOST], next: 0 });

impl Steps {
    fn add(&mut self, at: u32, what: &'static str) {
        let last = (self.next + MOST - 1) % MOST;
        match &mut self.all[last] {
            Some(s) if s.what == what => { s.times = s.times.saturating_add(1); s.at = at; }
            _ => { self.all[self.next] = Some(Step { at, what, times: 1 }); self.next = (self.next + 1) % MOST; }
        }
    }
    /// The oldest first.
    fn each(&self) -> impl Iterator<Item = &Step> { (0..MOST).filter_map(|i| self.all[(self.next + i) % MOST].as_ref()) }
}

/// Remembers what just happened, in words like "a click on the card".
pub fn step(what: &'static str) {
    let t = unsafe { GetLocalTime() };
    if let Ok(mut s) = STEPS.lock() { s.add(t.wHour as u32 * 3600 + t.wMinute as u32 * 60 + t.wSecond as u32, what); }
}

/// Never waits: a crash may have happened while a step was being added.
pub fn before(e: &mut Entry) {
    let Ok(s) = STEPS.try_lock() else { return };
    if s.each().next().is_none() { return }
    let _ = e.write_str("\n    Just before:");
    for s in s.each() { e.step(s); }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_the_last_ones_and_counts_what_repeats() {
        const NAMES: [&str; 12] = ["a", "b", "c", "d", "e", "f", "g", "h", "i", "j", "k", "l"];
        let mut s = Steps { all: [None; MOST], next: 0 };
        for (i, n) in NAMES.iter().enumerate() { for _ in 0..=i { s.add(i as u32, n); } }
        let all: Vec<_> = s.each().map(|s| (s.what, s.times)).collect();
        assert_eq!((all.len(), all[0], all[9]), (10, ("c", 3), ("l", 12)));
    }
}
