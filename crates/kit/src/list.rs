//! Lines to choose from in a window above the card: an icon, a name and what it does. Also the icon of an app, as it is on
//! the cover and in such a list.
use journal::Result;
use crate::disc;
use crate::draw::Painter;
use crate::look::{Face, Font, Look};
use crate::notes::Ink;
use crate::panel::{IN, PAD};
use crate::player::NOTE;
use crate::settings::Rgb;
use crate::shell::{rounded, v2, v3};
use crate::song::Cover;
use crate::sources::Source;
use crate::spring::*;
use std::rc::Rc;
use windows::UI::Composition::*;
use windows::core::*;

const ROW: f32 = 40.0;
const ICON: f32 = 20.0;
const TEXT: f32 = IN + ICON + 12.0;
const TITLE: Font = Font::new(Face::Text, 14.0, 20.0, false);
/// More than these would hardly fit above the taskbar, and nobody has them.
const MOST: usize = 5;

#[derive(Clone, PartialEq)]
pub enum Art { App(Cover), Ink(Ink, Rgb) }

#[derive(Clone, PartialEq)]
pub struct Item { pub id: u64, pub art: Art, pub title: String, pub does: String }

impl From<&Source> for Item {
    fn from(s: &Source) -> Self { Self { id: s.id, art: Art::App(s.icon.clone()), title: s.title.clone(), does: if s.playing { "Playing" } else { "Paused" }.into() } }
}

struct Line { item: Item, visual: ContainerVisual, plate: SpriteVisual }

pub struct List {
    paint: Rc<Painter>,
    look: Look,
    scale: f32,
    wide: f32,
    pub visual: ContainerVisual,
    lines: Vec<Line>,
    /// Upper edge in the window.
    top: f32,
    hot: Option<usize>,
    down: Option<u64>,
}

impl List {
    pub fn new(paint: Rc<Painter>, look: Look, scale: f32, wide: f32) -> Result<Self> {
        let visual = paint.c.CreateContainerVisual()?;
        Ok(Self { paint, look, scale, wide, visual, lines: vec![], top: 0.0, hot: None, down: None })
    }

    /// Without any there is no list at all.
    pub fn height(&self) -> f32 { if self.lines.is_empty() { 0.0 } else { self.lines.len() as f32 * ROW + PAD } }

    pub fn place(&mut self, top: f32) -> Result<()> { self.top = top; Ok(self.visual.SetOffset(v3(0.0, top))?) }

    pub fn set(&mut self, all: &[Item], first: bool) -> Result<()> {
        let all = &all[..all.len().min(MOST)];
        if all.iter().eq(self.lines.iter().map(|l| &l.item)) { return Ok(()) }
        let old = std::mem::take(&mut self.lines);
        self.hot = None;
        self.visual.Children()?.RemoveAll()?;
        for (n, s) in all.iter().enumerate() {
            let line = self.line(s, n as f32 * ROW)?;
            if !first && !old.iter().any(|l| l.item.id == s.id) { line.visual.SetOpacity(0.0)?; self.paint.motion.spring(&line.visual, h!("Opacity"), 1.0, FX)?; }
            self.lines.push(line);
        }
        Ok(())
    }

