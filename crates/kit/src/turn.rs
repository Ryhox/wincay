//! Decides which card is in front. First whoever cannot go on without the user, then a card that has come by itself, and
//! otherwise the card the user asked for last, by switching to it or by starting it. A card that has come by itself is only a
//! guest: the one the user asked for stays the same below it and comes back, after a while or as soon as the user does something
//! else. Nothing moves under the mouse. Plain logic: the time always comes from outside, in milliseconds.

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Which { Music, Claude, Timer, Downloads, Phone }
use Which::*;

impl Which {
    /// In the order in which they lie behind each other.
    pub const ALL: [Self; 5] = [Music, Claude, Timer, Downloads, Phone];
    /// The user starts and stops it themself. So starting it asks for its card, and once it has stopped there is
    /// little left to see. The plan usage is worth a look at any time.
    fn is_started(self) -> bool { matches!(self, Music | Timer) }
    /// The user can wipe it away, because it only shows something that will be over.
    pub fn can_go(self) -> bool { matches!(self, Timer | Downloads | Phone) }
    /// It is only there for a while. After that nobody waits for it.
    pub fn is_passing(self) -> bool { matches!(self, Downloads | Phone) }
}

/// After an answer the card stays, in case the next request follows.
const LINGER: u64 = 1200;
/// So long something stays in front that the user has been waiting for, unless they look at it.
pub const STAY: u64 = 10_000;
/// How long news stays in front, and how long the same card does not come up again after that.
const VISIT: u64 = 4000;
const QUIET: u64 = 30_000;
/// So long a card shows that something has begun. If a lot begins at once, only the first one does that.
const HELLO: u64 = 2000;
const HELLOS: u64 = 10_000;
/// Music that stops for less than this only goes on with the next song. Nobody has done anything then.
const GAP: u64 = 1000;
/// Stopped for this long, a card makes room for one that is busy. Shorter breaks change nothing.
const REST: u64 = 10 * 60_000;
/// After the mouse has left the card. And a mouse that lies still for longer than this is not about to click.
const AWAY: u64 = 600;
const STILL: u64 = 10_000;

/// What a card has to say right now.
#[derive(Clone, Copy, Default)]
struct Claim {
    /// It has something to show.
    there: bool,
    /// It only offers to start something. So it is never in front by itself if there is another card.
    spare: bool,
    /// Music plays, Claude works, or a timer counts.
    runs: bool,
    stopped: u64,
    /// It cannot go on without the user.
    calls: bool,
}

/// A card that has come by itself. `since`: when it was asked in, and then when it came to the front. `waits`: its time only
/// begins once it is in front, and stands still (`until` is `NEVER`) while somebody else is.
#[derive(Clone, Copy)]
struct Guest { who: Which, since: u64, until: u64, stays: u64, waits: bool }
const NEVER: u64 = u64::MAX;

#[derive(Clone)]
pub struct Turn {
    /// The card the user asked for last, and when.
    chosen: Which,
    since: u64,
    /// The one before it. It comes back once a timer has done its work, or the card is gone.
    before: Option<Which>,
    /// It has not had anything to show since then. Right after the start one card reports before the other.
    awaited: bool,
    claims: [Claim; Which::ALL.len()],
    /// It is in front only until then.
    linger: Option<(Which, u64)>,
    guest: Option<Guest>,
    /// The card whose news came up last has to wait until then with the next one.
    quiet: Option<(Which, u64)>,
    hello: u64,
    /// The newest news of every card so far, on the clock of whoever reports it.
    news: [u64; Which::ALL.len()],
    /// When the mouse moved on the card, and when it left it.
    mouse: Option<u64>,
    left: Option<u64>,
    /// The user is holding files over the cards, and only this one can take them.
    over: Option<Which>,
    /// Something belongs to the card in front and is open, so it has to stay.
    held: bool,
    /// Only the user changes the card, and starting something does not count.
    stays: bool,
}

impl Turn {
    pub fn new(stays: bool) -> Self { Self { chosen: Music, since: 0, before: None, awaited: true, claims: Default::default(), linger: None, guest: None, quiet: None, hello: 0, news: Default::default(), over: None, mouse: None, left: None, held: false, stays } }

    pub fn set_stays(&mut self, on: bool) { self.stays = on; }

    /// The card that belongs in front as long as nobody needs the user and there is no news.
    pub fn chosen(&self) -> Which { self.chosen }

    /// The user chose this card earlier, for example before a restart.
    pub fn remember(&mut self, w: Which, now: u64) { (self.chosen, self.since, self.before, self.awaited) = (w, now, None, true); }

    pub fn there(&mut self, w: Which, on: bool) { self.claims[w as usize].there = on; }

