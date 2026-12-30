//! Shows a share of something, as a ring or as a bar.
use journal::Result;
use crate::draw::Painter;
use crate::shell::v2;
use crate::spring::GLIDE;
use std::rc::Rc;
use windows::UI::Color;
use windows::UI::Composition::*;
use windows::core::*;

/// Too small to be seen as a movement. A timer does this every second, and dwm would draw all the time.
pub const SMALL_STEP: f32 = 0.02;

enum Moves { Ring(CompositionEllipseGeometry), Bar { value: CompositionRoundedRectangleGeometry, track: CompositionRoundedRectangleGeometry, wide: f32, high: f32 } }

pub struct Gauge {
    paint: Rc<Painter>,
    pub visual: Visual,
    moves: Moves,
    value: CompositionSpriteShape,
    track: CompositionSpriteShape,
    /// Of a ring. 0: it is a bar.
    stroke: f32,
    share: f32,
}

impl Gauge {
    pub fn ring(paint: Rc<Painter>, side: f32, stroke: f32) -> Result<Self> {
        let c = paint.c.clone();
        let v = c.CreateShapeVisual()?;
        v.SetSize(v2(side, side))?;
        let circle = || -> Result<_> {
            let g = c.CreateEllipseGeometry()?;
            g.SetCenter(v2(side / 2.0, side / 2.0))?;
            g.SetRadius(v2((side - stroke) / 2.0, (side - stroke) / 2.0))?;
            let s = c.CreateSpriteShapeWithGeometry(&g)?;
            s.SetStrokeThickness(stroke)?;
            v.Shapes()?.Append(&s)?;
            Ok((g, s))
        };
        let ((_, track), (g, value)) = (circle()?, circle()?);
        g.SetTrimEnd(0.0)?;
        // It begins at the top and goes clockwise by itself.
        value.SetStrokeStartCap(CompositionStrokeCap::Round)?;
        value.SetStrokeEndCap(CompositionStrokeCap::Round)?;
        // A round end without any length would be a dot.
        value.SetStrokeThickness(0.0)?;
        Ok(Self { paint, visual: v.cast()?, moves: Moves::Ring(g), value, track, stroke, share: 0.0 })
    }

    /// Has no width until it gets one.
    pub fn bar(paint: Rc<Painter>, high: f32) -> Result<Self> {
        let (c, h) = (paint.c.clone(), high);
        let v = c.CreateShapeVisual()?;
        let line = || -> Result<_> {
            let g = c.CreateRoundedRectangleGeometry()?;
            g.SetCornerRadius(v2(h / 2.0, h / 2.0))?;
            let s = c.CreateSpriteShapeWithGeometry(&g)?;
            v.Shapes()?.Append(&s)?;
            Ok((g, s))
        };
        let ((back, track), (front, value)) = (line()?, line()?);
        Ok(Self { paint, visual: v.cast()?, moves: Moves::Bar { value: front, track: back, wide: 0.0, high }, value, track, stroke: 0.0, share: 0.0 })
    }

    /// Another width, at once.
    pub fn set_wide(&mut self, w: f32) -> Result<()> {
        let Moves::Bar { value, track, wide, high } = &mut self.moves else { return Ok(()) };
        if w == *wide { return Ok(()) }
        *wide = w;
        self.visual.SetSize(v2(w, *high))?;
        track.SetSize(v2(w, *high))?;
        value.StopAnimation(h!("Size.X"))?;
        Ok(value.SetSize(v2(filled(w, self.share), *high))?)
    }

    pub fn color(&self, value: Color, track: Color) -> Result<()> {
        let brush = |c| self.paint.c.CreateColorBrushWithColor(c);
        for (s, c) in [(&self.value, value), (&self.track, track)] {
            if self.stroke > 0.0 { s.SetStrokeBrush(&brush(c)?)? } else { s.SetFillBrush(&brush(c)?)? }
        }
        Ok(())
    }

    /// Is at this share at once.
    pub fn jump(&mut self, share: f32) -> Result<()> {
        self.share = share;
        match &self.moves {
            Moves::Ring(g) => { self.value.SetStrokeThickness(if share > 0.0 { self.stroke } else { 0.0 })?; g.StopAnimation(h!("TrimEnd"))?; Ok(g.SetTrimEnd(share)?) }
            Moves::Bar { value, wide, high, .. } => { value.StopAnimation(h!("Size.X"))?; Ok(value.SetSize(v2(filled(*wide, share), *high))?) }
        }
    }

    /// Glides to a share from 0 to 1.
    pub fn set(&mut self, share: f32) -> Result<()> {
        if share == self.share { return Ok(()) }
        if share > 0.0 && (share - self.share).abs() < SMALL_STEP { return self.jump(share) }
        self.share = share;
        let m = &self.paint.motion;
        match &self.moves {
            Moves::Ring(g) => {
                self.value.SetStrokeThickness(if share > 0.0 { self.stroke } else { 0.0 })?;
                m.spring(g, h!("TrimEnd"), share, 2.0 * GLIDE)
            }
            Moves::Bar { value, wide, .. } => m.spring(value, h!("Size.X"), filled(*wide, share), 2.0 * GLIDE),
        }
    }
}

/// Never shorter than its round ends.
fn filled(wide: f32, share: f32) -> f32 { if share > 0.0 { (wide * share).max(4.0) } else { 0.0 } }
