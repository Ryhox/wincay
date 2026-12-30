//! The window above the timer card. It starts a timer or a stopwatch, and shows the one that runs in large.
use journal::Result;
use crate::clock::{self, Clock, Cmd, MINUTE, Reading, State};
use crate::dial;
use crate::draw::Painter;
use crate::edit::Edit;
use crate::keys::{Dress, Key, Keys, Rack};
use crate::look::{Face, Font, Look};
use crate::meter::Gauge;
use crate::numbers::track;
use crate::panel::{IN, PAD, Panel, TITLE};
use crate::settings::Settings;
use crate::shell::{rounded, v2, v3};
use crate::spring::*;
use crate::stack::{Act, Pointer, Which};
use crate::timers::Timers;
use std::borrow::Cow;
use std::rc::Rc;
use windows::UI::Composition::*;

pub const WIDE: f32 = 300.0;
const INSIDE: f32 = WIDE - 2.0 * IN;
const DIGITS: Font = Font::new(Face::Display, 40.0, 48.0, true);
/// Height of a button and of the field.
const HIGH: f32 = 32.0;
const GAP: f32 = 8.0;
/// Width of the button behind the field.
const START: f32 = 64.0;
const BAR: f32 = 6.0;
/// Where the ready times and the field begin.
const READY: f32 = 44.0;
const FIELD: f32 = READY + HIGH + GAP;

const TICK: usize = 0;
/// The window has come up, so the field may be seen.
const UP: usize = 1;

/// A row of buttons, and what each of them does. None: it does nothing yet.
struct Row { keys: Keys, does: Vec<Option<Cmd>> }

pub struct Starter {
    paint: Rc<Painter>,
    timers: Timers,
    settings: Settings,
    look: Look,
    scale: f32,
    pub panel: Panel,
    body: ContainerVisual,
    /// Below the field: what it has understood.
    hint: ContainerVisual,
    digits: ContainerVisual,
    said: String,
    bar: Gauge,
    rows: Vec<Row>,
    edit: Option<Edit>,
    clock: Clock,
    reading: Reading,
    high: f32,
    /// The window is there and has the keyboard.
    here: bool,
}

impl Starter {
    pub fn new(paint: Rc<Painter>, timers: Timers, settings: &Settings, light: bool, scale: f32, clock: &Clock) -> Result<Self> {
        let c = paint.c.clone();
        let look = Look::above(Which::Timer, settings, light);
        let panel = Panel::new(paint.clone(), look, scale, WIDE)?;
        let body = c.CreateContainerVisual()?;
        panel.visual.Children()?.InsertAtTop(&body)?;
        let mut bar = Gauge::bar(paint.clone(), BAR)?;
        bar.set_wide(INSIDE)?;
        bar.color(look.line(settings.timer.color), track(&look))?;
        let mut s = Self {
            hint: c.CreateContainerVisual()?, digits: c.CreateContainerVisual()?, said: String::new(), bar, rows: vec![], edit: None, clock: clock.clone(), reading: clock.read(clock::now()), high: 0.0, here: false,
            paint, timers, settings: settings.clone(), look, scale, panel, body,
        };
        s.build()?;
        Ok(s)
    }

    pub fn height(&self) -> f32 { self.high }

    /// Made with these settings, so it still looks right.
    pub fn is_for(&self, s: &Settings, light: bool) -> bool { self.settings == *s && self.look.light == light }

    /// The window is up and has the keyboard, so somebody can type at once.
    pub fn arrive(&mut self) -> Result<()> {
        self.here = true;
        self.open_field()?;
        // Windows draws the field, so it cannot come up together with the rest.
        self.timers.set(UP, 240);
        Ok(())
    }

    /// The field has to go before the window fades out, and before it is destroyed.
    pub fn leave(&mut self) { self.here = false; self.edit = None; }

    pub fn set_clock(&mut self, c: &Clock) -> Result<()> { self.clock = c.clone(); self.read() }

    fn read(&mut self) -> Result<()> {
        let old = std::mem::replace(&mut self.reading, self.clock.read(clock::now()));
        let same = |r: &Reading| (r.state, r.stopwatch, r.name.clone(), r.end, r.total);
        if same(&old) != same(&self.reading) { return self.build() }
        self.count()
    }

    fn build(&mut self) -> Result<()> {
        self.body.Children()?.RemoveAll()?;
        self.rows.clear();
        self.said.clear();
        if self.reading.state == State::Idle { self.build_idle()?; if self.here { self.open_field()?; self.show_field(); } } else { self.edit = None; self.build_running()?; }
        self.panel.set_height(self.high)?;
        self.count()
    }

