//! One or several files in the user's hand. They are lifted off its card, turns into a small tile that hangs from the mouse, and either sinks
//! into the place where it is dropped or flies home and is a card again. One number, the form, drives the whole change.
use journal::Result;
use crate::downloads::File;
use crate::draw::Painter;
use crate::keys::{Dress, Key, Keys, Rack};
use crate::look::{Face, Font, Look};
use crate::parcel::{self, SIDE};
use crate::pile;
use crate::settings::{Parcel, Settings};
use crate::exchange;
use crate::shell::{BESIDE, HEIGHT, MARK, TEXT_X, rounded, v2, v3};
use crate::spring::*;
use crate::turn::Which;
use std::rc::Rc;
use std::time::Instant;
use windows::UI::Composition::*;
use windows::core::*;

/// The tile, and what is in it: a picture fills it up to a small edge, an icon keeps its size.
const TILE: f32 = 88.0;
const EDGE: f32 = 5.0;
const ICON: f32 = 48.0;
/// Several of them lie on each other, so there has to be more room.
const SEVERAL: f32 = 66.0;
/// The mouse holds it here, from above. Below that nothing hides the place it is held over.
const GRIP: f32 = 0.62 * TILE;
/// Between the tile and the words below it, and the most they may take.
const BELOW: f32 = 8.0;
const WORDS: f32 = 220.0;
const PAD: f32 = 10.0;
const LINE: f32 = 26.0;
/// How it changes its form, how it is lifted, and how it swings.
const FORM: (f64, f64) = (0.34, 0.80);
const LIFT: (f64, f64) = (0.30, 0.70);
const LIFTED: f32 = 1.05;
const SWING: f64 = 0.35;
/// Degrees for every pixel per second, and the most.
const LEAN: (f32, f32) = (0.006, 9.0);
/// Smaller changes nobody sees.
const FINE: f32 = 0.6;
/// The shadow: how dark it is, how far it lies below, how far it reaches out, how soft it is, and how much of its ends keeps its form.
const SHADE: f32 = 0.34;
const SHADE_Y: f32 = 10.0;
const REACH: f32 = 26.0;
const SOFT: f32 = 11.0;
const ENDS: f32 = 40.0;

/// Where it was taken: a whole card this wide, or only the picture of one line, this large.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Origin { Card(f32), Line(f32) }

impl Origin {
    fn size(self) -> (f32, f32) { match self { Self::Card(w) => (w, HEIGHT), Self::Line(side) => (side, side) } }
    /// The picture in it: from the corner, and its size.
    fn picture(self) -> (f32, f32) { match self { Self::Card(_) => ((HEIGHT - MARK) / 2.0, MARK), Self::Line(side) => (0.0, side) } }
}

/// Where the mouse holds the tile, from its left edge: about where it held the card. A line of the list can be taken far beside
/// its picture, and then the tile still has to come below the mouse.
fn grip(grab: f32, wide: f32) -> f32 { (grab / wide).clamp(0.2, 0.8) * TILE }

pub struct Held {
    paint: Rc<Painter>,
    look: Look,
    /// Counts in pixels of the window it is in.
    pub visual: ContainerVisual,
    /// Turns and grows around the mouse.
    sway: ContainerVisual,
    shadow: SpriteVisual,
    follows: CompositionPropertySet,
    clock: Instant,
    form: Spring,
    grown: Spring,
    lean: f32,
    words: ContainerVisual,
    said: String,
    /// Between the mouse and the middle of the tile.
    middle: f32,
    /// Drawn for this scale, and shown at that one.
    scale: f32,
    now: f32,
}

