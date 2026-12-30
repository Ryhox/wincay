//! The window above the downloads card: everything that is downloading, and below it all finished downloads of the last
//! time. A click on one opens it, and a click on one that is running leads to the program that loads it. A finished one can
//! be dragged out of the window.
use journal::Result;
use crate::downloads::{Cmd, File, size};
use crate::files::{ART, BUTTON, Did, Entry, Files, ROW, TEXT};
use crate::draw::Painter;
use crate::keys::{Dress, Key, Keys, Rack};
use crate::look::{Face, Font, Look};
use crate::panel::{IN, PAD, Panel, TITLE};
use crate::loads::{Load, Loads};
use crate::numbers::track;
use crate::parcel::{VISIT, VISITS, load_art};
use crate::settings::Settings;
use crate::shell::{rounded, v2, v3};
use crate::speeds::{self, Graph};
use crate::spring::*;
use crate::stack::{Act, Pointer, Which};
use crate::words;
use std::rc::Rc;
use windows::UI::Composition::*;
use windows::core::*;

pub const WIDE: f32 = 380.0;
/// Where the list begins.
const FROM: f32 = 44.0;
/// Both speeds, the curve below them, one that is running, and its bar.
const SPEEDS: f32 = 104.0;
const CURVE: (f32, f32) = (34.0, 56.0);
const RUN: f32 = 58.0;
const BAR: f32 = 3.0;
/// For the text of one that is running.
const ROOM: f32 = WIDE - TEXT - IN - BUTTON;
/// The buttons in the head.
const HEAD: [(&str, Cmd); 2] = [("Open folder", Cmd::Folder), ("Clear", Cmd::Clear)];

/// One that is running. Its text is written again once a second.
struct Run { load: Load, visual: ContainerVisual, text: ContainerVisual, bar: ContainerVisual, fill: SpriteVisual, keys: Keys }

pub struct Recent {
    paint: Rc<Painter>,
    settings: Settings,
    look: Look,
    scale: f32,
    pub panel: Panel,
    head: Keys,
    /// Cuts the list off.
    view: ContainerVisual,
    list: ContainerVisual,
    speeds: ContainerVisual,
    graph: Graph,
    runs: Vec<Run>,
    files: Files,
    /// Greatest height of the window.
    most: f32,
    scroll: f32,
    mouse: Option<(f32, f32)>,
}

impl Recent {
    pub fn new(paint: Rc<Painter>, settings: &Settings, light: bool, scale: f32, most: f32) -> Result<Self> {
        let c = paint.c.clone();
        let look = Look::above(Which::Downloads, settings, light);
        let panel = Panel::new(paint.clone(), look, scale, WIDE)?;
        let (view, list, mut head) = (c.CreateContainerVisual()?, c.CreateContainerVisual()?, Keys::new(paint.clone())?);
        view.SetOffset(v3(0.0, FROM))?;
        view.SetClip(&c.CreateInsetClip()?)?;
        view.Children()?.InsertAtTop(&list)?;
        let (speeds, graph) = (c.CreateContainerVisual()?, Graph::new(paint.clone())?);
        speeds.SetOffset(v3(IN, 0.0))?;
        let frame = c.CreateContainerVisual()?;
        frame.SetOffset(v3(IN, CURVE.0))?;
        rounded(&c, &frame, (WIDE - 2.0 * IN, CURVE.1), look.inner_radius.min(8.0))?;
        frame.Children()?.InsertAtTop(&graph.visual)?;
        let files = Files::new(paint.clone(), look, scale, WIDE, settings.downloads.photos)?;
        for v in [&frame, &speeds, &files.visual] { list.Children()?.InsertAtTop(v)?; }
        panel.text(&panel.visual, "Downloads", TITLE, look.text, (IN, 12.0), (140.0, TITLE.line))?;
        let mut keys = vec![];
        for (ink, _) in HEAD { keys.push(Key { ink: ink.into(), font: Font::SMALL, w: paint.measure(ink, Font::SMALL)?.ceil() + 2.0 * PAD, dress: Dress::Bare, on: true }); }
        head.set(&keys, Rack { top: 8.0, high: BUTTON, from: f32::MIN, gap: 0.0 }, &look, scale, true)?;
        head.place(WIDE - PAD - head.row(), Go::Jump)?;
        head.show(true, Go::Jump)?;
        for v in [&view, &head.visual] { panel.visual.Children()?.InsertAtTop(v)?; }
        Ok(Self { paint, settings: settings.clone(), look, scale, panel, head, view, list, speeds, graph, runs: vec![], files, most, scroll: 0.0, mouse: None })
    }