    fn word(&self, ink: impl Into<Cow<'static, str>>, w: f32, dress: Dress) -> Key { Key { ink: ink.into(), font: Font::SMALL, w, dress, on: true } }

    /// A row of buttons whose upper left corner is here.
    fn put(&mut self, (x, y): (f32, f32), all: Vec<(Key, Option<Cmd>)>) -> Result<()> {
        let mut k = Keys::new(self.paint.clone())?;
        let (keys, does): (Vec<_>, Vec<_>) = all.into_iter().unzip();
        k.set(&keys, Rack { top: y, high: HIGH, from: f32::MIN, gap: GAP }, &self.look, self.scale, true)?;
        k.place(x, Go::Jump)?;
        k.show(true, Go::Jump)?;
        self.body.Children()?.InsertAtTop(&k.visual)?;
        self.rows.push(Row { keys: k, does });
        Ok(())
    }

    fn build_idle(&mut self) -> Result<()> {
        self.panel.text(&self.body, "Timer", TITLE, self.look.text, (IN, 12.0), (120.0, TITLE.line))?;
        let w = self.paint.measure("Stopwatch", Font::SMALL)?.ceil() + 2.0 * PAD;
        self.put((WIDE - PAD - w, 6.0), vec![(self.word("Stopwatch", w, Dress::Bare), Some(Cmd::Stopwatch))])?;
        let third = (INSIDE - 2.0 * GAP) / 3.0;
        let ready = self.settings.timer.ready.0.map(|m| (self.word(format!("{m} min"), third, Dress::Soft), Some(Cmd::Start { ms: m as u64 * MINUTE, name: String::new() })));
        self.put((IN, READY), ready.into())?;
        let (c, wide) = (&self.paint.c, INSIDE - GAP - START);
        let (field, paper) = (c.CreateContainerVisual()?, c.CreateSpriteVisual()?);
        field.SetSize(v2(wide, HIGH))?;
        field.SetOffset(v3(IN, FIELD))?;
        rounded(c, &field, (wide, HIGH), self.look.inner_radius.min(HIGH / 2.0))?;
        paper.SetSize(v2(wide, HIGH))?;
        paper.SetBrush(&c.CreateColorBrushWithColor(self.look.field().1)?)?;
        field.Children()?.InsertAtTop(&paper)?;
        self.body.Children()?.InsertAtTop(&field)?;
        self.put((WIDE - IN - START, FIELD), vec![(self.word("Start", START, Dress::Soft), None)])?;
        self.hint.SetOffset(v3(IN, FIELD + HIGH + 6.0))?;
        self.body.Children()?.InsertAtTop(&self.hint)?;
        self.high = FIELD + HIGH + 6.0 + Font::SMALL.line + 12.0;
        self.understood("")
    }

    fn build_running(&mut self) -> Result<()> {
        let (r, look) = (self.reading.clone(), self.look);
        let name = if !r.name.is_empty() { &r.name } else if r.stopwatch { "Stopwatch" } else { "Timer" };
        self.panel.text(&self.body, name, TITLE, look.text, (IN, 12.0), (INSIDE, TITLE.line))?;
        self.digits.SetOffset(v3(IN, 34.0))?;
        self.body.Children()?.InsertAtTop(&self.digits)?;
        let below = match r.state { State::Over => "Time is up".into(), State::Paused => "Paused".into(), _ => dial::until(&r, clock::now()) };
        self.panel.text(&self.body, &below, Font::SMALL, look.quiet, (IN, 84.0), (INSIDE, Font::SMALL.line))?;
        let mut y = 112.0;
        if !r.stopwatch {
            self.bar.visual.SetOffset(v3(IN, y))?;
            self.body.Children()?.InsertAtTop(&self.bar.visual)?;
            y += BAR + 14.0;
        }
        let all: Vec<_> = match r.state {
            State::Over => vec![("+1 min", Cmd::More), ("Done", Cmd::Stop)],
            State::Paused if r.stopwatch => vec![("Go on", Cmd::Toggle), ("Stop", Cmd::Stop)],
            State::Paused => vec![("Go on", Cmd::Toggle), ("+1 min", Cmd::More), ("Stop", Cmd::Stop)],
            _ if r.stopwatch => vec![("Pause", Cmd::Toggle), ("Stop", Cmd::Stop)],
            _ => vec![("Pause", Cmd::Toggle), ("+1 min", Cmd::More), ("Stop", Cmd::Stop)],
        };
        let w = (INSIDE - (all.len() - 1) as f32 * GAP) / all.len() as f32;
        let keys = all.into_iter().map(|(t, c)| (self.word(t, w, if t == "Done" { Dress::Strong } else { Dress::Soft }), Some(c))).collect();
        self.put((IN, y), keys)?;
        self.high = y + HIGH + IN;
        Ok(())
    }

    /// Only what changes every second.
    fn count(&mut self) -> Result<()> {
        if self.reading.state != State::Idle {
            if self.said != self.reading.digits {
                self.said.clone_from(&self.reading.digits);
                let new = self.paint.label(&self.said, DIGITS, self.look.text, (INSIDE, DIGITS.line), self.scale)?;
                self.digits.Children()?.RemoveAll()?;
                self.digits.Children()?.InsertAtTop(&new)?;
            }
            self.bar.set(self.reading.share)?;
        }
        match self.reading.next { Some(ms) => self.timers.set(TICK, ms as u32), None => self.timers.stop(TICK) }
        Ok(())
    }

    fn open_field(&mut self) -> Result<()> {
        if self.reading.state != State::Idle || self.edit.is_some() { return Ok(()) }
        self.edit = Some(Edit::open(self.timers.window, (IN, FIELD, INSIDE - GAP - START, HIGH), self.scale, self.look.field(), "", "Time and name")?);
        Ok(())
    }

    fn show_field(&self) { if let Some(e) = &self.edit { e.show(); } }

    /// Somebody typed: says what it means, and whether it can be started.
    pub fn typed(&mut self) -> Result<()> { let Some(text) = self.edit.as_ref().map(Edit::text) else { return Ok(()) }; self.understood(&text) }

    #[cfg(feature = "probe")]
    pub fn type_in(&mut self, text: &str) -> Result<()> {
        if let Some(e) = &self.edit { unsafe { windows::Win32::UI::WindowsAndMessaging::SetWindowTextW(e.hwnd, &windows::core::HSTRING::from(text))?; } }
        self.typed()
    }

    fn understood(&mut self, text: &str) -> Result<()> {
        let time = clock::typed(text);
        let says = match &time {
            Some((ms, name)) if name.is_empty() => clock::spoken(*ms),
            Some((ms, name)) => format!("{}, {name}", clock::spoken(*ms)),
            None if text.trim().is_empty() => "For example 1:30 Tea or 45 min".into(),
            None => "Write a time, like 10 or 1:30".into(),
        };
        self.hint.Children()?.RemoveAll()?;
        self.panel.text(&self.hint, &says, Font::SMALL, if time.is_some() { self.look.text } else { self.look.quiet }, (0.0, 0.0), (INSIDE, Font::SMALL.line))?;
        let key = self.word("Start", START, if time.is_some() { Dress::Strong } else { Dress::Soft });
        let Some(row) = self.rows.last_mut() else { return Ok(()) };
        row.does = vec![time.map(|(ms, name)| Cmd::Start { ms, name })];
        row.keys.set(&[Key { on: row.does[0].is_some(), ..key }], Rack { top: FIELD, high: HIGH, from: f32::MIN, gap: GAP }, &self.look, self.scale, false)
    }

    /// Enter starts what has been typed.
    pub fn enter(&self) -> Option<Act> { if self.edit.is_some() { self.rows.last()?.does.first()?.clone().map(Act::Timer) } else { None } }

    pub fn pointer(&mut self, p: Pointer) -> Result<Option<Act>> {
        let place = match p { Pointer::Move(x, y) | Pointer::Down(x, y) | Pointer::Up(x, y) => Some((x, y)), _ => None };
        for r in &mut self.rows {
            let at = place.and_then(|(x, y)| r.keys.at(x, y).filter(|_| r.keys.level(y)));
            r.keys.hover(at.filter(|i| r.does[*i].is_some()))?;
            match p {
                Pointer::Down(..) => r.keys.press(at)?,
                Pointer::Up(..) => {
                    let down = r.keys.down();
                    r.keys.press(None)?;
                    if let Some(c) = at.filter(|_| down == at).and_then(|i| r.does[i].clone()) { return Ok(Some(Act::Timer(c))) }
                }
                _ => if r.keys.down() != at { r.keys.press(None)?; },
            }
        }
        Ok(None)
    }

    pub fn timer(&mut self, id: usize) -> Result<()> {
        self.timers.stop(id);
        if id == TICK { self.read() } else { self.show_field(); Ok(()) }
    }
}

impl Drop for Starter { fn drop(&mut self) { for id in [TICK, UP] { self.timers.stop(id); } } }
