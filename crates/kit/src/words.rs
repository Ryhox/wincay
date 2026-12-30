//! What the Claude card says: every state of every session in plain words, and the plan usage. It shows only what
//! Claude Code really reported.
use crate::attention::{Attention, moment};
use crate::numbers::{self, Entry};
use crate::settings::{Claude, Limit, Moment, Reset, Settings, Unknown};
use claude::report::{Action, Failure, Request};
use claude::risk::Risk;
use claude::running::Running;
use claude::sessions::{Front, Session, Sessions, State};
use claude::usage::{self, Usage};
use windows::Win32::Foundation::SYSTEMTIME;
use windows::Win32::Globalization::{GetTimeFormatEx, TIME_NOSECONDS};
use windows::core::PCWSTR;

/// A request that can be answered on the card.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ask { pub id: u64,
    /// Allow has to be held.
    pub hold: bool,
    /// Everything about it is known. Otherwise it can only be allowed in the terminal.
    pub whole: bool }

#[derive(Clone, Debug, Default, PartialEq)]
pub struct View {
    pub title: String,
    /// Small, behind the title.
    pub note: String,
    pub line: String,
    pub ask: Option<Ask>,
    /// What has happened, so the line is worth reading.
    pub news: Option<Moment>,
    /// The session waits in its terminal. The overview has a button that leads there.
    pub waits: bool,
    /// The card belongs in front of the others, because of this.
    pub front: Option<Moment>,
    /// It belongs there for a moment. Tells this news from others.
    pub brief: Option<u64>,
    /// Somebody works or waits.
    pub busy: bool,
    /// What the coloured edge tells while the card is behind another one.
    pub edge: Option<Moment>,
    /// At least one session is open.
    pub open: bool,
    /// How much of each limit is used, in percent.
    pub session: Option<u8>,
    pub week: Option<u8>,
}

impl View {
    /// What stands on the card as an icon, in place of the logo: only what stays until the user does something.
    pub fn sign(&self) -> Option<Moment> { self.news.filter(|m| m.waits()) }
}

/// `now` in milliseconds since 1970.
pub fn view(s: &Sessions, mind: &mut Attention, set: &Claude, now: u64) -> View {
    let secs = now / 1000;
    let pick = mind.pick(s, set, now);
    let (waiting, all) = s.count();
    let plan = View { title: "Claude".into(), front: pick.front, brief: pick.brief, busy: s.busy(), edge: pick.edge, open: all > 0, ..used(&s.usage, secs) };
    let blocked = s.usage.blocked_until(secs).is_some();
    let tight = set.tight > 0 && [plan.session, plan.week].into_iter().flatten().any(|n| n >= set.tight);
    if let Some(m) = pick.plan {
        let line = match m { Moment::Tight => TIGHT.into(), Moment::Reset => "The limit has started over".into(), _ => REACHED.into() };
        return View { line, news: Some(m), ..plan }
    }
    let Some((session, front)) = pick.who else {
        let (line, news) = if blocked { (REACHED, Some(Moment::Reached)) } else if tight { (TIGHT, Some(Moment::Tight)) } else { ("Plan usage", None) };
        return View { line: line.into(), news, ..plan }
    };
    if waiting == 0 && all > 1 {
        let line = together(s, blocked);
        return View { title: format!("{all} sessions"), news: (line == REACHED).then_some(Moment::Reached), line, ..plan }
    }
    let one = told(s, session, front, set, blocked);
    let more = if waiting > 1 { format!("1 of {waiting}") } else { String::new() };
    let note = [one.note, more].into_iter().filter(|t| !t.is_empty()).collect::<Vec<_>>().join(", ");
    View { title: one.name, note, line: one.line, ask: one.ask, news: one.news, waits: one.there, ..plan }
}

const REACHED: &str = "Limit reached";
const TIGHT: &str = "Almost at the limit";

fn used(u: &Usage, secs: u64) -> View { View { session: u.session.map(|w| w.percent(secs)), week: u.week.map(|w| w.percent(secs)), ..Default::default() } }

/// One session in words.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Told { pub name: String, pub note: String, pub line: String, pub ask: Option<Ask>, news: Option<Moment>,
    /// It waits in its terminal, so it gets a button that leads there.
    pub there: bool }

