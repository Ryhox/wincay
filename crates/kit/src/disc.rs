//! The sign beside the card: a round piece that comes loose from its end like a drop. The ring in it shows how far
//! something is and closes when it is over. Then it rests until the user has looked. The neck of the drop is a sheet of
//! small pictures, and the place of the drop picks the one that fits. The sheet is only there while the drop moves.
use journal::Result;
use crate::draw::Painter;
use crate::drop::{self, HOME, R, TEAR};
use crate::logo;
use crate::look::{Face, Font, Look};
use crate::meter::Gauge;
use crate::notes::{self, Ink, Note, Tells};
use crate::numbers;
use crate::settings::Rgb;
use crate::shell::{HEIGHT, MARK, only_newest, swap, v2, v3};
use crate::spring::*;
use crate::timers::Timers;
use crate::turn::Which;
use std::rc::Rc;
use std::time::Instant;
use windows::UI::Color;
use windows::UI::Composition::*;
use windows::core::*;
use windows_numerics::Vector3;

/// From the card to the far end of the drop.
pub const WIDE: f32 = HOME + R;
/// So far it can be seen beyond that: it swings over its place, and the number sticks out.
pub const OVER: f32 = 6.0;
/// Between two pictures of the neck, and how many of them stand side by side on the sheet.
const STEP: f32 = 0.5;
const COLUMNS: usize = 10;
const PICTURES: usize = ((TEAR + R) / STEP) as usize + 1;
/// The torn ends need so long to draw back, in seconds.
const RECOIL: f64 = 0.13;

const STROKE: f32 = 3.0;
const ICON: f32 = 16.0;
/// Two icons that share the ring: their size, and how far each is away from the middle.
const HALF: f32 = 12.0;
const APART: f32 = 4.5;
const BADGE: f32 = 15.0;
const DIGIT: Font = Font::new(Face::Small, 10.0, 12.0, true);
/// The check mark, in a box as large as the icon.
const CHECK: [(f32, f32); 3] = [(2.6, 8.6), (6.3, 12.2), (13.2, 4.6)];
/// The icon needs so long to the card, in seconds.
const FLIGHT: f64 = 0.30;

const WHITE: Color = crate::look::grey(255, 255);

const CLOSE: usize = 0;
const TICK: usize = 1;
const REST: usize = 2;
/// Both icons change places once.
const TURN: usize = 3;
/// The drop has arrived, here or back in the card.
const STILL: usize = 4;
const LANDED: usize = 5;
pub const TIMERS: usize = 6;

pub struct Disc {
    paint: Rc<Painter>,
    timers: Timers,
    /// Lies behind the cards. Its left edge is the right edge of the front card.
    pub visual: ContainerVisual,
    /// Lies above the cards: the icon on its way into the card.
    pub over: ContainerVisual,
    /// "X" is where the middle of the drop is.
    p: CompositionPropertySet,
    at: Spring,
    clock: Instant,
    /// Everything that is liquid has this colour.
    ink: CompositionColorBrush,
    necks: ContainerVisual,
    /// The torn end on the drop. It moves with it.
    tail: ContainerVisual,
    plate: SpriteVisual,
    ring: Gauge,
    icons: ContainerVisual,
    check: ContainerVisual,
    badge: ContainerVisual,
    /// Of the front card.
    width: f32,
    corner: f32,
    look: Look,
    scale: f32,
    notes: Vec<Note>,
    out: bool,
    /// The front card has no background, so there is nothing a drop could come loose from. It grows like a bubble.
    bare: bool,
    /// The ring has not closed yet.
    closes: bool,
    /// The icon only comes after the check mark.
    late: bool,
    /// The icons have changed places.
    turned: bool,
    hover: bool,
}