    fn line(&self, s: &Item, y: f32) -> Result<Line> {
        let (c, look) = (&self.paint.c, &self.look);
        let (visual, back, plate) = (c.CreateContainerVisual()?, c.CreateContainerVisual()?, c.CreateSpriteVisual()?);
        visual.SetOffset(v3(0.0, y))?;
        let size = (self.wide - 2.0 * PAD, ROW);
        back.SetSize(v2(size.0, size.1))?;
        back.SetOffset(v3(PAD, 0.0))?;
        rounded(c, &back, size, look.inner_radius.min(8.0))?;
        plate.SetSize(v2(size.0, size.1))?;
        plate.SetBrush(&c.CreateColorBrushWithColor(look.hover)?)?;
        plate.SetOpacity(0.0)?;
        back.Children()?.InsertAtTop(&plate)?;
        let icon = match &s.art {
            Art::App(cover) => icon(&self.paint, cover, look, ICON, self.scale)?,
            Art::Ink(ink, tint) => { let v = c.CreateSpriteVisual()?; v.SetSize(v2(ICON, ICON))?; v.SetBrush(&disc::brush(&self.paint, look, ink, *tint, ICON, self.scale)?)?; v.cast()? }
        };
        icon.SetOffset(v3(IN, (ROW - ICON) / 2.0))?;
        let wide = self.paint.measure(&s.does, Font::SMALL)?.ceil() + 1.0;
        let state = self.paint.label(&s.does, Font::SMALL, look.quiet, (wide, Font::SMALL.line), self.scale)?;
        state.SetOffset(v3(self.wide - IN - wide, (ROW - Font::SMALL.line) / 2.0))?;
        let title = self.paint.label(&s.title, TITLE, look.text, (self.wide - IN - wide - PAD - TEXT, TITLE.line), self.scale)?;
        title.SetOffset(v3(TEXT, (ROW - TITLE.line) / 2.0))?;
        for v in [back.cast::<Visual>()?, icon.cast()?, title.cast()?, state.cast()?] { visual.Children()?.InsertAtTop(&v)?; }
        self.visual.Children()?.InsertAtTop(&visual)?;
        Ok(Line { item: s.clone(), visual, plate })
    }

    fn at(&self, mouse: Option<(f32, f32)>) -> Option<usize> {
        let (x, y) = mouse.filter(|m| (PAD..self.wide - PAD).contains(&m.0) && m.1 >= self.top)?;
        Some(((y - self.top) / ROW) as usize).filter(|n| *n < self.lines.len() && x >= PAD)
    }

    /// Shows what the mouse is on.
    pub fn feel(&mut self, mouse: Option<(f32, f32)>) -> Result<()> {
        let hot = self.at(mouse);
        if hot == self.hot { return Ok(()) }
        for (n, on) in [(self.hot, 0.0), (hot, 1.0)] { if let Some(l) = n.and_then(|n| self.lines.get(n)) { self.paint.motion.spring(&l.plate, h!("Opacity"), on, FX_FAST)?; } }
        self.hot = hot;
        Ok(())
    }

    pub fn press(&mut self, mouse: Option<(f32, f32)>) { self.down = self.at(mouse).map(|n| self.lines[n].item.id); }

    /// What was clicked. The list may have changed since the mouse went down.
    pub fn release(&mut self, mouse: Option<(f32, f32)>) -> Option<u64> {
        let down = self.down.take()?;
        self.at(mouse).map(|n| self.lines[n].item.id).filter(|id| *id == down)
    }
}

/// The icon of an app, or a note if it has none.
pub fn icon(paint: &Painter, icon: &Cover, look: &Look, side: f32, scale: f32) -> Result<ContainerVisual> {
    let v = paint.c.CreateContainerVisual()?;
    v.SetSize(v2(side, side))?;
    let add = |brush: CompositionBrush| -> Result<()> { let s = paint.c.CreateSpriteVisual()?; s.SetSize(v2(side, side))?; s.SetBrush(&brush)?; Ok(v.Children()?.InsertAtTop(&s)?) };
    if let Cover::Ready(p) = icon { add(paint.picture(p, side, scale)?.cast()?)?; } else {
        rounded(&paint.c, &v, (side, side), side / 4.0)?;
        add(paint.c.CreateColorBrushWithColor(crate::look::solid(look.color))?.cast()?)?;
        add(paint.c.CreateColorBrushWithColor(look.tile)?.cast()?)?;
        add(paint.text(NOTE, Font::new(Face::Icon, side * 0.6, side * 0.6, false), look.text, (side, side), scale)?.cast()?)?;
    }
    Ok(v)
}
