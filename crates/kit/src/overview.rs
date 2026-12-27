//! The overview above the Claude card: both limits of the plan with their reset times, and every session with what it
//! does. A click on a session leads to its terminal, and requests can be answered here, where all of them can be read.
use crate::answers::{self, Answers};
use crate::draw::Painter;
use crate::keys::{Dress, Key, Keys, Rack};
use crate::look::{Face, Font, Look, solid};
use crate::meter::Gauge;
use crate::numbers::track;
use crate::settings::Settings;
use crate::shell::{rounded, v2, v3};
use crate::spring::*;
use crate::stack::{Act, Pointer};
use crate::timers::Timers;
use crate::words::{All, Leads, Listed};
use std::rc::Rc;
use windows::UI::Color;
use windows::UI::Composition::*;
use windows::core::*;

pub const WIDE: f32 = 340.0;
/// Around everything, and between the text and the plate under the mouse.
const PAD: f32 = 8.0;
const IN: f32 = 2.0 * PAD;
const TITLE: Font = Font::new(Face::Text, 14.0, 20.0, true);
const STRONG: Font = Font::new(Face::Small, 12.0, 16.0, true);
const BAR: f32 = 6.0;
/// One limit: a line of text, and its bar.
const LIMIT: f32 = 36.0;
const BUTTON: f32 = 28.0;
/// A command may take this many lines. A longer one has to be held.
const LINES: f32 = 4.0;
const TURN_MS: u32 = 900;

const TURN: usize = 0;
const ROWS: usize = 1;

/// A session on the list.
struct Row { item: Listed, slot: usize, y: f32, h: f32, visual: ContainerVisual, plate: SpriteVisual, answers: Option<Answers>,
    /// Leads to the terminal, like a click on the row. Only on rows that wait there.
    there: Option<Keys> }

pub struct Overview {
    paint: Rc<Painter>,
    timers: Timers,
    settings: Settings,
    look: Look,
    scale: f32,
    /// The highest it may be.
    most: f32,
    pub visual: ContainerVisual,
    shape: CompositionRoundedRectangleGeometry,
    head: ContainerVisual,
    refresh: Keys,
    bars: [Gauge; 2],
    /// Cuts off sessions that do not fit.
    window: ContainerVisual,
    list: ContainerVisual,
    all: All,
    rows: Vec<Row>,
    /// Where the list begins, and how high all of it is.
    from: f32,
    long: f32,
    scroll: f32,
    mouse: Option<(f32, f32)>,
    hot: Option<usize>,
    down: Option<usize>,
    asking: bool,
}

impl Overview {
    pub fn new(paint: Rc<Painter>, timers: Timers, settings: &Settings, light: bool, scale: f32, most: f32) -> Result<Self> {
        let c = paint.c.clone();
        let look = Look::panel(settings, light);
        let (visual, ground, head, window, list) = (c.CreateContainerVisual()?, c.CreateSpriteVisual()?, c.CreateContainerVisual()?, c.CreateContainerVisual()?, c.CreateContainerVisual()?);
        let shape = rounded(&c, &visual, (WIDE, 0.0), look.radius)?;
        ground.SetRelativeSizeAdjustment(v2(1.0, 1.0))?;
        ground.SetBrush(&c.CreateColorBrushWithColor(solid(look.color))?)?;
        window.SetClip(&c.CreateInsetClip()?)?;
        let mut refresh = Keys::new(paint.clone())?;
        let turn = Key { ink: "\u{E72C}", font: Font::new(Face::Icon, 12.0, 12.0, false), w: BUTTON, dress: Dress::Bare, on: true };
        refresh.set(&[turn], Rack { top: 8.0, high: BUTTON, from: f32::MIN, gap: 0.0 }, &look, scale, true)?;
        refresh.place(WIDE - PAD - BUTTON, Go::Jump)?;
        refresh.show(true, Go::Jump)?;
        window.Children()?.InsertAtTop(&list)?;
        for v in [ground.cast::<Visual>()?, head.cast()?, window.cast()?, refresh.visual.cast()?] { visual.Children()?.InsertAtTop(&v)?; }
        let bars = [Gauge::bar(paint.clone(), BAR)?, Gauge::bar(paint.clone(), BAR)?];
        Ok(Self {
            paint, timers, settings: settings.clone(), look, scale, most, visual, shape, head, refresh, bars, window, list, all: All::default(), rows: vec![], from: 0.0, long: 0.0,
            scroll: 0.0, mouse: None, hot: None, down: None, asking: false,
        })
    }

