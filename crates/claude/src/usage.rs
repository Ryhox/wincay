//! How much of the plan is used and when it starts over. The installed Claude Code asks Anthropic for us with
//! its own /usage command. That costs no tokens, needs no open session, and we never see the sign-in.
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::os::windows::io::AsRawHandle;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use windows::Win32::Foundation::{FILETIME, HANDLE, SYSTEMTIME, WAIT_OBJECT_0};
use windows::Win32::System::Threading::{BELOW_NORMAL_PRIORITY_CLASS, CREATE_NO_WINDOW, WaitForSingleObject};
use windows::Win32::System::Time::{SystemTimeToFileTime, TzSpecificLocalTimeToSystemTime};

/// It takes about 1.5 seconds. Without a network Claude Code may try for longer.
const PATIENCE_MS: u32 = 30_000;
const DAY: u64 = 86_400;

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Usage { pub session: Option<Window>, pub week: Option<Window> }

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Window {
    percent: u8,
    /// Seconds since 1970.
    pub resets: u64,
}

impl Window {
    pub fn new(percent: u8, resets: u64) -> Self { Self { percent, resets } }
    /// Nothing is used yet, so there is no reset time either.
    const UNUSED: Self = Self { percent: 0, resets: 0 };
    /// Without a reset time only 0% makes sense: the limit has not begun.
    fn reported(percent: u8, resets: Option<u64>) -> Option<Self> { match resets { Some(at) => Some(Self::new(percent, at)), None => (percent == 0).then_some(Self::UNUSED) } }
    /// After the reset nothing is used until we hear otherwise.
    pub fn percent(&self, now: u64) -> u8 { if now < self.resets { self.percent } else { 0 } }
}

impl Usage {
    /// What Claude Code hands to a status line after every answer.
    pub fn live(limits: &Value) -> Option<Self> {
        // Rounded up, as Claude Code does it itself. But 99.2 is not "limit reached" yet.
        let whole = |p: f64| if p < 100.0 { p.max(0.0).ceil().min(99.0) as u8 } else { 100 };
        let window = |k: &str| Window::reported(whole(limits[k]["used_percentage"].as_f64()?), limits[k]["resets_at"].as_u64());
        Some(Self { session: window("five_hour"), week: window("seven_day") }).filter(|u| *u != Self::default())
    }

    /// For the line below the input field in the terminal.
    pub fn line(&self, now: u64) -> String {
        match (self.session.map(|w| w.percent(now)), self.week.map(|w| w.percent(now))) {
            (Some(s), Some(w)) => format!("Session {s}%, week {w}%"),
            (Some(s), None) => format!("Session {s}%"),
            (None, Some(w)) => format!("Week {w}%"),
            (None, None) => String::new(),
        }
    }

    /// Takes over what is new. A limit that is not mentioned keeps its numbers.
    pub fn renew(&mut self, new: Self) { (self.session, self.week) = (new.session.or(self.session), new.week.or(self.week)); }

    /// When Claude can go on, if a limit is used up. If both are, the later one counts.
    pub fn blocked_until(&self, now: u64) -> Option<u64> {
        [self.session, self.week].into_iter().flatten().filter(|w| w.percent(now) >= 100).map(|w| w.resets).max()
    }
    /// The next moment at which the numbers change by themselves.
    pub fn next_reset(&self, now: u64) -> Option<u64> { [self.session, self.week].into_iter().flatten().map(|w| w.resets).filter(|r| *r > now).min() }
}

/// Asks the installed Claude Code. Takes seconds, so never on a window's thread. None: no Claude Code, not signed
/// in with a plan, no network, or an answer we do not understand. Then the old numbers stay.
/// `known`: where a running session was started from. `folder`: an empty place, so that no project is read.
pub fn ask(known: Option<PathBuf>, folder: &Path, now: u64) -> Option<Usage> {
    let home = std::env::var_os("USERPROFILE").map(|h| Path::new(&h).join(r".local\bin\claude.exe")).filter(|p| p.exists());
    let out = known.into_iter().chain([PathBuf::from("claude.exe")]).chain(home).chain([PathBuf::from("claude.cmd")]).find_map(|p| run(&p, folder))?;
    let v: Value = serde_json::from_str(out.lines().find(|l| l.starts_with('{'))?).ok()?;
    read(v["result"].as_str()?, now)
}

fn run(program: &Path, folder: &Path) -> Option<String> {
    // Without any settings, so no hook runs, least of all our own.
    let mut child = Command::new(program).args(["-p", "/usage", "--output-format", "json", "--setting-sources", "", "--no-session-persistence"])
        .current_dir(folder).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW.0 | BELOW_NORMAL_PRIORITY_CLASS.0).spawn().ok()?;
    // The answer is far smaller than what the pipe holds, so the program can end before anybody reads.
    if unsafe { WaitForSingleObject(HANDLE(child.as_raw_handle()), PATIENCE_MS) } != WAIT_OBJECT_0 { let _ = child.kill(); }
    String::from_utf8(child.wait_with_output().ok()?.stdout).ok()
}

