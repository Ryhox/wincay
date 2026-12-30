//! The text of a card: one or two rows that scroll if they are too long, and change softly. dwm.exe does the
//! moving; between two rounds of scrolling nothing is drawn at all.
use journal::Result;
use crate::draw::{Line, Painter, Span};
use crate::place::PAD;
use crate::round::Round;
use crate::shell::{only_newest, v2, v3};
use crate::spring::*;
use crate::timers::Timers;
use std::rc::Rc;
use std::time::{Duration, Instant};
use windows::Foundation::TimeSpan;
use windows::UI::Color;
use windows::UI::Composition::*;
use windows::core::*;

/// Scrolling text fades out over this distance before it reaches what is on its left.
pub const LEAD: f32 = 8.0;
/// Between the end of a scrolling text and its beginning.
const AGAIN: f32 = 40.0;
/// Between two pieces in one row.
const GAP: f32 = 8.0;

const SCROLL: usize = 0;
const SETTLE: usize = 1;
pub const TIMERS: usize = 2;

/// Pieces of text behind each other, `y` below the top of the card. `middle`: centred, if it does not have to scroll.
pub struct Row<'a> { pub y: f32, pub spans: Vec<Span<'a>>, pub middle: bool }

/// Why the text is drawn again.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Change { First,
    /// Other words. They come from the right (1) or left (-1) after a skip, otherwise from below (0).
    New(f32),
    /// The same words in another place or size: no transition, and scrolling goes on where it was.
    Refit }

/// When and how text scrolls.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Flow {
    /// Again and again. Otherwise once, and when the mouse comes.
    pub always: bool,
    /// DIP per second.
    pub pace: f32,
    /// Seconds between two rounds.
    pub rest: f32,
}

pub struct Lines {
    paint: Rc<Painter>,
    timers: Timers,
    pub visual: ContainerVisual,
    fade: CompositionLinearGradientBrush,
    pub flow: Flow,
    /// Lines that are too long, and how far they go until they look the same again.
    loops: Vec<(CompositionSurfaceBrush, f32)>,
    /// How far each row stands from the left.
    shifts: Vec<f32>,
    /// When the current or next round of scrolling starts. None: no more rounds until the mouse comes.
    round: Option<Instant>,
    /// Nobody can see a card that is behind, so nothing of it scrolls.
    seen: bool,
}

