//! What the windows above a card share: their ground, their corners, and how they come and go.
use journal::Result;
use crate::draw::Painter;
use crate::look::{Face, Font, Look, solid};
use crate::shell::{rounded, v2, v3};
use crate::spring::*;
use std::rc::Rc;
use windows::UI::Color;
use windows::UI::Composition::*;
use windows::core::*;

/// Around everything, and between the text and the plate under the mouse.
pub const PAD: f32 = 8.0;
pub const IN: f32 = 2.0 * PAD;
pub const TITLE: Font = Font::new(Face::Text, 14.0, 20.0, true);
pub const STRONG: Font = Font::new(Face::Small, 12.0, 16.0, true);

pub struct Panel {
    paint: Rc<Painter>,
    scale: f32,
    pub wide: f32,
    pub visual: ContainerVisual,
    shape: CompositionRoundedRectangleGeometry,
}

impl Panel {
    /// Has no height until it gets one.
    pub fn new(paint: Rc<Painter>, look: Look, scale: f32, wide: f32) -> Result<Self> {
        let (visual, ground) = (paint.c.CreateContainerVisual()?, paint.c.CreateSpriteVisual()?);
        let shape = rounded(&paint.c, &visual, (wide, 0.0), look.radius)?;
        ground.SetRelativeSizeAdjustment(v2(1.0, 1.0))?;
        ground.SetBrush(&paint.c.CreateColorBrushWithColor(solid(look.color))?)?;
        visual.Children()?.InsertAtTop(&ground)?;
        Ok(Self { paint, scale, wide, visual, shape })
    }

    pub fn set_height(&self, h: f32) -> Result<()> {
        self.visual.SetSize(v2(self.wide, h))?;
        Ok(self.shape.SetSize(v2(self.wide, h))?)
    }

    pub fn text(&self, on: &ContainerVisual, text: &str, font: Font, color: Color, (x, y): (f32, f32), size: (f32, f32)) -> Result<()> {
        let v = self.paint.label(text, font, color, size, self.scale)?;
        v.SetOffset(v3(x, y))?;
        Ok(on.Children()?.InsertAtTop(&v)?)
    }

    /// Comes up from the taskbar.
    pub fn open(&self) -> Result<()> {
        let m = &self.paint.motion;
        if m.still() { return Ok(()) }
        self.visual.SetOpacity(0.0)?;
        self.visual.SetOffset(v3(0.0, 16.0))?;
        m.spring_from(&self.visual, h!("Opacity"), 1.0, FX, 0, 0.0)?;
        m.spring_from(&self.visual, h!("Offset.Y"), 0.0, GLIDE, 0, 0.0)
    }

    pub fn close(&self) -> Result<()> {
        self.paint.motion.spring(&self.visual, h!("Opacity"), 0.0, FX_FAST)?;
        self.paint.motion.spring(&self.visual, h!("Offset.Y"), 8.0, QUICK)
    }
}
