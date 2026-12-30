//! All running sessions, and which one needs the user most. Plain logic: the time always comes from outside.
use crate::report::*;
use crate::usage::Usage;

#[derive(Clone, Debug, PartialEq)]
pub enum State {
    /// Started or stopped by the user. Nothing to do.
    Ready,
    /// With what it is doing, if Claude said so.
    Working(String),
    Finished,
    /// Finished its turn as well, but this many things still run in the background. They may run for hours, like a server.
    Background(usize),
    /// Asks something in the terminal. The question, if we know it.
    Question(String),
    /// Waits for something in the terminal that we know nothing more about.
    Needs,
    Failed(Failure),
    LimitOver,
    LimitStays,
}

#[derive(Clone, Debug)]
pub struct Session {
    pub id: String,
    pub pid: u32,
    pub folder: String,
    title: Option<String>,
    pub state: State,
    /// Since when it is in this state, in milliseconds since 1970.
    pub since: u64,
    /// The newest report that counted.
    newest: u64,
    /// The question in the terminal comes from a helper, so it is over when the helper goes on.
    helper_asks: bool,
}

/// A request that waits for Allow or Deny. One session can have several, because its helpers ask as well.
#[derive(Clone, Debug, PartialEq)]
pub struct Open { pub id: u64, pub session: String, pub request: Request, pub since: u64 }

/// What the card shows in front.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Front<'a> { Request(&'a Open), State(&'a State) }

#[derive(Default)]
pub struct Sessions {
    list: Vec<Session>,
    open: Vec<Open>,
    /// All sessions share one plan.
    pub usage: Usage,
    next: u64,
}

impl Sessions {
    /// Takes in a report. Returns the number of the request if it has to be answered.
    pub fn take(&mut self, r: Report) -> Option<u64> {
        if r.event == Event::Ended { self.end(|s| s.id == r.session); return None }
        // After /clear or /resume the same window goes on as another session.
        if r.event == Event::Started { self.end(|s| s.pid == r.pid && s.id != r.session); }
        let i = self.list.iter().position(|s| s.id == r.session).unwrap_or_else(|| {
            self.list.push(Session { id: r.session.clone(), pid: r.pid, folder: r.folder.clone(), title: None, state: State::Ready, since: r.at, newest: 0, helper_asks: false });
            self.list.len() - 1
        });
        let s = &mut self.list[i];
        s.pid = r.pid;
        if r.title.is_some() { s.title = r.title; }
        if let Event::Wants(request) = r.event {
            self.next += 1;
            self.open.push(Open { id: self.next, session: r.session, request, since: r.at });
            return Some(self.next)
        }
        if let Event::Plan(new) = r.event { self.usage.renew(new); return None }
        if r.at < s.newest { return None }
        // Helpers work inside their session; only their requests and questions matter.
        let asks = matches!(r.event, Event::Question(_) | Event::Needs);
        if r.helper && !asks && !s.helper_asks { return None }
        // The same question, reported a second time after six seconds.
        if r.event == Event::Needs && (matches!(s.state, State::Question(_)) || self.open.iter().any(|o| o.session == s.id)) { return None }
        let state = match r.event {
            Event::Started | Event::Interrupted => State::Ready,
            Event::Working => match &s.state { w @ State::Working(_) => w.clone(), _ => State::Working(String::new()) },
            Event::Using(what) => State::Working(what),
            Event::Question(q) => State::Question(q),
            Event::Needs => State::Needs,
            Event::Finished { background: 0 } => State::Finished,
            Event::Finished { background } => State::Background(background),
            Event::Failed(f) => State::Failed(f),
            Event::LimitOver => State::LimitOver,
            Event::LimitStays => State::LimitStays,
            Event::Wants(_) | Event::Plan(_) | Event::Ended => return None,
        };
        // Its turn is over, so nothing it asked before still counts.
        if matches!(state, State::Ready | State::Finished | State::Failed(_)) { self.open.retain(|o| o.session != s.id || o.since > r.at); }
        s.newest = r.at;
        s.helper_asks = r.helper && asks;
        // Every end of a turn is a new one. After a background task Claude may go on and finish again without a word in between.
        let ends = matches!(state, State::Finished | State::Background(_));
        if ends || std::mem::discriminant(&state) != std::mem::discriminant(&s.state) { s.since = r.at; }
        s.state = state;
        None
    }