    pub fn height(&self) -> f32 { (self.from + self.long + PAD).min(self.most) }

    pub fn asks(&self) -> bool { self.rows.iter().any(|r| r.answers.is_some()) }

    fn text(&self, on: &ContainerVisual, text: &str, font: Font, color: Color, (x, y): (f32, f32), (w, h): (f32, f32)) -> Result<()> {
        let v = self.paint.label(text, font, color, (w, h), self.scale)?;
        v.SetOffset(v3(x, y))?;
        on.Children()?.InsertAtTop(&v)
    }

    pub fn set(&mut self, all: All, asking: bool) -> Result<()> {
        if asking && !self.asking { self.turn()?; }
        self.asking = asking;
        let first = self.from == 0.0;
        if first || all.limits != self.all.limits { self.draw_limits(&all)?; }
        if first || all.sessions != self.all.sessions { self.draw_sessions(&all.sessions, first)?; }
        self.all = all;
        let h = self.height();
        self.visual.SetSize(v2(WIDE, h))?;
        self.shape.SetSize(v2(WIDE, h))?;
        self.window.SetOffset(v3(0.0, self.from))?;
        self.window.SetSize(v2(WIDE, (h - self.from - PAD).max(0.0)))?;
        self.wheel(0.0)
    }

    fn draw_limits(&mut self, all: &All) -> Result<()> {
        let (look, wide) = (self.look, WIDE - 2.0 * IN);
        self.head.Children()?.RemoveAll()?;
        self.text(&self.head, "Plan usage", TITLE, look.text, (IN, 12.0), (200.0, 20.0))?;
        let mut y = 42.0;
        if all.limits.is_empty() { self.text(&self.head, "Asking Claude Code for it", Font::SMALL, look.quiet, (IN, y), (wide, 16.0))?; y += 24.0; }
        for (i, (e, reset)) in all.limits.iter().enumerate() {
            let name = self.paint.measure(e.long, STRONG)?.ceil() + 1.0;
            self.text(&self.head, e.long, STRONG, look.text, (IN, y), (name, 16.0))?;
            self.text(&self.head, reset, Font::SMALL, look.quiet, (IN + name + 8.0, y), (wide - name - 60.0, 16.0))?;
            let w = self.paint.measure(&e.percent, STRONG)?.ceil() + 1.0;
            self.text(&self.head, &e.percent, STRONG, if e.alarm { look.ink(e.tone) } else { look.text }, (WIDE - IN - w + 1.0, y), (w, 16.0))?;
            let bar = &mut self.bars[i];
            bar.color(look.line(e.tone), track(&look))?;
            bar.set_wide(wide)?;
            bar.set(e.share)?;
            bar.visual.SetOffset(v3(IN, y + 20.0))?;
            self.head.Children()?.InsertAtTop(&bar.visual)?;
            y += LIMIT;
        }
        y += 6.0;
        self.text(&self.head, "Sessions", TITLE, look.text, (IN, y), (200.0, 20.0))?;
        self.from = y + 24.0;
        Ok(())
    }

    /// Rows that say the same as before stay as they are, so nothing blinks and no button is locked without a reason.
    fn draw_sessions(&mut self, new: &[Listed], first: bool) -> Result<()> {
        let mut old = std::mem::take(&mut self.rows);
        (self.hot, self.down) = (None, None);
        let mut y = 0.0;
        for item in new {
            let row = match old.iter().position(|r| r.item == *item) {
                Some(i) => {
                    let mut r = old.remove(i);
                    if r.y != y {
                        r.y = y;
                        self.paint.motion.spring(&r.visual, h!("Offset.Y"), y, GLIDE)?;
                        // What was under the mouse has moved.
                        if let Some(a) = &mut r.answers { a.lock()?; }
                    }
                    r
                }
                None => {
                    let used = |n: &usize| self.rows.iter().chain(&old).any(|r| r.slot == *n);
                    let slot = (0..).find(|n| !used(n)).unwrap_or(0);
                    self.row(item.clone(), slot, y, first)?
                }
            };
            y += row.h;
            self.rows.push(row);
        }
        self.long = y;
        for r in old { self.list.Children()?.Remove(&r.visual)?; }
        if let Some((x, y)) = self.mouse { self.pointer(Pointer::Move(x, y))?; }
        Ok(())
    }