fn told(s: &Sessions, session: &Session, front: Front, set: &Claude, blocked: bool) -> Told {
    let name = s.name(session);
    match front {
        Front::Request(o) => {
            let hold = o.request.risk == Risk::Risky || o.request.risk == Risk::Unknown && set.unknown == Unknown::Hold;
            Told { name, note: wish(&o.request.action), line: detail(&o.request, session), ask: Some(Ask { id: o.id, hold, whole: o.request.whole }), ..Default::default() }
        }
        Front::State(state) => Told {
            name,
            note: if matches!(state, State::Question(_)) { "asks you" } else { "" }.into(),
            line: tell(state, set, blocked),
            ask: None,
            news: moment(state, blocked).filter(|m| !matches!(m, Moment::Working | Moment::Idle)),
            there: session.needs_user(),
        },
    }
}

/// Where a click on a line of the overview leads.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Leads { Terminal(u32), Settings, Nowhere }

/// One line of the overview.
#[derive(Clone, Debug, PartialEq)]
pub struct Listed { pub told: Told, pub leads: Leads,
    /// For how long it has been like this.
    pub since: String }

/// Everything the overview shows. Each limit comes with the words for its reset time.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct All { pub limits: Vec<(Entry, String)>, pub sessions: Vec<Listed> }

/// `others`: sessions that are open without having told us anything. `linked`: Claude Code is connected.
pub fn overview(s: &Sessions, others: &[Running], linked: bool, all: &Settings, now: u64) -> All {
    let (secs, set) = (now / 1000, &all.claude);
    // The card stays short if the user wants that. Here is the place for everything.
    let full = Claude { limit: Limit::Both, doing: true, ..set.clone() };
    let resets = [s.usage.session, s.usage.week].into_iter().flatten().map(|w| starts_over(w.resets, secs, set.reset));
    let limits = numbers::entries(&used(&s.usage, secs), &full).into_iter().zip(resets).collect();
    let blocked = s.usage.blocked_until(secs).is_some();
    let line = |x: &Session, front: Front| Listed { since: if matches!(front, Front::Request(_)) || x.needs_user() || x.state == State::Ready { String::new() } else { span(now.saturating_sub(x.since) / 1000) }, told: told(s, x, front, &full, blocked), leads: Leads::Terminal(x.pid) };
    // Whoever waits comes first. The others keep their order, so that nobody has to look for them.
    let mut sessions: Vec<_> = s.requests().map(|(x, o)| line(x, Front::Request(o))).collect();
    let mut rest: Vec<_> = s.all().iter().filter(|x| s.requests().all(|(y, _)| y.id != x.id)).collect();
    rest.sort_by_key(|x| !x.needs_user());
    sessions.extend(rest.into_iter().map(|x| line(x, Front::State(&x.state))));
    let unknown = others.iter().filter(|o| s.pids().all(|p| p != o.pid));
    sessions.extend(unknown.map(|o| Listed { told: Told { name: o.name.clone(), line: "Open".into(), ..Default::default() }, leads: Leads::Terminal(o.pid), since: String::new() }));
    let note = |line: &str, leads| Listed { told: Told { line: line.into(), ..Default::default() }, leads, since: String::new() };
    if !linked { sessions.push(note("Connect Claude Code in the settings to see here what your sessions are doing", Leads::Settings)); }
    else if sessions.is_empty() { sessions.push(note("No session is open", Leads::Nowhere)); }
    All { limits, sessions }
}

fn starts_over(at: u64, now: u64, how: Reset) -> String {
    if at <= now { return String::new() }
    let time = clock(at, now);
    if how == Reset::Span { format!("starts over in {}", span(at - now)) } else if time.contains(' ') && !time.ends_with('M') { format!("starts over {time}") } else { format!("starts over at {time}") }
}

/// All sessions in one line, for example "3 working, 1 finished".
fn together(s: &Sessions, blocked: bool) -> String {
    let count = |f: fn(&State) -> bool| s.all().iter().filter(|x| f(&x.state)).count();
    let stopped = count(|s| matches!(s, State::Failed(_) | State::LimitStays));
    if blocked && stopped > 0 { return REACHED.into() }
    let all = [(count(|s| matches!(s, State::Working(_))), "working"), (stopped, "stopped"), (count(|s| matches!(s, State::Finished | State::Background(_))), "finished"), (count(|s| *s == State::Ready), "ready")];
    all.iter().filter(|a| a.0 > 0).map(|(n, what)| format!("{n} {what}")).collect::<Vec<_>>().join(", ")
}