    /// Somebody works, or waits for the user.
    pub fn busy(&self) -> bool { !self.open.is_empty() || self.list.iter().any(|s| s.needs_user() || matches!(s.state, State::Working(_))) }

    pub fn is_open(&self, id: u64) -> bool { self.open.iter().any(|o| o.id == id) }

    /// The request was answered, here or in the terminal, or Claude Code gave up on it.
    pub fn close(&mut self, id: u64) { self.open.retain(|o| o.id != id); }

    /// The Claude Code process is gone, with or without saying goodbye.
    pub fn gone(&mut self, pid: u32) { self.end(|s| s.pid == pid); }

    fn end(&mut self, which: impl Fn(&Session) -> bool) {
        self.open.retain(|o| !self.list.iter().any(|s| s.id == o.session && which(s)));
        self.list.retain(|s| !which(s));
    }

    /// The session to show and what it needs. The one that has been waiting longest stays in front until it is
    /// answered: a new request must never slide under the mouse just before a click.
    pub fn front(&self) -> Option<(&Session, Front<'_>)> {
        let request = self.open.first().and_then(|o| Some((o.since, self.get(&o.session)?, Front::Request(o))));
        let state = self.list.iter().filter(|s| s.needs_user()).min_by_key(|s| s.since).map(|s| (s.since, s, Front::State(&s.state)));
        let waiting = request.into_iter().chain(state).min_by_key(|(since, ..)| *since).map(|(_, s, f)| (s, f));
        // Nobody waits: the most telling state, and among equals the newest.
        waiting.or_else(|| self.list.iter().max_by_key(|s| (s.weight(), s.since)).map(|s| (s, Front::State(&s.state))))
    }

    /// How many sessions wait for the user, and how many there are.
    pub fn count(&self) -> (usize, usize) {
        (self.list.iter().filter(|s| s.needs_user() || self.open.iter().any(|o| o.session == s.id)).count(), self.list.len())
    }

    pub fn all(&self) -> &[Session] { &self.list }
    /// Everything that waits for Allow or Deny, and whose it is. The oldest first.
    pub fn requests(&self) -> impl Iterator<Item = (&Session, &Open)> { self.open.iter().filter_map(|o| Some((self.get(&o.session)?, o))) }
    pub fn pids(&self) -> impl Iterator<Item = u32> { self.list.iter().map(|s| s.pid) }
    fn get(&self, id: &str) -> Option<&Session> { self.list.iter().find(|s| s.id == id) }

    /// What to call a session: its own name, or its folder. Sessions with the same name get a number, oldest first.
    pub fn name(&self, s: &Session) -> String {
        let same: Vec<_> = self.list.iter().filter(|o| o.plain_name() == s.plain_name()).collect();
        match same.iter().position(|o| o.id == s.id) { Some(n) if n > 0 => format!("{} {}", s.plain_name(), n + 1), _ => s.plain_name().into() }
    }
}

impl Session {
    /// It cannot go on without the user.
    pub fn needs_user(&self) -> bool {
        matches!(self.state, State::Question(_) | State::Needs | State::LimitOver | State::Failed(Failure::SignedOut | Failure::NotAllowed | Failure::OnHold | Failure::Payment))
    }

    fn weight(&self) -> u8 {
        match self.state { State::Failed(_) | State::LimitStays => 4, State::Working(_) => 3, State::Background(_) => 2, State::Finished => 1, _ => 0 }
    }