impl Disc {
    pub fn new(paint: Rc<Painter>, timers: Timers, look: Look, scale: f32) -> Result<Self> {
        let c = paint.c.clone();
        let layer = || c.CreateContainerVisual();
        let (visual, over, necks, tail, icons, check, badge) = (layer()?, layer()?, layer()?, layer()?, layer()?, layer()?, layer()?);
        let p = c.CreatePropertySet()?;
        for (what, v) in [(h!("X"), -R), (h!("Bare"), 0.0)] { p.InsertScalar(what, v)?; }
        let ink = c.CreateColorBrush()?;
        // Nothing of the drop is seen on the card, also if the card has no background.
        let (round, ball) = (layer()?, layer()?);
        round.SetOffset(v3(0.0, -4.0))?;
        round.SetSize(v2(WIDE + 2.0 * OVER, HEIGHT + 8.0))?;
        round.SetClip(&c.CreateInsetClip()?)?;
        ball.SetOffset(v3(-2.0 * R, 4.0))?;
        ball.SetCenterPoint(v3(R, R))?;
        let size = format!("Lerp(1.0, Clamp(p.X / {HOME:.1}, 0.0, 1.1), p.Bare)");
        for (what, rule) in [(h!("Offset.X"), format!("p.X - {R:.1}")), (h!("Scale.X"), size.clone()), (h!("Scale.Y"), size)] {
            let e = c.CreateExpressionAnimationWithExpression(&HSTRING::from(rule))?;
            e.SetReferenceParameter(h!("p"), &p)?;
            ball.StartAnimation(what, &e)?;
        }
        let ring = Gauge::ring(paint.clone(), MARK, STROKE)?;
        ring.visual.SetOffset(v3((HEIGHT - MARK) / 2.0, (HEIGHT - MARK) / 2.0))?;
        let (drop, plate) = (c.CreateSpriteVisual()?, c.CreateSpriteVisual()?);
        for v in [&drop, &plate] { v.SetSize(v2(HEIGHT, HEIGHT))?; }
        plate.SetOpacity(0.0)?;
        for v in [&icons, &check] { v.SetOffset(v3(R, R))?; }
        for v in [&tail.cast::<Visual>()?, &drop.cast()?, &plate.cast()?, &ring.visual, &icons.cast()?, &check.cast()?, &badge.cast()?] { ball.Children()?.InsertAtTop(v)?; }
        round.Children()?.InsertAtTop(&ball)?;
        for v in [&necks, &round] { visual.Children()?.InsertAtTop(v)?; }
        visual.SetOpacity(0.0)?;
        let d = Self {
            paint, timers, visual, over, p, at: Spring::rest(-R as f64), clock: Instant::now(), ink, necks, tail, plate, ring, icons, check, badge, width: 0.0, corner: 0.0, look, scale, notes: vec![], out: false, bare: false, closes: false, late: false, turned: false, hover: false,
        };
        drop.SetBrush(&d.cut(&d.paint.dot(HEIGHT, WHITE, scale)?)?)?;
        Ok(d)
    }

    /// Is simply there, in place of one with other colours.
    pub fn replace(&mut self, old: &Self) -> Result<()> {
        (self.out, self.notes, self.corner, self.turned, self.at) = (true, old.notes.clone(), old.corner, old.turned, Spring::rest(HOME as f64));
        self.p.InsertScalar(h!("X"), HOME)?;
        self.ink.SetColor(crate::look::solid(old.look.color))?;
        self.paint.motion.tint(&self.ink, crate::look::solid(self.look.color), GLIDE)?;
        self.visual.SetOpacity(1.0)?;
        if let Some(n) = self.notes.first() { self.ring.color(self.look.line(n.color), numbers::track(&self.look))?; self.ring.set(n.closed())?; }
        self.draw_icons(Go::Jump)?;
        self.draw_badge(self.notes.len(), true)
    }

    fn now(&self) -> f64 { self.clock.elapsed().as_secs_f64() }

    /// The colour of the drop in this form.
    fn cut(&self, form: &CompositionSurfaceBrush) -> Result<CompositionMaskBrush> {
        let m = self.paint.c.CreateMaskBrush()?;
        m.SetSource(&self.ink)?;
        m.SetMask(form)?;
        Ok(m)
    }

    /// It can be seen, or still needs its room.
    pub fn is_there(&self) -> bool { !self.notes.is_empty() || self.out }
    pub fn is_for(&self, look: &Look, scale: f32) -> bool { *look == self.look && scale == self.scale }

    /// The width of the front card.
    pub fn set_width(&mut self, w: f32, how: Go) -> Result<()> { self.width = w; self.paint.motion.go(&self.visual, h!("Offset.X"), w, GLIDE, how) }

    pub fn has(&self, x: f32) -> bool { !self.notes.is_empty() && (self.width + HOME - R..self.width + WIDE + OVER).contains(&x) }

