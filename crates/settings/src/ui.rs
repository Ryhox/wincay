//! Building blocks: shapes, text and icons that sit exactly on the pixels of the monitor.
use journal::Result;
use crate::theme::Theme;
use kit::draw::Painter;
use kit::look::{Face, Font};
use kit::spring::FX;
use std::rc::Rc;
use windows::UI::Color;
use windows::UI::Composition::*;
use windows::core::*;
use windows_numerics::{Vector2, Vector3};

pub const TITLE: Font = Font::new(Face::Display, 28.0, 36.0, true);
pub const HELLO: Font = Font::new(Face::Display, 40.0, 52.0, true);
pub const STRONG: Font = Font::new(Face::Text, 14.0, 20.0, true);
pub const BODY: Font = Font::new(Face::Text, 14.0, 20.0, false);
pub const SMALL: Font = Font::SMALL;
pub const ICON: Font = Font::ICON;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect { pub x: f32, pub y: f32, pub w: f32, pub h: f32 }

impl Rect {
    pub const fn new(x: f32, y: f32, w: f32, h: f32) -> Self { Self { x, y, w, h } }
    pub fn has(&self, x: f32, y: f32) -> bool { x >= self.x && x < self.x + self.w && y >= self.y && y < self.y + self.h }
    pub fn moved(&self, x: f32, y: f32) -> Self { Self { x: self.x + x, y: self.y + y, ..*self } }
    /// Smaller by this much on every side, or larger if negative.
    pub fn inset(&self, by: f32) -> Self { Self { x: self.x + by, y: self.y + by, w: self.w - 2.0 * by, h: self.h - 2.0 * by } }
}

pub fn v2(x: f32, y: f32) -> Vector2 { Vector2 { x, y } }
pub fn v3(x: f32, y: f32) -> Vector3 { Vector3 { x, y, z: 0.0 } }

/// A filled shape with round corners. Its shape can be animated too.
#[derive(Clone)]
pub struct Plate { pub visual: ShapeVisual, pub shape: CompositionRoundedRectangleGeometry }

pub struct Ui { pub paint: Rc<Painter>, pub theme: Theme, pub scale: f32 }

impl Ui {
    /// The nearest whole pixel of the monitor.
    pub fn snap(&self, v: f32) -> f32 { (v * self.scale).round() / self.scale }

    pub fn group(&self, at: (f32, f32)) -> Result<ContainerVisual> {
        let v = self.paint.c.CreateContainerVisual()?;
        v.SetOffset(v3(self.snap(at.0), self.snap(at.1)))?;
        Ok(v)
    }

    pub fn plate(&self, r: Rect, radius: f32, color: Color) -> Result<Plate> { self.shape(r, radius, Some(color), None) }

    /// Only the outline, inside the rectangle.
    pub fn ring(&self, r: Rect, radius: f32, width: f32, color: Color) -> Result<Plate> { self.shape(r, radius, None, Some((width, color))) }

    fn shape(&self, r: Rect, radius: f32, fill: Option<Color>, line: Option<(f32, Color)>) -> Result<Plate> {
        let c = &self.paint.c;
        let (x, y) = (self.snap(r.x), self.snap(r.y));
        let (w, h) = (self.snap(r.x + r.w) - x, self.snap(r.y + r.h) - y);
        let edge = line.map_or(0.0, |l| l.0 / 2.0);
        let shape = c.CreateRoundedRectangleGeometry()?;
        shape.SetOffset(v2(edge, edge))?;
        shape.SetSize(v2(w - 2.0 * edge, h - 2.0 * edge))?;
        shape.SetCornerRadius(v2(radius - edge, radius - edge))?;
        let sprite = c.CreateSpriteShapeWithGeometry(&shape)?;
        if let Some(f) = fill { sprite.SetFillBrush(&c.CreateColorBrushWithColor(f)?)?; }
        if let Some((width, color)) = line { sprite.SetStrokeThickness(width)?; sprite.SetStrokeBrush(&c.CreateColorBrushWithColor(color)?)?; }
        let visual = c.CreateShapeVisual()?;
        visual.SetSize(v2(w, h))?;
        visual.SetOffset(v3(x, y))?;
        visual.Shapes()?.Append(&sprite)?;
        Ok(Plate { visual, shape })
    }

    /// Text in a box. Wraps if the box has room for more than one line.
    pub fn text(&self, text: &str, font: Font, color: Color, r: Rect) -> Result<SpriteVisual> {
        let (w, h) = ((r.w * self.scale).ceil() / self.scale, (r.h * self.scale).ceil() / self.scale);
        let v = self.paint.c.CreateSpriteVisual()?;
        v.SetSize(v2(w, h))?;
        v.SetOffset(v3(self.snap(r.x), self.snap(r.y)))?;
        v.SetBrush(&self.paint.text(text, font, color, (w, h), self.scale)?)?;
        Ok(v)
    }

    /// One line, as wide as it is, vertically centred on `middle`.
    pub fn label(&self, text: &str, font: Font, color: Color, x: f32, middle: f32) -> Result<SpriteVisual> {
        self.text(text, font, color, Rect::new(x, middle - font.line / 2.0, self.wide(text, font)?, font.line))
    }

    pub fn wide(&self, text: &str, font: Font) -> Result<f32> { Ok(self.paint.measure(text, font)?.ceil() + 1.0) }

    pub fn fade<T: Interface>(&self, on: &T, visible: bool) -> Result<()> { self.paint.motion.spring(on, h!("Opacity"), visible as u8 as f32, FX) }

    pub fn spring<T: Interface>(&self, on: &T, what: &HSTRING, to: f32, response: f64) -> Result<()> { self.paint.motion.spring(on, what, to, response) }
}

/// Adds visuals on top, in this order.
pub fn add<T: Interface>(to: &ContainerVisual, what: &[&T]) -> Result<()> {
    let all = to.Children()?;
    for v in what { all.InsertAtTop(&v.cast::<Visual>()?)?; }
    Ok(())
}