impl Held {
    /// `of`: the card they lay on. `grab`: where the mouse holds it, in DIP from the corner of where it was taken.
    pub fn new(paint: Rc<Painter>, s: &Settings, light: bool, scale: f32, (files, of): (&[File], Which), from: Origin, grab: (f32, f32)) -> Result<Self> {
        let c = paint.c.clone();
        let (look, card) = (Look::above(of, s, light), Look::of(of, s, light));
        let ((w, h), (x, side)) = (from.size(), from.picture());
        let photos = s.photos(of);
        let photo = photos && matches!(files, [f] if f.photo.is_some());
        let (visual, sway, words) = (c.CreateContainerVisual()?, c.CreateContainerVisual()?, c.CreateContainerVisual()?);
        visual.SetScale(v3(scale, scale))?;
        visual.Children()?.InsertAtTop(&sway)?;
        let follows = c.CreatePropertySet()?;
        follows.InsertScalar(h!("Form"), 0.0)?;
        // From what it is on the card to what it is in the hand. It may swing a little further than that.
        let glide = |on: &CompositionObject, what: &HSTRING, (a, b): (f32, f32), least: f32| -> Result<()> {
            let e = c.CreateExpressionAnimationWithExpression(&HSTRING::from(format!("Max(Lerp({a:.3}, {b:.3}, p.Form), {least:.1})")))?;
            e.SetReferenceParameter(h!("p"), &follows)?;
            Ok(on.StartAnimation(what, &e)?)
        };
        let fades = |on: &ContainerVisual, share: &str| -> Result<()> {
            let e = c.CreateExpressionAnimationWithExpression(&HSTRING::from(format!("Clamp({share}, 0.0, 1.0)")))?;
            e.SetReferenceParameter(h!("p"), &follows)?;
            Ok(on.StartAnimation(h!("Opacity"), &e)?)
        };
        let (shadow, body) = (c.CreateSpriteVisual()?, c.CreateContainerVisual()?);
        shadow.SetBrush(&shade(&paint)?)?;
        shadow.SetOpacity(0.0)?;
        let grip = grip(grab.0, w);
        for (axis, (a, b), below) in [(h!("Offset.X"), (-grab.0, -grip), 0.0), (h!("Offset.Y"), (-grab.1, -GRIP), SHADE_Y)] {
            glide(&body.cast()?, axis, (a, b), -9999.0)?;
            glide(&shadow.cast()?, axis, (a - REACH + below, b - REACH + below), -9999.0)?;
        }
        let round = if matches!(from, Origin::Card(_)) { card.radius } else if photo { look.inner_radius.min(8.0) } else { 0.0 };
        let shape = rounded(&c, &body, (w, h), round)?;
        for (axis, a) in [(h!("Size.X"), w), (h!("Size.Y"), h)] {
            for on in [body.cast::<CompositionObject>()?, shape.cast()?] { glide(&on, axis, (a, TILE), 1.0)?; }
            glide(&shadow.cast()?, axis, (a + 2.0 * REACH, TILE + 2.0 * REACH), 1.0)?;
        }
        let corner = look.radius.min(14.0);
        for axis in [h!("CornerRadius.X"), h!("CornerRadius.Y")] { glide(&shape.cast()?, axis, (round, corner), 0.0)?; }
        let ground = c.CreateSpriteVisual()?;
        ground.SetRelativeSizeAdjustment(v2(1.0, 1.0))?;
        ground.SetBrush(&c.CreateColorBrushWithColor(crate::look::solid(look.color))?)?;
        // The picture of one line has no ground of its own.
        if let Origin::Line(_) = from { fades(&ground.cast()?, "p.Form * 2.0")?; }
        let large = if photo { TILE - 2.0 * EDGE } else if files.len() > 1 { SEVERAL } else { ICON };
        let art = c.CreateContainerVisual()?;
        art.SetSize(v2(large, large))?;
        match files { [f] => art.Children()?.InsertAtTop(&parcel::art(&paint, f, photos, &look, large, scale)?)?, all => art.Children()?.InsertAtTop(&pile::fan(&paint, all, photos, &look, large, scale)?)? }
        for axis in [h!("Offset.X"), h!("Offset.Y")] { glide(&art.cast()?, axis, (x, (TILE - large) / 2.0), -9999.0)?; }
        for axis in [h!("Scale.X"), h!("Scale.Y")] { glide(&art.cast()?, axis, (side / large, 1.0), 0.01)?; }
        if photo {
            let inner = if matches!(from, Origin::Card(_)) { card.inner_radius } else { round };
            let cut = rounded(&c, &art, (large, large), 0.0)?;
            // It is drawn large, so its corners shrink with it.
            for axis in [h!("CornerRadius.X"), h!("CornerRadius.Y")] { glide(&cut.cast()?, axis, (inner * large / side, (corner - EDGE).max(0.0)), 0.0)?; }
        }
        for v in [ground.cast::<Visual>()?, art.cast()?] { body.Children()?.InsertAtTop(&v)?; }
        if let Origin::Card(_) = from {
            let on_card = c.CreateContainerVisual()?;
            fades(&on_card, "1.0 - p.Form * 3.0")?;
            let wide = 2.0 * SIDE;
            let keys = of == Which::Downloads && s.downloads.parcel == Parcel::Buttons && w - TEXT_X.0 - BESIDE.0 - BESIDE.1 - wide >= parcel::MIN_TEXT;
            let area = (w - TEXT_X.0 - BESIDE.0 - BESIDE.1 - if keys { wide } else { 0.0 }).max(1.0);
            for (text, font, color, y) in [(exchange::title(files), look.title, look.text, 3.0), (exchange::below(files), Font::SMALL, look.quiet, 21.0)] {
                let v = paint.label(&text, font, color, (area, font.line), scale)?;
                v.SetOffset(v3(TEXT_X.0, y))?;
                on_card.Children()?.InsertAtTop(&v)?;
            }
            if keys {
                let mut all = Keys::new(paint.clone())?;
                let key = |ink: &'static str| Key { ink: ink.into(), font: Font::new(Face::Icon, 14.0, 14.0, false), w: SIDE, dress: Dress::Bare, on: true };
                all.set(&[key(parcel::OPEN), key(parcel::FOLDER)], Rack { top: (HEIGHT - SIDE) / 2.0, high: SIDE, from: f32::MIN, gap: 0.0 }, &look, scale, true)?;
                all.place(w - BESIDE.1 - wide, Go::Jump)?;
                all.show(true, Go::Jump)?;
                on_card.Children()?.InsertAtTop(&all.visual)?;
            }
            body.Children()?.InsertAtTop(&on_card)?;
        }
        fades(&words, "p.Form * 3.0 - 2.0")?;
        for v in [shadow.cast::<Visual>()?, body.cast()?, words.cast()?] { sway.Children()?.InsertAtTop(&v)?; }
        let mut held = Self { paint, look, visual, sway, shadow, follows, clock: Instant::now(), form: Spring::rest(0.0), grown: Spring::rest(1.0), lean: 0.0, words, said: String::new(), middle: TILE / 2.0 - grip, scale, now: scale };
        held.say(&exchange::title(files))?;
        Ok(held)
    }