    fn row(&self, item: Listed, slot: usize, y: f32, first: bool) -> Result<Row> {
        let (c, look, t) = (&self.paint.c, self.look, &item.told);
        let since = if item.since.is_empty() { 0.0 } else { self.paint.measure(&item.since, Font::SMALL)?.ceil() + 1.0 };
        let right = if t.ask.is_some() { answers::WIDE + 4.0 } else if t.there { BUTTON + 4.0 } else { since };
        let wide = WIDE - 2.0 * IN - if right > 0.0 { right + 8.0 } else { 0.0 };
        // What has to be read can take several lines. Everything else is one line.
        let read = t.ask.is_some() || t.there;
        let all = if read || item.leads == Leads::Settings { self.paint.height(&t.line, Font::SMALL, wide)?.ceil() } else { Font::SMALL.line };
        let lines = (all / Font::SMALL.line).ceil().clamp(1.0, LINES) * Font::SMALL.line;
        let name = if t.name.is_empty() { 0.0 } else { 18.0 };
        let h = 7.0 + name + lines + 7.0;
        let (visual, plate) = (c.CreateContainerVisual()?, c.CreateSpriteVisual()?);
        visual.SetSize(v2(WIDE, h))?;
        visual.SetOffset(v3(0.0, y))?;
        let back = c.CreateContainerVisual()?;
        back.SetSize(v2(WIDE - 2.0 * PAD, h))?;
        back.SetOffset(v3(PAD, 0.0))?;
        rounded(c, &back, (WIDE - 2.0 * PAD, h), (look.radius - PAD).max(4.0))?;
        plate.SetSize(v2(WIDE, h))?;
        plate.SetBrush(&c.CreateColorBrushWithColor(look.hover)?)?;
        plate.SetOpacity(0.0)?;
        back.Children()?.InsertAtTop(&plate)?;
        visual.Children()?.InsertAtTop(&back)?;
        if name > 0.0 {
            let w = (self.paint.measure(&t.name, look.title)?.ceil() + 1.0).min(wide);
            self.text(&visual, &t.name, look.title, look.text, (IN, 7.0), (w, 18.0))?;
            let base = 7.0 + look.title.base() - Font::SMALL.base();
            if !t.note.is_empty() && wide - w > 40.0 { self.text(&visual, &t.note, Font::SMALL, look.quiet, (IN + w + 8.0, base), (wide - w - 8.0, 16.0))?; }
        }
        self.text(&visual, &t.line, Font::SMALL, if read { look.text } else { look.quiet }, (IN, 7.0 + name), (wide, lines))?;
        if since > 0.0 && !read { self.text(&visual, &item.since, Font::SMALL, look.quiet, (WIDE - IN - since + 1.0, 7.0 + name), (since, 16.0))?; }
        let answers = match t.ask {
            Some(ask) => {
                let mut a = Answers::new(self.paint.clone(), self.timers.from(ROWS + slot * answers::TIMERS), (h - BUTTON) / 2.0)?;
                a.set(Some(ask), &look, self.scale)?;
                a.set_cut(all > lines);
                a.place(WIDE - IN - answers::WIDE, true, Go::Jump)?;
                a.lock()?;
                visual.Children()?.InsertAtTop(a.visual())?;
                Some(a)
            }
            None => None,
        };
        let there = if t.there {
            let mut k = Keys::new(self.paint.clone())?;
            let key = Key { ink: answers::THERE, font: Font::new(Face::Icon, 12.0, 12.0, false), w: BUTTON, dress: Dress::Strong, on: true };
            k.set(&[key], Rack { top: (h - BUTTON) / 2.0, high: BUTTON, from: f32::MIN, gap: 0.0 }, &look, self.scale, true)?;
            k.place(WIDE - IN - BUTTON, Go::Jump)?;
            k.show(true, Go::Jump)?;
            visual.Children()?.InsertAtTop(&k.visual)?;
            Some(k)
        } else { None };
        if !first { visual.SetOpacity(0.0)?; self.paint.motion.spring(&visual, h!("Opacity"), 1.0, FX)?; }
        self.list.Children()?.InsertAtTop(&visual)?;
        Ok(Row { item, slot, y, h, visual, plate, answers, there })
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

    fn turn(&self) -> Result<()> {
        self.timers.set(TURN, TURN_MS);
        self.refresh.spin(0, TURN_MS as i64)
    }

    /// The row at this place, and the place counted from its corner.
    fn at(&self, x: f32, y: f32) -> Option<(usize, f32, f32)> {
        if y < self.from || y >= self.height() - PAD { return None }
        let y = y - self.from + self.scroll;
        self.rows.iter().position(|r| y >= r.y && y < r.y + r.h).map(|i| (i, x, y - self.rows[i].y))
    }

    fn hover(&mut self, hot: Option<usize>) -> Result<()> {
        let hot = hot.filter(|&i| self.rows[i].item.leads != Leads::Nowhere);
        if hot == self.hot { return Ok(()) }
        for (i, to, how) in [(self.hot, 0.0, FX), (hot, 1.0, FX_FAST)] { if let Some(r) = i.and_then(|i| self.rows.get(i)) { self.paint.motion.spring(&r.plate, h!("Opacity"), to, how)?; } }
        self.hot = hot;
        Ok(())
    }

    pub fn pointer(&mut self, p: Pointer) -> Result<Option<Act>> {
        let place = match p { Pointer::Move(x, y) | Pointer::Down(x, y) | Pointer::Up(x, y) => Some((x, y)), _ => None };
        self.mouse = place;
        let at = place.and_then(|(x, y)| self.at(x, y));
        for (i, r) in self.rows.iter_mut().enumerate() {
            if let Some(k) = &mut r.there { let hot = at.filter(|t| t.0 == i).and_then(|(_, x, y)| k.at(x, y)); k.hover(hot)?; }
            let Some(a) = &mut r.answers else { continue };
            let here = at.filter(|t| t.0 == i);
            let said = a.pointer(match (p, here) { (Pointer::Move(..), Some((_, x, y))) => Pointer::Move(x, y), (Pointer::Down(..), Some((_, x, y))) => Pointer::Down(x, y), (Pointer::Up(..), Some((_, x, y))) => Pointer::Up(x, y), _ => Pointer::Leave })?;
            if let Some((id, answer)) = said { return Ok(Some(Act::Answer(id, answer))) }
        }
        let on_button = at.is_some_and(|(i, x, y)| self.rows[i].answers.as_ref().is_some_and(|a| a.at(x, y)));
        let key = place.and_then(|(x, y)| self.refresh.at(x, y).filter(|_| y < 36.0));
        self.hover(at.map(|t| t.0))?;
        self.refresh.hover(key)?;
        match p {
            Pointer::Down(..) => { self.refresh.press(key)?; self.down = at.map(|t| t.0).filter(|_| !on_button); }
            Pointer::Up(..) => {
                let pressed = self.refresh.down().is_some() && key.is_some();
                self.refresh.press(None)?;
                if pressed { return Ok(Some(Act::Refresh)) }
                if let Some(i) = self.down.take().filter(|&d| !on_button && at.is_some_and(|t| t.0 == d)) {
                    return Ok(match self.rows[i].item.leads { Leads::Terminal(pid) => Some(Act::Open(pid)), Leads::Settings => Some(Act::Settings), Leads::Nowhere => None })
                }
            }
            Pointer::Leave => { self.down = None; self.refresh.press(None)?; }
            _ => {}
        }
        Ok(None)
    }

    /// Up (positive) or down.
    pub fn wheel(&mut self, steps: f32) -> Result<()> {
        let to = (self.scroll - steps * 48.0).clamp(0.0, (self.long - (self.height() - self.from - PAD)).max(0.0));
        if to == self.scroll { return Ok(()) }
        self.scroll = to;
        self.paint.motion.spring(&self.list, h!("Offset.Y"), -to, GLIDE)?;
        for r in &mut self.rows { if let Some(a) = &mut r.answers { a.lock()?; } }
        if let Some((x, y)) = self.mouse { self.pointer(Pointer::Move(x, y))?; }
        Ok(())
    }

    pub fn timer(&mut self, id: usize) -> Result<Option<Act>> {
        if id >= ROWS {
            let (slot, id) = ((id - ROWS) / answers::TIMERS, (id - ROWS) % answers::TIMERS);
            let Some(a) = self.rows.iter_mut().find(|r| r.slot == slot).and_then(|r| r.answers.as_mut()) else { return Ok(None) };
            return Ok(a.timer(id)?.map(|(id, a)| Act::Answer(id, a)))
        }
        self.timers.stop(id);
        if self.asking { self.turn()?; }
        Ok(None)
    }

    /// Made with these settings, so it still looks right.
    pub fn is_for(&self, s: &Settings, light: bool) -> bool { self.settings == *s && self.look.light == light }
}

impl Drop for Overview { fn drop(&mut self) { self.timers.stop(TURN); } }