fn wish(a: &Action) -> String {
    match a {
        Action::Command => "wants to run".into(),
        Action::Change => "wants to change".into(),
        Action::Read => "wants to read".into(),
        Action::Page => "wants to open".into(),
        Action::Search => "wants to search for".into(),
        Action::Tool(t) => format!("wants to use {t}"),
    }
}

/// Files inside the project are shown from there on.
fn detail(r: &Request, s: &Session) -> String {
    let path = matches!(r.action, Action::Change | Action::Read);
    match r.detail.strip_prefix(&s.folder) { Some(rest) if path && rest.starts_with(['/', '\\']) => rest[1..].into(), _ if r.detail.is_empty() => if path { "The whole project" } else { "Only the terminal shows the details" }.into(), _ => r.detail.clone() }
}

fn tell(state: &State, set: &Claude, blocked: bool) -> String {
    let limit = || if blocked { REACHED } else { "Slowed down by Claude, try again soon" }.into();
    match state {
        State::Ready => "Ready".into(),
        State::Working(what) if set.doing && !what.is_empty() => what.clone(),
        State::Working(_) => "Working".into(),
        State::Finished => "Finished".into(),
        State::Background(1) => "Finished, 1 task still running".into(),
        State::Background(n) => format!("Finished, {n} tasks still running"),
        State::Question(q) if q.is_empty() => "The terminal shows the question".into(),
        State::Question(q) => q.clone(),
        State::Needs => "Needs you in the terminal".into(),
        State::LimitOver => "The limit is over, press Enter to go on".into(),
        State::LimitStays => limit(),
        State::Failed(f) => match f {
            Failure::Limit => limit(),
            Failure::Server => "Claude's servers have a problem, try again soon".into(),
            Failure::SignedOut => "Signed out, sign in again with /login".into(),
            Failure::NotAllowed => "Your organisation does not allow this sign-in".into(),
            Failure::OnHold => "Your account is on hold".into(),
            Failure::Payment => "There is a problem with your payment".into(),
            Failure::Other => "Stopped with an error".into(),
        },
    }
}

