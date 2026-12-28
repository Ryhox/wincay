//! Critically damped springs. dwm.exe animates them as ordinary curves; this mirrors the maths, because an interrupted
//! animation must hand over its current speed and Windows does not tell us. Windows' own springs are not used: they
//! crash dwm.exe (CNaturalAnimation, dwmcore.dll 10.0.26100.10248), and then every monitor turns black.
use std::cell::Cell;
use std::f64::consts::TAU;
use windows::Foundation::TimeSpan;
use windows::UI::Composition::{CompositionEasingFunction, CompositionObject, Compositor};
use windows::Win32::UI::WindowsAndMessaging::{SPI_GETCLIENTAREAANIMATION, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, SystemParametersInfoW};
use windows::core::*;
use windows_numerics::Vector2;

/// Response times in seconds, from the design spec.
pub const PRESS: f64 = 0.14;
pub const QUICK: f64 = 0.20;
pub const GLIDE: f64 = 0.26;
pub const FX: f64 = 0.16;
pub const FX_FAST: f64 = 0.10;

/// After this many times 1/omega a spring has arrived.
const ARRIVED: f64 = 7.0;
/// The curve from rest to rest that comes closest to a spring.
const CURVE: [f32; 4] = [0.15, 0.0, 0.14, 1.0];

fn seconds(response: f64) -> f64 { ARRIVED * response / TAU }

/// The same curve, but it begins with this speed. Beyond a certain speed it would shoot over the target.
fn curve(push: f32, response: f64) -> [f32; 4] {
    let [x, _, x2, y2] = CURVE;
    [x, (x * push * seconds(response) as f32).clamp(-1.0, 1.0), x2, y2]
}

/// A speed in units per second as the share of the `way` that is still to go, so it fits everything that moves along.
pub fn push(speed: f32, way: f32) -> f32 { if way.abs() < 0.5 { 0.0 } else { speed / way } }

#[derive(Clone, Copy)]
pub struct Spring {
    start: f64,
    pub target: f64,
    x0: f64,
    v0: f64,
    omega: f64,
}

impl Spring {
    pub fn rest(at: f64) -> Self { Self { start: 0.0, target: at, x0: 0.0, v0: 0.0, omega: 1.0 } }

    /// Position and speed (per second) at a time in seconds.
    pub fn at(&self, now: f64) -> (f64, f64) {
        let t = (now - self.start).max(0.0);
        let b = self.v0 + self.omega * self.x0;
        let e = (-self.omega * t).exp();
        (self.target + (self.x0 + b * t) * e, (self.v0 - self.omega * b * t) * e)
    }

    /// Heads for a new target from wherever it is now. Returns the speed to hand to the compositor.
    pub fn retarget(&mut self, now: f64, target: f64, response: f64) -> f64 {
        let (x, v) = self.at(now);
        *self = Self { start: now, target, x0: x - target, v0: v, omega: TAU / response };
        v
    }
}

/// How something gets to a new place.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Go { Jump,
    /// With the speed it already has, see `push`.
    Glide(f32) }

/// Starts springs in dwm.exe.
pub struct Motion { c: Compositor, still: Cell<bool> }

impl Motion {
    pub fn new(c: Compositor) -> Self {
        let m = Self { c, still: Cell::new(false) };
        m.read();
        m
    }

