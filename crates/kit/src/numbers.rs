//! The plan usage on the Claude card: a short row for each limit, right of the text. When a limit starts over is
//! only in the overview, so that the card stays calm.
use crate::draw::Painter;
use crate::look::{Face, Font, Look};
use crate::meter::Gauge;
use crate::settings::{Claude, Count, Limit, Meter, Rgb};
use crate::shell::v3;
use crate::words::View;
use std::rc::Rc;
use windows::UI::Color;
use windows::UI::Composition::*;
use windows::core::*;

const STRONG: Font = Font::new(Face::Small, 12.0, 16.0, true);
/// Between a bar or a name and its percentage.
const GAP: f32 = 8.0;
const BAR: (f32, f32) = (32.0, 4.0);

// Yellow 200 and red 400 of claude.ai's style sheet. Blue 400 is the default of `Claude::bars`.
const YELLOW: Rgb = Rgb([0xFA, 0xB2, 0x19]);
const RED: Rgb = Rgb([0xE3, 0x49, 0x48]);

/// One limit, ready to be shown.
#[derive(Clone, Debug, PartialEq)]
pub struct Entry { pub long: &'static str, short: &'static str, pub percent: String, widest: &'static str, pub share: f32, pub tone: Rgb,
    /// Almost or completely used up.
    pub alarm: bool }

/// The limits the user wants to see, the session first. Both have the same colours, as on Claude's own page: a colour
/// says how much is used.
pub fn entries(v: &View, c: &Claude) -> Vec<Entry> {
    let one = |long, short, used: Option<u8>| used.map(|n| entry(long, short, n, c));
    let (session, week) = (one("Session", "5 h", v.session), one("Week", "Week", v.week));
    match c.limit { Limit::Both => [session, week], Limit::Session => [session, None], Limit::Week => [None, week] }.into_iter().flatten().collect()
}

fn entry(long: &'static str, short: &'static str, used: u8, c: &Claude) -> Entry {
    let used = used.min(100);
    let left = c.count == Count::Left;
    let shown = if left { 100 - used } else { used };
    // Red from half way between the first warning and the limit.
    let tone = match used { 100 => RED, n if c.tight == 0 || n < c.tight => c.bars, n if n < (c.tight + 100) / 2 => YELLOW, _ => RED };
    // In words, because a number alone is taken for what is used.
    Entry { long, short, percent: format!("{shown}%{}", if left { " left" } else { "" }), widest: if left { "100% left" } else { "100%" }, share: shown as f32 / 100.0, tone, alarm: tone != c.bars }
}

pub struct Numbers { paint: Rc<Painter>, pub visual: ContainerVisual, bars: [Gauge; 2] }

impl Numbers {
    pub fn new(paint: Rc<Painter>) -> Result<Self> {
        Ok(Self { visual: paint.c.CreateContainerVisual()?, bars: [Gauge::bar(paint.clone(), BAR.1)?, Gauge::bar(paint.clone(), BAR.1)?], paint })
    }

    /// Widths of both columns. The second is always as wide as "100%", so that nothing moves when a digit is added.
    fn columns(&self, all: &[Entry], meter: Meter) -> Result<(f32, f32)> {
        let names = all.iter().try_fold(0.0f32, |w, e| Ok::<_, Error>(w.max(self.paint.measure(e.short, Font::SMALL)?.ceil())))?;
        Ok((if meter == Meter::Bars { BAR.0 } else { names }, self.paint.measure(all.first().map_or("", |e| e.widest), STRONG)?.ceil()))
    }

    /// The width it needs. 0: there is nothing to show.
    pub fn wide(&self, all: &[Entry], meter: Meter) -> Result<f32> {
        if all.is_empty() { return Ok(0.0) }
        self.columns(all, meter).map(|(first, percent)| first + GAP + percent)
    }

    /// Bars beside the percentages, or names if the rings already show the shares.
    pub fn draw(&mut self, all: &[Entry], meter: Meter, look: &Look, scale: f32) -> Result<()> {
        let (first, percent) = self.columns(all, meter)?;
        self.visual.Children()?.RemoveAll()?;
        let rows = if all.len() == 1 { [12.0; 2] } else { [4.0, 20.0] };
        for (i, (e, y)) in all.iter().zip(rows).enumerate() {
            if meter == Meter::Bars { self.bar(i, e, y, look)? } else { self.text(e.short, Font::SMALL, look.quiet, first, y, scale)? }
            // Numbers have the colour of all text, until they matter.
            self.text(&e.percent, STRONG, if e.alarm { look.ink(e.tone) } else { look.text }, first + GAP + percent, y, scale)?;
        }
        Ok(())
    }

    fn bar(&mut self, i: usize, e: &Entry, y: f32, look: &Look) -> Result<()> {
        let b = &mut self.bars[i];
        b.color(look.line(e.tone), track(look))?;
        b.set_wide(BAR.0)?;
        b.set(e.share)?;
        b.visual.SetOffset(v3(0.0, y + (STRONG.line - BAR.1) / 2.0))?;
        self.visual.Children()?.InsertAtTop(&b.visual)
    }

    /// Ends at `right`.
    fn text(&self, text: &str, font: Font, color: Color, right: f32, y: f32, scale: f32) -> Result<()> {
        let w = self.paint.measure(text, font)?.ceil() + 1.0;
        let v = self.paint.label(text, font, color, (w, font.line), scale)?;
        v.SetOffset(v3(right - w + 1.0, y))?;
        self.visual.Children()?.InsertAtTop(&v)
    }
}

/// What a meter fills.
pub fn track(look: &Look) -> Color { Color { A: 40, ..look.text } }


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn used_or_left() {
        let c = |count| Claude { count, ..Default::default() };
        let e = |used, c: &Claude| { let e = entry("Session", "5 h", used, c); (e.percent, e.alarm) };
        assert_eq!(e(62, &c(Count::Used)), ("62%".into(), false));
        assert_eq!(e(62, &c(Count::Left)), ("38% left".into(), false));
        assert_eq!(e(100, &c(Count::Left)), ("0% left".into(), true), "the warning is about what is used");
        assert_eq!(e(95, &Claude { tight: 0, ..Default::default() }), ("95%".into(), false));
    }

    #[test]
    fn first_yellow_then_red() {
        let tone = |used, tight| { let c = Claude { tight, ..Default::default() }; entry("Session", "5 h", used, &c).tone };
        let blue = Claude::default().bars;
        for (used, tight, is) in [(79, 80, blue), (80, 80, YELLOW), (89, 80, YELLOW), (90, 80, RED), (100, 80, RED), (94, 90, YELLOW), (95, 90, RED), (99, 0, blue), (100, 0, RED)] {
            assert_eq!(tone(used, tight), is, "{used}% with the warning at {tight}");
        }
    }
}