    fn time(&self) -> f64 { self.clock.elapsed().as_secs_f64() }

    /// The mouse is here now, in pixels of the window.
    pub fn follow(&self, (x, y): (f32, f32)) -> Result<()> { Ok(self.visual.SetOffset(v3(x, y))?) }

    /// It comes off the card, towards the user.
    pub fn lift(&mut self) -> Result<()> {
        self.grow(LIFTED, LIFT)?;
        self.shade(SHADE)
    }

    fn grow(&mut self, to: f32, how: (f64, f64)) -> Result<()> {
        let now = self.time();
        self.grown.swing(now, to as f64, how);
        for axis in [h!("Scale.X"), h!("Scale.Y")] { self.paint.motion.follow(&self.sway, axis, &self.grown)?; }
        Ok(())
    }

    fn shade(&self, to: f32) -> Result<()> { self.paint.motion.spring(&self.shadow, h!("Opacity"), to, GLIDE) }

    /// A tile in the hand, or the card again because it is held over its place.
    pub fn turn(&mut self, tile: bool) -> Result<()> {
        let (now, to) = (self.time(), tile as u8 as f64);
        if self.form.target == to { return Ok(()) }
        self.form.swing(now, to, FORM);
        self.paint.motion.follow(&self.follows, h!("Form"), &self.form)
    }

    /// Leans back a little while it is moved sideways this fast, in DIP per second. 0: it hangs straight again.
    pub fn lean(&mut self, speed: f32) -> Result<()> {
        let to = if self.form.target == 0.0 || self.paint.motion.still() { 0.0 } else { (speed * LEAN.0).clamp(-LEAN.1, LEAN.1) };
        if (to - self.lean).abs() < FINE && (to != 0.0 || self.lean == 0.0) { return Ok(()) }
        self.lean = to;
        self.paint.motion.spring(&self.sway, h!("RotationAngleInDegrees"), to, SWING)
    }

