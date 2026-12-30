//! Buttons on a card: icons or words in one row, with a plate under the mouse and a small press. Buttons that
//! have to be held fill up while they are held.
use journal::Result;
use crate::draw::Painter;
use crate::look::{Font, Look, grey};
use crate::shell::{bend, rounded, v2, v3};
use crate::spring::*;
use std::borrow::Cow;
use std::rc::Rc;
use windows::Foundation::TimeSpan;
use windows::UI::Color;
use windows::UI::Composition::*;
use windows::core::*;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Dress {
    /// Only a plate under the mouse.
    Bare,
    Soft,
    /// The one that stands out.
    Strong,
}

/// `ink`: a word or an icon.
#[derive(Clone, Debug, PartialEq)]
pub struct Key { pub ink: Cow<'static, str>, pub font: Font, pub w: f32, pub dress: Dress, pub on: bool }

/// Where the plates are in the card, and from which height on a click counts.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rack { pub top: f32, pub high: f32, pub from: f32,
    /// Between two plates.
    pub gap: f32 }

struct Slot { key: Key, x: f32, shape: CompositionRoundedRectangleGeometry, base: SpriteVisual, plate: SpriteVisual, filling: SpriteVisual, ink: SpriteVisual }

pub struct Keys {
    paint: Rc<Painter>,
    pub visual: ContainerVisual,
    slots: Vec<Slot>,
    rack: Rack,
    x: f32,
    shown: bool,
    hot: Option<usize>,
    down: Option<usize>,
}

impl Keys {
    pub fn new(paint: Rc<Painter>) -> Result<Self> {
        let visual = paint.c.CreateContainerVisual()?;
        visual.SetOpacity(0.0)?;
        Ok(Self { paint, visual, slots: vec![], rack: Rack { top: 0.0, high: 0.0, from: 0.0, gap: 0.0 }, x: 0.0, shown: false, hot: None, down: None })
    }

    pub fn shown(&self) -> bool { self.shown }

    /// Width of the whole row.
    pub fn row(&self) -> f32 { self.slots.last().map_or(0.0, |s| s.x + s.key.w) }

    /// Other buttons, or the same ones in another look. Only what is different is drawn again.
    pub fn set(&mut self, keys: &[Key], rack: Rack, look: &Look, scale: f32, all: bool) -> Result<()> {
        let same = rack == self.rack && keys.len() == self.slots.len() && keys.iter().zip(&self.slots).all(|(k, s)| k.w == s.key.w && k.dress == s.key.dress);
        if !same {
            self.rack = rack;
            (self.hot, self.down) = (None, None);
            self.visual.Children()?.RemoveAll()?;
            self.slots.clear();
            let mut x = 0.0;
            for k in keys { self.slots.push(self.slot(k.clone(), x, look)?); x += k.w + rack.gap; }
        }
        for (s, k) in self.slots.iter_mut().zip(keys) {
            if same && !all && s.key == *k { continue }
            s.key = k.clone();
            let ink = if k.dress == Dress::Strong { look.under_ink() } else { look.text };
            s.ink.SetBrush(&self.paint.word(&k.ink, k.font, ink, (k.w, rack.high), scale)?)?;
            s.ink.SetOpacity(if k.on { 1.0 } else { 0.35 })?;
            for (v, c) in [(&s.base, base(k.dress, look)), (&s.plate, look.hover), (&s.filling, Color { A: 90, ..ink })] { v.SetBrush(&self.paint.c.CreateColorBrushWithColor(c)?)?; }
            bend(&self.paint.motion, &s.shape, radius(look, rack.high))?;
        }
        Ok(())
    }

    fn slot(&self, key: Key, x: f32, look: &Look) -> Result<Slot> {
        let (c, h) = (&self.paint.c, self.rack.high);
        let visual = c.CreateContainerVisual()?;
        visual.SetSize(v2(key.w, h))?;
        visual.SetOffset(v3(x, self.rack.top))?;
        let shape = rounded(c, &visual, (key.w, h), radius(look, h))?;
        let part = || -> Result<SpriteVisual> { let v = c.CreateSpriteVisual()?; v.SetSize(v2(key.w, h))?; visual.Children()?.InsertAtTop(&v)?; Ok(v) };
        let (base, plate, filling, ink) = (part()?, part()?, part()?, part()?);
        plate.SetOpacity(0.0)?;
        filling.SetScale(v3(0.0, 1.0))?;
        ink.SetCenterPoint(v3(key.w / 2.0, h / 2.0))?;
        self.visual.Children()?.InsertAtTop(&visual)?;
        Ok(Slot { key, x, shape, base, plate, filling, ink })
    }