    /// Whatever ran there is over, and the card only offers to start something new.
    pub fn spare(&mut self, w: Which, on: bool, now: u64) {
        if std::mem::replace(&mut self.claims[w as usize].spare, on) == on || !on || self.chosen != w || self.stays { return }
        if let Some(b) = self.before.take() { (self.chosen, self.since) = (b, now); }
    }

    pub fn runs(&mut self, w: Which, on: bool, now: u64) {
        let c = &mut self.claims[w as usize];
        if std::mem::replace(&mut c.runs, on) == on { return }
        let stopped = c.stopped;
        if !on { c.stopped = now; }
        if !w.is_started() { return }
        // Stopped, by itself or by the user: the same as with the next song.
        if !on { return self.turns(now) }
        let pause = now - stopped.min(now);
        // A card that was chosen while it ran was chosen against it. Going on after a short break changes nothing about that,
        // but a card that only shows something for a while is never meant to stay.
        let new = stopped <= self.since || pause >= REST || self.chosen.is_passing() && pause >= GAP;
        if new && !self.stays { self.ask_for(w, now); }
        if pause >= GAP { self.dismiss(now); } else { self.turns(now); }
    }

    /// Another song has begun, by itself or because the user wants it. Nobody can tell, so whoever has just come is seen first.
    pub fn turns(&mut self, now: u64) { self.shorten(VISIT, now); }

    /// The user has done something else, so nothing comes up by itself any more, also not what still waits.
    fn dismiss(&mut self, now: u64) { self.shorten(0, now); self.guest = None; }

    /// A guest that is in front goes once it has been there for so long. One that nobody has seen yet still comes.
    fn shorten(&mut self, after: u64, now: u64) {
        let Some(g) = self.guest.as_mut().filter(|g| g.until > now && g.until < NEVER) else { return };
        g.until = g.until.min(now.max(g.since + after));
        if let Some((_, end)) = &mut self.quiet { *end = (*end).min(g.until + QUIET); }
    }

    /// Its time begins anew, because the user is looking at it.
    fn renew(&mut self, now: u64) { if let Some(g) = self.guest.as_mut().filter(|g| g.until > now && g.until < NEVER) { g.until = now + g.stays; } }

    pub fn calls(&mut self, w: Which, on: bool, now: u64) {
        let was = std::mem::replace(&mut self.claims[w as usize].calls, on);
        if on { self.linger = None; } else if was { self.linger = Some((w, now + LINGER)); }
    }

    /// Whether the user is holding something over the cards that is meant for this one. Nothing else matters meanwhile.
    pub fn over(&mut self, w: Which, on: bool, now: u64) {
        if on { self.over = Some(w); } else if self.over.take_if(|o| *o == w).is_some() { self.linger = Some((w, now + LINGER)); }
    }

    /// The user has put something there. They have not said anything about the other cards.
    pub fn given(&mut self, w: Which, now: u64) { self.invite(w, STAY, true, now); }

    /// `at` tells one news from another. What a card has to say shortly after its last visit waits until the user looks.
    pub fn news(&mut self, w: Which, at: u64, now: u64) {
        if at <= self.news[w as usize] { return }
        self.news[w as usize] = at;
        let waits = self.quiet.is_some_and(|(last, until)| last == w && now < until);
        if !waits && self.visits(w, now, VISIT) { self.quiet = Some((w, now + VISIT + QUIET)); }
    }

    /// Something has begun there. The card shows it for a moment and goes back.
    pub fn begins(&mut self, w: Which, at: u64, now: u64) {
        if at <= self.hello { return }
        let first = self.hello == 0 || at >= self.hello + HELLOS;
        self.hello = at;
        if first { self.visits(w, now, HELLO); }
    }

    /// Whether the card may come up: not while another one does, and not under the mouse.
    fn visits(&mut self, w: Which, now: u64, ms: u64) -> bool {
        let may = self.guest.is_none_or(|g| now >= g.until) && w != self.chosen && self.busy(now).is_none();
        if may { self.invite(w, ms, false, now); }
        may
    }

    fn invite(&mut self, who: Which, stays: u64, waits: bool, now: u64) { self.guest = Some(Guest { who, since: now, until: if waits { NEVER } else { now + stays }, stays, waits }); }

    /// Something the user has been waiting for is there. Its card comes at once, or as soon as the mouse is away. Where only
    /// they may change the card it is no more than news.
    pub fn came(&mut self, w: Which, at: u64, now: u64) {
        if self.stays { return self.news(w, at, now) }
        if at <= self.news[w as usize] { return }
        self.news[w as usize] = at;
        self.invite(w, STAY, true, now);
    }