    /// The words below it: its name, or what would happen here.
    pub fn say(&mut self, text: &str) -> Result<()> {
        if self.said == text { return Ok(()) }
        self.said = text.into();
        let wide = (self.paint.measure(text, Font::SMALL)?.ceil() + 1.0).min(WORDS);
        let (all, ground) = (self.paint.c.CreateContainerVisual()?, self.paint.c.CreateSpriteVisual()?);
        let size = (wide + 2.0 * PAD, LINE);
        all.SetSize(v2(size.0, size.1))?;
        rounded(&self.paint.c, &all, size, self.look.radius.min(LINE / 2.0))?;
        ground.SetSize(v2(size.0, size.1))?;
        ground.SetBrush(&self.paint.c.CreateColorBrushWithColor(crate::look::solid(self.look.color))?)?;
        let label = self.paint.label(text, Font::SMALL, self.look.text, (wide, Font::SMALL.line), self.scale)?;
        label.SetOffset(v3(PAD, (LINE - Font::SMALL.line) / 2.0))?;
        for v in [&ground, &label] { all.Children()?.InsertAtTop(v)?; }
        all.SetOffset(v3((self.middle - size.0 / 2.0).round(), TILE - GRIP + BELOW))?;
        self.words.Children()?.RemoveAll()?;
        Ok(self.words.Children()?.InsertAtTop(&all)?)
    }

    /// On a monitor with another scale it stays as large as everything else there.
    pub fn set_scale(&mut self, scale: f32) -> Result<()> { if std::mem::replace(&mut self.now, scale) == scale { return Ok(()) } for axis in [h!("Scale.X"), h!("Scale.Y")] { self.paint.motion.spring(&self.visual, axis, scale, GLIDE)?; } Ok(()) }

    /// Back to where it was taken from. There it is the card again. `to`: where the mouse would hold it there.
    pub fn fly_home(&mut self, to: (f32, f32)) -> Result<()> {
        self.turn(false)?;
        self.lean(0.0)?;
        self.grow(1.0, BACK)?;
        self.shade(0.0)?;
        self.set_scale(self.scale)?;
        for (axis, to) in [(h!("Offset.X"), to.0), (h!("Offset.Y"), to.1)] { self.paint.motion.spring(&self.visual, axis, to, GLIDE)?; }
        Ok(())
    }

    /// It sinks into the place where it was dropped.
    pub fn land(&mut self) -> Result<()> {
        self.grow(0.55, (0.24, 1.0))?;
        self.shade(0.0)?;
        self.fade()
    }

    pub fn fade(&self) -> Result<()> { self.paint.motion.spring(&self.visual, h!("Opacity"), 0.0, FX) }
}

/// A soft dark patch that keeps its ends when it is stretched. Drawn once and small, because nobody sees its pixels.
fn shade(paint: &Painter) -> Result<CompositionNineGridBrush> {
    let n = 2 * ENDS as usize + 2;
    // Half as dark right below the edge of the tile, and nothing any more at its own.
    let dark = |i: usize| { let x = (i.min(n - 1 - i) as f32 + 0.5 - REACH) / SOFT; ((1.0 + (x * 1.7).tanh()) / 2.0 - 0.02).max(0.0) };
    let pixels: Vec<u8> = (0..n * n).flat_map(|i| [0, 0, 0, (255.0 * dark(i % n) * dark(i / n)) as u8]).collect();
    let g = paint.c.CreateNineGridBrush()?;
    g.SetSource(&paint.image(&pixels, (n as u32, n as u32), (n as f32, n as f32), 1.0)?)?;
    g.SetInsets(ENDS)?;
    Ok(g)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_tile_is_always_below_the_mouse() {
        for (grab, wide) in [(140.0, 280.0), (0.0, 280.0), (280.0, 280.0), (16.0, 32.0), (300.0, 32.0), (-20.0, 32.0)] { assert!((1.0..TILE).contains(&grip(grab, wide)), "{grab} of {wide}"); }
        assert_eq!(grip(140.0, 280.0), TILE / 2.0);
    }
}
