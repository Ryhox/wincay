//! The numbers of a download, each with a sign in front of it, and the curve of the last minute.
use journal::Result;
use crate::downloads::size;
use crate::draw::{Curve, Line, Painter, Span};
use crate::loads::{Load, Loads, pace};
use crate::look::{Face, Font, Look};
use crate::settings::Rgb;
use crate::shell::{v2, v3};
use crate::spring::*;
use std::rc::Rc;
use windows::UI::Composition::*;
use windows::core::*;

const ARRIVES: &str = "\u{E74B}";
const DRIVE: &str = "\u{EDA2}";
/// Seconds the curve goes back.
pub const TRAIL: usize = 60;
const PAUSED: &str = "Paused";
/// Room above the highest point.
const AIR: f32 = 1.15;

/// Fonts and distances of a row of numbers.
pub struct Size { sign: Font, text: Font, near: f32, far: f32 }
pub const SMALL: Size = Size { sign: Font::new(Face::Icon, 11.0, 16.0, false), text: Font::SMALL, near: 4.0, far: 10.0 };
pub const LARGE: Size = Size { sign: Font::new(Face::Icon, 16.0, 28.0, false), text: Font::new(Face::Display, 20.0, 28.0, true), near: 7.0, far: 22.0 };

/// What a number is about.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Of { Amount, Arrives, Drive, More, Paused }

#[derive(Clone, Debug, PartialEq)]
pub struct Piece { of: Of, text: String }

pub fn arrives(speed: u64) -> Piece { Piece { of: Of::Arrives, text: pace(speed) } }
pub fn paused() -> Piece { Piece { of: Of::Paused, text: PAUSED.into() } }
pub fn drive(speed: u64) -> Piece { Piece { of: Of::Drive, text: pace(speed) } }

/// How much is there, how fast it arrives, how fast the drive writes, and how many others there are. The most
/// important ones first. One that is paused has no speed.
pub fn pieces(l: &Load, all: &Loads) -> Vec<Piece> {
    let amount = match l.share() { Some(s) => Some(format!("{:.0}%", (s * 100.0).floor())), None if l.done > 0 => Some(size(l.done)), None => None };
    let more = (all.all.len() > 1).then(|| Piece { of: Of::More, text: format!("+{}", all.all.len() - 1) });
    let amount = amount.map(|text| Piece { of: Of::Amount, text });
    if l.paused { return [paused()].into_iter().chain(amount).chain(more).collect() }
    amount.into_iter().chain([arrives(l.speed), drive(all.drive)]).chain(more).collect()
}

impl Piece {
    fn sign(&self) -> Option<&'static str> { match self.of { Of::Arrives => Some(ARRIVES), Of::Drive => Some(DRIVE), Of::Amount | Of::More | Of::Paused => None } }

    /// The longest it can get. It keeps this room, so that the next one stays where it is while the numbers change.
    fn longest(&self) -> &str { match self.of { Of::Arrives | Of::Drive => "999 MB/s", Of::Amount if self.text.ends_with('%') => "100%", Of::Amount => "999 MB", Of::More | Of::Paused => &self.text } }

    fn before(&self, s: &Size) -> f32 { self.sign().map_or(0.0, |_| s.sign.size + s.near) }
    fn wide(&self, paint: &Painter, s: &Size) -> f32 { self.before(s) + paint.measure(&self.text, s.text).unwrap_or(0.0) }
    fn room(&self, paint: &Painter, s: &Size) -> f32 { self.wide(paint, s).max(self.before(s) + paint.measure(self.longest(), s.text).unwrap_or(0.0)).ceil() + s.far }
}

/// How much room they need at most.
pub fn longest(paint: &Painter, all: &[Piece], s: &Size) -> f32 { all.iter().map(|p| p.room(paint, s)).sum::<f32>() - s.far }

/// How much room they need right now.
pub fn wide(paint: &Painter, all: &[Piece], s: &Size) -> f32 { all.split_last().map_or(0.0, |(last, others)| others.iter().map(|p| p.room(paint, s)).sum::<f32>() + last.wide(paint, s)) }

/// As many of them as there is room for.
pub fn fitting(paint: &Painter, mut all: Vec<Piece>, s: &Size, room: f32) -> Vec<Piece> {
    while all.len() > 1 && wide(paint, &all, s) > room { all.pop(); }
    all
}