    /// `corner`: of the front card. `from`: its colour at this end, if it has one.
    pub fn show(&mut self, new: &[Note], corner: f32, from: impl FnOnce() -> Option<Color>) -> Result<()> {
        if new == self.notes { return Ok(()) }
        self.corner = corner;
        let old = std::mem::replace(&mut self.notes, new.to_vec());
        let Some(lead) = new.first() else { return self.leave(from()) };
        let arrives = !self.out;
        if arrives { self.arrive(from())?; }
        let news = lead.tells != Tells::Runs && !old.iter().any(|b| lead.goes_on(b));
        if arrives || old.first().is_none_or(|b| b.color != lead.color) { self.ring.color(self.look.line(lead.color), numbers::track(&self.look))?; }
        let hidden = self.late;
        if news {
            // Of the same thing it closes from where it is.
            if !old.iter().any(|b| b.who == lead.who) { self.ring.set(0.0)?; }
            for t in [TICK, REST, TURN] { self.timers.stop(t); }
            (self.closes, self.late) = (true, lead.good && !self.paint.motion.still());
            self.timers.set(CLOSE, if arrives { 280 } else { 60 });
        } else if !self.closes { self.ring.set(lead.closed())?; }
        let shows = |all: &[Note]| (all.first().map(|n| (n.ink.clone(), n.tint)), notes::pair(all).map(|n| (n.ink.clone(), n.tint)));
        if arrives || shows(&old) != shows(new) { self.turned = false; self.draw_icons(if arrives { Go::Jump } else { Go::Glide(0.0) })?; }
        if self.late != hidden || self.late && arrives { self.paint.motion.spring(&self.icons, h!("Opacity"), !self.late as u8 as f32, FX_FAST)?; }
        if arrives || old.len() != new.len() { self.draw_badge(new.len(), arrives)?; }
        if !news && notes::pair(new).is_some() && !self.turned { self.timers.set(TURN, 700); }
        Ok(())
    }

    fn arrive(&mut self, from: Option<Color>) -> Result<()> {
        let now = self.now();
        let (paint, ground) = (self.paint.clone(), crate::look::solid(self.look.color));
        let m = &paint.motion;
        if (self.at.at(now).0 - self.at.target).abs() < 0.5 {
            self.bare(from.is_none())?;
            self.at = Spring::rest(self.home());
            self.ink.StopAnimation(h!("Color"))?;
            self.ink.SetColor(from.unwrap_or(ground))?;
        }
        self.at.swing(now, HOME as f64, DROP);
        self.out = true;
        self.draw_necks()?;
        let torn = self.at.passes(TEAR as f64).unwrap_or(0.0);
        for v in [&self.necks, &self.tail] { if let Ok(end) = v.Children()?.First()?.Current() { m.ramp(&end, h!("Scale.X"), (1.0, 0.0), torn, RECOIL)?; } }
        self.visual.StopAnimation(h!("Opacity"))?;
        self.visual.SetOpacity(1.0)?;
        m.follow(&self.p, h!("X"), &self.at)?;
        m.tint(&self.ink, ground, 2.0 * GLIDE)?;
        // What is in it comes when the drop is large enough.
        let wait = if self.bare { 60 } else { 170 };
        for v in [&self.ring.visual, &self.icons.cast()?, &self.badge.cast()?] {
            v.SetOpacity(0.0)?;
            m.spring_from(v, h!("Opacity"), 1.0, FX, wait, 0.0)?;
        }
        self.icons.SetScale(Vector3 { x: 0.5, y: 0.5, z: 1.0 })?;
        for axis in [h!("Scale.X"), h!("Scale.Y")] { m.spring_from(&self.icons, axis, 1.0, 1.4 * GLIDE, wait, 0.0)?; }
        self.timers.set(STILL, (self.at.lasts() * 1000.0) as u32 + 60);
        Ok(())
    }

    fn bare(&mut self, on: bool) -> Result<()> { self.bare = on; Ok(self.p.InsertScalar(h!("Bare"), on as u8 as f32)?) }

    /// Where the drop is while it is not there.
    fn home(&self) -> f64 { if self.bare { 0.0 } else { -R as f64 } }

