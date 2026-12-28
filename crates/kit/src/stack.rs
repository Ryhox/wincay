//! All cards that share one place on the taskbar. The stack decides which card is in front, moves them, and gives
//! all of them the same width, so they always have the same form. One number, the pull, drives the whole
//! movement: the front card follows it, and the one behind comes up as it leaves.
use crate::agent::{self, Agent};
use crate::draw::Painter;
use crate::look::{Look, solid};
use crate::media::Cmd;
use crate::player::{self, Player};
use crate::rim::Rim;
use crate::settings::Settings;
use crate::shell::{HEIGHT, v2, v3};
use crate::song::Song;
use crate::spring::*;
use crate::timers::Timers;
use crate::words::View;
use claude::line::Answer;
use std::rc::Rc;
use std::time::Instant;
use windows::UI::Composition::*;
use windows::core::*;

/// The mouse, in DIP from the top left corner of the card.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Pointer { Move(f32, f32), Down(f32, f32), Up(f32, f32), Middle, Leave }

/// What a card asks its program to do.
#[derive(Clone, Debug, PartialEq)]
pub enum Act {
    Music(Cmd),
    /// Bring the app the music comes from to the front.
    Source { app: String, title: String },
    Answer(u64, Answer),
    /// The user looks at the Claude card, so its numbers should not be old.
    Look,
    /// The user wants new numbers now.
    Refresh,
    /// Open the overview above the card, or close it.
    Overview,
    /// Open the settings on the page about Claude.
    Settings,
    /// Bring the window of this Claude Code process to the front.
    Open(u32),
    /// The user put this card in front.
    Chosen(Which),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Which { Music, Claude }
use Which::*;

impl Which { fn other(self) -> Self { if self == Music { Claude } else { Music } } }

/// How far a card moves until it is gone: its height and the space around it on the taskbar.
const TRAVEL: f32 = HEIGHT + 8.0;
/// The mouse has to move this far before a click becomes a pull.
const SLACK: f32 = 5.0;
/// Pulled this far, or this fast (DIP per second), a card is switched.
const ENOUGH: (f32, f32) = (12.0, 250.0);

const SETTLE: usize = 0;
const GONE: usize = 1;
const SWITCHED: usize = 2;
const BACK: usize = 3;
const PLAYER: usize = 4;
const AGENT: usize = PLAYER + player::TIMERS;
pub const TIMERS: usize = AGENT + agent::TIMERS;

/// A pull with the mouse: where it began, where it is, and its last speed.
struct Pull { from: f32, y: f32, at: Instant, speed: f32, moving: bool }

pub struct Stack {
    paint: Rc<Painter>,
    timers: Timers,
    settings: Settings,
    light: bool,
    scale: f32,
    pub visual: ContainerVisual,
    /// One place per card. The card inside knows nothing about being moved.
    seats: [ContainerVisual; 2],
    pulled: CompositionPropertySet,
    rim: Rim,
    music: Option<Player>,
    claude: Option<Agent>,
    /// Free width. 0: there is no place, or something covers it.
    room: f32,
    clock: Instant,
    width: Spring,
    /// How much room is needed right now, also while the cards are still shrinking or fading out.
    extent: f32,
    shown: bool,
    front: Which,
    /// What the user put in front. Only a waiting Claude overrules it.
    chosen: Which,
    /// The card in front is only arriving; the other one is still leaving.
    switching: bool,
    /// Claude has just been answered and stays for a moment, in case the next request follows.
    staying: bool,
    pull: Option<Pull>,
    /// The user has just pushed the Claude card aside. Until its next view arrives, it must not come back.
    pushed: bool,
}

impl Stack {
    pub fn new(paint: Rc<Painter>, timers: Timers, settings: &Settings, light: bool, scale: f32) -> Result<Self> {
        let c = paint.c.clone();
        let visual = c.CreateContainerVisual()?;
        visual.SetSize(v2(crate::shell::WIDEST, HEIGHT))?;
        visual.SetOpacity(0.0)?;
        let rim = Rim::new(paint.clone())?;
        visual.Children()?.InsertAtTop(&rim.visual)?;
        let seat = || -> Result<ContainerVisual> { let s = c.CreateContainerVisual()?; s.SetSize(v2(HEIGHT, HEIGHT))?; visual.Children()?.InsertAtTop(&s)?; Ok(s) };
        let pulled = c.CreatePropertySet()?;
        let mut s = Self {
            seats: [seat()?, seat()?], pulled, rim, music: None, claude: None, settings: settings.clone(), light, scale, visual, room: 0.0,
            clock: Instant::now(), width: Spring::rest(HEIGHT as f64), extent: 0.0, shown: false, front: Music, chosen: Music, switching: false, staying: false, pull: None, pushed: false, paint, timers,
        };
        s.seat()?;
        Ok(s)
    }

