//! The cards behind the front one that have news: narrower and in the colour of the news, and only their lower ends can
//! be seen. They are there or not, nothing of them moves by itself. Only what lies below the front card is drawn, so it
//! also works behind a card without a background. When the first of them comes forward, the card itself takes over from
//! exactly this place, see `Rise`.
use journal::Result;
use crate::draw::{Painter, d2d};
use crate::shell::{HEIGHT, v2, whole};
use crate::spring::*;
use std::rc::Rc;
use windows::UI::Color;
use windows::UI::Composition::*;
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::core::*;

/// So far the front card goes up to make room. A taskbar leaves only 4 below it.
pub const UP: f32 = 2.0;
/// How far they reach out in all, and the first one if there is a second.
const OUT: f32 = 5.0;
const FIRST: f32 = 3.0;
/// The shadow of a card on the one behind it: its height, and how dark it is.
const SHADE: (f32, u8) = (1.0, 70);
/// The second one lies further back, so less of its colour is left.
const BACK: u8 = 150;
/// How much narrower than the front card they are on each side.
pub const INSET: [f32; MOST] = [7.0, 14.0];
/// More of them would be too thin to be seen.
const MOST: usize = 2;

/// What a picture of them depends on.
#[derive(Clone, Copy, PartialEq)]
struct Form { width: f32, radius: f32, colors: [Option<Color>; MOST], scale: f32 }

/// One picture for each of them, because the first one leaves before the second.
pub struct Peek { paint: Rc<Painter>, pub visual: ContainerVisual, ends: [SpriteVisual; MOST], width: f32, drawn: Option<Form> }

impl Peek {
    pub fn new(paint: Rc<Painter>) -> Result<Self> {
        let visual = paint.c.CreateContainerVisual()?;
        visual.SetSize(v2(0.0, HEIGHT))?;
        visual.SetIsVisible(false)?;
        let end = || -> Result<_> { let e = paint.c.CreateSpriteVisual()?; e.SetRelativeSizeAdjustment(v2(1.0, 1.0))?; visual.Children()?.InsertAtBottom(&e)?; Ok(e) };
        let ends = [end()?, end()?];
        Ok(Self { paint, visual, ends, width: 0.0, drawn: None })
    }

    /// The width of the front card. They stay as wide as it is while it changes.
    pub fn set_width(&mut self, w: f32, how: Go) -> Result<()> {
        self.width = w;
        self.paint.motion.go(&self.visual, h!("Size.X"), w, GLIDE, how)?;
        let Some(form) = self.drawn.filter(|f| f.width != w) else { return Ok(()) };
        self.draw(Form { width: w, ..form })
    }

    /// The colours of the news, the most important first. None: there is nothing to tell.
    pub fn show(&mut self, colors: &[Color], radius: f32, scale: f32) -> Result<()> {
        self.visual.SetIsVisible(!colors.is_empty())?;
        let form = Form { width: self.width, radius, colors: std::array::from_fn(|i| colors.get(i).copied()), scale };
        if colors.is_empty() || self.drawn == Some(form) { return Ok(()) }
        self.draw(form)
    }

    /// The first one: its colour, how much narrower it is on each side, and how far it reaches out.
    pub fn first(&self) -> Option<(Color, f32, f32)> {
        let [first, second] = self.drawn.filter(|_| self.visual.IsVisible().unwrap_or(false))?.colors;
        first.map(|c| (c, INSET[0], if second.is_some() { FIRST } else { OUT }))
    }

    /// When the first one can be seen, while the front card is pulled. None: always.
    pub fn follow(&self, how: Option<(&CompositionPropertySet, &str)>) -> Result<()> {
        let Some((pulled, rule)) = how else { return self.paint.motion.go(&self.ends[0], h!("Opacity"), 1.0, GLIDE, Go::Jump) };
        let e = self.paint.c.CreateExpressionAnimationWithExpression(&HSTRING::from(rule))?;
        e.SetReferenceParameter(h!("p"), pulled)?;
        Ok(self.ends[0].StartAnimation(h!("Opacity"), &e)?)
    }

    /// Below the card down to the edge of the screen, which stops the mouse.
    pub fn has(&self, x: f32, y: f32) -> bool { self.visual.IsVisible().unwrap_or(false) && y >= HEIGHT && (0.0..self.width).contains(&x) }

    /// Only both corners and a little in between; the middle is stretched.
    fn draw(&mut self, form: Form) -> Result<()> {
        let Form { width, radius, colors, scale } = form;
        let r = radius.min(HEIGHT / 2.0);
        let side = whole(INSET[MOST - 1] + r + 2.0, scale);
        let w = (2.0 * side + 2.0).min(width.max(1.0));
        let card = |inset: f32, y: f32| D2D1_ROUNDED_RECT { rect: D2D_RECT_F { left: inset, top: y, right: w - inset, bottom: y + HEIGHT }, radiusX: r, radiusY: r };
        // The picture lies as far down as they reach, so the front card is above it.
        let out = whole(OUT, scale);
        let down = |i: usize| if i == 0 && colors[1].is_some() { whole(FIRST, scale) - out } else { 0.0 };
        for (i, end) in self.ends.iter().enumerate() {
            let Some(c) = colors[i] else { end.SetBrush(None)?; continue };
            let picture = self.paint.surface((w, HEIGHT), scale, |dc| unsafe {
                let nothing = dc.CreateSolidColorBrush(&D2D1_COLOR_F::default(), None)?;
                let ink = |c| dc.CreateSolidColorBrush(&d2d(c), None);
                let front = |more: f32| if i == 0 { card(0.0, more - out) } else { card(whole(INSET[i - 1], scale), down(i - 1) + more) };
                // The shadow falls only on the card itself.
                let factory = dc.GetFactory()?;
                let (own, dark, both) = (factory.CreateRoundedRectangleGeometry(&card(whole(INSET[i], scale), down(i)))?, factory.CreateRoundedRectangleGeometry(&front(whole(SHADE.0, scale)))?, factory.CreatePathGeometry()?);
                let sink = both.Open()?;
                own.CombineWithGeometry(&dark, D2D1_COMBINE_MODE_INTERSECT, None, 0.25, &sink)?;
                sink.Close()?;
                dc.FillGeometry(&own, &ink(if i == 0 { c } else { Color { A: BACK, ..c } })?, None);
                dc.FillGeometry(&both, &ink(Color { A: SHADE.1, R: 0, G: 0, B: 0 })?, None);
                // Takes the card in front of it out again.
                dc.SetPrimitiveBlend(D2D1_PRIMITIVE_BLEND_COPY);
                dc.FillRoundedRectangle(&front(0.0), &nothing);
                dc.SetPrimitiveBlend(D2D1_PRIMITIVE_BLEND_SOURCE_OVER);
                Ok(())
            })?;
            let nine = self.paint.c.CreateNineGridBrush()?;
            nine.SetSource(&picture)?;
            let side = ((w - 2.0) / 2.0 * scale).floor().max(0.0);
            nine.SetLeftInset(side)?;
            nine.SetRightInset(side)?;
            nine.SetLeftInsetScale(1.0 / scale)?;
            nine.SetRightInsetScale(1.0 / scale)?;
            end.SetBrush(&nine)?;
        }
        self.visual.SetOffset(crate::shell::v3(0.0, out))?;
        self.drawn = Some(form);
        Ok(())
    }
}
