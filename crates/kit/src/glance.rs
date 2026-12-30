//! Notices when the user has seen what is on a card, so that the card can go. Plain logic: the time always comes from
//! outside, in milliseconds. What is on the card is only a number here, a larger one for something newer.

/// The mouse has to stay on the card for so long, because it often only crosses it on its way to somewhere else.
const REST: u64 = 400;
/// The card goes so long after the mouse has left it, like any that is in front by itself.
const AFTER: u64 = crate::turn::STAY;

#[derive(Default)]
pub struct Glance {
    /// What lies under the mouse, and since when.
    under: Option<(u64, u64)>,
    seen: Option<u64>,
    /// The mouse is on the card, or something that belongs to the card is open.
    on: bool,
    held: bool,
    due: Option<u64>,
}

impl Glance {
    /// The mouse is on the card. `what`: what could go, if there is anything. `used`: the user does something with it.
    pub fn mouse_on(&mut self, what: Option<u64>, used: bool, now: u64) {
        (self.on, self.due) = (true, None);
        if self.under.map(|u| u.0) != what { self.rested(now); self.under = what.map(|w| (w, now)); }
        if used { self.seen = self.seen.max(what); }
    }

    pub fn mouse_off(&mut self, now: u64) {
        if !std::mem::take(&mut self.on) { return }
        self.rested(now);
        self.under = None;
        self.count(now);
    }

    /// The user goes on to another card. Whatever lay under the mouse was in front of them.
    pub fn leave(&mut self) { self.seen = self.seen.max(self.under.map(|u| u.0)); }

    /// The newest of what has been seen and is still there.
    pub fn seen(&self) -> Option<u64> { self.seen }

    /// Something that belongs to the card is open, or no longer.
    pub fn hold(&mut self, on: bool, now: u64) {
        if std::mem::replace(&mut self.held, on) == on { return }
        self.count(now);
    }

    fn rested(&mut self, now: u64) { if let Some((what, _)) = self.under.filter(|u| now >= u.1 + REST) { self.seen = self.seen.max(Some(what)); } }

    fn count(&mut self, now: u64) { self.due = self.seen.filter(|_| !self.on && !self.held).map(|_| now + AFTER); }

    /// When the card may go, if nothing else happens.
    pub fn due(&self) -> Option<u64> { self.due }

    /// It is time. Everything up to this one has been seen.
    pub fn take(&mut self) -> Option<u64> { self.due.take().and(self.seen.take()) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn whoever_goes_on_has_seen_it() {
        let mut g = Glance::default();
        g.mouse_on(Some(7), false, 1000);
        assert_eq!(g.seen(), None);
        g.leave();
        g.mouse_on(None, false, 1100);
        assert_eq!((g.seen(), g.due()), (Some(7), None), "the mouse is on the next card now");
        g.mouse_off(3000);
        assert_eq!(g.due(), Some(3000 + AFTER));
    }

    /// The mouse is on something from one time to another.
    fn looked(what: Option<u64>, from: u64, to: u64) -> Glance { let mut g = Glance::default(); g.mouse_on(what, false, from); g.mouse_off(to); g }

    #[test]
    fn it_goes_after_a_look_but_not_when_the_mouse_only_crosses_it() {
        let mut g = looked(Some(7), 1000, 2000);
        assert_eq!((g.due(), g.take(), g.due()), (Some(2000 + AFTER), Some(7), None));
        assert_eq!(looked(Some(7), 1000, 1000 + REST - 1).due(), None);
        assert_eq!(looked(None, 1000, 9000).due(), None, "nothing on it that could go");
    }

    #[test]
    fn a_click_counts_at_once() {
        let mut g = Glance::default();
        g.mouse_on(Some(7), true, 1000);
        assert_eq!(g.due(), None, "never under the mouse");
        g.mouse_off(1100);
        assert_eq!(g.due(), Some(1100 + AFTER));
    }

    #[test]
    fn whoever_comes_back_has_all_the_time_again() {
        let mut g = looked(Some(7), 1000, 2000);
        g.mouse_on(Some(7), false, 6000);
        assert_eq!(g.due(), None);
        g.mouse_off(6100);
        assert_eq!(g.due(), Some(6100 + AFTER), "a short visit is enough once it has been seen");
    }

    #[test]
    fn it_waits_while_its_window_is_open() {
        let mut g = Glance::default();
        g.mouse_on(Some(7), true, 1000);
        g.hold(true, 1000);
        g.mouse_off(1200);
        assert_eq!(g.due(), None);
        g.hold(false, 9000);
        assert_eq!(g.due(), Some(9000 + AFTER));
        g.hold(false, 9500);
        assert_eq!(g.due(), Some(9000 + AFTER), "told twice");
    }

    #[test]
    fn something_new_has_to_be_seen_as_well() {
        let mut g = Glance::default();
        g.mouse_on(Some(7), false, 1000);
        g.mouse_on(Some(8), false, 3000);
        g.mouse_off(3100);
        assert_eq!(g.take(), Some(7), "the new one was there for a moment only");
        g.mouse_on(Some(8), false, 5000);
        g.mouse_off(6000);
        assert_eq!(g.take(), Some(8));
        assert_eq!(Glance::default().take(), None);
    }
}
