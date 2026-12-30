//! A pull with the mouse on the front card: how far the card follows, when it is let go for good, and how little a card
//! gives way that has to stay. Plain arithmetic in DIP and seconds.
use crate::shell::HEIGHT;
use crate::spring::Spring;

/// How far a card moves up or down until it is gone: its height and the space around it on the taskbar.
pub const TRAVEL: f32 = HEIGHT + 8.0;
/// Between a card that leaves to the side and the one that is uncovered.
pub const APART: f32 = 6.0;
/// The mouse has to move this far before a click becomes a pull. Further if the card cannot go that way, because then it
/// was more likely a click.
const SLACK: (f32, f32) = (5.0, 8.0);
/// A card that has to stay gives way so far at most, up or down and to the side.
const GIVE: (f32, f32) = (8.0, 26.0);
/// How hard that is at the beginning. 1: it follows the mouse.
const EASY: f32 = 0.55;
/// Pulled up or down so far, or so fast, a card is switched.
const SWITCHES: (f32, f32) = (12.0, 250.0);
/// To the side it has to be this share of its width, within these limits, or so fast after so far.
const WIPES: (f32, (f32, f32), f32, f32) = (0.3, (45.0, 90.0), 500.0, 14.0);
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Way { Switch, Aside }

impl Way {
    fn along(self, (x, y): (f32, f32)) -> f32 { if self == Self::Switch { y } else { x } }
    pub fn give(self) -> f32 { if self == Self::Switch { GIVE.0 } else { GIVE.1 } }
    /// How far a card goes that way until nothing can be seen of it.
    pub fn far(self, width: f32) -> f32 { if self == Self::Switch { TRAVEL } else { width + TRAVEL - HEIGHT } }
}

/// Follows more and more slowly and never gets further than `most`.
fn yields(far: f32, most: f32) -> f32 { let k = far.abs() * EASY / most; far.signum() * most * k / (k + 1.0) }
/// How far the mouse has gone when the card is there.
fn pulled(at: f32, most: f32) -> f32 { let s = (at.abs() / most).min(0.98); at.signum() * most * s / (1.0 - s) / EASY }

/// Where a card ends up when the mouse lets go of it. The speed is that of the card.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct End { pub way: Way, pub at: f32, pub speed: f32,
    /// To which side it goes away. None: it comes back.
    pub goes: Option<f32> }

/// Without a way it may still be a click.
#[derive(Clone, Debug)]
pub struct Pull { from: (f32, f32), way: Option<Way>, free: bool, width: f32, at: f32, speed: f32, time: f64 }

impl Pull {
    pub fn new(from: (f32, f32)) -> Self { Self { from, way: None, free: false, width: 0.0, at: 0.0, speed: 0.0, time: 0.0 } }

    pub fn way(&self) -> Option<Way> { self.way }
    /// The card may go that way.
    pub fn is_free(&self) -> bool { self.free }

    /// Whether the mouse has just moved so far that this is a pull. It keeps its way until the mouse lets go. `free`: whether the
    /// card can go there. `width`: that of the card. `back`: it is still on its way back from the last pull. From here on
    /// the card follows the mouse without a jump.
    pub fn begin(&mut self, to: (f32, f32), free: impl Fn(Way) -> bool, width: f32, back: Option<(Way, Spring)>, now: f64) -> Option<Way> {
        if self.way.is_some() { return None }
        let far = (to.0 - self.from.0, to.1 - self.from.1);
        let way = if far.0.abs() > far.1.abs() { Way::Aside } else { Way::Switch };
        let (free, far) = (free(way), way.along(far));
        let slack = if free { SLACK.0 } else { SLACK.1 };
        if far.abs() <= slack { return None }
        (self.way, self.free, self.width, self.time) = (Some(way), free, width, now);
        self.at = back.filter(|b| b.0 == way).map_or(0.0, |b| b.1.at(now).0 as f32);
        let before = if free { self.at } else { pulled(self.at, way.give()) };
        *if way == Way::Aside { &mut self.from.0 } else { &mut self.from.1 } += slack * far.signum() - before;
        Some(way)
    }

    /// Where the card is when the mouse is there. None: it is not being pulled.
    pub fn follow(&mut self, to: (f32, f32), now: f64) -> Option<(Way, f32)> {
        let way = self.way?;
        let far = way.along(to) - way.along(self.from);
        let at = if self.free { far.clamp(-way.far(self.width), way.far(self.width)) } else { yields(far, way.give()) };
        // The mouse reports in small steps, so a single one says little about the speed.
        self.speed = self.speed * 0.6 + (at - self.at) / (now - self.time).max(0.001) as f32 * 0.4;
        (self.at, self.time) = (at, now);
        Some((way, at))
    }

