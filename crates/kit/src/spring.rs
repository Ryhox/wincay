//! Critically damped springs. dwm.exe animates them; this mirrors the maths, because
//! an interrupted animation must hand over its current speed and Windows does not tell us.
use std::cell::Cell;
use std::f64::consts::TAU;
use windows::Foundation::{IReference, PropertyValue, TimeSpan};
use windows::UI::Composition::{CompositionObject, Compositor};
use windows::Win32::UI::WindowsAndMessaging::{SPI_GETCLIENTAREAANIMATION, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, SystemParametersInfoW};
use windows::core::*;

/// Response times in seconds, from the design spec.
pub const PRESS: f64 = 0.14;
pub const QUICK: f64 = 0.20;
pub const GLIDE: f64 = 0.26;
pub const FX: f64 = 0.16;
pub const FX_FAST: f64 = 0.10;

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
    /// With the speed it already has, per second.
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
        match how { Go::Jump => self.jump(&on.cast()?, what, to), Go::Glide(speed) => self.spring_from(on, what, to, response, 0, speed) }
    }

    fn jump(&self, on: &CompositionObject, what: &HSTRING, to: f32) -> Result<()> {
        let a = self.c.CreateScalarKeyFrameAnimation()?;
        a.InsertKeyFrame(1.0, to)?;
        a.SetDuration(TimeSpan::from_millis(1))?;
        on.StartAnimation(what, &a)
    }

    /// `delay` in milliseconds, `speed` in units per second.
    pub fn spring_from<T: Interface>(&self, on: &T, what: &HSTRING, to: f32, response: f64, delay: i64, speed: f32) -> Result<()> {
        let on = on.cast::<CompositionObject>()?;
        if self.still() { return self.jump(&on, what, to) }
        let a = self.c.CreateSpringScalarAnimation()?;
        let end: IReference<f32> = PropertyValue::CreateSingle(to)?.cast()?;
        a.SetFinalValue(&end)?;
        a.SetDampingRatio(1.0)?;
        a.SetPeriod(TimeSpan::from_ticks((response / TAU * 1e7) as i64))?;
        a.SetInitialVelocity(speed)?;
        if delay > 0 { a.SetDelayTime(TimeSpan::from_millis(delay))?; }
        on.StartAnimation(what, &a)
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

    #[test]
    fn arrives_without_overshoot() {
        let mut s = Spring::rest(0.0);
        s.retarget(0.0, 100.0, GLIDE);
        assert!((0..400).all(|ms| s.at(ms as f64 / 1000.0).0 <= 100.0));
        assert!(s.at(0.275).0 > 98.9);
    }
}