/// The time as Windows writes it for this user, with the day if it is not today. In seconds since 1970.
pub fn clock(at: u64, now: u64) -> String {
    let (Some(t), Some(today)) = (usage::local(at), usage::local(now)) else { return String::new() };
    let time = time(&t);
    if (t.wMonth, t.wDay) == (today.wMonth, today.wDay) { time } else { format!("{} {time}", ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"][t.wDayOfWeek as usize % 7]) }
}

fn time(t: &SYSTEMTIME) -> String {
    let mut text = [0u16; 40];
    let n = unsafe { GetTimeFormatEx(PCWSTR::null(), TIME_NOSECONDS, Some(t), None, Some(&mut text)) };
    String::from_utf16_lossy(&text[..(n as usize).saturating_sub(1)])
}

fn span(secs: u64) -> String {
    let m = secs.div_ceil(60);
    match (m / 1440, m / 60 % 24, m % 60) {
        (0, 0, m) => format!("{m} min"),
        (0, h, 0) => format!("{h} h"),
        (0, h, m) => format!("{h} h {m} min"),
        (1, 0, _) => "1 day".into(),
        (1, h, _) => format!("1 day {h} h"),
        (d, ..) => format!("{d} days"),
    }
}

/// Every state there is, by name, made by the same code that reads the real reports. For the preview and for
/// the pictures.
pub fn samples(set: &Claude, now: u64) -> Vec<(&'static str, View)> {
    use claude::report::{Event, Report};
    use claude::usage::Window;
    let secs = now / 1000;
    let plan = |session, week| Usage { session: Some(Window::new(session, secs + 6300)), week: Some(Window::new(week, secs + 200_000)) };
    let report = |id: &str, folder: &str, event| Report { session: id.into(), pid: 1, at: now, folder: folder.into(), title: None, helper: false, event };
    let one = |usage: Usage, event: Option<Event>| {
        let mut s = Sessions::default();
        s.usage = usage;
        if let Some(e) = event { s.take(report("a", "C:\\code\\website", e)); }
        view(&s, &mut Attention::default(), set, now)
    };
    let run = |detail: &str, risk, whole| Event::Wants(Request { action: Action::Command, detail: detail.into(), whole, risk });
    let used = plan(62, 34);
    let mut all = vec![
        ("idle", one(used, None)),
        ("unknown", one(Usage::default(), None)),
        ("ready", one(used, Some(Event::Started))),
        ("working", one(used, Some(Event::Using("Runs the tests".into())))),
        ("finished", one(used, Some(Event::Finished { background: 0 }))),
        ("background", one(used, Some(Event::Finished { background: 2 }))),
        ("asks-plain", one(used, Some(run("cargo test --workspace", Risk::Plain, true)))),
        ("asks-risky", one(used, Some(run("git push origin main", Risk::Risky, true)))),
        ("asks-long", one(used, Some(run("Get-ChildItem -Recurse -Filter *.png | ForEach-Object { magick $_.FullName -resize 50% (Join-Path out $_.Name) }", Risk::Plain, true)))),
        ("asks-cut", one(used, Some(run("node -e \"…", Risk::Unknown, false)))),
        ("asks-change", one(used, Some(Event::Wants(Request { action: Action::Change, detail: "C:\\code\\website\\src\\main.ts".into(), whole: true, risk: Risk::Plain })))),
        ("question", one(used, Some(Event::Question("Which database should the login use?".into())))),
        ("needs", one(used, Some(Event::Needs))),
        ("tight", one(plan(86, 91), Some(Event::Working))),
        ("limit", one(plan(100, 91), Some(Event::Failed(Failure::Limit)))),
        ("limit-idle", one(plan(100, 91), None)),
        ("slowed", one(used, Some(Event::Failed(Failure::Limit)))),
        ("week-tight", one(plan(18, 94), Some(Event::Working))),
        ("limit-over", one(plan(0, 91), Some(Event::LimitOver))),
        ("limit-stays", one(plan(100, 91), Some(Event::LimitStays))),
    ];
    for (name, f) in [("server", Failure::Server), ("signed-out", Failure::SignedOut), ("not-allowed", Failure::NotAllowed), ("on-hold", Failure::OnHold), ("payment", Failure::Payment), ("error", Failure::Other)] { all.push((name, one(used, Some(Event::Failed(f))))); }
    let mut many = Sessions::default();
    many.usage = used;
    for (id, folder, e) in [("a", "C:\\code\\website", Event::Working), ("b", "C:\\code\\api", run("npm test", Risk::Plain, true)), ("c", "C:\\code\\api", Event::Question("Keep the old route?".into()))] { many.take(report(id, folder, e)); }
    all.push(("several-ask", view(&many, &mut Attention::default(), set, now)));
    let mut many = Sessions::default();
    many.usage = used;
    for (id, folder, e) in [("a", "C:\\code\\website", Event::Working), ("b", "C:\\code\\api", Event::Working), ("c", "C:\\code\\docs", Event::Working), ("d", "C:\\code\\shop", Event::Finished { background: 0 })] { many.take(report(id, folder, e)); }
    all.push(("several", view(&many, &mut Attention::default(), set, now)));
    // The plan changes while no session is open.
    for (name, before, after) in [("plan-tight", 62, 86), ("plan-reached", 86, 100), ("plan-reset", 100, 0)] {
        let (mut s, mut mind) = (Sessions::default(), Attention::default());
        s.usage = plan(before, 34);
        view(&s, &mut mind, set, now - 1);
        s.usage = plan(after, 34);
        all.push((name, view(&s, &mut mind, set, now)));
    }
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: u64 = 1_800_000_000_000;

    fn get(name: &str, set: &Claude) -> View { samples(set, NOW).into_iter().find(|s| s.0 == name).unwrap().1 }

    #[test]
    fn every_state_says_something() {
        for (name, v) in samples(&Claude::default(), NOW) { assert!(!v.title.is_empty() && !v.line.is_empty(), "{name}"); }
    }

    #[test]
    fn only_what_needs_the_user_comes_to_the_front() {
        let front: Vec<_> = samples(&Claude::default(), NOW).into_iter().filter(|(_, v)| v.front.is_some()).map(|s| s.0).collect();
        assert_eq!(front, ["asks-plain", "asks-risky", "asks-long", "asks-cut", "asks-change", "question", "needs", "limit-over", "signed-out", "not-allowed", "on-hold", "payment", "several-ask"]);
    }

    #[test]
    fn requests() {
        let c = Claude::default();
        let v = get("asks-plain", &c);
        assert_eq!((v.title.as_str(), v.note.as_str(), v.line.as_str(), v.ask.unwrap().hold), ("website", "wants to run", "cargo test --workspace", false));
        assert!(get("asks-risky", &Claude { unknown: Unknown::Click, ..c.clone() }).ask.unwrap().hold, "risky ones are always held");
        assert!(get("asks-cut", &c).ask.unwrap().hold && !get("asks-cut", &Claude { unknown: Unknown::Click, ..c.clone() }).ask.unwrap().hold);
        assert_eq!(get("asks-change", &c).line, "src\\main.ts", "inside the project the path starts there");
    }

    #[test]
    fn several_sessions_are_told_together_until_one_needs_the_user() {
        let c = Claude::default();
        let v = get("several", &c);
        assert_eq!((v.title.as_str(), v.line.as_str()), ("4 sessions", "3 working, 1 finished"));
        let v = get("several-ask", &c);
        assert_eq!((v.title.as_str(), v.note.as_str(), v.line.as_str()), ("api", "wants to run, 1 of 2", "npm test"));
    }

    #[test]
    fn the_overview_lists_everyone_and_whoever_waits_comes_first() {
        use claude::report::{Event, Report};
        let mut s = Sessions::default();
        let run = Request { action: Action::Command, detail: "npm test".into(), whole: true, risk: Risk::Plain };
        for (n, id, e) in [(1, "a", Event::Working), (2, "b", Event::Finished { background: 0 }), (3, "c", Event::Question("Which one?".into())), (4, "d", Event::Wants(run))] {
            s.take(Report { session: id.into(), pid: n, at: NOW - 130_000, folder: format!("C:\\code\\{id}"), title: None, helper: false, event: e });
        }
        let others = [Running { pid: 2, name: "known".into() }, Running { pid: 9, name: "older".into() }];
        let list = |linked| overview(&s, &others, linked, &Settings::default(), NOW).sessions;
        let names: Vec<_> = list(true).iter().map(|l| (l.told.name.clone(), l.leads, l.since.clone())).collect();
        assert_eq!(names, [("d".into(), Leads::Terminal(4), "".into()), ("c".into(), Leads::Terminal(3), "".into()), ("a".into(), Leads::Terminal(1), "3 min".into()), ("b".into(), Leads::Terminal(2), "3 min".into()), ("older".into(), Leads::Terminal(9), "".into())]);
        assert_eq!(list(false).last().unwrap().leads, Leads::Settings);
        assert_eq!(overview(&Sessions::default(), &[], true, &Settings::default(), NOW).sessions[0].leads, Leads::Nowhere);
    }

    /// The logo stays unless the user has to do something.
    #[test]
    fn only_what_needs_the_user_has_an_icon() {
        let c = Claude::default();
        for (name, sign, waits) in [
            ("working", None, false), ("idle", None, false), ("ready", None, false), ("several", None, false), ("asks-plain", None, false),
            ("question", Some(Moment::Question), true), ("needs", Some(Moment::Question), true), ("signed-out", Some(Moment::Account), true), ("payment", Some(Moment::Account), true),
            ("limit-over", Some(Moment::Question), true), ("finished", None, false), ("error", None, false), ("limit", None, false), ("limit-idle", None, false),
            ("tight", None, false), ("plan-tight", None, false), ("plan-reached", None, false), ("plan-reset", None, false),
        ] {
            let v = get(name, &c);
            assert_eq!((v.sign(), v.waits), (sign, waits), "{name}");
        }
    }

    /// "Rate limit" can also be a short brake. Only at 100% is it the plan's limit.
    #[test]
    fn a_limit_is_only_claimed_when_it_is_one() {
        assert_eq!(get("limit", &Claude::default()).line, REACHED);
        assert!(get("slowed", &Claude::default()).line.starts_with("Slowed down"));
        assert_eq!(get("limit-idle", &Claude::default()).line, REACHED);
        assert_eq!(get("plan-tight", &Claude::default()).line, TIGHT);
        assert_eq!(get("plan-tight", &Claude { tight: 0, ..Default::default() }).line, "Plan usage");
    }

    #[test]
    fn spans() {
        for (secs, words) in [(30, "1 min"), (3600, "1 h"), (6000, "1 h 40 min"), (86_400, "1 day"), (100_000, "1 day 3 h"), (200_000, "2 days")] { assert_eq!(span(secs), words); }
    }

    #[test]
    fn nothing_is_shown_that_the_user_switched_off() {
        assert_eq!(get("working", &Claude { doing: false, ..Default::default() }).line, "Working");
    }
}