    /// The width that is needed right now. 0: nothing is visible.
    pub fn extent(&self) -> f32 { self.extent }
    /// The width the cards have, or are on their way to.
    pub fn wide(&self) -> f32 { self.width.target as f32 }

    pub fn front(&self) -> Which { self.front }

    /// Which cards are in this stack.
    pub fn set_cards(&mut self, music: bool, claude: bool) -> Result<()> {
        if music != self.music.is_some() {
            self.music = if music { Some(Player::new(self.paint.clone(), self.timers.from(PLAYER), &self.settings, self.light, self.scale)?) } else { None };
            self.take_seat(Music)?;
        }
        if claude != self.claude.is_some() {
            self.claude = if claude { Some(Agent::new(self.paint.clone(), self.timers.from(AGENT), &self.settings, self.light, self.scale)?) } else { None };
            self.take_seat(Claude)?;
        }
        self.settle()
    }

    fn take_seat(&self, w: Which) -> Result<()> {
        let seat = self.seats[w as usize].Children()?;
        seat.RemoveAll()?;
        match w { Music => self.music.as_ref().map(|p| seat.InsertAtTop(p.visual())), Claude => self.claude.as_ref().map(|a| seat.InsertAtTop(a.visual())) }.unwrap_or(Ok(()))
    }

    pub fn set_song(&mut self, song: Option<Song>) -> Result<()> {
        if let Some(p) = &mut self.music { p.set_song(song)?; }
        self.settle()
    }

    pub fn set_view(&mut self, v: View) -> Result<()> {
        self.pushed = false;
        if let Some(a) = &mut self.claude { a.set_view(v)?; }
        self.settle()
    }

    pub fn set_style(&mut self, s: &Settings, light: bool) -> Result<()> {
        (self.settings, self.light) = (s.clone(), light);
        if let Some(p) = &mut self.music { p.set_style(s, light)?; }
        if let Some(a) = &mut self.claude { a.set_style(s, light)?; }
        self.settle()
    }

    /// Another place: more or less room, or none at all. Everything the cards show just goes on.
    /// `soft`: they appear there softly instead of jumping.
    pub fn set_place(&mut self, room: f32, scale: f32, soft: bool) -> Result<()> {
        (self.room, self.scale) = (room, scale);
        if soft { self.leave()?; self.disappear()?; }
        if let Some(p) = &mut self.music { p.set_scale(scale)?; }
        if let Some(a) = &mut self.claude { a.set_scale(scale)?; }
        self.settle()
    }

    /// The width a card would like. 0: it has nothing to show.
    fn wants(&self, w: Which) -> f32 { match w { Music => self.music.as_ref().map_or(0.0, |p| p.wants(self.room)), Claude => self.claude.as_ref().map_or(0.0, |a| a.wants(self.room)) } }

    fn view(&self) -> Option<&View> { self.claude.as_ref().map(|a| a.view()) }

    /// Brings everything in line with what the cards have to show.
    fn settle(&mut self) -> Result<()> {
        if self.room == 0.0 {
            // Behind a full-screen app: gone at once, without a fade over somebody's game.
            self.leave()?;
            self.disappear()?;
            self.extent = 0.0;
            return Ok(())
        }
        if self.pull.as_ref().is_none_or(|p| !p.moving) { self.pick()?; }
        let to = self.wants(self.front);
        // Whichever card needs more decides for both, also while it is behind.
        if to > 0.0 { self.fit(to.max(self.wants(self.front.other())).max(self.settings.form.least.min(self.room)))?; }
        if (to > 0.0) != self.shown {
            self.shown = to > 0.0;
            if self.shown { self.timers.stop(GONE) } else { self.timers.set(GONE, 200) }
            self.paint.motion.spring(&self.visual, h!("Opacity"), self.shown as u8 as f32, if self.shown { FX } else { FX_FAST })?;
        }
        self.show_rim()
    }

    /// Which card belongs in front now.
    fn pick(&mut self) -> Result<()> {
        let called = !self.pushed && self.view().is_some_and(|v| v.front) && self.wants(Claude) > 0.0;
        let to = match self.chosen {
            _ if called => Claude,
            c if self.wants(c) > 0.0 => c,
            c if self.wants(c.other()) > 0.0 => c.other(),
            _ => return Ok(()),
        };
        if to == self.front { self.staying = false; self.timers.stop(BACK); return Ok(()) }
        // Nothing to look at yet, so nothing to move either.
        if !self.shown || self.wants(self.front) == 0.0 { self.front = to; return self.seat() }
        if to == Music { if !std::mem::replace(&mut self.staying, true) { self.timers.set(BACK, 1200); } return Ok(()) }
        self.switch(to, -1.0, 0.0, false)
    }