    /// None: it was a click.
    pub fn end(&self, now: f64) -> Option<End> {
        let way = self.way?;
        // Somebody who has stopped before letting go does not throw it.
        let speed = if now - self.time < 0.08 { self.speed } else { 0.0 };
        let (far, fast, least) = match way {
            Way::Switch => (SWITCHES.0, SWITCHES.1, 0.0),
            Way::Aside => ((self.width * WIPES.0).clamp(WIPES.1.0, WIPES.1.1), WIPES.2, WIPES.3),
        };
        let outward = self.at * speed >= 0.0;
        let goes = self.free && self.at != 0.0 && outward && (self.at.abs() > far || self.at.abs() > least && speed.abs() > fast);
        Some(End { way, at: self.at, speed, goes: goes.then(|| self.at.signum()) })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::spring::GLIDE;

    const WIDE: f32 = 280.0;

    /// Pulls in even steps of 8 ms and lets go after `rest` seconds.
    fn pull(free: bool, to: (f32, f32), steps: u32, rest: f64) -> (Vec<f32>, Option<End>) {
        let (mut p, mut seen) = (Pull::new((100.0, 20.0)), vec![]);
        for i in 1..=steps {
            let (s, now) = (i as f32 / steps as f32, i as f64 * 0.008);
            let at = (100.0 + to.0 * s, 20.0 + to.1 * s);
            p.begin(at, |_| free, WIDE, None, now);
            seen.extend(p.follow(at, now).map(|f| f.1));
        }
        (seen, p.end(steps as f64 * 0.008 + rest))
    }
    fn goes(e: Option<End>) -> Option<f32> { e.and_then(|e| e.goes) }

    #[test]
    fn a_small_movement_is_still_a_click() {
        assert_eq!(pull(true, (4.0, 3.0), 5, 0.0).1, None);
        assert_eq!(pull(false, (7.5, 0.0), 5, 0.0).1, None);
        assert!(pull(true, (7.5, 0.0), 5, 0.0).1.is_some());
    }

    #[test]
    fn a_card_that_can_go_follows_the_mouse_exactly() {
        let (seen, end) = pull(true, (-105.0, 0.0), 21, 0.0);
        assert!(seen[0].abs() < 5.1, "no jump at the beginning");
        assert!(seen.windows(2).all(|w| (w[0] - w[1] - 5.0).abs() < 0.01));
        assert_eq!((*seen.last().unwrap(), goes(end)), (-100.0, Some(-1.0)));
        assert_eq!(*pull(true, (900.0, 0.0), 50, 0.0).0.last().unwrap(), WIDE + 8.0, "no further than out of sight");
    }

    #[test]
    fn it_only_goes_when_somebody_means_it() {
        assert_eq!(goes(pull(true, (60.0, 0.0), 60, 0.2).1), None, "not far enough, and stopped");
        assert_eq!(goes(pull(true, (60.0, 0.0), 8, 0.0).1), Some(1.0), "thrown");
        assert_eq!(goes(pull(true, (17.0, 0.0), 2, 0.0).1), None, "a twitch");
        assert_eq!(goes(pull(true, (0.0, 20.0), 60, 0.2).1), Some(1.0), "switching takes little");
        let mut p = Pull::new((0.0, 0.0));
        for (i, x) in [20.0, 60.0, 120.0, 100.0, 70.0].into_iter().enumerate() { let now = i as f64 * 0.016; p.begin((x, 0.0), |_| true, WIDE, None, now); p.follow((x, 0.0), now); }
        assert_eq!(goes(p.end(0.066)), None, "on its way back");
    }

    #[test]
    fn a_card_that_has_to_stay_gives_way_a_little() {
        for (to, most) in [((400.0, 0.0), 26.0), ((-400.0, 0.0), 26.0), ((0.0, 300.0), 8.0)] {
            let (seen, end) = pull(false, to, 60, 0.0);
            let end = end.unwrap();
            assert!(seen.windows(2).all(|w| w[1].abs() > w[0].abs()), "it always moves on");
            assert!(end.at.abs() > most * 0.8 && end.at.abs() < most && end.goes.is_none(), "{end:?}");
        }
    }

    #[test]
    fn it_keeps_the_way_it_began_with() {
        for (first, then, way) in [((0.0, -10.0), (120.0, -10.0), Way::Switch), ((-10.0, 0.0), (-10.0, -60.0), Way::Aside)] {
            let mut p = Pull::new((0.0, 0.0));
            assert_eq!(p.begin(first, |_| true, WIDE, None, 0.0), Some(way));
            assert_eq!(p.begin(then, |_| true, WIDE, None, 0.1), None);
            assert_eq!(p.follow(then, 0.1), Some((way, -5.0)));
        }
    }

    #[test]
    fn caught_on_its_way_back_it_goes_on_from_there() {
        for free in [true, false] {
            let back = Spring::moving(0.0, 20.0, 0.0, 0.0, GLIDE);
            let is = back.at(0.05).0 as f32;
            let mut p = Pull::new((50.0, 20.0));
            let slack = if free { 5.0 } else { 8.0 };
            assert_eq!(p.begin((50.0 + slack + 0.01, 20.0), |_| free, WIDE, Some((Way::Aside, back)), 0.05), Some(Way::Aside));
            let at = p.follow((50.0 + slack + 0.01, 20.0), 0.051).unwrap().1;
            assert!((at - is).abs() < 0.1, "{at} instead of {is}");
        }
    }
}