    /// Height of the speeds. They are only there while something arrives.
    fn speeds(&self) -> f32 { if self.runs.iter().any(|r| !r.load.paused) { SPEEDS } else { 0.0 } }
    /// Height of everything that is running or paused, above the finished ones.
    fn above(&self) -> f32 { self.speeds() + self.runs.len() as f32 * RUN }
    fn all(&self) -> f32 { self.above() + self.files.height() }
    pub fn height(&self) -> f32 { (FROM + self.all() + PAD).min(self.most) }
    fn is_empty(&self) -> bool { self.files.is_empty() && self.runs.is_empty() }

    /// Made with these settings, so it still looks right.
    pub fn is_for(&self, s: &Settings, light: bool) -> bool { self.settings == *s && self.look.light == light }

    /// Those that are still there glide to their new place.
    pub fn set(&mut self, files: &[File], loads: &Loads) -> Result<()> {
        let (first, was, high) = (self.is_empty(), self.above(), self.files.height());
        self.run(loads, first)?;
        let now = crate::clock::now();
        self.files.set(&self.panel, files.iter().map(|f| Entry { file: f.clone(), below: format!("{}, {}", size(f.size), words::clock(f.at / 1000, now / 1000)) }).collect(), first)?;
        // Usually only the numbers are new.
        if !first && (was, high) == (self.above(), self.files.height()) { return Ok(()) }
        self.paint.motion.go(&self.files.visual, h!("Offset.Y"), self.above(), GLIDE, if first { Go::Jump } else { Go::Glide(0.0) })?;
        self.head.show(!self.is_empty(), Go::Jump)?;
        self.panel.set_height(self.height())?;
        self.view.SetSize(v2(WIDE, self.seen()))?;
        self.scroll_to(self.scroll)?;
        if let Some((x, y)) = self.mouse { self.pointer(Pointer::Move(x, y))?; }
        Ok(())
    }

    /// Everything that is running or paused.
    fn run(&mut self, loads: &Loads, first: bool) -> Result<()> {
        let look = self.look;
        self.speeds.Children()?.RemoveAll()?;
        let (color, room) = (self.settings.downloads.color, WIDE - 2.0 * IN);
        self.graph.show(&loads.trail, &look, color, false, (room, CURVE.1), self.scale)?;
        if loads.runs() {
            let both = [speeds::arrives(loads.net), speeds::drive(loads.drive)];
            self.speeds.Children()?.InsertAtTop(&speeds::row(&self.paint, &both, &look, color, &speeds::LARGE, room, self.scale)?)?;
        }
        let mut old = std::mem::take(&mut self.runs);
        for (n, l) in loads.all.iter().enumerate() {
            let y = if loads.runs() { SPEEDS } else { 0.0 } + n as f32 * RUN;
            let mut run = match old.iter().position(|r| r.load.path == l.path) {
                Some(i) => { let r = old.remove(i); self.paint.motion.spring(&r.visual, h!("Offset.Y"), y, GLIDE)?; r }
                None => self.new_run(l, y, first)?,
            };
            run.load = l.clone();
            run.keys.show(l.home.is_some(), Go::Jump)?;
            self.write(&run)?;
            self.paint.motion.spring(&run.bar, h!("Opacity"), l.share().is_some() as u8 as f32, FX)?;
            self.paint.motion.spring(&run.fill, h!("Scale.X"), l.share().unwrap_or(0.0), 2.0 * GLIDE)?;
            self.runs.push(run);
        }
        for r in old { self.list.Children()?.Remove(&r.visual)?; }
        Ok(())
    }