    /// Moves the row to its place in the card.
    pub fn place(&mut self, x: f32, how: Go) -> Result<()> {
        if x == self.x { return Ok(()) }
        self.x = x;
        self.paint.motion.go(&self.visual, h!("Offset.X"), x, GLIDE, how)
    }

    pub fn show(&mut self, on: bool, how: Go) -> Result<()> {
        if std::mem::replace(&mut self.shown, on) == on { return Ok(()) }
        self.paint.motion.go(&self.visual, h!("Opacity"), on as u8 as f32, FX, if how == Go::Jump { how } else { Go::Glide(0.0) })
    }

    /// Whether a place is between the upper and the lower edge of the plates.
    pub fn level(&self, y: f32) -> bool { (self.rack.top..self.rack.top + self.rack.high).contains(&y) }

    /// Dims the row while it does not react.
    pub fn dim(&self, on: bool) -> Result<()> { if self.shown { self.paint.motion.spring(&self.visual, h!("Opacity"), if on { 0.4 } else { 1.0 }, FX) } else { Ok(()) } }

    /// The button at this place of the card.
    pub fn at(&self, x: f32, y: f32) -> Option<usize> {
        let x = x - self.x;
        self.slots.iter().position(|s| x >= s.x && x < s.x + s.key.w + self.rack.gap).filter(|_| self.shown && y >= self.rack.from)
    }

    pub fn hover(&mut self, hot: Option<usize>) -> Result<()> {
        if hot == self.hot { return Ok(()) }
        if let Some(s) = self.hot.and_then(|i| self.slots.get(i)) { self.paint.motion.spring(&s.plate, h!("Opacity"), 0.0, FX)?; }
        if let Some(s) = hot.and_then(|i| self.slots.get(i)) { self.paint.motion.spring(&s.plate, h!("Opacity"), 1.0, FX_FAST)?; }
        self.hot = hot;
        Ok(())
    }

    /// Which button is down. Coming up again is slower than going down.
    pub fn press(&mut self, down: Option<usize>) -> Result<()> {
        let (i, scale, r) = match (self.down, down) { (_, Some(i)) => (i, 0.92, PRESS), (Some(i), None) => (i, 1.0, QUICK), _ => return Ok(()) };
        if let Some(s) = self.slots.get(i) { for axis in [h!("Scale.X"), h!("Scale.Y")] { self.paint.motion.spring(&s.ink, axis, scale, r)?; } }
        self.down = down;
        Ok(())
    }

    pub fn down(&self) -> Option<usize> { self.down }
    pub fn hot(&self) -> Option<usize> { self.hot }

    /// Fills a button within this time, or lets it run empty.
    pub fn hold(&self, i: usize, ms: Option<i64>) -> Result<()> {
        let Some(s) = self.slots.get(i) else { return Ok(()) };
        let Some(ms) = ms else { return self.paint.motion.spring(&s.filling, h!("Scale.X"), 0.0, QUICK) };
        let a = self.paint.c.CreateScalarKeyFrameAnimation()?;
        a.InsertKeyFrame(0.0, 0.0)?;
        a.InsertKeyFrameWithEasingFunction(1.0, 1.0, &self.paint.c.CreateLinearEasingFunction()?)?;
        a.SetDuration(TimeSpan::from_millis(ms))?;
        Ok(s.filling.StartAnimation(h!("Scale.X"), &a)?)
    }

    /// One full turn of an icon.
    pub fn spin(&self, i: usize, ms: i64) -> Result<()> {
        let Some(s) = self.slots.get(i).filter(|_| !self.paint.motion.still()) else { return Ok(()) };
        let a = self.paint.c.CreateScalarKeyFrameAnimation()?;
        a.InsertKeyFrame(0.0, 0.0)?;
        a.InsertKeyFrameWithEasingFunction(1.0, 360.0, &self.paint.c.CreateLinearEasingFunction()?)?;
        a.SetDuration(TimeSpan::from_millis(ms))?;
        Ok(s.ink.StartAnimation(h!("RotationAngleInDegrees"), &a)?)
    }
}

fn base(d: Dress, look: &Look) -> Color { match d { Dress::Bare => grey(0, 0), Dress::Soft => Color { A: 36, ..look.text }, Dress::Strong => look.text } }

/// The corners of a button follow those of the card, as far as its height allows.
fn radius(look: &Look, high: f32) -> f32 { look.inner_radius.min(high / 2.0) }