    /// Flows back into the card.
    fn leave(&mut self, to: Option<Color>) -> Result<()> {
        if !std::mem::replace(&mut self.out, false) { return Ok(()) }
        for t in [CLOSE, TICK, REST, TURN] { self.timers.stop(t); }
        (self.closes, self.late) = (false, false);
        let now = self.now();
        self.bare(to.is_none())?;
        self.at.swing(now, self.home(), BACK);
        self.draw_necks()?;
        for v in [&self.necks, &self.tail] { if let Ok(end) = v.Children()?.First()?.Current() { end.SetScale(v3(0.0, 1.0))?; } }
        let m = &self.paint.motion;
        m.follow(&self.p, h!("X"), &self.at)?;
        if let Some(c) = to { m.tint(&self.ink, c, 1.5 * GLIDE)?; }
        for v in [&self.ring.visual, &self.icons.cast()?, &self.check.cast()?, &self.badge.cast()?, &self.plate.cast()?] { m.spring(v, h!("Opacity"), 0.0, FX_FAST)?; }
        self.timers.set(STILL, (self.at.lasts() * 1000.0) as u32 + 20);
        Ok(())
    }

    /// The neck in every stage, and both ends after it has torn. The first child of each layer is the end.
    fn draw_necks(&self) -> Result<()> {
        if self.bare { return Ok(()) }
        let c = &self.paint.c;
        let left = self.corner.min(R).ceil() + 2.0;
        let wide = ((left + TEAR + 2.0) * self.scale).ceil() / self.scale;
        let rows = PICTURES.div_ceil(COLUMNS);
        let place = |i: usize| ((i % COLUMNS) as f32 * wide, (i / COLUMNS) as f32 * HEIGHT);
        let all: Vec<Vec<_>> = (0..PICTURES).map(|i| { let (x, y) = place(i); drop::neck(i as f32 * STEP - R + 0.01, self.corner).into_iter().map(|p| (p.0 + x + left, p.1 + y)).collect() }).collect();
        let size = (COLUMNS as f32 * wide, rows as f32 * HEIGHT);
        let brush = self.cut(&self.paint.outlines(&all, WHITE, size, self.scale)?)?;
        // A window on the sheet, from x on.
        let window = |x: f32, w: f32| -> Result<(ContainerVisual, SpriteVisual)> {
            let (v, sheet) = (c.CreateContainerVisual()?, c.CreateSpriteVisual()?);
            v.SetSize(v2(w, HEIGHT))?;
            v.SetClip(&c.CreateInsetClip()?)?;
            sheet.SetSize(v2(size.0, size.1))?;
            sheet.SetBrush(&brush)?;
            let last = place(PICTURES - 1);
            sheet.SetOffset(v3(-last.0 - x, -last.1))?;
            v.Children()?.InsertAtTop(&sheet)?;
            Ok((v, sheet))
        };
        let rule = |on: &CompositionObject, what: &HSTRING, rule: String| -> Result<()> {
            let e = c.CreateExpressionAnimationWithExpression(&HSTRING::from(rule))?;
            e.SetReferenceParameter(h!("p"), &self.p)?;
            Ok(on.StartAnimation(what, &e)?)
        };
        let (thin, begins) = drop::torn(self.corner);
        let (neck, sheet) = window(0.0, wide)?;
        neck.SetOffset(v3(-left, 0.0))?;
        rule(&neck.cast()?, h!("Opacity"), format!("p.X < {TEAR:.1} ? 1.0 : 0.0"))?;
        let picture = format!("Clamp(Floor((p.X + {R:.1}) / {STEP:.1} + 0.5), 0.0, {:.1})", (PICTURES - 1) as f32);
        rule(&sheet.cast()?, h!("Offset.X"), format!("-{wide:.4} * Mod({picture}, {COLUMNS:.1})", COLUMNS = COLUMNS as f32))?;
        rule(&sheet.cast()?, h!("Offset.Y"), format!("-{HEIGHT:.1} * Floor({picture} / {COLUMNS:.1})", COLUMNS = COLUMNS as f32))?;
        let end = window(0.0, left + thin)?.0;
        end.SetOffset(v3(-left, 0.0))?;
        end.SetCenterPoint(v3(left, 0.0))?;
        let tail = window(left + thin, TEAR + 2.0 - thin)?.0;
        tail.SetOffset(v3(thin - TEAR + R, 0.0))?;
        tail.SetCenterPoint(v3(begins - thin, 0.0))?;
        for v in [&end, &tail] { rule(&v.cast()?, h!("Opacity"), format!("p.X < {TEAR:.1} ? 0.0 : 1.0"))?; }
        for (layer, all) in [(&self.necks, vec![end, neck]), (&self.tail, vec![tail])] {
            layer.Children()?.RemoveAll()?;
            for v in all { layer.Children()?.InsertAtTop(&v)?; }
        }
        Ok(())
    }