/// Reads lines like "Current session: 97% used · 2h 52m of 5h · resets Dec 27, 8pm (Europe/Rome)".
fn read(text: &str, now: u64) -> Option<Usage> {
    let window = |start: &str| {
        let line = text.lines().map(str::trim).find(|l| l.starts_with(start))?;
        let percent: f32 = line.split_once('%')?.0.rsplit([' ', ':']).next()?.parse().ok()?;
        let resets = match line.rsplit_once("resets ") { Some((_, at)) => Some(moment(at, now)?), None => None };
        Window::reported(percent.clamp(0.0, 100.0).ceil() as u8, resets)
    };
    // Without "all models" it would be the limit of a single model.
    let week = window("Current week (all models)");
    // A session that has not begun may also be left out. Any other line with a percentage could be the session under a new name.
    let left_out = || week.is_some() && text.lines().filter(|l| l.contains("% used")).all(|l| l.trim().starts_with("Current week"));
    Some(Usage { session: window("Current session").or_else(|| left_out().then_some(Window::UNUSED)), week }).filter(|u| *u != Usage::default())
}

/// "Dec 27, 8pm (Europe/Rome)", "Dec 27, 8:30pm", "8pm", or "Jan 5, 2027, 5pm" if it is in another year. Claude Code
/// uses this PC's time zone, and so do we.
fn moment(s: &str, now: u64) -> Option<u64> {
    let s = s.split(" (").next()?.trim().to_lowercase();
    let (date, time) = match s.rsplit_once([',', ' ']) { Some((d, t)) => (Some(d.trim().trim_end_matches(" at").trim_end_matches(',')), t.trim()), None => (None, s.as_str()) };
    let (clock, late) = time.strip_suffix("pm").map(|t| (t, true)).or(time.strip_suffix("am").map(|t| (t, false)))?;
    let (h, m) = clock.split_once(':').unwrap_or((clock, "0"));
    let (h, m): (u16, u16) = (h.parse().ok().filter(|h| (1..=12).contains(h))?, m.parse().ok().filter(|m| *m < 60)?);
    let hour = h % 12 + if late { 12 } else { 0 };
    let at = |year: u16, month: u16, day: u16| unix(SYSTEMTIME { wYear: year, wMonth: month, wDay: day, wHour: hour, wMinute: m, ..Default::default() });
    let year = 1970 + (now as f64 / (365.2425 * DAY as f64)) as u16;
    match date {
        Some(d) => {
            let (name, day) = d.split_once(' ')?;
            let month = 1 + ["jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec"].iter().position(|m| name.starts_with(m))? as u16;
            let (day, told) = match day.split_once(',') { Some((d, y)) => (d, Some(y.trim().parse().ok()?)), None => (day, None) };
            let day = day.trim().parse().ok()?;
            // Mostly there is no year in it. A reset is never far away, so take the one closest to now.
            told.map_or(year - 1..=year + 1, |y| y..=y).filter_map(|y| at(y, month, day)).min_by_key(|t| t.abs_diff(now))
        }
        // Today or tomorrow. Counting from the first of January keeps clear of month ends.
        None => (0..2).map(|d| now + d * DAY).find_map(|t| { let (y, mo, da) = local_day(t)?; at(y, mo, da).filter(|t| *t > now) }),
    }
}

/// Local time to seconds since 1970.
fn unix(local: SYSTEMTIME) -> Option<u64> {
    let (mut utc, mut f) = (SYSTEMTIME::default(), FILETIME::default());
    unsafe { TzSpecificLocalTimeToSystemTime(None, &local, &mut utc).ok()?; SystemTimeToFileTime(&utc, &mut f).ok()?; }
    (((f.dwHighDateTime as u64) << 32 | f.dwLowDateTime as u64) / 10_000_000).checked_sub(11_644_473_600)
}

pub fn local(now: u64) -> Option<SYSTEMTIME> {
    use windows::Win32::System::Time::{FileTimeToSystemTime, SystemTimeToTzSpecificLocalTime};
    let t = (now + 11_644_473_600) * 10_000_000;
    let (f, mut utc, mut l) = (FILETIME { dwLowDateTime: t as u32, dwHighDateTime: (t >> 32) as u32 }, SYSTEMTIME::default(), SYSTEMTIME::default());
    unsafe { FileTimeToSystemTime(&f, &mut utc).ok()?; SystemTimeToTzSpecificLocalTime(None, &utc, &mut l).ok()?; }
    Some(l)
}

fn local_day(now: u64) -> Option<(u16, u16, u16)> { local(now).map(|l| (l.wYear, l.wMonth, l.wDay)) }

#[cfg(test)]
mod tests {
    use super::*;

    fn at(y: u16, mo: u16, d: u16, h: u16, mi: u16) -> u64 { unix(SYSTEMTIME { wYear: y, wMonth: mo, wDay: d, wHour: h, wMinute: mi, ..Default::default() }).unwrap() }