    /// Reads "Animation effects" from Windows' settings again.
    pub fn read(&self) {
        let mut on = BOOL::from(true);
        unsafe { let _ = SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, Some((&raw mut on).cast()), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0)); }
        self.still.set(!on.as_bool());
    }

    /// The user does not want anything to move.
    pub fn still(&self) -> bool { self.still.get() }

    pub fn spring<T: Interface>(&self, on: &T, what: &HSTRING, to: f32, response: f64) -> Result<()> { self.spring_from(on, what, to, response, 0, 0.0) }

    pub fn go<T: Interface>(&self, on: &T, what: &HSTRING, to: f32, response: f64, how: Go) -> Result<()> {
        match how { Go::Jump => self.jump(&on.cast()?, what, to), Go::Glide(push) => self.spring_from(on, what, to, response, 0, push) }
    }

    fn jump(&self, on: &CompositionObject, what: &HSTRING, to: f32) -> Result<()> {
        let a = self.c.CreateScalarKeyFrameAnimation()?;
        a.InsertKeyFrame(1.0, to)?;
        a.SetDuration(TimeSpan::from_millis(1))?;
        on.StartAnimation(what, &a)
    }

    fn ease(&self, [x1, y1, x2, y2]: [f32; 4]) -> Result<CompositionEasingFunction> { self.c.CreateCubicBezierEasingFunction(Vector2 { x: x1, y: y1 }, Vector2 { x: x2, y: y2 })?.cast() }

    /// `delay` in milliseconds. `push`: the speed it already has, see there.
    pub fn spring_from<T: Interface>(&self, on: &T, what: &HSTRING, to: f32, response: f64, delay: i64, push: f32) -> Result<()> {
        let on = on.cast::<CompositionObject>()?;
        if self.still() { return self.jump(&on, what, to) }
        let a = self.c.CreateScalarKeyFrameAnimation()?;
        a.InsertKeyFrameWithEasingFunction(1.0, to, &self.ease(curve(push, response))?)?;
        a.SetDuration(TimeSpan::from_ticks((seconds(response) * 1e7) as i64))?;
        if delay > 0 { a.SetDelayTime(TimeSpan::from_millis(delay))?; }
        on.StartAnimation(what, &a)
    }

    /// Out of its place at 0 by this much, and back like a spring.
    pub fn hop<T: Interface>(&self, on: &T, what: &HSTRING, by: f32, response: f64) -> Result<()> {
        if self.still() { return Ok(()) }
        let a = self.c.CreateScalarKeyFrameAnimation()?;
        // A push takes a spring out for 1/omega. From there it comes back as from rest.
        let all = ARRIVED + 1.0;
        a.InsertKeyFrameWithEasingFunction((1.0 / all) as f32, by, &self.ease([0.33, 0.9, 0.67, 1.0])?)?;
        a.InsertKeyFrameWithEasingFunction(1.0, 0.0, &self.ease(CURVE)?)?;
        a.SetDuration(TimeSpan::from_ticks((all * response / TAU * 1e7) as i64))?;
        on.cast::<CompositionObject>()?.StartAnimation(what, &a)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn interruption_keeps_position_and_speed() {
        let mut s = Spring::rest(40.0);
        s.retarget(1.0, 280.0, GLIDE);
        let before = s.at(1.08);
        s.retarget(1.08, 40.0, GLIDE);
        let after = s.at(1.08);
        assert!((before.0 - after.0).abs() < 1e-9 && (before.1 - after.1).abs() < 1e-9);
    }

    /// Where a curve is at a share of its time.
    fn along([x1, y1, x2, y2]: [f32; 4], time: f32) -> f32 {
        let at = |a: f32, b: f32, s: f32| 3.0 * (1.0 - s) * (1.0 - s) * s * a + 3.0 * (1.0 - s) * s * s * b + s * s * s;
        let (mut low, mut high) = (0.0, 1.0);
        for _ in 0..24 { let s = (low + high) / 2.0; if at(x1, x2, s) < time { low = s } else { high = s } }
        at(y1, y2, low)
    }

    #[test]
    fn the_curve_moves_like_the_spring() {
        let mut s = Spring::rest(0.0);
        s.retarget(0.0, 1.0, GLIDE);
        for i in 0..=100 {
            let t = i as f32 / 100.0;
            let (is, wanted) = (along(CURVE, t), s.at(t as f64 * seconds(GLIDE)).0 as f32);
            assert!((is - wanted).abs() < 0.03, "{t}: {is} instead of {wanted}");
        }
    }

    #[test]
    fn the_curve_begins_with_the_speed_it_is_given() {
        for speed in [-6.0, 0.0, 3.0, 12.0] {
            let gone = along(curve(speed, GLIDE), 0.002) / (0.002 * seconds(GLIDE) as f32);
            assert!((gone - speed).abs() < 0.8, "{gone} instead of {speed}");
        }
        assert_eq!((push(90.0, 30.0), push(90.0, 0.0)), (3.0, 0.0));
    }

    #[test]
    fn arrives_without_overshoot() {
        let mut s = Spring::rest(0.0);
        s.retarget(0.0, 100.0, GLIDE);
        assert!((0..400).all(|ms| s.at(ms as f64 / 1000.0).0 <= 100.0));
        assert!(s.at(0.275).0 > 98.9);
    }
}
