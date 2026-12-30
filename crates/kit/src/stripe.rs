//! The sign below the card, for taskbars without room beside it: the same drop, rolled out into a line. It falls out of the
//! card as a small drop, runs to both sides, and then fills like the ring does. Every card with news has its own part.
use journal::Result;
use crate::draw::Painter;
use crate::look::Look;
use crate::meter::Gauge;
use crate::notes::{Note, Tells};
use crate::numbers;
use crate::shell::{HEIGHT, rounded, v2, v3, whole};
use crate::spring::*;
use crate::timers::Timers;
use std::rc::Rc;
use std::time::Instant;
use windows::UI::Composition::*;
use windows::core::*;

/// So far the card goes up to make room. A taskbar leaves only 4 below it.
pub const UP: f32 = 2.0;
const HIGH: f32 = 3.0;
const GAP: f32 = 2.0;
/// Between the ends of the card and of the line, and between two parts.
const INSET: f32 = 12.0;
const BETWEEN: f32 = 4.0;
/// The drop before it runs to both sides. It is thicker than the line.
const DOT: f32 = 5.0;
/// It holds back a little more than the drop beside the card, because the line must not get longer than the card.
const RUNS: (f64, f64) = (0.60, 0.78);

const CLOSE: usize = 0;
const STILL: usize = 1;
const SPREAD: usize = 2;
pub const TIMERS: usize = 3;

pub struct Stripe {
    paint: Rc<Painter>,
    timers: Timers,
    /// Lies behind the cards.
    pub visual: ContainerVisual,
    drop: SpriteVisual,
    /// Cuts the line to the part that is there already.
    line: ContainerVisual,
    shape: CompositionRoundedRectangleGeometry,
    parts: Vec<Gauge>,
    long: Spring,
    clock: Instant,
    look: Look,
    scale: f32,
    /// Of the front card.
    width: f32,
    notes: Vec<Note>,
    out: bool,
    /// It has not run to both sides yet, or has not been filled.
    closes: bool,
}

impl Stripe {
    pub fn new(paint: Rc<Painter>, timers: Timers, look: Look, scale: f32) -> Result<Self> {
        let (visual, line) = (paint.c.CreateContainerVisual()?, paint.c.CreateContainerVisual()?);
        let high = whole(HIGH, scale);
        line.SetSize(v2(0.0, high))?;
        let shape = rounded(&paint.c, &line, (DOT, high), high / 2.0)?;
        // Always in the middle, however long it is.
        let middle = paint.c.CreateExpressionAnimationWithExpression(h!("(line.Size.X - shape.Size.X) / 2.0"))?;
        middle.SetReferenceParameter(h!("line"), &line)?;
        middle.SetReferenceParameter(h!("shape"), &shape)?;
        shape.StartAnimation(h!("Offset.X"), &middle)?;
        let drop = paint.c.CreateSpriteVisual()?;
        drop.SetSize(v2(DOT, DOT))?;
        drop.SetCenterPoint(v3(DOT / 2.0, DOT / 2.0))?;
        let middle = paint.c.CreateExpressionAnimationWithExpression(&HSTRING::from(format!("(line.Size.X - {DOT:.1}) / 2.0")))?;
        middle.SetReferenceParameter(h!("line"), &line)?;
        drop.StartAnimation(h!("Offset.X"), &middle)?;
        for v in [&line.cast::<Visual>()?, &drop.cast()?] { visual.Children()?.InsertAtTop(v)?; }
        visual.SetOpacity(0.0)?;
        visual.SetOffset(v3(INSET, HEIGHT - 2.0 * HIGH))?;
        Ok(Self { paint, timers, visual, drop, line, shape, parts: vec![], long: Spring::rest(DOT as f64), clock: Instant::now(), look, scale, width: 0.0, notes: vec![], out: false, closes: false })
    }

    pub fn is_there(&self) -> bool { !self.notes.is_empty() || self.out }
    pub fn is_for(&self, look: &Look, scale: f32) -> bool { *look == self.look && scale == self.scale }

    fn long(&self) -> f32 { whole((self.width - 2.0 * INSET).max(DOT), self.scale) }

    /// The width of the front card.
    pub fn set_width(&mut self, w: f32, how: Go) -> Result<()> {
        if w == self.width { return Ok(()) }
        self.width = w;
        self.paint.motion.go(&self.line, h!("Size.X"), self.long(), GLIDE, how)?;
        if self.out && !self.closes { self.run(self.long(), (GLIDE, 1.0))?; }
        self.arrange()
    }

    /// Below the card down to the edge of the screen, which stops the mouse.
    pub fn has(&self, x: f32, y: f32) -> bool { !self.notes.is_empty() && y >= HEIGHT && (0.0..self.width).contains(&x) }