    fn brush(&self, n: &Note, side: f32) -> Result<CompositionBrush> { brush(&self.paint, &self.look, &n.ink, n.tint, side, self.scale) }

    /// One icon in the middle, or two that share the place. Everything is counted from the middle.
    fn draw_icons(&self, how: Go) -> Result<()> {
        let c = &self.paint.c;
        let both = c.CreateSpriteVisual()?;
        let Some(lead) = self.notes.first() else { return Ok(()) };
        let all = match notes::pair(&self.notes) { None => vec![(lead, ICON, 0.0)], Some(b) => vec![(b, HALF, if self.turned { -APART } else { APART }), (lead, HALF, if self.turned { APART } else { -APART })] };
        for (n, side, at) in all {
            let v = c.CreateSpriteVisual()?;
            v.SetSize(v2(side, side))?;
            v.SetCenterPoint(v3(side / 2.0, side / 2.0))?;
            v.SetOffset(v3(at - side / 2.0, at * 0.8 - side / 2.0))?;
            v.SetBrush(&self.brush(n, side)?)?;
            // It stays upright while both go round each other.
            let upright = c.CreateExpressionAnimationWithExpression(h!("-both.RotationAngleInDegrees"))?;
            upright.SetReferenceParameter(h!("both"), &both)?;
            v.StartAnimation(h!("RotationAngleInDegrees"), &upright)?;
            both.Children()?.InsertAtTop(&v)?;
        }
        swap(&self.paint.motion, &self.icons, &both, how)
    }

    /// The number of cards that have something to say, if it is more than one.
    fn draw_badge(&self, count: usize, arrives: bool) -> Result<()> {
        let v = self.paint.c.CreateSpriteVisual()?;
        if count > 1 {
            v.SetSize(v2(BADGE, BADGE))?;
            v.SetBrush(&self.paint.dot(BADGE, self.look.text, self.scale)?)?;
            let n = self.paint.c.CreateSpriteVisual()?;
            n.SetSize(v2(BADGE, BADGE))?;
            n.SetBrush(&self.paint.word(&count.to_string(), DIGIT, self.look.under_ink(), (BADGE, BADGE), self.scale)?)?;
            v.Children()?.InsertAtTop(&n)?;
            // On the ring's upper right.
            v.SetOffset(v3(R + 14.0 - BADGE / 2.0, R - 14.0 - BADGE / 2.0))?;
        }
        swap(&self.paint.motion, &self.badge, &v, if arrives { Go::Jump } else { Go::Glide(0.0) })
    }

    fn show_check(&self, on: bool) -> Result<()> {
        let m = &self.paint.motion;
        if !on { return m.spring(&self.check, h!("Opacity"), 0.0, FX) }
        let color = self.look.line(self.notes.first().map_or(Rgb([255; 3]), |n| n.color));
        let v = self.paint.c.CreateSpriteVisual()?;
        v.SetSize(v2(ICON, ICON))?;
        v.SetBrush(&self.paint.strokes(&[CHECK.to_vec()], 2.2, color, (ICON, ICON), self.scale)?)?;
        v.SetOffset(v3(-ICON / 2.0, -ICON / 2.0))?;
        // It is drawn from the left to the right.
        let clip = self.paint.c.CreateInsetClip()?;
        clip.SetRightInset(ICON)?;
        v.SetClip(&clip)?;
        self.check.Children()?.RemoveAll()?;
        self.check.Children()?.InsertAtTop(&v)?;
        self.check.StopAnimation(h!("Opacity"))?;
        self.check.SetOpacity(1.0)?;
        m.spring(&clip, h!("RightInset"), 0.0, 1.4 * GLIDE)
    }