    /// What it is, how far it is and how fast. While the mouse is on the button, what that one does.
    fn write(&self, run: &Run) -> Result<()> {
        let (l, look, room) = (&run.load, self.look, ROOM);
        run.text.Children()?.RemoveAll()?;
        self.panel.text(&run.text, &l.title(), look.title, look.text, (TEXT, 4.0), (room, look.title.line))?;
        let speed = [if l.paused { speeds::paused() } else { speeds::arrives(l.speed) }];
        let wide = speeds::wide(&self.paint, &speed, &speeds::SMALL).ceil() + 1.0;
        let below = if run.keys.hot().is_some() { VISITS.into() } else { progress(l) };
        self.panel.text(&run.text, &below, Font::SMALL, look.quiet, (TEXT, 23.0), (room - wide - PAD, Font::SMALL.line))?;
        let speed = speeds::row(&self.paint, &speed, &look, self.settings.downloads.color, &speeds::SMALL, wide, self.scale)?;
        speed.SetOffset(v3(TEXT + room - wide, 23.0))?;
        Ok(run.text.Children()?.InsertAtTop(&speed)?)
    }

    fn new_run(&self, l: &Load, y: f32, first: bool) -> Result<Run> {
        let c = &self.paint.c;
        let (visual, text, bar, fill, back) = (c.CreateContainerVisual()?, c.CreateContainerVisual()?, c.CreateContainerVisual()?, c.CreateSpriteVisual()?, c.CreateSpriteVisual()?);
        visual.SetOffset(v3(0.0, y))?;
        let art = load_art(&self.paint, l, &self.look, ART, self.scale)?;
        art.SetOffset(v3(IN, 6.0))?;
        let room = ROOM;
        bar.SetSize(v2(room, BAR))?;
        bar.SetOffset(v3(TEXT, 44.0))?;
        bar.SetOpacity(0.0)?;
        rounded(c, &bar, (room, BAR), BAR / 2.0)?;
        for (v, color) in [(&back, track(&self.look)), (&fill, self.look.line(self.settings.downloads.color))] {
            v.SetRelativeSizeAdjustment(v2(1.0, 1.0))?;
            v.SetBrush(&c.CreateColorBrushWithColor(color)?)?;
            bar.Children()?.InsertAtTop(v)?;
        }
        fill.SetScale(v3(l.share().unwrap_or(0.0), 1.0))?;
        let mut keys = Keys::new(self.paint.clone())?;
        keys.set(&[Key { ink: VISIT.into(), font: Font::new(Face::Icon, 14.0, 14.0, false), w: BUTTON, dress: Dress::Bare, on: true }], Rack { top: 8.0, high: BUTTON, from: f32::MIN, gap: 0.0 }, &self.look, self.scale, true)?;
        keys.place(WIDE - IN - BUTTON + 4.0, Go::Jump)?;
        keys.show(l.home.is_some(), Go::Jump)?;
        for v in [art.cast::<Visual>()?, text.cast()?, bar.cast()?, keys.visual.cast()?] { visual.Children()?.InsertAtTop(&v)?; }
        if !first { visual.SetOpacity(0.0)?; self.paint.motion.spring(&visual, h!("Opacity"), 1.0, FX)?; }
        self.list.Children()?.InsertAtTop(&visual)?;
        Ok(Run { load: l.clone(), visual, text, bar, fill, keys })
    }

    fn seen(&self) -> f32 { self.height() - FROM - PAD }

    /// The running one whose button is at this place.
    fn visit(&self, (x, y): (f32, f32)) -> Option<usize> {
        if y < FROM || y >= FROM + self.seen() { return None }
        let y = y - FROM + self.scroll - self.speeds();
        let i = (y >= 0.0).then_some((y / RUN) as usize)?;
        let k = &self.runs.get(i)?.keys;
        let y = y - i as f32 * RUN;
        k.at(x, y).filter(|_| k.level(y)).map(|_| i)
    }

