//! Where a song is: a line that goes on by itself, the time on both sides below it, and a knob to pull while the mouse
//! is on it. dwm.exe moves the line, so nothing is drawn by us but the time once a second.
use journal::Result;
use crate::clock::{digits, now};
use crate::draw::Painter;
use crate::look::{Font, Look};
use crate::numbers::track;
use crate::shell::{rounded, v2, v3};
use crate::song::Time;
use crate::spring::*;
use std::rc::Rc;
use windows::Foundation::TimeSpan;
use windows::UI::Composition::*;
use windows::core::*;

pub const HIGH: f32 = 24.0;
const LINE: f32 = 4.0;
const KNOB: f32 = 12.0;
const TIMES: f32 = 8.0;
/// So far above and below the line it can be grabbed.
const NEAR: f32 = 10.0;
/// A smaller difference to what the music app says is not worth a correction.
const CLOSE: u64 = 250;
/// How long the line takes to another place, in milliseconds.
const MOVE: u64 = 260;

pub struct Progress {
    paint: Rc<Painter>,
    look: Look,
    scale: f32,
    wide: f32,
    pub visual: ContainerVisual,
    fill: SpriteVisual,
    knob: SpriteVisual,
    times: [ContainerVisual; 2],
    said: [String; 2],
    time: Option<Time>,
    playing: bool,
    hover: bool,
    /// Where the user holds it, from 0 to 1.
    pull: Option<f32>,
}

impl Progress {
    pub fn new(paint: Rc<Painter>, look: Look, scale: f32, wide: f32) -> Result<Self> {
        let c = paint.c.clone();
        let (visual, line, back, fill, knob) = (c.CreateContainerVisual()?, c.CreateContainerVisual()?, c.CreateSpriteVisual()?, c.CreateSpriteVisual()?, c.CreateSpriteVisual()?);
        line.SetSize(v2(wide, LINE))?;
        rounded(&c, &line, (wide, LINE), LINE / 2.0)?;
        for (v, color) in [(&back, track(&look)), (&fill, look.text)] {
            v.SetRelativeSizeAdjustment(v2(1.0, 1.0))?;
            v.SetBrush(&c.CreateColorBrushWithColor(color)?)?;
            line.Children()?.InsertAtTop(v)?;
        }
        fill.SetScale(v3(0.0, 1.0))?;
        knob.SetSize(v2(KNOB, KNOB))?;
        knob.SetOffset(v3(-KNOB / 2.0, (LINE - KNOB) / 2.0))?;
        knob.SetOpacity(0.0)?;
        knob.SetBrush(&paint.dot(KNOB, look.text, scale)?)?;
        let follow = c.CreateExpressionAnimationWithExpression(&HSTRING::from(format!("f.Scale.X * {wide:.1} - {:.1}", KNOB / 2.0)))?;
        follow.SetReferenceParameter(h!("f"), &fill)?;
        knob.StartAnimation(h!("Offset.X"), &follow)?;
        let times = [c.CreateContainerVisual()?, c.CreateContainerVisual()?];
        for v in [line.cast::<Visual>()?, knob.cast()?, times[0].cast()?, times[1].cast()?] { visual.Children()?.InsertAtTop(&v)?; }
        Ok(Self { paint, look, scale, wide, visual, fill, knob, times, said: Default::default(), time: None, playing: false, hover: false, pull: None })
    }

    /// Where the song is now, in milliseconds.
    pub fn place(&self) -> u64 { self.time.map_or(0, |t| t.now(self.playing, now())) }

    pub fn set(&mut self, time: Option<Time>, playing: bool) -> Result<()> {
        let (old, was, before) = (self.time, self.playing, self.place());
        (self.time, self.playing) = (time, playing);
        let Some(t) = time else { return Ok(()) };
        let far = self.place().abs_diff(before) > CLOSE;
        if old.is_some_and(|o| o.all == t.all && o.rate == t.rate) && was == playing && !far { return Ok(()) }
        self.run(old.is_some())
    }

