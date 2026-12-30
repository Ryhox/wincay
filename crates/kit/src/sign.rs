//! The sign that a card behind has something to tell: beside the front card, or below it where there is no room, or
//! as the card behind. It only exists while there is something to tell.
use journal::Result;
use crate::disc::{self, Disc};
use crate::draw::Painter;
use crate::look::Look;
use crate::notes::{Note, Tells};
use crate::peek::{self, Peek};
use crate::place::Spot;
use crate::settings::Settings;
use crate::shell::{v2, whole};
use crate::spring::Go;
use crate::stripe::{self, Stripe, UP};
use crate::timers::Timers;
use crate::turn::Which;
use std::rc::Rc;
use windows::UI::Color;
use windows::UI::Composition::*;

/// The card whose lower end looks out from behind the front one: its colour there, how much narrower it is on each side,
/// and how far it reaches out.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Behind { pub who: Which, pub color: Color, pub inset: f32, pub out: f32 }

const STRIPE: usize = disc::TIMERS;
pub const TIMERS: usize = STRIPE + stripe::TIMERS;

pub struct Sign {
    paint: Rc<Painter>,
    timers: Timers,
    /// Lies behind the cards.
    pub visual: ContainerVisual,
    /// Lies above them.
    pub over: ContainerVisual,
    disc: Option<Disc>,
    stripe: Option<Stripe>,
    peek: Option<Peek>,
    notes: Vec<Note>,
    width: f32,
    /// How it was shown last. None: something about its look has changed.
    was: Option<(Spot, bool, f32)>,
}

impl Sign {
    pub fn new(paint: Rc<Painter>, timers: Timers) -> Result<Self> {
        let layer = || -> Result<_> { let v = paint.c.CreateContainerVisual()?; v.SetSize(v2(1.0, 1.0))?; Ok(v) };
        Ok(Self { visual: layer()?, over: layer()?, paint, timers, disc: None, stripe: None, peek: None, notes: vec![], width: 0.0, was: None })
    }

    /// The width of the front card.
    pub fn set_width(&mut self, w: f32, how: Go) -> Result<()> {
        self.width = w;
        if let Some(d) = &mut self.disc { d.set_width(w, how)?; }
        if let Some(s) = &mut self.stripe { s.set_width(w, how)?; }
        if let Some(p) = &mut self.peek { p.set_width(w, how)?; }
        Ok(())
    }

    /// The settings have changed, so it has to be looked at again.
    pub fn restyle(&mut self) { self.was = None; }

    pub fn notes(&self) -> &[Note] { &self.notes }

    pub fn behind(&self) -> Option<Behind> {
        let (note, (color, inset, out)) = (self.notes.first()?, self.peek.as_ref()?.first()?);
        Some(Behind { who: note.who, color, inset, out })
    }
    /// See `Peek::follow`.
    pub fn follow(&self, how: Option<(&CompositionPropertySet, &str)>) -> Result<()> { self.peek.as_ref().map_or(Ok(()), |p| p.follow(how)) }
    /// Something that is always as wide as the cards, also while their width changes.
    pub fn ruler(&self) -> Option<&ContainerVisual> { self.peek.as_ref().map(|p| &p.visual) }

    /// So far it reaches beyond the end of the card.
    pub fn reach(&self) -> f32 { if self.disc.as_ref().is_some_and(Disc::is_there) { disc::WIDE + disc::OVER } else { 0.0 } }
    /// So far the card has to go up for it.
    pub fn lift(&self, scale: f32) -> f32 { if self.notes.is_empty() { 0.0 } else if self.peek.is_some() { whole(peek::UP, scale) } else if self.stripe.is_some() { whole(UP, scale) } else { 0.0 } }