    /// Sends the front card away, up (-1) or down (1), and brings another one to the front. `push`: its speed, see there.
    fn switch(&mut self, to: Which, way: f32, push: f32, by_hand: bool) -> Result<()> {
        self.arrive()?;
        self.leave()?;
        if by_hand {
            (self.chosen, self.pushed) = (to, to == Music);
        }
        (self.front, self.switching, self.staying) = (to, true, false);
        if let (Claude, Some(a)) = (to, &mut self.claude) { a.lock()?; }
        self.paint.motion.spring_from(&self.pulled, h!("Y"), way * TRAVEL, GLIDE, 0, push)?;
        self.timers.set(SWITCHED, 450);
        Ok(())
    }

    /// The switch is over: the front card gets the seat that follows the pull.
    fn arrive(&mut self) -> Result<()> {
        if !std::mem::replace(&mut self.switching, false) { return Ok(()) }
        self.timers.stop(SWITCHED);
        self.seat()
    }

    fn seat(&mut self) -> Result<()> {
        // A new one every time. An animation leaves the old one at its last value, and setting it back to 0 does
        // nothing, because our side still thinks that it is 0.
        self.pulled = self.paint.c.CreatePropertySet()?;
        self.pulled.InsertScalar(h!("Y"), 0.0)?;
        let (front, behind) = (&self.seats[self.front as usize], &self.seats[self.front.other() as usize]);
        let rule = |on: &ContainerVisual, what: &HSTRING, rule: &str| -> Result<()> {
            let e = self.paint.c.CreateExpressionAnimationWithExpression(&HSTRING::from(rule.replace("away", &format!("Clamp(Abs(p.Y) / {TRAVEL:.1}, 0.0, 1.0)"))))?;
            e.SetReferenceParameter(h!("p"), &self.pulled)?;
            on.StartAnimation(what, &e)
        };
        for (s, y, seen, size) in [(front, "p.Y", "1.0 - away * away", "1.0"), (behind, "0.0", "away", "0.94 + 0.06 * away")] {
            rule(s, h!("Offset.Y"), y)?;
            rule(s, h!("Opacity"), seen)?;
            for axis in [h!("Scale.X"), h!("Scale.Y")] { rule(s, axis, size)?; }
        }
        let all = self.visual.Children()?;
        all.Remove(front)?;
        all.InsertAtTop(front)
    }

    fn fit(&mut self, to: f32) -> Result<()> {
        self.extent = self.extent.max(to);
        let how = if !self.shown { self.width = Spring::rest(to as f64); Go::Jump }
            else if to as f64 != self.width.target { 
                let now = self.clock.elapsed().as_secs_f64();
                let way = to - self.width.at(now).0 as f32;
                Go::Glide(push(self.width.retarget(now, to as f64, GLIDE) as f32, way))
            }
            else { Go::Glide(0.0) };
        if let Some(p) = &mut self.music { p.fit(to, how)?; }
        if let Some(a) = &mut self.claude { a.fit(to, how)?; }
        // They grow and shrink around their middle when one comes up behind the other.
        for s in &self.seats { s.SetCenterPoint(v3(to / 2.0, HEIGHT / 2.0))?; }
        self.rim.set_width(to, how)?;
        if self.extent != to { self.timers.set(SETTLE, 500); }
        Ok(())
    }

    fn show_rim(&mut self) -> Result<()> {
        let tells = self.view().and_then(|v| v.edge).filter(|_| self.front == Music && self.shown);
        let radius = Look::music(&self.settings, self.light).radius;
        self.rim.show(tells.map(|m| solid(self.settings.claude.edge.get(m))), radius, self.scale)
    }

    /// Invisible at once. The next update fades it in again if it should be seen.
    fn disappear(&mut self) -> Result<()> {
        self.arrive()?;
        self.shown = false;
        self.visual.StopAnimation(h!("Opacity"))?;
        self.visual.SetOpacity(0.0)
    }

    fn leave(&mut self) -> Result<()> {
        self.pull = None;
        if let Some(p) = &mut self.music { p.leave()?; }
        if let Some(a) = &mut self.claude { a.leave()?; }
        Ok(())
    }

    /// Puts a card in front as if the user had pulled it.
    pub fn choose(&mut self, to: Which) -> Result<()> {
        if self.front != to { self.switch(to, -1.0, 0.0, true)?; }
        self.settle()
    }