    /// Recorded from Claude Code 2.1.358 on 2026-12-27.
    #[test]
    fn a_recorded_answer() {
        let now = at(2026, 12, 27, 17, 53);
        let u = read("You are currently using your subscription to power your Claude Code usage\n\nCurrent session: 97% used · 2h 52m of 5h · resets Dec 27, 8pm (Europe/Rome)\nCurrent week (all models): 91% used · day 6 of 7 · resets Dec 29, 5pm (Europe/Rome)\n\nWhat's contributing to your usage?\n  83%  Start fresh", now).unwrap();
        assert_eq!(u, Usage { session: Some(Window::new(97, at(2026, 12, 27, 20, 0))), week: Some(Window::new(91, at(2026, 12, 29, 17, 0))) });
        assert_eq!((u.blocked_until(now), u.next_reset(now)), (None, Some(at(2026, 12, 27, 20, 0))));
        assert_eq!(u.session.unwrap().percent(at(2026, 12, 27, 20, 0)), 0);
    }

    /// Recorded on 2026-12-29. The year is only there when the reset is in another one.
    #[test]
    fn a_week_that_ends_next_year() {
        let now = at(2026, 12, 29, 19, 18);
        let u = read("Current session: 66% used · 2h 18m of 5h · resets Dec 29, 10pm (Europe/Rome)\nCurrent week (all models): 9% used · day 1 of 7 · resets Jan 5, 2027, 5pm (Europe/Rome)", now).unwrap();
        assert_eq!(u, Usage { session: Some(Window::new(66, at(2026, 12, 29, 22, 0))), week: Some(Window::new(9, at(2027, 1, 5, 17, 0))) });
    }

    #[test]
    fn a_session_that_has_not_begun_is_at_zero() {
        let now = at(2026, 12, 27, 17, 53);
        let week = "Current week (all models): 91% used · day 6 of 7 · resets Dec 29, 5pm (Europe/Rome)";
        let session = |first: &str| read(&format!("{first}\n{week}"), now).unwrap().session.map(|w| w.percent(now));
        assert_eq!([session("Current session: 0% used"), session(""), session("Current session: 5% used"), session("Session (5 h): 12% used")], [Some(0), Some(0), None, None]);
        let live = Usage::live(&serde_json::json!({ "five_hour": { "used_percentage": 0, "resets_at": null }, "seven_day": { "used_percentage": 91, "resets_at": now + 60 } })).unwrap();
        assert_eq!((live.session.unwrap().percent(now), live.next_reset(now)), (0, Some(now + 60)));
        assert_eq!((live.line(now), Usage { session: None, ..live }.line(now)), ("Session 0%, week 91%".into(), "Week 91%".into()));
    }

    #[test]
    fn times_in_every_form() {
        let now = at(2026, 12, 31, 23, 30);
        assert_eq!(moment("Jan 1, 2:15am (Europe/Rome)", now), Some(at(2027, 1, 1, 2, 15)));
        assert_eq!(moment("Dec 31, 11pm", now), Some(at(2026, 12, 31, 23, 0)));
        assert_eq!(moment("12am", now), Some(at(2027, 1, 1, 0, 0)));
        assert_eq!(moment("11:45pm", now), Some(at(2026, 12, 31, 23, 45)));
        assert_eq!(moment("Jan 3 at 12pm", now), Some(at(2027, 1, 3, 12, 0)));
        assert_eq!(moment("Jan 5, 2027, 5pm (Europe/Rome)", now), Some(at(2027, 1, 5, 17, 0)));
        assert_eq!(moment("Jan 5, 2027 at 5:30pm", now), Some(at(2027, 1, 5, 17, 30)));
        for s in ["Jan 5, soon, 5pm", "", "soon", "Dec 27", "Foo 3, 8pm", "13pm", "8:75am", "Dec x, 8pm"] { assert_eq!(moment(s, now), None, "{s}"); }
    }

    #[test]
    fn unknown_answers_show_nothing() {
        for s in ["", "Not signed in", "Current session: lots", "Current session: 5% used", "Current week (Opus): 99% used · resets Dec 29, 5pm"] { assert_eq!(read(s, 1_798_000_000), None, "{s}"); }
    }

    #[test]
    fn the_later_limit_counts() {
        let u = |s, w| Usage { session: Some(Window::new(s, 50)), week: Some(Window::new(w, 900)) };
        assert_eq!([u(100, 80).blocked_until(10), u(100, 80).blocked_until(60), u(100, 100).blocked_until(10), u(99, 99).blocked_until(10)], [Some(50), None, Some(900), None]);
    }

    /// Needs Claude Code and a network: cargo test -p claude -- --ignored --nocapture
    #[test]
    #[ignore]
    fn the_real_answer() {
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs();
        println!("{:?}", ask(None, &std::env::temp_dir(), now).unwrap());
    }
}
