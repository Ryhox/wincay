//! The form of a card: one height, one width, the same corners, a background, and a plate under the mouse. All
//! cards of a stack are built on this, so their forms cannot differ.
use journal::Result;
use crate::draw::Painter;
use crate::look::Look;
use crate::spring::*;
use std::rc::Rc;
use windows::UI::Composition::*;
use windows::core::*;
use windows_numerics::{Vector2, Vector3};

pub const HEIGHT: f32 = 40.0;
/// Widest card there is.
pub const WIDEST: f32 = crate::settings::WIDTH.1;
/// The picture at the left end: the logo, or an icon.
pub const MARK: f32 = 32.0;
/// Where the text begins beside a ring and beside a smaller picture, so that the gap is always as wide as on the music card.
pub const TEXT_X: (f32, f32) = (46.0, 40.0);
/// Between the text and the buttons, and behind them.
pub const BESIDE: (f32, f32) = (8.0, 6.0);

pub fn v2(x: f32, y: f32) -> Vector2 { Vector2 { x, y } }
pub fn v3(x: f32, y: f32) -> Vector3 { Vector3 { x, y, z: 0.0 } }

/// On whole pixels, so that edges stay sharp.
pub fn whole(v: f32, scale: f32) -> f32 { (v * scale).round() / scale }

/// Cuts a visual to a box with round corners.
pub fn rounded(c: &Compositor, v: &ContainerVisual, (w, h): (f32, f32), radius: f32) -> Result<CompositionRoundedRectangleGeometry> {
    let g = c.CreateRoundedRectangleGeometry()?;
    g.SetSize(v2(w, h))?;
    g.SetCornerRadius(v2(radius, radius))?;
    v.SetClip(&c.CreateGeometricClipWithGeometry(&g)?)?;
    Ok(g)
}

/// Glides the corners of a shape to another radius.
pub fn bend(m: &Motion, shape: &CompositionRoundedRectangleGeometry, radius: f32) -> Result<()> {
    for axis in [h!("CornerRadius.X"), h!("CornerRadius.Y")] { m.spring(shape, axis, radius, GLIDE)?; }
    Ok(())
}

/// Keeps at most the newest layer. An outgoing one is only there while it fades.
pub fn only_newest(layers: &VisualCollection) -> Result<()> {
    while layers.Count()? > 1 { layers.Remove(&layers.First()?.Current()?)?; }
    Ok(())
}

/// Puts a new picture in place of the old one. The caller has to tidy up with `only_newest` once the old one has faded.
pub fn swap(m: &Motion, on: &ContainerVisual, new: &SpriteVisual, how: Go) -> Result<()> {
    let layers = on.Children()?;
    only_newest(&layers)?;
    if how == Go::Jump { layers.RemoveAll()?; } else {
        if let Ok(old) = layers.First()?.Current() { m.spring(&old, h!("Opacity"), 0.0, FX_FAST)?; }
        new.SetOpacity(0.0)?;
        m.spring(new, h!("Opacity"), 1.0, FX)?;
    }
    Ok(layers.InsertAtTop(new)?)
}

pub struct Shell {
    paint: Rc<Painter>,
    /// What the card shows goes in here, above everything of the shell.
    pub body: ContainerVisual,
    shape: CompositionRoundedRectangleGeometry,
    back: ContainerVisual,
    grounds: ContainerVisual,
    /// Lies on the background and is always as wide as the card.
    pub under: ContainerVisual,
    plate: SpriteVisual,
}

impl Shell {
    pub fn new(paint: Rc<Painter>, look: &Look) -> Result<Self> {
        let c = paint.c.clone();
        let body = c.CreateContainerVisual()?;
        body.SetSize(v2(WIDEST, HEIGHT))?;
        let shape = rounded(&c, &body, (HEIGHT, HEIGHT), look.radius)?;
        let back = c.CreateContainerVisual()?;
        back.SetSize(v2(HEIGHT, HEIGHT))?;
        let (grounds, under, plate) = (c.CreateContainerVisual()?, c.CreateContainerVisual()?, c.CreateSpriteVisual()?);
        plate.SetBrush(&c.CreateColorBrushWithColor(look.hover)?)?;
        plate.SetOpacity(0.0)?;
        for v in [grounds.cast::<Visual>()?, under.cast()?, plate.cast()?] {
            v.SetRelativeSizeAdjustment(v2(1.0, 1.0))?;
            back.Children()?.InsertAtTop(&v)?;
        }
        body.Children()?.InsertAtTop(&back)?;
        Ok(Self { paint, body, shape, back, grounds, under, plate })
    }

    /// Puts the parts of a card above the background, in this order.
    pub fn fill(&self, parts: &[Visual]) -> Result<()> { for p in parts { self.body.Children()?.InsertAtTop(p)?; } Ok(()) }

    pub fn set_look(&self, new: &Look, old: &Look) -> Result<()> {
        if new.radius != old.radius { bend(&self.paint.motion, &self.shape, new.radius)?; }
        if new.hover != old.hover { self.plate.SetBrush(&self.paint.c.CreateColorBrushWithColor(new.hover)?)?; }
        Ok(())
    }

    pub fn set_width(&self, w: f32, how: Go) -> Result<()> {
        self.paint.motion.go(&self.shape, h!("Size.X"), w, GLIDE, how)?;
        self.paint.motion.go(&self.back, h!("Size.X"), w, GLIDE, how)
    }

    /// Fades to another background, or to none.
    pub fn set_ground(&self, brush: Option<CompositionBrush>) -> Result<()> {
        let layers = self.grounds.Children()?;
        only_newest(&layers)?;
        let old = layers.First()?.Current().ok();
        let new = self.paint.c.CreateSpriteVisual()?;
        new.SetRelativeSizeAdjustment(v2(1.0, 1.0))?;
        if let Some(b) = brush {
            new.SetBrush(&b)?;
            new.SetOpacity(0.0)?;
            self.paint.motion.spring(&new, h!("Opacity"), 1.0, FX)?;
        } else if let Some(old) = old {
            // Nothing above it, so here the old one has to go itself.
            self.paint.motion.spring(&old, h!("Opacity"), 0.0, FX)?;
        }
        Ok(layers.InsertAtTop(&new)?)
    }

    /// Forgets the outgoing background once it has faded.
    pub fn tidy(&self) -> Result<()> { only_newest(&self.grounds.Children()?) }

    pub fn hover(&self, on: bool) -> Result<()> { self.paint.motion.spring(&self.plate, h!("Opacity"), on as u8 as f32, if on { FX_FAST } else { FX }) }
}
