//! One round of scrolling text: gets going, runs at an even pace, and comes to rest very softly. Plain
//! arithmetic, no Windows calls.
use std::time::Duration;

/// Seconds to get going and to come to rest.
const START: f32 = 0.8;
const STOP: f32 = 2.4;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Round { way: f32, pace: f32, start: f32, stop: f32 }

/// A part of the round: when it ends and where, both from 0 to 1, with the two handles of its curve.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Step { pub end: f32, pub at: f32, pub curve: ((f32, f32), (f32, f32)) }

impl Round {
    pub fn new(way: f32, pace: f32) -> Self {
        // A short way has no even part, so both ends share it.
        let k = (way / (pace * (START / 2.0 + STOP / 3.0))).min(1.0);
        Self { way, pace, start: START * k, stop: STOP * k }
    }

    /// Speed grows evenly, so half the pace on average. At the end it falls as (1-t)^2, a third on average:
    /// no jump in speed and none in how fast the speed changes at the very end.
    fn ends(&self) -> (f32, f32) { (self.pace * self.start / 2.0, self.pace * self.stop / 3.0) }

    fn seconds(&self) -> f32 { let (a, b) = self.ends(); self.start + (self.way - a - b).max(0.0) / self.pace + self.stop }

    pub fn length(&self) -> Duration { Duration::from_secs_f32(self.seconds()) }

    pub fn steps(&self) -> [Step; 3] {
        let ((a, b), all) = (self.ends(), self.seconds());
        const T: f32 = 1.0 / 3.0;
        [
            Step { end: self.start / all, at: a / self.way, curve: ((T, 0.0), (2.0 * T, T)) },
            Step { end: 1.0 - self.stop / all, at: 1.0 - b / self.way, curve: ((T, T), (2.0 * T, 2.0 * T)) },
            Step { end: 1.0, at: 1.0, curve: ((T, 1.0), (2.0 * T, 1.0)) },
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Where the text is after a share of the time. The handles lie at 1/3 and 2/3, so time runs evenly in the curve.
    fn at(r: &Round, t: f32) -> f32 {
        let (mut from, mut was) = (0.0, 0.0);
        for s in r.steps() {
            if t <= s.end {
                let u = (t - from) / (s.end - from).max(1e-6);
                let y = 3.0 * (1.0 - u) * (1.0 - u) * u * s.curve.0.1 + 3.0 * (1.0 - u) * u * u * s.curve.1.1 + u * u * u;
                return (was + (s.at - was) * y) * r.way
            }
            (from, was) = (s.end, s.at);
        }
        r.way
    }

    #[test]
    fn the_speed_never_jumps() {
        for (way, pace) in [(140.0, 32.0), (100.0, 80.0), (900.0, 16.0), (45.0, 80.0)] {
            let r = Round::new(way, pace);
            let (n, all) = (2000, r.length().as_secs_f32());
            let speed = |i: usize| (at(&r, (i + 1) as f32 / n as f32) - at(&r, i as f32 / n as f32)) * n as f32 / all;
            let mut last = 0.0;
            for i in 0..n {
                let v = speed(i);
                assert!(v > -0.5 && v <= pace * 1.02, "{v} at {i} of {way}/{pace}");
                assert!((v - last).abs() < pace * 0.03 * (all / 5.0).max(1.0), "from {last} to {v} at {i} of {way}/{pace}");
                last = v;
            }
            assert!(last < pace * 0.01, "still moving at the end");
        }
    }

    #[test]
    fn the_last_pixels_take_long() {
        let r = Round::new(200.0, 32.0);
        let left = |s: f32| 200.0 - at(&r, 1.0 - s / r.length().as_secs_f32());
        assert!(left(1.0) < 2.0 && left(0.5) < 0.3, "{} {}", left(1.0), left(0.5));
    }
}