    /// The user put this card in front by hand.
    pub fn choose(&mut self, w: Which, now: u64) {
        self.ask_for(w, now);
        self.dismiss(now);
        for other in Which::ALL { if other != w { self.claims[other as usize].calls = false; } }
    }

    fn ask_for(&mut self, w: Which, now: u64) {
        if w != self.chosen { self.before = Some(self.chosen); }
        (self.chosen, self.since, self.awaited, self.linger) = (w, now, false, None);
    }

    pub fn mouse_on(&mut self, now: u64) { self.mouse = Some(now); self.renew(now); }
    pub fn mouse_off(&mut self, now: u64) { if self.mouse.take().is_some() { self.left = Some(now); self.renew(now); } }
    pub fn hold(&mut self, on: bool, now: u64) {
        if std::mem::replace(&mut self.held, on) == on { return }
        // Its time stands still as long as something is open above it.
        if let Some(g) = self.guest.as_mut().filter(|g| g.until > now) { g.until = if on { NEVER } else { now + g.stays }; }
    }
    /// It needs the user and has not been put aside.
    pub fn is_calling(&self, w: Which) -> bool { self.claims[w as usize].calls }

    /// The user is busy with the card in front, until then unless something changes.
    fn busy(&self, now: u64) -> Option<u64> {
        if self.held { return Some(NEVER) }
        [self.mouse.map(|m| m + STILL), self.left.map(|l| l + AWAY)].into_iter().flatten().filter(|t| *t > now).max()
    }