    /// Lets the line go on from where the song is. `glide`: it was somewhere else before.
    fn run(&mut self, glide: bool) -> Result<()> {
        let Some(t) = self.time.filter(|_| self.pull.is_none()) else { return Ok(()) };
        let (at, all) = (self.place(), t.all as f32);
        let share = |ms: f32| (ms / all).min(1.0);
        let scale = h!("Scale.X");
        let left = ((t.all - at) as f32 / t.rate) as u64;
        if !glide { self.fill.StopAnimation(scale)?; self.fill.SetScale(v3(share(at as f32), 1.0))?; }
        if !self.playing || left <= MOVE || self.paint.motion.still() { return if glide { self.paint.motion.spring(&self.fill, scale, share(at as f32), GLIDE) } else { Ok(()) } }
        let c = &self.paint.c;
        let a = c.CreateScalarKeyFrameAnimation()?;
        if glide {
            let ease = c.CreateCubicBezierEasingFunction(v2(0.2, 0.0), v2(0.2, 1.0))?;
            a.InsertKeyFrameWithEasingFunction(MOVE as f32 / left as f32, share(at as f32 + MOVE as f32 * t.rate), &ease)?;
        }
        a.InsertKeyFrameWithEasingFunction(1.0, 1.0, &c.CreateLinearEasingFunction()?)?;
        a.SetDuration(TimeSpan::from_millis(left as i64))?;
        Ok(self.fill.StartAnimation(scale, &a)?)
    }

    /// Writes the time. Returns after how many milliseconds it is another one.
    pub fn tick(&mut self) -> Result<Option<u32>> {
        let Some(t) = self.time else { return Ok(None) };
        let at = self.pull.map_or(self.place(), |p| (p * t.all as f32) as u64);
        let new = [digits(at / 1000), digits(t.all / 1000)];
        for (i, text) in new.into_iter().enumerate() {
            if self.said[i] == text { continue }
            let w = self.paint.measure(&text, Font::SMALL)?.ceil();
            let v = self.paint.label(&text, Font::SMALL, self.look.quiet, (w, Font::SMALL.line), self.scale)?;
            v.SetOffset(v3(if i == 0 { 0.0 } else { self.wide - w }, TIMES))?;
            self.times[i].Children()?.RemoveAll()?;
            self.times[i].Children()?.InsertAtTop(&v)?;
            self.said[i] = text;
        }
        if self.playing && self.paint.motion.still() { self.run(false)?; }
        Ok((self.playing && self.pull.is_none() && at < t.all).then(|| ((1000 - at % 1000) as f32 / t.rate) as u32 + 5))
    }

    /// Whether it can be pulled here.
    pub fn at(&self, x: f32, y: f32) -> bool { self.time.is_some_and(|t| t.can_jump) && (-NEAR..=self.wide + NEAR).contains(&x) && (-NEAR..=LINE + NEAR).contains(&y) }
    pub fn is_pulled(&self) -> bool { self.pull.is_some() }

    /// Shows the knob.
    pub fn hover(&mut self, on: bool) -> Result<()> {
        if std::mem::replace(&mut self.hover, on) == on { return Ok(()) }
        self.paint.motion.spring(&self.knob, h!("Opacity"), on as u8 as f32, if on { FX_FAST } else { FX })
    }

    pub fn pull(&mut self, x: f32) -> Result<()> {
        let to = (x / self.wide).clamp(0.0, 1.0);
        self.pull = Some(to);
        self.fill.StopAnimation(h!("Scale.X"))?;
        Ok(self.fill.SetScale(v3(to, 1.0))?)
    }

    /// The user lets go: the place they want to jump to.
    pub fn release(&mut self) -> Option<u64> { Some((self.pull.take()? * self.time?.all as f32) as u64) }

    /// The mouse was taken away, so the song goes on where it is.
    pub fn cancel(&mut self) -> Result<()> { if self.pull.take().is_some() { self.run(true) } else { Ok(()) } }
}
