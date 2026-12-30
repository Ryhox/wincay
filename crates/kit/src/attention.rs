//! Decides which state of Claude matters right now, and how the user wants to hear of it: the card comes to the
//! front, for good or for a moment, only its edge sticks out, or nothing happens. Plain logic: the time always
//! comes from outside.
use crate::settings::{Claude, Moment, Show};
use claude::report::Failure;
use claude::sessions::{Front, Session, Sessions, State};
use claude::usage::Usage;
use std::cmp::Reverse;

/// One thing that is the case, or that has happened.
#[derive(Clone, Copy, Debug)]
struct Now<'a> { moment: Moment, since: u64, who: Option<(&'a Session, Front<'a>)> }

/// What the card has to do.
pub struct Pick<'a> {
    /// The session to show and what it does.
    pub who: Option<(&'a Session, Front<'a>)>,
    /// This about the plan is what the card is about, not a session.
    pub plan: Option<Moment>,
    /// The card belongs in front, because of this.
    pub front: Option<Moment>,
    /// News that has just come and belongs in front for a moment: when it happened, which also tells it from other news.
    pub brief: Option<u64>,
    /// What the edge tells while the card is behind another one.
    pub edge: Option<Moment>,
}

/// For how long the card itself says that a limit has started over.
const NEWS_MS: u64 = 10 * 60_000;
/// Older news does not come up any more, for example after a game.
const BRIEF_MS: u64 = 10_000;

/// How full a limit is.
#[derive(Clone, Copy, Debug, PartialEq, PartialOrd)]
enum Level { Fine, Tight, Reached }

/// Remembers what the user has already seen, and what the plan was like before. All times in milliseconds.
#[derive(Default)]
pub struct Attention {
    /// Everything that happened before this is old news.
    seen: u64,
    /// Whoever was already waiting or working then has been put aside by the user.
    aside: u64,
    /// The user put the Claude card in front and has not left it since.
    looks: bool,
    levels: [Option<Level>; 2],
    plan: Option<(Moment, u64)>,
    /// Since when no session is open. 0: one is.
    empty: u64,
}

impl Attention {
    /// The user put the Claude card in front.
    pub fn taken(&mut self) { (self.aside, self.looks) = (0, true); }
    /// The user put another card in front of it.
    pub fn put_aside(&mut self, now: u64) { (self.aside, self.seen, self.looks) = (now, now, false); }
    /// Another card came in front by itself, for example because music was started. What the user has looked at until
    /// then is no news any more.
    pub fn left(&mut self, now: u64) { if std::mem::take(&mut self.looks) { self.seen = now; } }
    /// The user looked at the news.
    pub fn read(&mut self, now: u64) { self.seen = now; }

    pub fn pick<'a>(&mut self, s: &'a Sessions, set: &Claude, now: u64) -> Pick<'a> {
        self.notice(&s.usage, set.tight, now);
        self.empty = match (s.all().is_empty(), self.empty) { (false, _) => 0, (true, 0) => now, (true, e) => e };
        let all = self.all(s);
        let fresh = |n: &Now| n.since > if n.moment.lasts() { self.aside } else { self.seen };
        let show = |n: &Now| set.when.get(n.moment);
        // Whoever waits longest stays, so that nothing slides under the mouse just before a click.
        let first = |n: &&Now| if n.moment.waits() { (0, n.since, Reverse(0)) } else { (1, 0, Reverse(n.since)) };
        let front = || all.iter().filter(|n| show(n) == Show::Front && fresh(n));
        let calls = front().filter(|n| n.moment.waits() || !n.moment.lasts()).min_by_key(first);
        let brief = all.iter().filter(|n| show(n) == Show::Brief && fresh(n) && now.saturating_sub(n.since) < BRIEF_MS).max_by_key(|n| n.since);
        let news = all.iter().filter(|n| matches!(show(n), Show::Edge | Show::Brief) && fresh(n) && !n.moment.lasts() && n.who.is_some()).max_by_key(|n| n.since);
        let usual = s.front();
        let waiting = usual.as_ref().is_some_and(|(s, f)| matches!(f, Front::Request(_)) || s.needs_user());
        // Only while nobody works, because then the card is about the work.
        let quiet = news.is_none() && usual.as_ref().is_none_or(|(x, _)| x.state == State::Ready);
        let started = self.plan.filter(|(m, at)| *m == Moment::Reset && quiet && now.saturating_sub(*at) < NEWS_MS).map(|p| p.0);
        let (who, plan) = match calls {
            Some(n) if n.who.is_none() => (usual, Some(n.moment)),
            Some(n) => (n.who, None),
            None if waiting => (usual, None),
            None if brief.is_some_and(|n| n.who.is_none()) => (usual, brief.map(|n| n.moment)),
            None => (news.map_or(usual, |n| n.who), started),
        };
        // Put aside, it still says that somebody is waiting or working.
        let told = |n: &&Now| match show(n) { Show::Edge | Show::Brief => fresh(n) || n.moment.lasts(), Show::Front => !fresh(n) && n.moment.lasts() && n.moment != Moment::Idle, Show::Behind => false };
        let edge = all.iter().filter(told).max_by_key(|n| (match n.moment { Moment::Idle => 0, Moment::Working => 1, m if m.waits() => 3, _ => 2 }, n.since)).map(|n| n.moment);
        Pick { who, plan, front: front().min_by_key(first).map(|n| n.moment), brief: brief.map(|n| n.since), edge }
    }

    fn all<'a>(&self, s: &'a Sessions) -> Vec<Now<'a>> {
        let mut all: Vec<_> = s.requests().map(|(of, o)| Now { moment: Moment::Command, since: o.since, who: Some((of, Front::Request(o))) }).collect();
        let asks = all.len();
        all.extend(s.all().iter().filter_map(|x| Some(Now { moment: moment(&x.state, s.usage.blocked_until(x.since / 1000).is_some())?, since: x.since, who: Some((x, Front::State(&x.state))) })));
        all.extend(self.plan.map(|(moment, since)| Now { moment, since, who: None }));
        // Only if nobody does anything at all.
        let ready = s.all().iter().all(|x| x.state == State::Ready);
        if ready && asks == 0 { all.push(Now { moment: Moment::Idle, since: s.all().iter().map(|x| x.since).max().unwrap_or(self.empty), who: s.front() }); }
        all
    }

    /// The first numbers after the start are not news.
    fn notice(&mut self, u: &Usage, tight: u8, now: u64) {
        for (w, was) in [u.session, u.week].into_iter().zip(&mut self.levels) {
            let Some(w) = w else { continue };
            let is = match w.percent(now / 1000) { 100.. => Level::Reached, n if tight > 0 && n >= tight => Level::Tight, _ => Level::Fine };
            let Some(was) = was.replace(is) else { continue };
            let what = match is { Level::Reached if was < is => Moment::Reached, Level::Tight if was < is => Moment::Tight, Level::Fine if was > is => Moment::Reset, _ => continue };
            self.plan = Some((what, now));
        }
    }
}

