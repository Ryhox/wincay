//! The coloured rim that sticks out above the front card when the one behind it has news. It has exactly the
//! corners and the width of the card, and only the part that sticks out is drawn, so it also works behind a card
//! without a background.
use crate::draw::{Painter, d2d};
use crate::shell::{HEIGHT, v2, v3};
use crate::spring::*;
use std::rc::Rc;
use windows::UI::Color;
use windows::UI::Composition::*;
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::core::*;

/// How far it sticks out.
pub const OUT: f32 = 3.0;

pub struct Rim { paint: Rc<Painter>, pub visual: SpriteVisual, drawn: Option<(f32, Color, f32)>, shown: bool }

impl Rim {
    pub fn new(paint: Rc<Painter>) -> Result<Self> {
        let visual = paint.c.CreateSpriteVisual()?;
        visual.SetOpacity(0.0)?;
        visual.SetOffset(v3(0.0, 0.0))?;
        Ok(Self { paint, visual, drawn: None, shown: false })
    }

    pub fn set_width(&self, w: f32, how: Go) -> Result<()> { self.paint.motion.go(&self.visual, h!("Size.X"), w, GLIDE, how) }

    /// Rises behind the card, or sinks back. None: no news.
    pub fn show(&mut self, color: Option<Color>, radius: f32, scale: f32) -> Result<()> {
        if let Some(c) = color && self.drawn != Some((radius, c, scale)) { self.draw(radius, c, scale)?; }
        if std::mem::replace(&mut self.shown, color.is_some()) == color.is_some() { return Ok(()) }
        self.paint.motion.spring(&self.visual, h!("Offset.Y"), if self.shown { -OUT } else { 0.0 }, GLIDE)?;
        self.paint.motion.spring(&self.visual, h!("Opacity"), self.shown as u8 as f32, FX)
    }

    /// Only both corners and a little in between; the middle is stretched.
    fn draw(&mut self, radius: f32, color: Color, scale: f32) -> Result<()> {
        let r = radius.min(HEIGHT / 2.0);
        let side = (r * scale).ceil() / scale + 1.0;
        let (w, h) = (2.0 * side + 2.0, HEIGHT);
        let card = |y: f32| D2D1_ROUNDED_RECT { rect: D2D_RECT_F { left: 0.0, top: y, right: w, bottom: y + HEIGHT }, radiusX: r, radiusY: r };
        let picture = self.paint.surface((w, h), scale, |dc| unsafe {
            let ink = dc.CreateSolidColorBrush(&d2d(color), None)?;
            dc.FillRoundedRectangle(&card(0.0), &ink);
            // Takes the front card out of it again.
            let nothing = dc.CreateSolidColorBrush(&D2D1_COLOR_F::default(), None)?;
            dc.SetPrimitiveBlend(D2D1_PRIMITIVE_BLEND_COPY);
            dc.FillRoundedRectangle(&card(OUT), &nothing);
            dc.SetPrimitiveBlend(D2D1_PRIMITIVE_BLEND_SOURCE_OVER);
            Ok(())
        })?;
        let nine = self.paint.c.CreateNineGridBrush()?;
        nine.SetSource(&picture)?;
        nine.SetLeftInset((side * scale).round())?;
        nine.SetRightInset((side * scale).round())?;
        nine.SetLeftInsetScale(1.0 / scale)?;
        nine.SetRightInsetScale(1.0 / scale)?;
        self.visual.SetBrush(&nine)?;
        let was = self.visual.Size()?;
        self.visual.SetSize(v2(was.x, HEIGHT))?;
        self.drawn = Some((radius, color, scale));
        Ok(())
    }
}