/// The width of a row, and where each piece in it begins.
fn places<'a>(paint: &Painter, r: &Row<'a>) -> Result<(f32, Vec<(f32, Span<'a>)>)> {
    let (mut x, mut all) = (0.0, vec![]);
    for s in r.spans.iter().filter(|s| !s.text.is_empty()) {
        if x > 0.0 { x += GAP; }
        all.push((x, *s));
        x += paint.measure(s.text, s.font)?.ceil();
    }
    Ok((x, all))
}

/// The width that shows everything.
pub fn wants(paint: &Painter, rows: &[Row]) -> Result<f32> { rows.iter().try_fold(0.0, |w: f32, r| Ok(w.max(places(paint, r)?.0))) }

impl Lines {
    pub fn new(paint: Rc<Painter>, timers: Timers, flow: Flow) -> Result<Self> {
        let c = paint.c.clone();
        let fade = c.CreateLinearGradientBrush()?;
        fade.SetMappingMode(CompositionMappingMode::Absolute)?;
        fade.SetStartPoint(v2(0.0, 0.0))?;
        fade.SetEndPoint(v2(LEAD + PAD + 1.0, 0.0))?;
        // Clear, solid, solid, clear. The inner two keep their distance to the ends while the width moves.
        for (at, a, inner) in [(0.0, 0, None), (0.1, 255, Some(format!("{LEAD:.1} / f.EndPoint.X"))), (0.9, 255, Some(format!("1.0 - {PAD:.1} / f.EndPoint.X"))), (1.0, 0, None)] {
            let stop = c.CreateColorGradientStopWithOffsetAndColor(at, Color { A: a, R: 255, G: 255, B: 255 })?;
            fade.ColorStops()?.Append(&stop)?;
            if let Some(rule) = inner {
                let e = c.CreateExpressionAnimationWithExpression(&HSTRING::from(rule))?;
                e.SetReferenceParameter(h!("f"), &fade)?;
                stop.StartAnimation(h!("Offset"), &e)?;
            }
        }
        Ok(Self { visual: c.CreateContainerVisual()?, paint, timers, fade, flow, loops: vec![], shifts: vec![], round: None, seen: true })
    }

    /// The visible width moves together with the card.
    pub fn set_area(&self, area: f32, how: Go) -> Result<()> { self.paint.motion.go(&self.fade, h!("EndPoint.X"), LEAD + area + PAD, GLIDE, how) }

    /// `how`: the way the card gets to its width, so that centred text moves along with it.
    pub fn show(&mut self, rows: &[Row], area: f32, how: Go, change: Change, scale: f32) -> Result<()> {
        let m = &self.paint.motion;
        // Only what is visible now becomes the outgoing layer, so there are never more than two.
        let layers = self.visual.Children()?;
        only_newest(&layers)?;
        let side = if let Change::New(side) = change { Some(side) } else { None };
        if let Ok(old) = layers.First()?.Current() { if side.is_some() { m.spring(&old, h!("Opacity"), 0.0, FX_FAST)? } else { layers.RemoveAll()? } }
        let new = self.paint.c.CreateContainerVisual()?;
        self.loops.clear();
        let before = std::mem::take(&mut self.shifts);
        for (n, row) in rows.iter().enumerate() {
            let (width, spans) = places(&self.paint, row)?;
            let shift = if row.middle { (((area - width) / 2.0).max(0.0) * scale).round() / scale } else { 0.0 };
            self.shifts.push(shift);
            let x = shift - LEAD;
            let Some(first) = spans.first().filter(|_| area > 0.0) else { continue };
            let (h, y) = (first.1.font.line, row.y);
            let window = LEAD + area + PAD;
            let round = (width > area).then(|| ((width + AGAIN) * scale).round() / scale);
            let brush = self.paint.line(&Line { spans: &spans, lead: LEAD, again: round }, (window + round.unwrap_or(0.0), h), scale)?;
            let mask = self.paint.c.CreateMaskBrush()?;
            mask.SetSource(&brush)?;
            mask.SetMask(&self.fade)?;
            let v = self.paint.c.CreateSpriteVisual()?;
            v.SetSize(v2(window, h))?;
            v.SetBrush(&mask)?;
            v.SetOffset(v3(before.get(n).filter(|_| change == Change::Refit).map_or(x, |old| old - LEAD), y))?;
            if change == Change::Refit { m.go(&v, h!("Offset.X"), x, GLIDE, how)?; }
            if let Some(d) = side {
                let delay = 50 + 25 * n as i64;
                v.SetOpacity(0.0)?;
                m.spring_from(&v, h!("Opacity"), 1.0, FX, delay, 0.0)?;
                let (axis, from, to) = if d != 0.0 { (h!("Offset.X"), x + 8.0 * d, x) } else { (h!("Offset.Y"), y + 6.0, y) };
                v.SetOffset(if d != 0.0 { v3(from, y) } else { v3(x, from) })?;
                m.spring_from(&v, axis, to, GLIDE, delay, 0.0)?;
            }
            new.Children()?.InsertAtTop(&v)?;
            if let Some(r) = round { self.loops.push((brush, r)); }
        }
        layers.InsertAtTop(&new)?;
        // Time to read the beginning first.
        if change != Change::Refit { self.round = (!self.paint.motion.still()).then(|| Instant::now() + Duration::from_secs(2)); }
        self.timers.set(SETTLE, 500);
        self.scroll()
    }

    /// The mouse came: shows the whole text once if it rests.
    pub fn read(&mut self) -> Result<()> {
        if self.round.is_some() { return Ok(()) }
        self.round = Some(Instant::now() + Duration::from_millis(300));
        self.scroll()
    }

    pub fn set_seen(&mut self, on: bool) -> Result<()> {
        if std::mem::replace(&mut self.seen, on) == on { return Ok(()) }
        if !on {
            for (brush, _) in &self.loops { brush.StopAnimation(h!("Offset.X"))?; brush.SetOffset(v2(0.0, 0.0))?; }
        } else if self.round.is_some_and(|at| at + self.length() < Instant::now()) {
            // The round nobody saw comes now, after some time to read the beginning.
            self.round = Some(Instant::now() + Duration::from_secs(2));
        }
        self.scroll()
    }

    /// How long a round takes: that of the longest line.
    fn length(&self) -> Duration { self.loops.iter().map(|(_, way)| Round::new(*way, self.flow.pace).length()).max().unwrap_or_default() }

    /// Starts the round that is due, joins one that is already going, or sets the timer for the next.
    pub fn scroll(&mut self) -> Result<()> {
        if self.loops.is_empty() || !self.seen { self.timers.stop(SCROLL); return Ok(()) }
        let (now, length, rest) = (Instant::now(), self.length(), Duration::from_secs_f32(self.flow.rest));
        let again = self.flow.always && !self.paint.motion.still();
        let start = match self.round {
            Some(at) if now < at + length => at,
            // The last round is over.
            Some(at) if again => { let next = (at + length + rest).max(now); self.round = Some(next); next }
            None if again => { let next = now + rest; self.round = Some(next); next }
            _ => { self.round = None; return Ok(()) }
        };
        if start > now { self.timers.set(SCROLL, (start - now).as_millis() as u32 + 1); return Ok(()) }
        for (brush, way) in &self.loops { self.run(brush, *way, now - start)?; }
        self.timers.set(SCROLL, (start + length - now).as_millis() as u32 + 1);
        Ok(())
    }

    /// One round, entered `gone` after its start.
    fn run(&self, brush: &CompositionSurfaceBrush, way: f32, gone: Duration) -> Result<()> {
        let c = &self.paint.c;
        let round = Round::new(way, self.flow.pace);
        let a = c.CreateScalarKeyFrameAnimation()?;
        a.InsertKeyFrame(0.0, 0.0)?;
        for s in round.steps() {
            let ((x1, y1), (x2, y2)) = s.curve;
            a.InsertKeyFrameWithEasingFunction(s.end, -way * s.at, &c.CreateCubicBezierEasingFunction(v2(x1, y1), v2(x2, y2))?)?;
        }
        a.SetDuration(TimeSpan::from_millis(round.length().as_millis() as i64))?;
        brush.StartAnimation(h!("Offset.X"), &a)?;
        if gone > Duration::from_millis(50) {
            let at = brush.TryGetAnimationController(h!("Offset.X"))?;
            at.Pause()?;
            at.SetProgress((gone.as_secs_f32() / round.length().as_secs_f32()).min(1.0))?;
            at.Resume()?;
        }
        Ok(())
    }

    pub fn timer(&mut self, id: usize) -> Result<()> {
        self.timers.stop(id);
        match id { SCROLL => self.scroll(), SETTLE => only_newest(&self.visual.Children()?), _ => Ok(()) }
    }
}

impl Drop for Lines { fn drop(&mut self) { for id in 0..TIMERS { self.timers.stop(id); } } }