    /// Lifts the front card for a moment, to show that there is one behind it.
    pub fn nudge(&self) -> Result<()> {
        if self.switching || self.pull.is_some() || !self.several() { return Ok(()) }
        self.paint.motion.hop(&self.pulled, h!("Y"), -17.0, 0.45)
    }

    fn hand(&mut self, p: Pointer) -> Result<Option<Act>> {
        match self.front { Music => Ok(match &mut self.music { Some(c) => c.pointer(p)?, None => None }), Claude => match &mut self.claude { Some(a) => a.pointer(p), None => Ok(None) } }
    }

    /// There is another card with something to show.
    fn several(&self) -> bool { self.wants(self.front.other()) > 0.0 }

    /// The user is about to answer a request, so only a real device counts.
    pub fn asks(&self) -> bool { self.front == Claude && self.view().is_some_and(|v| v.ask.is_some()) }

    pub fn pointer(&mut self, p: Pointer) -> Result<Option<Act>> {
        match p {
            Pointer::Down(_, y) => { self.arrive()?; self.pull = Some(Pull { from: y, y, at: Instant::now(), speed: 0.0, moving: false }); }
            Pointer::Move(_, y) if self.several() => if let Some(pull) = &mut self.pull {
                if !pull.moving && (y - pull.from).abs() > SLACK {
                    pull.moving = true;
                    pull.from += SLACK * (y - pull.from).signum();
                    self.hand(Pointer::Leave)?;
                }
                let Some(pull) = self.pull.as_mut().filter(|p| p.moving) else { return self.hand(p) };
                let gone = pull.at.elapsed().as_secs_f32().max(0.001);
                // The mouse reports in small steps, so a single one says little about the speed.
                pull.speed = pull.speed * 0.6 + (y - pull.y) / gone * 0.4;
                (pull.y, pull.at) = (y, Instant::now());
                self.pulled.InsertScalar(h!("Y"), (y - pull.from).clamp(-TRAVEL, TRAVEL))?;
                return Ok(None)
            },
            Pointer::Up(..) => if let Some(pull) = self.pull.take().filter(|p| p.moving) {
                let (way, speed) = (pull.y - pull.from, if pull.at.elapsed().as_millis() < 80 { pull.speed } else { 0.0 });
                let at = way.clamp(-TRAVEL, TRAVEL);
                let go = way.abs() > ENOUGH.0 && way * speed >= 0.0 || speed.abs() > ENOUGH.1 && way * speed > 0.0;
                if go { self.switch(self.front.other(), way.signum(), push(speed, way.signum() * TRAVEL - at), true)?; } else { self.paint.motion.spring_from(&self.pulled, h!("Y"), 0.0, GLIDE, 0, push(speed, -at))?; }
                self.settle()?;
                return Ok(go.then_some(Act::Chosen(self.front)))
            },
            Pointer::Leave => {
                // Only if the pull was taken away from us; with the button down the mouse may be anywhere.
                if self.pull.take().is_some_and(|p| p.moving) { self.paint.motion.spring(&self.pulled, h!("Y"), 0.0, GLIDE)?; }
            }
            _ => {}
        }
        let act = self.hand(p)?;
        self.settle()?;
        Ok(act)
    }

    /// The mouse wheel, up (positive) or down.
    pub fn wheel(&mut self, steps: f32) -> Result<Option<Act>> {
        if self.switching || !self.several() || steps == 0.0 { return Ok(None) }
        self.switch(self.front.other(), if steps > 0.0 { -1.0 } else { 1.0 }, 0.0, true)?;
        self.settle()?;
        Ok(Some(Act::Chosen(self.front)))
    }

    /// One of our timers is due, counted from `Timers::first`.
    pub fn timer(&mut self, id: usize) -> Result<Option<Act>> {
        let act = match id {
            AGENT.. => match &mut self.claude { Some(a) => a.timer(id - AGENT)?, None => None },
            PLAYER.. => match &mut self.music { Some(p) => p.timer(id - PLAYER)?, None => None },
            _ => {
                self.timers.stop(id);
                match id {
                    SETTLE => if self.shown { self.extent = self.width.target as f32; },
                    GONE => if !self.shown { self.extent = 0.0; return Ok(None) },
                    SWITCHED => self.arrive()?,
                    BACK if self.staying => {
                        if self.front == Claude && self.wants(Music) > 0.0 { self.switch(Music, -1.0, 0.0, false)?; }
                        self.staying = false;
                    }
                    _ => {}
                }
                None
            }
        };
        self.settle()?;
        Ok(act)
    }
}

impl Drop for Stack { fn drop(&mut self) { for id in 0..PLAYER { self.timers.stop(id); } } }