/// All of them behind each other. The arrow has the colour of the downloads.
pub fn row(paint: &Painter, all: &[Piece], look: &Look, color: Rgb, s: &Size, room: f32, scale: f32) -> Result<SpriteVisual> {
    let (mut spans, mut x) = (vec![], 0.0);
    for p in all {
        let arrives = p.of == Of::Arrives;
        if let Some(text) = p.sign() { spans.push((x, Span { text, font: s.sign, color: if arrives { look.ink(color) } else { look.quiet } })); }
        spans.push((x + p.before(s), Span { text: &p.text, font: s.text, color: if arrives { look.text } else { look.quiet } }));
        x += p.room(paint, s);
    }
    let (v, size) = (paint.c.CreateSpriteVisual()?, (room.max(1.0), s.text.line));
    v.SetSize(v2(size.0, size.1))?;
    v.SetBrush(&paint.line(&Line { spans: &spans, lead: 0.0, again: None }, size, scale)?)?;
    Ok(v)
}

/// The curve of the last minute. It moves on by one step a second.
pub struct Graph { paint: Rc<Painter>, pub visual: ContainerVisual, drawn: Vec<(u64, u64)>, size: (f32, f32) }

impl Graph {
    pub fn new(paint: Rc<Painter>) -> Result<Self> {
        let visual = paint.c.CreateContainerVisual()?;
        visual.SetClip(&paint.c.CreateInsetClip()?)?;
        Ok(Self { paint, visual, drawn: vec![], size: (0.0, 0.0) })
    }

    /// It is drawn again the next time, for example in another colour.
    pub fn forget(&mut self) { self.size = (0.0, 0.0); }

    /// `ground`: only what arrives, as an area behind text. Otherwise a line for each of both.
    pub fn show(&mut self, trail: &[(u64, u64)], look: &Look, color: Rgb, ground: bool, size: (f32, f32), scale: f32) -> Result<()> {
        if trail == self.drawn && size == self.size { return Ok(()) }
        let moves = size == self.size && trail.len() > 1;
        (self.drawn, self.size) = (trail.to_vec(), size);
        self.visual.SetSize(v2(size.0, size.1))?;
        let layers = self.visual.Children()?;
        layers.RemoveAll()?;
        if trail.is_empty() { return Ok(()) }
        let step = size.0 / (TRAIL - 1) as f32;
        let top = trail.iter().map(|t| if ground { t.0 } else { t.0.max(t.1) }).max().unwrap_or(0).max(1) as f32 * AIR;
        // One step wider than what can be seen, so that the newest point can come in from the right.
        let points = |of: fn(&(u64, u64)) -> u64| points(&trail.iter().map(|t| of(t) as f32 / top).collect::<Vec<_>>(), size, step);
        let (mut net, mut drive) = (points(|t| t.0), points(|t| t.1));
        // Before the download there was nothing, and that is part of the curve as well.
        if !ground && net[0].0 > 0.0 { for c in [&mut net, &mut drive] { c.insert(0, (0.0, size.1)); } }
        let mut all = vec![Curve { points: &net, line: None, below: Some(look.wash(color)) }];
        if !ground { all.push(Curve { points: &drive, line: Some(look.quiet), below: None }); all.push(Curve { points: &net, line: Some(look.line(color)), below: None }); }
        let (v, wide) = (self.paint.c.CreateSpriteVisual()?, (size.0 + step, size.1));
        v.SetSize(v2(wide.0, wide.1))?;
        v.SetBrush(&self.paint.curves(&all, wide, scale)?)?;
        layers.InsertAtTop(&v)?;
        if moves { return self.paint.motion.spring(&v, h!("Offset.X"), -step, 2.0 * GLIDE) }
        Ok(v.SetOffset(v3(-step, 0.0))?)
    }
}

/// Where the values (0 to 1) lie, the newest one at the right edge. The curve comes up from the bottom.
fn points(all: &[f32], (w, h): (f32, f32), step: f32) -> Vec<(f32, f32)> {
    let n = all.len();
    let at = |i: usize| w + step - (n - i) as f32 * step;
    std::iter::once((at(0), h)).chain(all.iter().enumerate().map(|(i, v)| (at(i + 1), h - v * h))).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn says_how_far_a_download_is() {
        let mut all = crate::downloads::running();
        let says = |n: usize, all: &Loads| pieces(&all.all[n], all).into_iter().map(|p| p.text).collect::<Vec<_>>().join(" ");
        assert_eq!([says(0, &all), says(1, &all)], ["41% 42 MB/s 92 MB/s +1", "202 MB 6.1 MB/s 92 MB/s +1"]);
        all.all.truncate(1);
        assert_eq!(says(0, &all), "41% 42 MB/s 92 MB/s");
        all.all[0].paused = true;
        assert_eq!(says(0, &all), "Paused 41%");
    }

    #[test]
    fn the_newest_point_is_at_the_right_edge() {
        let p = points(&[0.5, 1.0], (100.0, 20.0), 10.0);
        assert_eq!(p, [(90.0, 20.0), (100.0, 10.0), (110.0, 0.0)], "one step is still outside");
    }
}