    pub fn show(&mut self, new: &[Note]) -> Result<()> {
        if new == self.notes { return Ok(()) }
        let old = std::mem::replace(&mut self.notes, new.to_vec());
        if new.is_empty() { return self.leave() }
        let arrives = !self.out;
        if arrives { self.arrive(&new[0])?; }
        if new.len() != self.parts.len() {
            self.line.Children()?.RemoveAll()?;
            self.parts = new.iter().map(|_| Gauge::bar(self.paint.clone(), whole(HIGH, self.scale))).collect::<Result<_>>()?;
            for p in &self.parts { self.line.Children()?.InsertAtTop(&p.visual)?; }
            self.arrange()?;
        }
        for (p, n) in self.parts.iter().zip(new) { p.color(self.look.line(n.color), numbers::track(&self.look))?; }
        let news = arrives || new.iter().any(|n| n.tells != Tells::Runs && !old.iter().any(|b| n.goes_on(b)));
        // What has happened has its colour from the first drop on. What still runs fills afterwards.
        if arrives { for (p, _) in self.parts.iter_mut().zip(new).filter(|(_, n)| n.closed() == 1.0) { p.jump(1.0)?; } }
        if news { self.closes = true; self.timers.set(CLOSE, if arrives { 420 } else { 60 }); } else if !self.closes { self.fill()?; }
        Ok(())
    }

    fn fill(&mut self) -> Result<()> { for (p, n) in self.parts.iter_mut().zip(&self.notes) { p.set(n.closed())?; } Ok(()) }

    /// All parts are equally long and together as long as the line.
    fn arrange(&mut self) -> Result<()> {
        let (n, all) = (self.parts.len() as f32, self.long());
        let one = (all - BETWEEN * (n - 1.0)) / n;
        for (i, p) in self.parts.iter_mut().enumerate() {
            p.set_wide(one)?;
            p.visual.SetOffset(v3(whole(i as f32 * (one + BETWEEN), self.scale), 0.0))?;
        }
        Ok(())
    }

    fn run(&mut self, to: f32, how: (f64, f64)) -> Result<()> {
        self.long.swing(self.clock.elapsed().as_secs_f64(), to as f64, how);
        self.paint.motion.follow(&self.shape, h!("Size.X"), &self.long)
    }

    fn arrive(&mut self, lead: &Note) -> Result<()> {
        self.out = true;
        self.timers.stop(STILL);
        let m = &self.paint.motion;
        self.drop.SetBrush(&self.paint.dot(DOT, if lead.closed() == 1.0 { self.look.line(lead.color) } else { numbers::track(&self.look) }, self.scale)?)?;
        for (what, v) in [(h!("Opacity"), 1.0), (h!("Scale.Y"), 1.0)] { m.go(&self.drop, what, v, 0.0, Go::Jump)?; }
        m.spring(&self.visual, h!("Opacity"), 1.0, FX_FAST)?;
        let mut fall = Spring::rest((HEIGHT - 2.0 * HIGH) as f64);
        fall.swing(0.0, whole(HEIGHT + GAP, self.scale) as f64, (0.34, 0.7));
        m.follow(&self.visual, h!("Offset.Y"), &fall)?;
        self.timers.set(SPREAD, 110);
        Ok(())
    }

    fn leave(&mut self) -> Result<()> {
        if !std::mem::replace(&mut self.out, false) { return Ok(()) }
        for t in [CLOSE, SPREAD] { self.timers.stop(t); }
        self.closes = false;
        self.run(DOT, (0.30, 1.0))?;
        let m = &self.paint.motion;
        m.spring_from(&self.visual, h!("Offset.Y"), HEIGHT - 2.0 * HIGH, QUICK, 150, 0.0)?;
        m.spring_from(&self.visual, h!("Opacity"), 0.0, FX_FAST, 190, 0.0)?;
        self.timers.set(STILL, 420);
        Ok(())
    }

    pub fn timer(&mut self, id: usize) -> Result<()> {
        self.timers.stop(id);
        match id {
            SPREAD => {
                self.run(self.long(), RUNS)?;
                let m = &self.paint.motion;
                m.spring(&self.drop, h!("Scale.Y"), HIGH / DOT, QUICK)?;
                m.spring_from(&self.drop, h!("Opacity"), 0.0, FX, 90, 0.0)?;
            }
            CLOSE => { self.closes = false; self.fill()?; }
            STILL => { self.line.Children()?.RemoveAll()?; self.parts.clear(); }
            _ => {}
        }
        Ok(())
    }
}

impl Drop for Stripe { fn drop(&mut self) { for id in 0..TIMERS { self.timers.stop(id); } } }