    /// The card that belongs in front, and when to ask again if nothing else happens. `front`: the one that is there.
    pub fn pick(&mut self, front: Which, now: u64) -> (Which, Option<u64>) {
        let claims = self.claims;
        let is = |w: Which| claims[w as usize];
        let first = Which::ALL.into_iter().find(|w| is(*w).there && !is(*w).spare);
        let any = first.or(Which::ALL.into_iter().find(|w| is(*w).there));
        let works = Which::ALL.into_iter().find(|w| *w != self.chosen && is(*w).there && is(*w).runs);
        // The card that was asked for has nothing to show any more, or only something old.
        let mut rests = None;
        self.awaited &= !is(self.chosen).there;
        let before = self.before.filter(|b| is(*b).there && !is(*b).spare);
        let gone = !is(self.chosen).there && !self.awaited;
        if gone && self.chosen.is_passing() && let Some(b) = before { (self.chosen, self.since, self.before) = (b, now, None); }
        if !self.stays {
            let old = is(self.chosen).stopped.max(self.since) + REST;
            let idle = self.chosen.is_started() && !is(self.chosen).runs && !is(self.chosen).calls && works.is_some();
            if idle && now < old { rests = Some(old); }
            let new = if !is(self.chosen).there { before.or(first).filter(|_| !self.awaited) } else if idle && now >= old { works } else { None };
            if let Some(w) = new { (self.chosen, self.since) = (w, now); }
        }
        // Whoever has waited too long is no news any more.
        self.guest = self.guest.filter(|g| g.until > now && is(g.who).there && (g.until < NEVER || self.held || now < g.since + REST));
        let (linger, guest) = (self.linger.filter(|(w, until)| *until > now && is(*w).there), self.guest.map(|g| g.who));
        // Of two that need the user, the one that is already in front stays there.
        let calls = [front].into_iter().chain(Which::ALL).find(|w| is(*w).calls && is(*w).there);
        let over = self.over.filter(|w| is(*w).there);
        let wanted = over.or(calls).or(linger.map(|l| l.0)).or(guest).or(is(self.chosen).there.then_some(self.chosen)).or(any).unwrap_or(front);
        let free = self.busy(now).filter(|_| over.is_none() && wanted != front && is(front).there);
        let to = if free.is_some() { front } else { wanted };
        if let Some(g) = self.guest.as_mut().filter(|g| g.waits && !self.held) {
            if to != g.who || wanted != to { g.until = NEVER; } else if g.until == NEVER { (g.since, g.until) = (now, now + g.stays); }
        }
        let next = [linger.map(|l| l.1), self.guest.map(|g| g.until), rests, free].into_iter().flatten().filter(|t| *t < NEVER).min();
        (to, next)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MIN: u64 = 60_000;

    /// A stack with music and Claude, and what is in front of it.
    struct Test { turn: Turn, front: Which }

    impl Test {
        fn new(stays: bool, playing: bool) -> Self {
            let mut turn = Turn::new(stays);
            for w in [Music, Claude] { turn.there(w, true); }
            if playing { turn.runs(Music, true, 0); }
            Self { turn, front: Music }
        }
        fn at(&mut self, now: u64) -> Which { self.front = self.turn.pick(self.front, now).0; self.front }
        fn swipe(&mut self, to: Which, now: u64) { self.turn.choose(to, now); self.front = to; assert_eq!(self.at(now), to); }
        fn play(&mut self, on: bool, now: u64) -> Which { self.turn.runs(Music, on, now); self.at(now) }
    }

    /// The user has files in the hand and needs a place for them now, whatever else is going on.
    #[test]
    fn whoever_holds_files_over_the_cards_gets_the_phone() {
        let mut t = Test::new(false, true);
        t.turn.there(Phone, true);
        t.turn.mouse_on(1000);
        t.turn.calls(Claude, true, 1000);
        t.turn.over(Phone, true, 2000);
        assert_eq!(t.at(2000), Phone, "also under the mouse, and although Claude waits");
        t.turn.over(Phone, false, 3000);
        t.turn.calls(Claude, false, 3000);
        t.turn.mouse_off(3000);
        assert_eq!(t.at(6000), Music, "nothing was dropped, so everything is as before");
    }

    #[test]
    fn what_was_dropped_shows_for_a_while() {
        let mut t = Test::new(false, true);
        t.turn.there(Phone, true);
        t.turn.over(Phone, true, 1000);
        t.at(1000);
        t.turn.over(Phone, false, 2000);
        t.turn.given(Phone, 2000);
        t.at(2000);
        assert_eq!((t.at(1999 + STAY), t.at(2000 + STAY)), (Phone, Music));
    }

    #[test]
    fn a_request_is_not_put_aside_by_files() {
        let mut t = Test::new(false, true);
        t.turn.there(Phone, true);
        t.turn.calls(Claude, true, 1000);
        t.turn.over(Phone, true, 2000);
        t.at(2000);
        t.turn.over(Phone, false, 3000);
        t.turn.given(Phone, 3000);
        assert_eq!(t.at(3000), Claude);
    }

    #[test]
    fn starting_music_brings_it_back() {
        let mut t = Test::new(false, false);
        t.swipe(Claude, 1000);
        assert_eq!(t.at(50 * MIN), Claude, "it stays as long as nothing happens");
        assert_eq!(t.play(true, 51 * MIN), Music);
    }

    #[test]
    fn a_card_chosen_while_music_plays_stays() {
        let mut t = Test::new(false, true);
        t.swipe(Claude, 1000);
        assert_eq!(t.play(false, MIN), Claude);
        assert_eq!(t.play(true, MIN + 500), Claude, "the next song, or a short break");
        assert_eq!(t.play(false, 100 * MIN), Claude);
        assert_eq!(t.play(true, 111 * MIN), Music, "after a long break it is a new start");
        t.swipe(Claude, 112 * MIN);
        t.play(false, 113 * MIN);
        t.swipe(Claude, 114 * MIN);
        assert_eq!(t.play(true, 114 * MIN + 1), Music, "looked at in silence, and then music was started");
    }

    #[test]
    fn a_question_interrupts_and_then_everything_is_as_before() {
        for (chosen, playing) in [(Music, true), (Claude, true), (Music, false)] {
            let mut t = Test::new(false, playing);
            t.swipe(chosen, 1000);
            t.turn.calls(Claude, true, 2000);
            assert_eq!(t.at(2000), Claude);
            assert_eq!(t.at(5 * MIN), Claude, "until it is answered");
            t.turn.calls(Claude, false, 5 * MIN);
            assert_eq!(t.turn.pick(Claude, 5 * MIN), (Claude, Some(5 * MIN + LINGER)), "the next one may follow");
            assert_eq!(t.at(5 * MIN + LINGER), chosen);
        }
    }

    #[test]
    fn put_aside_a_question_stays_behind() {
        let mut t = Test::new(false, true);
        t.turn.calls(Claude, true, 1000);
        assert_eq!(t.at(1000), Claude);
        t.swipe(Music, 2000);
        assert_eq!(t.at(9 * MIN), Music);
    }

    #[test]
    fn news_comes_up_once_and_goes_back() {
        let mut t = Test::new(false, true);
        t.turn.news(Claude, 7, 1000);
        assert_eq!(t.turn.pick(Music, 1000), (Claude, Some(1000 + VISIT)));
        assert_eq!((t.at(1000), t.at(1000 + VISIT)), (Claude, Music));
        t.turn.news(Claude, 7, 2 * MIN);
        assert_eq!(t.at(2 * MIN), Music, "the same news");
        t.turn.news(Claude, 8, 3 * MIN);
        assert_eq!(t.at(3 * MIN), Claude);
        t.turn.news(Claude, 9, 3 * MIN + VISIT + 1000);
        assert_eq!(t.at(3 * MIN + VISIT + 1000), Music, "too soon after the last one");
    }

    #[test]
    fn pushed_away_news_does_not_come_back_as_the_next_one() {
        let mut t = Test::new(false, true);
        t.turn.news(Claude, 7, 1000);
        t.at(1000);
        t.swipe(Music, 2000);
        t.turn.news(Claude, 8, 4000);
        assert_eq!(t.at(4000), Music);
        t.turn.news(Claude, 9, 2000 + QUIET);
        assert_eq!(t.at(2000 + QUIET), Claude);
    }

    #[test]
    fn starting_music_ends_a_visit() {
        let mut t = Test::new(false, false);
        t.turn.news(Claude, 7, 1000);
        assert_eq!((t.at(1000), t.play(true, 2000)), (Claude, Music));
    }

    #[test]
    fn nothing_moves_under_the_mouse() {
        let mut t = Test::new(false, true);
        t.turn.mouse_on(1000);
        t.turn.news(Claude, 7, 1100);
        assert_eq!(t.at(1100), Music);
        t.turn.calls(Claude, true, 1200);
        assert_eq!(t.turn.pick(Music, 1200), (Music, Some(1000 + STILL)));
        t.turn.mouse_off(1300);
        assert_eq!((t.at(1300), t.at(1300 + AWAY)), (Music, Claude));
        t.turn.calls(Claude, false, 3000);
        t.turn.mouse_on(3100);
        assert_eq!(t.at(5000), Claude, "answered, but the mouse is still there");
        assert_eq!(t.at(3100 + STILL), Music, "it was only left lying there");
    }

    #[test]
    fn a_card_that_is_gone_makes_room_at_once() {
        let mut t = Test::new(false, true);
        t.at(500);
        t.turn.mouse_on(1000);
        t.turn.there(Music, false);
        t.turn.runs(Music, false, 1100);
        assert_eq!(t.at(1100), Claude);
        t.turn.there(Music, true);
        assert_eq!(t.at(30 * MIN), Claude, "a player that was only opened");
        assert_eq!(t.play(true, 31 * MIN), Music);
    }

    #[test]
    fn it_stays_while_something_is_open_above_it() {
        let mut t = Test::new(false, true);
        t.turn.news(Claude, 7, 1000);
        assert_eq!(t.at(1000), Claude);
        t.turn.hold(true, 2000);
        assert_eq!(t.turn.pick(Claude, 9 * MIN), (Claude, None), "nothing to wait for");
        t.turn.hold(false, 9 * MIN);
        assert_eq!((t.at(9 * MIN), t.at(9 * MIN + VISIT)), (Claude, Music), "its time begins anew");
    }

    #[test]
    fn music_that_rests_makes_room_for_work() {
        let mut t = Test::new(false, true);
        t.play(false, MIN);
        assert_eq!(t.at(30 * MIN), Music, "nobody needs the place");
        t.turn.runs(Claude, true, 31 * MIN);
        assert_eq!(t.at(31 * MIN), Claude);
        t.turn.runs(Claude, false, 32 * MIN);
        assert_eq!(t.at(33 * MIN), Claude, "it does not jump back and forth");
        assert_eq!(t.play(true, 34 * MIN), Music);
        t.play(false, 35 * MIN);
        t.turn.runs(Claude, true, 36 * MIN);
        assert_eq!(t.turn.pick(Music, 36 * MIN), (Music, Some(45 * MIN)));
        t.swipe(Music, 44 * MIN);
        assert_eq!((t.at(53 * MIN), t.at(54 * MIN)), (Music, Claude), "a new choice counts from the start");
    }

    #[test]
    fn if_the_choice_stays_only_questions_and_news_come_up() {
        let mut t = Test::new(true, false);
        t.swipe(Claude, 1000);
        assert_eq!(t.play(true, MIN), Claude);
        t.swipe(Music, 2 * MIN);
        t.play(false, 3 * MIN);
        t.turn.runs(Claude, true, 4 * MIN);
        assert_eq!(t.at(90 * MIN), Music);
        t.turn.news(Claude, 7, 91 * MIN);
        assert_eq!((t.at(91 * MIN), t.at(91 * MIN + VISIT)), (Claude, Music));
        t.turn.calls(Claude, true, 92 * MIN);
        assert_eq!(t.at(92 * MIN), Claude);
        t.turn.calls(Claude, false, 93 * MIN);
        assert_eq!(t.at(94 * MIN), Music);
    }

    #[test]
    fn a_choice_from_before_a_restart_still_counts() {
        for stays in [true, false] {
            let mut t = Test::new(stays, false);
            t.turn.there(Music, false);
            t.turn.remember(Claude, 0);
            assert_eq!(t.at(10), Claude);
            t.turn.there(Music, true);
            assert_eq!(t.play(true, MIN), if stays { Claude } else { Music });
        }
    }

    #[test]
    fn the_card_that_reports_first_does_not_take_the_place_of_the_other() {
        let mut t = Test::new(false, false);
        t.turn.there(Music, false);
        assert_eq!(t.at(10), Claude);
        t.turn.there(Music, true);
        assert_eq!(t.at(500), Music, "paused, but it is the card the user had in front");
    }

    #[test]
    fn a_card_that_stays_comes_back_as_soon_as_it_has_something_to_show() {
        let mut t = Test::new(true, true);
        t.swipe(Claude, 1000);
        t.turn.there(Claude, false);
        assert_eq!(t.at(2000), Music);
        t.turn.there(Claude, true);
        assert_eq!(t.at(3000), Claude);
    }

    /// The same with a timer card on which nothing has been started.
    fn with_timer(stays: bool, playing: bool) -> Test {
        let mut t = Test::new(stays, playing);
        t.turn.there(Timer, true);
        t.turn.spare(Timer, true, 0);
        t
    }

    impl Test {
        fn count(&mut self, on: bool, now: u64) -> Which { self.turn.spare(Timer, false, now); self.turn.runs(Timer, on, now); self.at(now) }
        fn over(&mut self, now: u64) -> Which { self.turn.runs(Timer, false, now); self.turn.calls(Timer, true, now); self.at(now) }
        fn done(&mut self, now: u64) -> Which { self.turn.runs(Timer, false, now); self.turn.calls(Timer, false, now); self.turn.spare(Timer, true, now); self.at(now) }
    }

    #[test]
    fn a_timer_comes_when_it_is_started_and_leaves_when_it_is_done() {
        for chosen in [Music, Claude] {
            let mut t = with_timer(false, true);
            t.swipe(chosen, 1000);
            assert_eq!(t.count(true, MIN), Timer);
            assert_eq!(t.at(4 * MIN), Timer);
            assert_eq!(t.over(5 * MIN), Timer);
            assert_eq!(t.at(50 * MIN), Timer, "until somebody reacts");
            t.done(51 * MIN);
            assert_eq!(t.at(51 * MIN + LINGER), chosen, "back to the card from before");
        }
    }

    #[test]
    fn a_timer_that_was_put_behind_comes_back_when_it_is_over() {
        let mut t = with_timer(false, true);
        t.count(true, MIN);
        t.swipe(Music, 2 * MIN);
        assert_eq!(t.at(4 * MIN), Music);
        assert_eq!(t.over(5 * MIN), Timer);
        t.done(6 * MIN);
        assert_eq!(t.at(6 * MIN + LINGER), Music);
    }

    #[test]
    fn stopping_it_brings_the_card_back_too() {
        let mut t = with_timer(false, true);
        t.count(true, MIN);
        t.turn.mouse_on(2 * MIN);
        assert_eq!(t.done(2 * MIN), Timer, "the mouse is still on it");
        t.turn.mouse_off(2 * MIN + 500);
        assert_eq!(t.at(2 * MIN + 500 + AWAY), Music);
    }

    #[test]
    fn an_empty_timer_card_only_shows_if_there_is_no_other() {
        let mut t = with_timer(false, false);
        for w in [Music, Claude] { t.turn.there(w, false); }
        assert_eq!(t.at(1000), Timer);
        t.turn.there(Claude, true);
        assert_eq!(t.at(2000), Claude);
        t.swipe(Timer, 3000);
        assert_eq!(t.at(9 * MIN), Timer, "the user wants to see it");
        t.turn.runs(Claude, true, 10 * MIN);
        assert_eq!(t.at(11 * MIN), Claude, "nothing was started for a long time, and somebody works");
    }

    #[test]
    fn of_two_that_need_the_user_the_first_one_stays() {
        let mut t = with_timer(false, true);
        t.count(true, MIN);
        t.turn.calls(Claude, true, 2 * MIN);
        assert_eq!(t.at(2 * MIN), Claude);
        assert_eq!(t.over(3 * MIN), Claude);
        t.turn.calls(Claude, false, 4 * MIN);
        assert_eq!(t.at(4 * MIN), Timer);
    }

    #[test]
    fn where_the_choice_stays_a_timer_only_comes_when_it_is_over() {
        let mut t = with_timer(true, true);
        t.swipe(Claude, 1000);
        assert_eq!(t.count(true, MIN), Claude);
        assert_eq!(t.over(2 * MIN), Timer);
        t.done(3 * MIN);
        assert_eq!(t.at(3 * MIN + LINGER), Claude);
    }

    /// Music plays, and a download is finished.
    fn with_download(stays: bool, chosen: Which) -> Test {
        let mut t = Test::new(stays, true);
        t.swipe(chosen, 1000);
        t.turn.there(Downloads, true);
        t
    }

    #[test]
    fn a_download_comes_and_goes_back_to_the_card_before_it() {
        for chosen in [Music, Claude] {
            let mut t = with_download(false, chosen);
            t.turn.came(Downloads, 7, 2000);
            assert_eq!(t.turn.pick(chosen, 2000), (Downloads, Some(2000 + STAY)));
            t.front = Downloads;
            t.turn.came(Downloads, 7, 3000);
            assert_eq!((t.at(1999 + STAY), t.at(2000 + STAY), t.at(5 * MIN)), (Downloads, chosen, chosen), "the same one does not come again");
            t.turn.came(Downloads, 8, 6 * MIN);
            t.at(6 * MIN);
            t.turn.came(Downloads, 9, 6 * MIN + 9000);
            t.at(6 * MIN + 9000);
            assert_eq!((t.at(6 * MIN + 11_000), t.at(6 * MIN + 9000 + STAY)), (Downloads, chosen), "the next one has its own time");
        }
    }

    #[test]
    fn pointing_at_a_download_starts_its_time_over() {
        let mut t = with_download(false, Music);
        t.turn.came(Downloads, 7, 2000);
        t.at(2000);
        t.turn.mouse_on(9000);
        t.turn.mouse_off(11_000);
        assert_eq!((t.at(2000 + STAY), t.at(10_999 + STAY), t.at(11_000 + STAY)), (Downloads, Downloads, Music));
    }

    #[test]
    fn music_sends_a_download_back() {
        // Started: at once. Also if it was only paused a moment ago.
        for paused in [500, 2500] {
            let mut t = with_download(false, Music);
            t.play(false, paused);
            t.turn.came(Downloads, 7, 2000);
            t.at(2600);
            assert_eq!(t.play(true, 5000), Music);
        }
        // The next song, or stopped: once there was time to read it.
        for next in [true, false] {
            let mut t = with_download(false, Music);
            t.turn.came(Downloads, 7, 2000);
            t.at(2000);
            if next { t.turn.turns(3000); } else { t.play(false, 3000); }
            assert_eq!((t.at(1999 + VISIT), t.at(2000 + VISIT)), (Downloads, Music));
        }
    }

    #[test]
    fn music_also_replaces_a_download_that_was_put_in_front() {
        let mut t = with_download(false, Music);
        t.swipe(Downloads, 2000);
        assert_eq!(t.at(5 * MIN), Downloads, "the user wants to see it");
        t.play(false, 6 * MIN);
        assert_eq!(t.play(true, 6 * MIN + 300), Downloads, "only the next song");
        t.play(false, 7 * MIN);
        assert_eq!(t.play(true, 7 * MIN + GAP), Music);
    }

    /// Its time only begins once somebody can see it.
    #[test]
    fn a_download_waits_until_there_is_room() {
        let mut t = with_download(false, Music);
        t.turn.mouse_on(1900);
        t.turn.came(Downloads, 7, 2000);
        assert_eq!(t.at(2000), Music, "the mouse is on the other card");
        t.turn.mouse_off(9000);
        assert_eq!(t.at(9000 + AWAY), Downloads);
        assert_eq!((t.at(8999 + AWAY + STAY), t.at(9000 + AWAY + STAY)), (Downloads, Music));
        t.turn.calls(Claude, true, MIN);
        t.at(MIN);
        t.turn.came(Downloads, 8, MIN);
        t.turn.calls(Claude, false, 3 * MIN);
        assert_eq!((t.at(3 * MIN), t.at(3 * MIN + LINGER)), (Claude, Downloads));
        t.turn.calls(Claude, true, 4 * MIN);
        t.turn.came(Downloads, 9, 4 * MIN);
        t.at(4 * MIN);
        t.turn.calls(Claude, false, 20 * MIN);
        assert_eq!(t.at(20 * MIN + LINGER), Music, "too old to come up for it");
    }

    /// Whatever happens, in any order: whoever needs the user is in front, music that has just been started is too, and what
    /// has only come by itself never stays.
    #[test]
    fn no_order_of_events_breaks_the_rules() {
        let mut dice = 1u64;
        let mut roll = |n: u64| { dice ^= dice << 13; dice ^= dice >> 7; dice ^= dice << 17; dice % n };
        for round in 0..3000 {
            let mut t = with_timer(false, roll(2) == 0);
            for w in [Downloads, Phone] { t.turn.there(w, true); }
            let (mut now, mut at, mut plays, mut asks, mut on, mut open) = (1000, 0, t.turn.claims[0].runs, false, false, false);
            // When a card last had a reason to come or to stay, and when the user last touched anything.
            let (mut reason, mut touched, mut paused) = (0, 0, 0);
            for step in 0..60 {
                let until = now + [50, 700, 3000, 12_000, 40_000][roll(5) as usize];
                // Time goes by, and the stack only looks when it was told to.
                loop {
                    let (front, next) = t.turn.pick(t.front, now);
                    if front != t.front { reason = reason.max(if front.is_passing() { now } else { 0 }); }
                    t.front = front;
                    let quiet = !on && !open && now >= touched + AWAY;
                    if asks && quiet { assert_eq!(front, Claude, "round {round}, step {step}: it needs the user"); }
                    if front.is_passing() && quiet && !asks { assert!(now < reason + STAY, "round {round}, step {step}: {front:?} stays"); }
                    match next.filter(|n| *n <= until) { Some(n) => { assert!(n > now, "round {round}, step {step}: it asks again and again"); now = n; } None => break }
                }
                now = until;
                at += 1;
                match roll(9) {
                    0 => { t.turn.came(Downloads, at, now); reason = now; }
                    1 => { t.turn.came(Phone, at, now); reason = now; }
                    2 => t.turn.news(Claude, at, now),
                    3 => t.turn.begins(Downloads, now, now),
                    4 => { plays = !plays; t.turn.runs(Music, plays, now); if !plays { paused = now; } else if now >= paused + GAP && !on && !open && !asks && now >= touched + AWAY {
                        assert!(!t.at(now).is_passing(), "round {round}, step {step}: music was started");
                    } }
                    5 if !open => { on = !on; if on { t.turn.mouse_on(now); } else { t.turn.mouse_off(now); (touched, reason) = (now, now); } }
                    6 if on => { open = !open; t.turn.hold(open, now); (touched, reason) = (now, now); }
                    7 => { asks = !asks; t.turn.calls(Claude, asks, now); if !asks { reason = now + LINGER; } }
                    // Switching to the card that asks does not put its request aside.
                    8 => { let to = [Music, Claude][roll(2) as usize]; t.swipe(to, now); asks &= to == Claude; reason = 0; }
                    _ => {}
                }
            }
        }
    }

    #[test]
    fn where_the_choice_stays_a_download_is_only_news() {
        let mut t = with_download(true, Claude);
        t.turn.came(Downloads, 7, 2000);
        assert_eq!((t.at(2000), t.at(2000 + VISIT)), (Downloads, Claude));
        t.swipe(Downloads, MIN);
        t.turn.there(Downloads, false);
        assert_eq!(t.at(2 * MIN), Claude, "nobody waits for the next download");
        t.turn.there(Downloads, true);
        assert_eq!(t.at(3 * MIN), Claude);
    }

    /// Both report on their own clock.
    #[test]
    fn news_of_one_card_does_not_hide_that_of_another() {
        let mut t = with_download(false, Music);
        t.turn.news(Claude, 900, 2000);
        assert_eq!((t.at(2000), t.at(2000 + VISIT)), (Claude, Music));
        t.turn.news(Downloads, 5, 2000 + VISIT);
        assert_eq!((t.at(2000 + VISIT), t.at(2000 + 2 * VISIT)), (Downloads, Music));
        t.turn.news(Downloads, 6, 10_000);
        t.turn.news(Claude, 901, 11_000);
        assert_eq!(t.at(11_000), Claude, "the same card has to wait, another one does not");
        t.turn.news(Downloads, 7, 12_000);
        assert_eq!(t.at(12_000), Claude, "one after the other");
    }

    #[test]
    fn a_download_shows_for_a_moment_that_it_begins() {
        let mut t = with_download(false, Music);
        t.turn.begins(Downloads, 900, 2000);
        assert_eq!((t.at(2000), t.at(2000 + HELLO)), (Downloads, Music));
        t.turn.begins(Downloads, 1900, 5000);
        assert_eq!(t.at(5000), Music, "many at once");
        t.turn.news(Downloads, 3000, 6000);
        assert_eq!((t.at(6000), t.at(6000 + VISIT)), (Downloads, Music), "that it is finished is something else");
    }

    #[test]
    fn a_question_goes_before_a_download() {
        let mut t = with_download(false, Music);
        t.turn.came(Downloads, 7, 2000);
        t.turn.calls(Claude, true, 3000);
        assert_eq!(t.at(3000), Claude);
        t.turn.calls(Claude, false, 4000);
        assert_eq!((t.at(4000 + LINGER), t.at(4000 + LINGER + STAY)), (Downloads, Music), "it has not been seen for long");
    }

    #[test]
    fn with_a_single_card_there_is_nothing_to_decide() {
        let mut t = Turn::new(false);
        assert_eq!(t.pick(Music, 0), (Music, None));
        t.there(Claude, true);
        t.news(Claude, 1, 10);
        assert_eq!(t.pick(Claude, 10).0, Claude);
    }
}