/// None: the state is told by something else.
pub fn moment(s: &State, blocked: bool) -> Option<Moment> {
    Some(match s {
        State::Ready => return None,
        State::Working(_) => Moment::Working,
        // Its answer is there, whatever still runs in the background.
        State::Finished | State::Background(_) => Moment::Finished,
        // After the limit is over Claude Code waits for Enter.
        State::Question(_) | State::Needs | State::LimitOver => Moment::Question,
        State::Failed(Failure::SignedOut | Failure::NotAllowed | Failure::OnHold | Failure::Payment) => Moment::Account,
        State::LimitStays => Moment::Reached,
        State::Failed(Failure::Limit) if blocked => Moment::Reached,
        State::Failed(_) => Moment::Failed,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::When;
    use claude::report::{Action, Event, Report, Request};
    use claude::risk::Risk;
    use claude::usage::Window;

    fn put(s: &mut Sessions, id: &str, at: u64, event: Event) { s.take(Report { session: id.into(), pid: id.as_bytes()[0] as u32, at, folder: id.into(), title: None, helper: false, event }); }
    fn asks() -> Event { Event::Wants(Request { action: Action::Command, detail: "x".into(), whole: true, risk: Risk::Plain }) }
    const DONE: Event = Event::Finished { background: 0 };
    /// Which session is shown, whether the card belongs in front, and the edge.
    fn look(w: &mut Attention, s: &Sessions, when: When, now: u64) -> (String, bool, Option<Moment>) {
        let p = w.pick(s, &Claude { when, ..Default::default() }, now);
        (p.plan.map(|m| format!("{m:?}")).or(p.who.map(|w| w.0.id.clone())).unwrap_or_default(), p.front.is_some(), p.edge)
    }

    #[test]
    fn by_default_only_what_needs_the_user_comes_to_the_front() {
        let (mut w, mut s, d) = (Attention::default(), Sessions::default(), When::default());
        assert_eq!(look(&mut w, &s, d, 1), ("".into(), false, None));
        put(&mut s, "a", 2, Event::Working);
        assert_eq!(look(&mut w, &s, d, 2), ("a".into(), false, None));
        put(&mut s, "b", 3, asks());
        assert_eq!(look(&mut w, &s, d, 3), ("b".into(), true, None));
        s.close(1);
        put(&mut s, "b", 4, DONE);
        assert_eq!(look(&mut w, &s, d, 4), ("b".into(), false, Some(Moment::Finished)), "the edge and the card tell the same");
        w.put_aside(5);
        assert_eq!(look(&mut w, &s, d, 5), ("a".into(), false, None), "seen");
    }

    #[test]
    fn finished_is_news_also_while_a_task_still_runs() {
        let (mut w, mut s, d) = (Attention::default(), Sessions::default(), When::default());
        put(&mut s, "a", 1, Event::Working);
        put(&mut s, "a", 2, Event::Finished { background: 1 });
        assert_eq!(look(&mut w, &s, d, 2).2, Some(Moment::Finished));
        w.read(3);
        assert_eq!(look(&mut w, &s, d, 3).2, None, "seen");
        put(&mut s, "a", 4, DONE);
        assert_eq!(look(&mut w, &s, d, 4).2, Some(Moment::Finished), "the task is done, and Claude has said something about it");
    }

    #[test]
    fn put_aside_it_stays_behind_until_something_new_comes() {
        let (mut w, mut s, d) = (Attention::default(), Sessions::default(), When::default());
        put(&mut s, "a", 1, asks());
        assert!(look(&mut w, &s, d, 1).1);
        w.put_aside(2);
        assert_eq!(look(&mut w, &s, d, 2), ("a".into(), false, Some(Moment::Command)), "it still waits, and says so");
        put(&mut s, "b", 3, asks());
        assert_eq!(look(&mut w, &s, d, 3), ("b".into(), true, Some(Moment::Command)));
        w.taken();
        assert_eq!(look(&mut w, &s, d, 4).0, "a", "taken back by hand, whoever waits longest is first again");
    }

    #[test]
    fn every_state_can_come_to_the_front_or_only_tell() {
        for (event, m) in [(asks(), Moment::Command), (Event::Needs, Moment::Question), (Event::Failed(Failure::Payment), Moment::Account), (DONE, Moment::Finished), (Event::Failed(Failure::Other), Moment::Failed), (Event::Working, Moment::Working), (Event::Started, Moment::Idle)] {
            let mut s = Sessions::default();
            put(&mut s, "a", 5, event);
            for (show, want) in [(Show::Front, (true, None)), (Show::Brief, (false, Some(m))), (Show::Edge, (false, Some(m))), (Show::Behind, (false, None))] {
                let when = When { command: show, question: show, account: show, finished: show, failed: show, tight: show, reached: show, reset: show, working: show, idle: show };
                let (who, front, edge) = look(&mut Attention::default(), &s, when, 6);
                assert_eq!((who.as_str(), front, edge), ("a", want.0, want.1), "{m:?} {show:?}");
            }
        }
    }

    #[test]
    fn news_comes_up_for_a_moment_and_only_while_it_is_new() {
        let when = When { finished: Show::Brief, tight: Show::Brief, ..When::default() };
        let (mut w, mut s, c) = (Attention::default(), Sessions::default(), Claude { when, ..Claude::default() });
        put(&mut s, "a", 1000, DONE);
        assert_eq!(w.pick(&s, &c, 1000).brief, Some(1000));
        assert_eq!(w.pick(&s, &c, 1000 + BRIEF_MS).brief, None);
        put(&mut s, "b", 2000, DONE);
        assert_eq!(w.pick(&s, &c, 2000).brief, Some(2000), "the newest one");
        w.read(3000);
        let p = w.pick(&s, &c, 3000);
        assert_eq!((p.brief, p.edge), (None, None), "seen");
        s.usage.session = Some(Window::new(50, 100));
        w.pick(&s, &c, 4000);
        s.usage.session = Some(Window::new(85, 100));
        let p = w.pick(&s, &c, 5000);
        assert_eq!((p.brief, p.plan, p.edge), (Some(5000), Some(Moment::Tight), Some(Moment::Tight)), "the card says what it came up for");
    }

    #[test]
    fn what_was_looked_at_is_no_news_after_music_was_started() {
        let (mut w, mut s, c) = (Attention::default(), Sessions::default(), Claude::default());
        put(&mut s, "a", 1000, DONE);
        w.left(2000);
        assert_eq!(w.pick(&s, &c, 2000).edge, Some(Moment::Finished), "it was never looked at");
        w.taken();
        assert!(w.pick(&s, &c, 3000).who.is_some());
        w.left(4000);
        assert_eq!(w.pick(&s, &c, 4000).edge, None);
    }

    #[test]
    fn the_edge_stays_while_claude_works_but_news_are_told_once() {
        let when = When { working: Show::Edge, ..Default::default() };
        let (mut w, mut s) = (Attention::default(), Sessions::default());
        put(&mut s, "a", 1, Event::Working);
        w.put_aside(2);
        assert_eq!(look(&mut w, &s, when, 3).2, Some(Moment::Working));
        put(&mut s, "a", 4, DONE);
        assert_eq!(look(&mut w, &s, when, 4).2, Some(Moment::Finished));
        w.read(5);
        assert_eq!(look(&mut w, &s, when, 5).2, None);
    }

    #[test]
    fn the_plan_is_news_only_when_it_changes() {
        let when = When { tight: Show::Front, reached: Show::Front, reset: Show::Front, ..Default::default() };
        let (mut w, mut s) = (Attention::default(), Sessions::default());
        let mut at = |now: u64, percent: u8, w: &mut Attention| { s.usage.session = Some(Window::new(percent, 100)); look(w, &s, when, now * 1000).0 };
        assert_eq!(at(1, 85, &mut w), "", "it was already like that at the start");
        assert_eq!(at(2, 100, &mut w), "Reached");
        w.read(3000);
        assert_eq!(at(4, 100, &mut w), "");
        assert_eq!(at(101, 100, &mut w), "Reset", "by the clock alone, without new numbers");
        assert_eq!(at(102, 100, &mut w), "Reset");
    }
}
