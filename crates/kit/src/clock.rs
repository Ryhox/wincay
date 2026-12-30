//! A timer or a stopwatch. Plain logic: everything is worked out from the time of day, in milliseconds since 1970, so
//! sleep and a restart change nothing.
use serde::{Deserialize, Serialize};
use std::time::{SystemTime, UNIX_EPOCH};

const SECOND: u64 = 1000;
pub const MINUTE: u64 = 60 * SECOND;
const HOUR: u64 = 60 * MINUTE;
/// 99:59:59.
const LONGEST: u64 = 100 * HOUR - SECOND;
/// Letters of a name. More would only scroll.
const NAME: usize = 60;

/// Milliseconds since 1970.
pub fn now() -> u64 { SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64) }

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum What { #[default] Nothing, Timer { name: String, total: u64 }, Stopwatch }

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Clock {
    what: What,
    /// What had been counted before the last pause.
    before: u64,
    /// Counts since then. None: it does not.
    since: Option<u64>,
    /// The user does not want to see it until it is over.
    #[serde(default)]
    hidden: bool,
}

/// What the user can do with it.
#[derive(Clone, Debug, PartialEq)]
pub enum Cmd {
    Start { ms: u64, name: String },
    Stopwatch,
    /// Pauses, or goes on.
    Toggle,
    /// One minute more, also when it is already over.
    More,
    Stop,
    /// Put the card away. The timer goes on.
    Hide,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum State { #[default] Idle, Runs, Paused, Over }

/// What there is to see at one moment.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Reading {
    pub state: State,
    /// It counts up.
    pub stopwatch: bool,
    pub name: String,
    /// "12:34".
    pub digits: String,
    /// How much of the timer is left. On a stopwatch the seconds of this minute.
    pub share: f32,
    /// How long the timer is in all.
    pub total: u64,
    /// When it is or was over.
    pub end: Option<u64>,
    /// Milliseconds until the digits change.
    pub next: Option<u64>,
}

impl Clock {
    /// Reads what `text` wrote. Anything else is a clock that does nothing.
    pub fn parse(text: &str) -> Self { serde_json::from_str(text).unwrap_or_default() }
    pub fn text(&self) -> String { serde_json::to_string(self).unwrap_or_default() }

    /// Somebody's tea, for pictures of the card.
    pub fn sample(now: u64) -> Self { Self { what: What::Timer { name: "Tea".into(), total: 5 * MINUTE }, before: 78 * SECOND, since: Some(now), hidden: false } }

    fn counted(&self, now: u64) -> u64 { self.before + self.since.map_or(0, |s| now.saturating_sub(s)) }

    pub fn state(&self, now: u64) -> State {
        match (&self.what, self.since) {
            (What::Nothing, _) => State::Idle,
            (What::Timer { total, .. }, _) if self.counted(now) >= *total => State::Over,
            (_, None) => State::Paused,
            _ => State::Runs,
        }
    }

    pub fn is_hidden(&self, now: u64) -> bool { self.hidden && self.state(now) != State::Over }

    /// When the timer is or was over, if it is counting.
    pub fn end(&self) -> Option<u64> { if let (What::Timer { total, .. }, Some(since)) = (&self.what, self.since) { Some(since + total.saturating_sub(self.before)) } else { None } }

    pub fn apply(&mut self, c: Cmd, now: u64) {
        let (state, counted) = (self.state(now), self.counted(now));
        self.hidden = false;
        match c {
            Cmd::Start { ms, name } => *self = Self { what: What::Timer { name: name.trim().chars().take(NAME).collect(), total: ms.clamp(SECOND, LONGEST) }, before: 0, since: Some(now), hidden: false },
            Cmd::Stopwatch => *self = Self { what: What::Stopwatch, before: 0, since: Some(now), hidden: false },
            Cmd::Toggle => match state {
                State::Runs => (self.before, self.since) = (counted, None),
                State::Paused => self.since = Some(now),
                State::Idle | State::Over => {}
            },
            Cmd::More => if let What::Timer { total, .. } = &mut self.what {
                // After the end it counts from now, not from when it was over.
                if state == State::Over { (self.before, self.since) = (*total, Some(now)); }
                *total = (*total + MINUTE).min(LONGEST);
            },
            Cmd::Stop => *self = Self::default(),
            // Whoever wipes it away then has noticed that the time is over.
            Cmd::Hide => if state == State::Over { *self = Self::default(); } else { self.hidden = true; },
        }
    }

    pub fn read(&self, now: u64) -> Reading {
        let (state, counted) = (self.state(now), self.counted(now));
        let runs = |ms: u64| (state == State::Runs).then_some(ms);
        match &self.what {
            What::Nothing => Reading::default(),
            What::Timer { name, total } => {
                let left = total.saturating_sub(counted);
                // It says 0:01 until the last second is over, so 0:00 is really the end.
                Reading { state, stopwatch: false, name: name.clone(), digits: digits(left.div_ceil(SECOND)), share: left as f32 / *total as f32, total: *total, end: self.end(), next: runs((left + SECOND - 1) % SECOND + 1) }
            }
            What::Stopwatch => Reading { state, stopwatch: true, name: String::new(), digits: digits(counted / SECOND), share: (counted / SECOND % 60) as f32 / 60.0, total: 0, end: None, next: runs(SECOND - counted % SECOND) },
        }
    }
}

/// "1:30", or "1:02:30" from an hour on.
pub fn digits(secs: u64) -> String {
    let (h, m, s) = (secs / 3600, secs / 60 % 60, secs % 60);
    if h > 0 { format!("{h}:{m:02}:{s:02}") } else { format!("{m}:{s:02}") }
}

/// "1 h 30 min".
pub fn spoken(ms: u64) -> String {
    let secs = ms.div_ceil(SECOND);
    let all: Vec<_> = [(secs / 3600, "h"), (secs / 60 % 60, "min"), (secs % 60, "s")].into_iter().filter(|p| p.0 > 0).map(|(n, unit)| format!("{n} {unit}")).collect();
    all.join(" ")
}

/// Understands what people type: "10", "1:30", "1:30:00", "90 s", "1h30", "1.5 h", with a name before or after it.
pub fn typed(text: &str) -> Option<(u64, String)> {
    let text = text.trim();
    if text.starts_with(|c: char| c.is_ascii_digit()) {
        let (ms, rest) = time(text)?;
        return Some((ms, rest.trim().into()))
    }
    // The name comes first, so all of the rest has to be a time.
    let cut = text.char_indices().filter(|(_, c)| c.is_whitespace()).map(|(i, _)| i);
    cut.filter_map(|i| Some((text[..i].trim(), time(text[i..].trim_start())?))).find(|(_, (_, rest))| rest.trim().is_empty()).map(|(name, (ms, _))| (ms, name.into()))
}

/// The time at the beginning of a text, and what comes after it.
fn time(text: &str) -> Option<(u64, &str)> {
    let end = text.find(|c: char| !c.is_ascii_digit() && c != ':').unwrap_or(text.len());
    let (ms, rest) = if text[..end].contains(':') { (colons(&text[..end])?, &text[end..]) } else { units(text)? };
    // "10x" is no time, and neither is one that is too long or none at all.
    ((SECOND..=LONGEST).contains(&ms) && !rest.starts_with(|c: char| c.is_alphanumeric())).then_some((ms, rest))
}

/// "1:30" is a minute and a half, as on the card itself.
fn colons(text: &str) -> Option<u64> {
    let all = text.split(':').map(|p| p.parse().ok()).collect::<Option<Vec<u64>>>()?;
    match all[..] { [m, s] if s < 60 => Some((m.checked_mul(60)? + s) * SECOND), [h, m, s] if m < 60 && s < 60 && h < 100 => Some((h * 3600 + m * 60 + s) * SECOND), _ => None }
}

/// "1 h 30 min", "90 s", or a plain number of minutes.
fn units(text: &str) -> Option<(u64, &str)> {
    let (mut ms, mut rest, mut last) = (0.0, text, None);
    loop {
        let next = rest.trim_start();
        let end = next.find(|c: char| !c.is_ascii_digit() && c != '.' && c != ',').unwrap_or(next.len());
        let Ok(n) = next[..end].trim_end_matches(['.', ',']).replace(',', ".").parse::<f64>() else { break };
        let after = &next[end..];
        let word = after.trim_start();
        let (word, more) = word.split_at(word.find(|c: char| !c.is_alphabetic()).unwrap_or(word.len()));
        let unit = match word.to_lowercase().as_str() { "h" | "hr" | "hrs" | "hour" | "hours" => Some(HOUR), "m" | "min" | "mins" | "minute" | "minutes" => Some(MINUTE), "s" | "sec" | "secs" | "second" | "seconds" => Some(SECOND), _ => None };
        match (unit, last) {
            // Each unit once, from large to small.
            (Some(u), l) if l.is_none_or(|l| u < l) => (ms, rest, last) = (ms + n * u as f64, more, Some(u)),
            (None, None) => return Some(((n * MINUTE as f64).round() as u64, after)),
            // "1h30": the number belongs to the next smaller unit. "10 min 3 eggs": it belongs to the name.
            (None, Some(l)) if l > SECOND && (next.len() == rest.len() || after.trim().is_empty()) => return Some(((ms + n * (l / 60) as f64).round() as u64, after)),
            _ => break,
        }
    }
    last.map(|_| (ms.round() as u64, rest))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_timer_that_was_put_away_goes_on() {
        let mut c = Clock::default();
        c.apply(Cmd::Start { ms: 5 * MINUTE, name: String::new() }, 0);
        c.apply(Cmd::Hide, MINUTE);
        assert!(c.is_hidden(2 * MINUTE) && c.state(2 * MINUTE) == State::Runs);
        assert!(!c.is_hidden(5 * MINUTE), "it is back when the time is over");
        assert!(Clock::parse(&c.text()).is_hidden(2 * MINUTE), "also after a restart");
        let mut more = c.clone();
        more.apply(Cmd::More, 2 * MINUTE);
        assert!(!more.is_hidden(2 * MINUTE), "whoever uses it wants to see it");
        c.apply(Cmd::Hide, 6 * MINUTE);
        assert_eq!(c, Clock::default(), "wiped away once it was over");
    }

    const T: u64 = 1_800_000_000_000;

    fn start(ms: u64) -> Clock { let mut c = Clock::default(); c.apply(Cmd::Start { ms, name: "Tea".into() }, T); c }

    #[test]
    fn counts_down_to_the_end() {
        let c = start(5 * MINUTE);
        let at = |ms: u64| { let r = c.read(T + ms); (r.state, r.digits, r.next) };
        assert_eq!(at(0), (State::Runs, "5:00".into(), Some(1000)));
        assert_eq!(at(1), (State::Runs, "5:00".into(), Some(999)));
        assert_eq!(at(1000), (State::Runs, "4:59".into(), Some(1000)));
        assert_eq!(at(5 * MINUTE - 1), (State::Runs, "0:01".into(), Some(1)));
        assert_eq!(at(5 * MINUTE), (State::Over, "0:00".into(), None));
        assert_eq!(at(9 * HOUR), (State::Over, "0:00".into(), None), "the PC was asleep");
        assert_eq!(c.end(), Some(T + 5 * MINUTE));
    }

    /// Asked again when it says so, the digits have changed by exactly one second.
    #[test]
    fn every_second_is_shown_once() {
        for (mut c, up) in [(start(90 * SECOND + 250), false), ({ let mut c = Clock::default(); c.apply(Cmd::Stopwatch, T); c }, true)] {
            c.apply(Cmd::Toggle, T + 321);
            c.apply(Cmd::Toggle, T + 700);
            let (mut now, mut seen) = (T + 700, vec![]);
            while let Some(next) = c.read(now).next.filter(|_| seen.len() < 60) { seen.push(c.read(now).digits); now += next; }
            assert!(seen.windows(2).all(|w| w[0] != w[1]), "{seen:?}");
            assert_eq!((seen[0].as_str(), seen[59].as_str()), if up { ("0:00", "0:59") } else { ("1:30", "0:31") });
        }
    }

    #[test]
    fn a_pause_stops_the_time() {
        let mut c = start(10 * MINUTE);
        c.apply(Cmd::Toggle, T + 4 * MINUTE);
        assert_eq!((c.state(T + 9 * HOUR), c.end(), c.read(T + 9 * HOUR).digits), (State::Paused, None, "6:00".into()));
        c.apply(Cmd::Toggle, T + 9 * HOUR);
        assert_eq!(c.end(), Some(T + 9 * HOUR + 6 * MINUTE));
    }

    #[test]
    fn one_minute_more() {
        let mut c = start(MINUTE);
        c.apply(Cmd::More, T + 30 * SECOND);
        assert_eq!(c.end(), Some(T + 2 * MINUTE));
        c.apply(Cmd::More, T + HOUR);
        assert_eq!((c.state(T + HOUR), c.end()), (State::Runs, Some(T + HOUR + MINUTE)), "long over, so it counts from now");
        let mut idle = Clock::default();
        idle.apply(Cmd::More, T);
        assert_eq!(idle, Clock::default());
    }

    #[test]
    fn a_restart_changes_nothing() {
        for c in [start(5 * MINUTE), Clock::default(), Clock::sample(T)] { assert_eq!(Clock::parse(&c.text()), c); }
        for broken in ["", "{", "{\"what\":7}"] { assert_eq!(Clock::parse(broken), Clock::default()); }
    }

    #[test]
    fn long_times_have_hours() {
        assert_eq!([0, 59, 60, 3599, 3600, 3725].map(digits), ["0:00", "0:59", "1:00", "59:59", "1:00:00", "1:02:05"]);
        assert_eq!([45 * SECOND, 90 * SECOND, 90 * MINUTE, HOUR].map(spoken), ["45 s", "1 min 30 s", "1 h 30 min", "1 h"]);
    }

    #[test]
    fn understands_what_people_type() {
        let s = |n: u64, name: &str| Some((n * SECOND, name.to_string()));
        for (text, is) in [
            ("10", s(600, "")), (" 1:30 ", s(90, "")), ("1:30:00", s(5400, "")), ("90s", s(90, "")), ("90 sec", s(90, "")), ("1h30", s(5400, "")), ("1h 30", s(5400, "")), ("1 h 30 min", s(5400, "")), ("1.5h", s(5400, "")), ("1,5 h", s(5400, "")),
            ("2m30s", s(150, "")), ("0:45", s(45, "")), ("0.5", s(30, "")),
            ("10 pizza", s(600, "pizza")), ("1:30 green tea", s(90, "green tea")), ("10 min 3 eggs", s(600, "3 eggs")), ("5 3 eggs", s(300, "3 eggs")), ("10 minutes", s(600, "")), ("5 Müsli", s(300, "Müsli")),
            ("tea 5", s(300, "tea")), ("green tea 1:30", s(90, "green tea")), ("call mum 1h", s(3600, "call mum")),
            ("", None), ("tea", None), ("0", None), ("0:00", None), ("1:75", None), ("1:2:3:4", None), (":30", None), ("10x", None), ("100h", None), ("99999999999999999999", None), ("ä 5ü", None),
        ] { assert_eq!(typed(text), is, "{text:?}"); }
    }
}