    fn plain_name(&self) -> &str {
        self.title.as_deref().unwrap_or_else(|| self.folder.trim_end_matches(['/', '\\']).rsplit(['/', '\\']).next().filter(|n| !n.is_empty()).unwrap_or("Claude"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::risk::Risk;

    fn report(session: &str, at: u64, event: Event) -> Report {
        Report { session: session.into(), pid: session.bytes().map(u32::from).sum(), at, folder: format!(r"C:\code\{session}"), title: None, helper: false, event }
    }
    fn wants(what: &str) -> Event { Event::Wants(Request { action: Action::Command, detail: what.into(), whole: true, risk: Risk::Plain }) }
    fn many(list: &[(&str, u64, Event)]) -> Sessions { let mut s = Sessions::default(); for (id, at, e) in list { s.take(report(id, *at, e.clone())); } s }
    fn shown(s: &Sessions) -> String {
        match s.front() { None => "nothing".into(), Some((s, Front::Request(o))) => format!("{} wants {}", s.id, o.request.detail), Some((s, Front::State(t))) => format!("{} {t:?}", s.id) }
    }

    #[test]
    fn whoever_waits_longest_stays_in_front() {
        let mut s = many(&[("a", 1, Event::Working), ("b", 2, wants("one")), ("c", 3, Event::Question("which".into())), ("a", 4, wants("two"))]);
        assert_eq!((shown(&s).as_str(), s.count()), ("b wants one", (3, 3)));
        s.close(1);
        assert_eq!(shown(&s), r#"c Question("which")"#);
        s.take(report("c", 5, Event::Working));
        assert_eq!((shown(&s).as_str(), s.count()), ("a wants two", (1, 3)));
        s.close(2);
        assert_eq!(s.count(), (0, 3));
    }

    #[test]
    fn helpers_are_not_sessions_but_may_ask() {
        let mut s = many(&[("a", 1, Event::Working)]);
        for (at, e) in [(2, wants("x")), (3, Event::Using("its own thing".into())), (4, wants("y"))] { s.take(Report { helper: true, ..report("a", at, e) }); }
        assert_eq!((shown(&s).as_str(), s.count()), ("a wants x", (1, 1)));
        assert_eq!(s.all()[0].state, State::Working(String::new()));
    }

    #[test]
    fn a_question_of_a_helper_ends_with_the_helper_going_on() {
        let mut s = many(&[("a", 1, Event::Working)]);
        let mut helper = |at, e| { s.take(Report { helper: true, ..report("a", at, e) }); shown(&s) };
        assert_eq!(helper(2, Event::Needs), "a Needs");
        assert_eq!(helper(3, Event::Working), r#"a Working("")"#);
    }

    #[test]
    fn a_stopped_turn_takes_its_requests_with_it() {
        let mut s = many(&[("a", 1, wants("old")), ("a", 5, wants("new"))]);
        s.take(report("a", 3, Event::Interrupted));
        assert_eq!((shown(&s).as_str(), s.is_open(1), s.is_open(2)), ("a wants new", false, true));
    }

    #[test]
    fn late_reports_change_nothing() {
        let mut s = many(&[("a", 1, Event::Working), ("a", 9, Event::Finished { background: 0 })]);
        s.take(report("a", 8, Event::Working));
        assert_eq!(shown(&s), "a Finished");
    }

    #[test]
    fn the_same_question_counts_once() {
        let mut s = many(&[("a", 1, wants("x")), ("a", 7, Event::Needs)]);
        s.close(1);
        assert_eq!(shown(&s), "a Ready");
        s.take(report("a", 8, Event::Needs));
        assert_eq!(shown(&s), "a Needs");
    }

    #[test]
    fn a_closed_terminal_takes_everything_with_it() {
        let mut s = many(&[("a", 1, wants("x")), ("b", 2, Event::Working)]);
        s.gone(97);
        assert_eq!((shown(&s).as_str(), s.count()), (r#"b Working("")"#, (0, 1)));
        s.take(report("b", 3, Event::Ended));
        assert_eq!(shown(&s), "nothing");
    }

    #[test]
    fn clear_goes_on_as_another_session_in_the_same_window() {
        let mut s = many(&[("a", 1, Event::Working)]);
        s.take(Report { pid: 97, ..report("z", 2, Event::Started) });
        assert_eq!((shown(&s).as_str(), s.count()), ("z Ready", (0, 1)));
    }

    #[test]
    fn names_stay_apart() {
        let mut s = many(&[("a", 1, Event::Working)]);
        for id in ["b", "c"] { s.take(Report { folder: "C:/code/a/".into(), ..report(id, 2, Event::Working) }); }
        s.take(Report { title: Some("Fix the login".into()), ..report("c", 3, Event::Working) });
        assert_eq!(s.all().iter().map(|x| s.name(x)).collect::<Vec<_>>(), ["a", "a 2", "Fix the login"]);
    }

    #[test]
    fn every_end_of_a_turn_is_a_new_one() {
        let mut s = many(&[("a", 1, Event::Finished { background: 2 })]);
        assert!(!s.busy(), "its turn is over");
        for (at, background) in [(5, 2), (9, 1), (12, 0), (15, 0)] { s.take(report("a", at, Event::Finished { background })); assert_eq!(s.all()[0].since, at); }
    }

    #[test]
    fn background_work_is_not_done() {
        let s = many(&[("a", 1, Event::Finished { background: 2 }), ("b", 2, Event::Finished { background: 0 })]);
        assert_eq!(shown(&s), "a Background(2)");
    }
}