    pub fn pointer(&mut self, p: Pointer) -> Result<Option<Act>> {
        let place = match p { Pointer::Move(x, y) | Pointer::Down(x, y) | Pointer::Up(x, y) => Some((x, y)), _ => None };
        self.mouse = place;
        let head = place.and_then(|(x, y)| self.head.at(x, y).filter(|_| self.head.level(y)));
        self.head.hover(head)?;
        let visit = place.and_then(|p| self.visit(p));
        for n in 0..self.runs.len() {
            let (on, was) = (visit.filter(|i| *i == n).map(|_| 0), self.runs[n].keys.hot());
            self.runs[n].keys.hover(on)?;
            if on != was { self.write(&self.runs[n])?; }
        }
        let top = FROM + self.above() - self.scroll;
        let below = match p { Pointer::Move(x, y) => Pointer::Move(x, y - top), Pointer::Down(x, y) => Pointer::Down(x, y - top), Pointer::Up(x, y) => Pointer::Up(x, y - top), other => other };
        let on = place.is_some_and(|(_, y)| y >= FROM && y < FROM + self.seen());
        if let Some(did) = self.files.pointer(below, on)? {
            return Ok(Some(match did {
                Did::Open(f) => Act::File(Cmd::Open(f)), Did::Show(f) => Act::File(Cmd::Show(f)), Did::Remove(f) => Act::File(Cmd::Remove(f)),
                Did::Lift(f, [x, y, w, h]) => Act::Lift(Which::Downloads, vec![f], [x, y + top, w, h]),
            }))
        }
        match p {
            Pointer::Down(..) => {
                self.head.press(head)?;
                if let Some(i) = visit { self.runs[i].keys.press(Some(0))?; }
            }
            Pointer::Up(..) => {
                let pressed = self.head.down().filter(|_| self.head.down() == head);
                self.head.press(None)?;
                let mut act = pressed.and_then(|i| HEAD.get(i)).map(|h| h.1.clone());
                for (n, r) in self.runs.iter_mut().enumerate() {
                    if r.keys.down().is_some() && visit == Some(n) { act = r.load.home.clone().map(Cmd::Visit); }
                    r.keys.press(None)?;
                }
                return Ok(act.map(Act::File))
            }
            _ => {}
        }
        Ok(None)
    }

    /// Up (positive) or down.
    pub fn wheel(&mut self, steps: f32) -> Result<()> {
        self.scroll_to(self.scroll - steps * ROW)?;
        if let Some((x, y)) = self.mouse { self.pointer(Pointer::Move(x, y))?; }
        Ok(())
    }

    fn scroll_to(&mut self, y: f32) -> Result<()> {
        let to = y.clamp(0.0, (self.all() - self.seen()).max(0.0));
        if std::mem::replace(&mut self.scroll, to) == to { return Ok(()) }
        self.paint.motion.spring(&self.list, h!("Offset.Y"), -to, GLIDE)
    }
}

/// "Game shop, 41% of 4.3 GB". Without a known size it says how much is there.
fn progress(l: &Load) -> String {
    let far = match (l.share(), l.total) { (Some(s), Some(t)) => format!("{:.0}% of {}", (s * 100.0).floor(), size(t)), _ if l.done > 0 => format!("{} so far", size(l.done)), _ => String::new() };
    let who = if l.what.is_some() { l.program.as_str() } else { "" };
    [who, &far].into_iter().filter(|t| !t.is_empty()).collect::<Vec<_>>().join(", ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn says_who_loads_how_much() {
        let all = crate::downloads::running().all;
        assert_eq!(all.iter().map(progress).collect::<Vec<_>>(), ["Game shop, 41% of 4.3 GB", "Browser, 202 MB so far"]);
        assert_eq!(progress(&Load { what: None, ..all[1].clone() }), "202 MB so far", "the title already says which program it is");
    }
}
