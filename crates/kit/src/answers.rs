//! The two buttons that answer a request of Claude: a check to allow it and a cross to deny it. They do not react
//! for a moment after a request arrives, dangerous ones have to be held, and each request is answered only once.
use journal::Result;
use crate::draw::Painter;
use crate::keys::{Dress, Key, Keys, Rack};
use crate::look::{Face, Font, Look};
use crate::spring::Go;
use crate::stack::Pointer;
use crate::timers::Timers;
use crate::words::Ask;
use claude::line::Answer;
use std::rc::Rc;
use windows::UI::Composition::ContainerVisual;

pub const SIDE: f32 = 28.0;
const GAP: f32 = 4.0;
/// Width of both buttons.
pub const WIDE: f32 = 2.0 * SIDE + GAP;
/// So that nobody clicks on something they have not seen yet.
const LOCKED_MS: u32 = 500;
const HOLD_MS: u32 = 600;

const CHECK: &str = "\u{E73E}";
const CROSS: &str = "\u{E711}";
/// A window with an arrow: to the terminal.
pub const THERE: &str = "\u{E8A7}";

const LOCK: usize = 0;
const HOLD: usize = 1;
pub const TIMERS: usize = 2;

pub struct Answers {
    keys: Keys,
    timers: Timers,
    /// Where the buttons begin, from the top of the card.
    top: f32,
    ask: Option<Ask>,
    /// Not all of the request can be read here.
    cut: bool,
    locked: bool,
    /// This one has been answered; Claude Code just does not know yet.
    answered: Option<u64>,
}

impl Answers {
    pub fn new(paint: Rc<Painter>, timers: Timers, top: f32) -> Result<Self> { Ok(Self { keys: Keys::new(paint)?, timers, top, ask: None, cut: false, locked: false, answered: None }) }

    pub fn visual(&self) -> &ContainerVisual { &self.keys.visual }

    /// Allow has to be held.
    fn hold(&self) -> bool { self.ask.is_some_and(|a| a.hold || self.cut) }

    pub fn set(&mut self, ask: Option<Ask>, look: &Look, scale: f32) -> Result<()> {
        let new = ask.map(|a| a.id) != self.ask.map(|a| a.id);
        if new { self.stop()?; self.cut = false; }
        self.ask = ask;
        let key = |ink: &'static str, dress| Key { ink: ink.into(), font: Font::new(Face::Icon, 12.0, 12.0, false), w: SIDE, dress, on: true };
        let all = ask.map(|a| [key(if a.whole { CHECK } else { THERE }, Dress::Strong), key(CROSS, Dress::Soft)]);
        self.keys.set(all.as_ref().map_or(&[], |a| a), Rack { top: self.top, high: SIDE, from: f32::MIN, gap: GAP }, look, scale, true)?;
        if new && ask.is_some() { self.lock()?; }
        Ok(())
    }

    /// Nobody can allow with one click what they cannot read completely.
    pub fn set_cut(&mut self, cut: bool) { self.cut = cut; }

    pub fn place(&mut self, x: f32, on: bool, how: Go) -> Result<()> { self.keys.place(x, how)?; self.keys.show(on, how) }

    /// Does not react for a moment.
    pub fn lock(&mut self) -> Result<()> {
        if self.ask.is_none() { return Ok(()) }
        self.locked = true;
        self.timers.set(LOCK, LOCKED_MS);
        self.keys.dim(true)
    }

    /// What the button under the mouse does.
    pub fn hint(&self) -> Option<&'static str> {
        let ask = self.ask?;
        Some(match self.keys.hot()? { 0 if !ask.whole => "answer in the terminal", 0 if self.hold() => "hold to allow", 0 => "allow", _ => "deny" })
    }

    pub fn at(&self, x: f32, y: f32) -> bool { self.keys.at(x, y).is_some() }

    pub fn leave(&mut self) -> Result<()> { self.stop()?; self.keys.hover(None) }

    fn stop(&mut self) -> Result<()> { self.timers.stop(HOLD); self.keys.hold(0, None)?; self.keys.press(None) }

    fn answer(&mut self, a: Answer) -> Result<Option<(u64, Answer)>> {
        let Some(ask) = self.ask.filter(|k| self.answered != Some(k.id)) else { return Ok(None) };
        self.answered = Some(ask.id);
        self.keys.dim(true)?;
        Ok(Some((ask.id, a)))
    }

    pub fn pointer(&mut self, p: Pointer) -> Result<Option<(u64, Answer)>> {
        let Some(ask) = self.ask else { return Ok(None) };
        match p {
            Pointer::Move(x, y) => {
                let hot = self.keys.at(x, y);
                self.keys.hover(hot)?;
                if self.keys.down().is_some() && hot != self.keys.down() { self.stop()?; }
            }
            Pointer::Down(x, y) => {
                let k = self.keys.at(x, y).filter(|_| !self.locked);
                self.keys.press(k)?;
                if k == Some(0) && ask.whole && self.hold() && self.answered != Some(ask.id) { self.keys.hold(0, Some(HOLD_MS as i64))?; self.timers.set(HOLD, HOLD_MS); }
            }
            Pointer::Up(x, y) => {
                let hit = self.keys.down().filter(|d| self.keys.at(x, y) == Some(*d));
                self.stop()?;
                match hit {
                    Some(0) if !ask.whole => return self.answer(Answer::Terminal),
                    // Let go too early.
                    Some(0) if self.hold() => {}
                    Some(0) => return self.answer(Answer::Allow),
                    Some(_) => return self.answer(Answer::Deny),
                    None => {}
                }
            }
            Pointer::Leave => self.leave()?,
            Pointer::Middle => {}
        }
        Ok(None)
    }

    pub fn timer(&mut self, id: usize) -> Result<Option<(u64, Answer)>> {
        self.timers.stop(id);
        match id {
            LOCK => { self.locked = false; if self.ask.map(|a| a.id) != self.answered { self.keys.dim(false)?; } }
            HOLD if self.keys.down() == Some(0) => return self.answer(Answer::Allow),
            _ => {}
        }
        Ok(None)
    }
}

impl Drop for Answers { fn drop(&mut self) { for id in 0..TIMERS { self.timers.stop(id); } } }