    pub fn timer(&mut self, id: usize) -> Result<()> {
        self.timers.stop(id);
        match id {
            CLOSE => {
                if let Some(n) = self.notes.first() { self.ring.set(n.closed())?; }
                if self.late { self.timers.set(TICK, 420) } else { self.rest(500) }
            }
            TICK => { self.show_check(true)?; self.timers.set(REST, 1300); }
            REST => {
                self.show_check(false)?;
                self.paint.motion.spring_from(&self.icons, h!("Opacity"), 1.0, FX, 80, 0.0)?;
                self.rest(900);
            }
            TURN => if let Some(both) = self.icons.Children()?.into_iter().last().filter(|_| notes::pair(&self.notes).is_some()) {
                self.turned = true;
                let mut s = Spring::rest(0.0);
                s.swing(0.0, 180.0, (0.8, 0.72));
                self.paint.motion.follow(&both, h!("RotationAngleInDegrees"), &s)?;
            },
            STILL => {
                for v in [&self.necks, &self.tail] { v.Children()?.RemoveAll()?; }
                if self.out { for v in [&self.icons, &self.badge] { only_newest(&v.Children()?)?; } } else {
                    self.visual.SetOpacity(0.0)?;
                    self.ring.set(0.0)?;
                    for v in [&self.icons, &self.check, &self.badge] { v.Children()?.RemoveAll()?; }
                }
            }
            LANDED => self.over.Children()?.RemoveAll()?,
            _ => {}
        }
        Ok(())
    }

    /// The ring is closed. Two icons change places once, so that one sees that there are two.
    fn rest(&mut self, soon: u32) {
        (self.closes, self.late) = (false, false);
        if notes::pair(&self.notes).is_some() && !self.turned { self.timers.set(TURN, soon); }
    }

    pub fn hover(&mut self, on: bool) -> Result<()> {
        if std::mem::replace(&mut self.hover, on) == on { return Ok(()) }
        if on { self.plate.SetBrush(&self.paint.dot(HEIGHT, self.look.hover, self.scale)?)?; }
        self.paint.motion.spring(&self.plate, h!("Opacity"), on as u8 as f32, if on { FX_FAST } else { FX })
    }

    /// The icon of this card glides to the place where the card has it, while the drop flows back. `mark`: the icon on the
    /// card and its size. It is not seen before the other one has arrived.
    pub fn fly(&self, who: Which, (mark, side): (&ContainerVisual, f32)) -> Result<()> {
        let m = &self.paint.motion;
        let Some(n) = self.notes.iter().find(|n| n.who == who).filter(|_| self.out && !m.still()) else { return Ok(()) };
        let v = self.paint.c.CreateSpriteVisual()?;
        v.SetSize(v2(side, side))?;
        v.SetCenterPoint(v3(side / 2.0, side / 2.0))?;
        v.SetBrush(&self.brush(n, side)?)?;
        v.SetOffset(v3(self.width + HOME - side / 2.0, R - side / 2.0))?;
        v.SetScale(Vector3 { x: ICON / side, y: ICON / side, z: 1.0 })?;
        self.over.Children()?.RemoveAll()?;
        self.over.Children()?.InsertAtTop(&v)?;
        self.icons.StopAnimation(h!("Opacity"))?;
        self.icons.SetOpacity(0.0)?;
        m.spring(&v, h!("Offset.X"), R - side / 2.0, 1.2 * GLIDE)?;
        for axis in [h!("Scale.X"), h!("Scale.Y")] {
            m.spring(&v, axis, 1.0, 1.2 * GLIDE)?;
            m.ramp(mark, axis, (0.0, 1.0), FLIGHT, 0.001)?;
        }
        m.spring_from(&v, h!("Opacity"), 0.0, FX_FAST, (FLIGHT * 1000.0) as i64 + 20, 0.0)?;
        self.timers.set(LANDED, 600);
        Ok(())
    }
}

/// What stands for a card, as large as this.
pub fn brush(paint: &Painter, look: &Look, ink: &Ink, tint: Rgb, side: f32, scale: f32) -> Result<CompositionBrush> {
    let color = look.line(tint);
    Ok(match ink {
        Ink::Logo => paint.outline(&logo::CLAUDE, logo::BOX, color, side, scale),
        Ink::Glyph(g) => paint.text(g, Font::new(Face::Icon, side, side, false), color, (side, side), scale),
        Ink::Picture(p) => paint.picture(p, side, scale),
    }?.cast()?)
}

impl Drop for Disc { fn drop(&mut self) { for id in 0..TIMERS { self.timers.stop(id); } } }