    /// Shows what the cards behind have to tell, the most important first. `corner` and `from`: of the front card, see `Disc`.
    pub fn show(&mut self, mut new: Vec<Note>, spot: Spot, (s, light, scale): (&Settings, bool, f32), corner: f32, from: impl FnOnce() -> Option<Color>) -> Result<()> {
        // The card behind only tells what has happened. What still runs would keep it there all the time.
        if spot == Spot::Behind { new.retain(|n| n.tells != Tells::Runs); }
        let is = Some((spot, light, scale));
        if new == self.notes && self.was == is { return Ok(()) }
        self.was = is;
        let lead = new.first().map(|n| n.who);
        let [there, below, behind] = [Spot::Beside, Spot::Below, Spot::Behind].map(|s| if s == spot { &new[..] } else { &[] });
        if let Some(look) = lead.filter(|_| spot == Spot::Beside).map(|w| Look::sign(w, s, light)) && self.disc.as_ref().is_none_or(|d| !d.is_for(&look, scale)) {
            // In other colours it is another one, which is simply there.
            let mut d = Disc::new(self.paint.clone(), self.timers, look, scale)?;
            d.set_width(self.width, Go::Jump)?;
            if let Some(old) = self.disc.take().filter(Disc::is_there) { d.replace(&old)?; }
            self.visual.Children()?.RemoveAll()?;
            self.over.Children()?.RemoveAll()?;
            self.visual.Children()?.InsertAtTop(&d.visual)?;
            self.over.Children()?.InsertAtTop(&d.over)?;
            self.disc = Some(d);
        }
        if let Some(d) = &mut self.disc { d.show(there, corner, from)?; }
        let look = Look::plain(&s.form, light);
        if !below.is_empty() && self.stripe.as_ref().is_none_or(|x| !x.is_for(&look, scale)) {
            let mut x = Stripe::new(self.paint.clone(), self.timers.from(STRIPE), look, scale)?;
            x.set_width(self.width, Go::Jump)?;
            if let Some(old) = &self.stripe { self.visual.Children()?.Remove(&old.visual)?; }
            self.visual.Children()?.InsertAtTop(&x.visual)?;
            self.stripe = Some(x);
        }
        if let Some(x) = &mut self.stripe { x.show(below)?; }
        if spot != Spot::Behind { if let Some(p) = self.peek.take() { self.visual.Children()?.Remove(&p.visual)?; } }
        else if self.peek.is_none() {
            let mut p = Peek::new(self.paint.clone())?;
            p.set_width(self.width, Go::Jump)?;
            self.visual.Children()?.InsertAtTop(&p.visual)?;
            self.peek = Some(p);
        }
        if let Some(p) = &mut self.peek { p.show(&behind.iter().map(|n| look.line(n.color)).collect::<Vec<_>>(), corner, scale)?; }
        self.notes = new;
        Ok(())
    }

    /// Whether the mouse is on it. y counts from the top of the card.
    pub fn has(&self, x: f32, y: f32) -> bool { self.disc.as_ref().is_some_and(|d| d.has(x)) || self.stripe.as_ref().is_some_and(|s| s.has(x, y)) || self.peek.as_ref().is_some_and(|p| p.has(x, y)) }

    pub fn hover(&mut self, on: bool) -> Result<()> { self.disc.as_mut().map_or(Ok(()), |d| d.hover(on)) }

    /// This card comes to the front, and its icon goes there.
    pub fn fly(&self, who: Which, mark: (&ContainerVisual, f32)) -> Result<()> { self.disc.as_ref().map_or(Ok(()), |d| d.fly(who, mark)) }

    pub fn timer(&mut self, id: usize) -> Result<()> {
        if id >= STRIPE {
            if let Some(s) = &mut self.stripe { s.timer(id - STRIPE)?; }
            if self.stripe.as_ref().is_some_and(|s| !s.is_there()) && self.notes.is_empty() { self.stripe.take().map_or(Ok(()), |s| self.visual.Children()?.Remove(&s.visual))?; }
            return Ok(())
        }
        self.disc.as_mut().map_or(Ok(()), |d| d.timer(id))
    }
}
