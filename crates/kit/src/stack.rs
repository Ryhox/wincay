//! All cards that share one place on the taskbar. The stack moves them and gives all of them the same width, so
//! they always have the same form. Which one is in front is decided in turn.rs. One number, the pull, drives the
//! whole movement: the front card follows it, and the one behind comes up as it leaves.
use journal::Result;
use crate::agent::{self, Agent};
use crate::clock::{self, Clock, Cmd as Count, State};
use crate::courier::{self, Courier};
use crate::dial::{self, Dial};
use crate::disc;
use crate::downloads::{self, File, Shown};
use crate::draw::Painter;
use crate::exchange;
use crate::glance::Glance;
use crate::list::{Art, Item};
use crate::look::{Look, solid};
use crate::media::Cmd;
use crate::parcel::{self, Parcel};
use crate::notes::{self, Ink, Note, Tells};
use crate::peek::INSET;
use crate::place::{self, EDGE, Spot};
use crate::player::{self, Player};
use crate::pull::{APART, End, Pull, TRAVEL, Way};
use crate::settings::{Background, Moment, Settings, Show};
use crate::shell::{HEIGHT, rounded, v2, v3};
use crate::rise::Rise;
use crate::sign::{self, Behind, Sign};
use crate::slot::Slot;
use crate::song::Song;
use crate::spring::*;
use crate::timers::Timers;
use crate::turn::Turn;
pub use crate::turn::Which;
use crate::words::View;
use claude::line::Answer;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Instant;
use windows::UI::Color;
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
    /// The user looks at this card, so its numbers should not be old, and its news is none any more.
    Look(Which),
    /// The user wants new numbers now.
    Refresh,
    Timer(Count),
    File(downloads::Cmd),
    /// The same for files that go to a phone or come from one, and everything about phones.
    Phone(exchange::Cmd),
    /// The user takes these files from this card into the hand. Where they were: left, top, width and height, counted like the mouse.
    Lift(Which, Vec<PathBuf>, [f32; 4]),
    /// Open the window that belongs to this card, above it, or close it.
    Above(Which),
    /// Open the settings on the page about Claude.
    Settings,
    /// Bring the window of this Claude Code process to the front.
    Open(u32),
    /// The user put this card in front.
    Chosen(Which),
    /// Several cards have something to say. Ask which one the user wants to see.
    Pick,
    /// That one. It has to come to the front.
    Fetch(Which),
}

use Which::*;

/// Milliseconds until a card is gone upwards or downwards, and to the side.
const SWITCH: u32 = 450;
const WIPE: u32 = 330;
/// To the right a card fades before it reaches the icons of the taskbar, but not on a shorter way than this.
const FADE: f32 = 24.0;
/// Held still for so long, a file comes off its card. As long as on phones, and longer than a click.
const HOLDS: u32 = 300;

fn axis(way: Way) -> &'static HSTRING { if way == Way::Switch { h!("Y") } else { h!("X") } }

const SETTLE: usize = 0;
const GONE: usize = 1;
const SWITCHED: usize = 2;
/// Another card may belong in front now.
const TURN: usize = 3;
/// The card has flown away, so its program can be told.
const OWED: usize = 4;
/// The ring of a timer that runs behind the front card.
const RING: usize = 5;
const HOLD: usize = 6;
/// The user has seen what is on the card.
const SEEN: usize = 7;
const SIGN: usize = 8;
const PLAYER: usize = SIGN + sign::TIMERS;
const AGENT: usize = PLAYER + player::TIMERS;
const DIAL: usize = AGENT + agent::TIMERS;
const PARCEL: usize = DIAL + dial::TIMERS;
const COURIER: usize = PARCEL + parcel::TIMERS;
pub const TIMERS: usize = COURIER + courier::TIMERS;

/// What the stack needs from every card.
trait Part {
    fn visual(&self) -> &ContainerVisual;
    /// Whether anybody can see it. If not, nothing in it moves.
    fn set_seen(&mut self, on: bool) -> Result<()>;
    /// The icon at the left end and its size, if the sign can stand for this card.
    fn mark(&self) -> Option<(&ContainerVisual, f32)>;
    fn wants(&self, room: f32) -> f32;
    fn fit(&mut self, width: f32, how: Go) -> Result<()>;
    fn set_scale(&mut self, scale: f32) -> Result<()>;
    fn set_style(&mut self, s: &Settings, light: bool) -> Result<()>;
    fn leave(&mut self) -> Result<()>;
    fn pointer(&mut self, p: Pointer) -> Result<Option<Act>>;
    fn timer(&mut self, id: usize) -> Result<Option<Act>>;
}

macro_rules! parts { ($($card:ty),+) => { $(impl Part for $card {
    fn visual(&self) -> &ContainerVisual { <$card>::visual(self) }
    fn set_seen(&mut self, on: bool) -> Result<()> { <$card>::set_seen(self, on) }
    fn mark(&self) -> Option<(&ContainerVisual, f32)> { <$card>::mark(self) }
    fn wants(&self, room: f32) -> f32 { <$card>::wants(self, room) }
    fn fit(&mut self, width: f32, how: Go) -> Result<()> { <$card>::fit(self, width, how) }
    fn set_scale(&mut self, scale: f32) -> Result<()> { <$card>::set_scale(self, scale) }
    fn set_style(&mut self, s: &Settings, light: bool) -> Result<()> { <$card>::set_style(self, s, light) }
    fn leave(&mut self) -> Result<()> { <$card>::leave(self) }
    fn pointer(&mut self, p: Pointer) -> Result<Option<Act>> { <$card>::pointer(self, p) }
    fn timer(&mut self, id: usize) -> Result<Option<Act>> { <$card>::timer(self, id) }
})+ } }
parts!(Player, Agent, Dial, Parcel, Courier);

pub struct Stack {
    paint: Rc<Painter>,
    timers: Timers,
    settings: Settings,
    light: bool,
    scale: f32,
    pub visual: ContainerVisual,
    /// All cards and the sign. They go up a little when it is below the card.
    body: ContainerVisual,
    /// The seats, in the order in which they lie on each other.
    cards: ContainerVisual,
    up: f32,
    /// One place per card. The card inside knows nothing about being moved.
    seats: [ContainerVisual; Which::ALL.len()],
    pose: Pose,
    /// The colour of its news lies on the card behind until that has come forward.
    veil: Option<SpriteVisual>,
    /// The user has just switched away from this one, although it still has something to say.
    aside: Option<Which>,
    /// The front card is being wiped away, or could be. The next one lies below it and is uncovered.
    wipes: bool,
    next: Option<Which>,
    /// Wiped away just now, and its program does not know yet. It is told once the card is out of sight, because
    /// otherwise the card would change while it flies.
    swept: Option<Which>,
    owed: Option<Act>,
    /// The user does not want to see the timer.
    hidden: bool,
    /// No card can be wiped away, because this is only a preview.
    pub fixed: bool,
    pulled: CompositionPropertySet,
    sign: Sign,
    /// The mouse went down on it.
    pressed: bool,
    /// It goes to the end of the card, and its place there is kept free.
    spot: Spot,
    music: Option<Player>,
    claude: Option<Agent>,
    timer: Option<Dial>,
    downloads: Option<Parcel>,
    phone: Option<Courier>,
    /// A download is finished that the user has not seen.
    fresh: bool,
    /// The widest a card may be. 0: there is no place, or something covers it.
    room: f32,
    /// The widest the settings allow.
    most: f32,
    /// The free part of the taskbar.
    slot: Slot,
    /// Where the cards begin, in DIP from the left end of the taskbar.
    x: f32,
    clock: Instant,
    width: Spring,
    /// From where to where something may be seen, also while the cards still move or fade out. None: nothing is visible.
    span: Option<(f32, f32)>,
    shown: bool,
    front: Which,
    turn: Turn,
    glance: Glance,
    /// The card that it is about.
    glanced: Which,
    /// The newest file on each card that the user has had in front of them.
    known: [u64; Which::ALL.len()],
    /// On the main monitor music may come back by itself. Everywhere else every choice stays.
    main: bool,
    /// When the timer for the turn is due.
    again: Option<u64>,
    /// The card in front is only arriving; the other one is still leaving.
    switching: bool,
    pull: Option<Pull>,
    /// On its way back after a pull that was not enough.
    back: Option<(Way, Spring)>,
}

/// What the rules for the movement of the cards depend on.
#[derive(Clone, Copy, Default, PartialEq)]
struct Pose {
    /// The cards that come when the front one goes up or down.
    sides: [Option<Which>; 2],
    behind: Option<Behind>,
    /// Nothing can be seen through the front card.
    solid: bool,
    wide: f32,
}

impl Stack {
    pub fn new(paint: Rc<Painter>, timers: Timers, settings: &Settings, light: bool, scale: f32) -> Result<Self> {
        let c = paint.c.clone();
        let visual = c.CreateContainerVisual()?;
        visual.SetSize(v2(crate::shell::WIDEST, HEIGHT))?;
        visual.SetOpacity(0.0)?;
        let body = c.CreateContainerVisual()?;
        visual.Children()?.InsertAtTop(&body)?;
        let (sign, cards) = (Sign::new(paint.clone(), timers.from(SIGN))?, c.CreateContainerVisual()?);
        for v in [&sign.visual, &cards, &sign.over] { body.Children()?.InsertAtTop(v)?; }
        let seat = || -> Result<ContainerVisual> { let s = c.CreateContainerVisual()?; s.SetSize(v2(HEIGHT, HEIGHT))?; cards.Children()?.InsertAtTop(&s)?; Ok(s) };
        let pulled = c.CreatePropertySet()?;
        let mut s = Self {
            seats: [seat()?, seat()?, seat()?, seat()?, seat()?], pose: Pose::default(), veil: None, aside: None, wipes: false, next: None, swept: None, owed: None, hidden: false, fixed: false, pulled, sign, pressed: false, spot: Spot::Beside, body, cards, up: 0.0, music: None, claude: None, timer: None, downloads: None, phone: None, fresh: false, settings: settings.clone(), light, scale, visual, room: 0.0, most: 0.0, slot: Slot::NONE, x: 0.0,
            clock: Instant::now(), width: Spring::rest(HEIGHT as f64), span: None, shown: false, front: Music, turn: Turn::new(settings.form.stays), glance: Glance::default(), glanced: Downloads, known: Default::default(), main: true, again: None, switching: false, pull: None, back: None, paint, timers,
        };
        s.seat()?;
        Ok(s)
    }

    /// The part of the taskbar that is needed right now, in DIP from its left end. None: nothing is visible.
    pub fn span(&self) -> Option<(f32, f32)> { self.span }
    /// Where the front card begins.
    pub fn x(&self) -> f32 { self.x }
    /// The width the cards have, or are on their way to.
    pub fn wide(&self) -> f32 { self.width.target as f32 }

    pub fn front(&self) -> Which { self.front }
    /// The card that is in front whenever nothing else comes up for a moment.
    pub fn chosen(&self) -> Which { self.turn.chosen() }

    /// The stack is about to come to another monitor. `chosen`: what the user had in front there before.
    pub fn set_monitor(&mut self, main: bool, chosen: Option<Which>) {
        self.main = main;
        self.turn.set_stays(self.stays());
        if let Some(w) = chosen { self.turn.remember(w, self.now()); }
    }

    fn stays(&self) -> bool { self.settings.form.stays || !self.main }

    /// Milliseconds since the stack was made.
    fn now(&self) -> u64 { self.clock.elapsed().as_millis() as u64 }
    fn seconds(&self) -> f64 { self.clock.elapsed().as_secs_f64() }

    fn card(&self, w: Which) -> Option<&dyn Part> {
        match w { Music => self.music.as_ref().map(|c| c as _), Claude => self.claude.as_ref().map(|c| c as _), Timer => self.timer.as_ref().map(|c| c as _), Downloads => self.downloads.as_ref().map(|c| c as _), Phone => self.phone.as_ref().map(|c| c as _) }
    }

    fn card_mut(&mut self, w: Which) -> Option<&mut dyn Part> {
        match w { Music => self.music.as_mut().map(|c| c as _), Claude => self.claude.as_mut().map(|c| c as _), Timer => self.timer.as_mut().map(|c| c as _), Downloads => self.downloads.as_mut().map(|c| c as _), Phone => self.phone.as_mut().map(|c| c as _) }
    }

    /// Does the same with every card that is there.
    fn all(&mut self, act: impl Fn(&mut dyn Part) -> Result<()>) -> Result<()> { Which::ALL.into_iter().try_for_each(|w| self.card_mut(w).map_or(Ok(()), &act)) }

    /// Which cards are in this stack.
    pub fn set_cards(&mut self, on: &[Which]) -> Result<()> {
        let [music, claude, timer, downloads, phone] = Which::ALL.map(|w| on.contains(&w));
        if music != self.music.is_some() {
            self.music = if music { Some(Player::new(self.paint.clone(), self.timers.from(PLAYER), &self.settings, self.light, self.scale)?) } else { None };
            self.take_seat(Music)?;
        }
        if claude != self.claude.is_some() {
            self.claude = if claude { Some(Agent::new(self.paint.clone(), self.timers.from(AGENT), &self.settings, self.light, self.scale)?) } else { None };
            self.listen(&View::default());
            self.take_seat(Claude)?;
        }
        if timer != self.timer.is_some() {
            self.timer = if timer { Some(Dial::new(self.paint.clone(), self.timers.from(DIAL), &self.settings, self.light, self.scale)?) } else { None };
            self.count();
            self.take_seat(Timer)?;
        }
        if downloads != self.downloads.is_some() {
            self.downloads = if downloads { Some(Parcel::new(self.paint.clone(), self.timers.from(PARCEL), &self.settings, self.light, self.scale)?) } else { None };
            self.fresh = false;
            self.take_seat(Downloads)?;
        }
        if phone != self.phone.is_some() {
            self.phone = if phone { Some(Courier::new(self.paint.clone(), self.timers.from(COURIER), &self.settings, self.light, self.scale)?) } else { None };
            self.ring_up();
            self.take_seat(Phone)?;
        }
        self.settle()
    }

    fn take_seat(&self, w: Which) -> Result<()> {
        let seat = self.seats[w as usize].Children()?;
        seat.RemoveAll()?;
        self.card(w).map_or(Ok(()), |c| Ok(seat.InsertAtTop(c.visual())?))
    }

    pub fn set_song(&mut self, song: Option<Song>) -> Result<()> {
        let now = self.now();
        if let Some(p) = &mut self.music && p.set_song(song)? { self.turn.turns(now); }
        self.settle()
    }

    /// Whether Claude needs the user, has news or works.
    fn listen(&mut self, v: &View) {
        let now = self.now();
        self.turn.calls(Claude, v.front.is_some(), now);
        self.turn.runs(Claude, v.busy, now);
        if let Some(at) = v.brief { self.turn.news(Claude, at, now); }
    }

    pub fn set_view(&mut self, v: View) -> Result<()> {
        self.listen(&v);
        if let Some(a) = &mut self.claude { a.set_view(v)?; }
        self.settle()
    }

    /// `at`: the time at which it stands still, for pictures. None: it goes on.
    pub fn set_clock(&mut self, c: &Clock, at: Option<u64>) -> Result<()> {
        if let Some(d) = &mut self.timer { d.set_clock(c, at)?; }
        self.hidden = c.is_hidden(at.unwrap_or_else(clock::now));
        self.is_told(Timer);
        self.count();
        self.settle()
    }

    pub fn set_downloads(&mut self, s: &Shown) -> Result<()> {
        let Some(p) = &mut self.downloads else { return Ok(()) };
        p.set_shown(s)?;
        self.is_told(Downloads);
        let (now, when) = (self.now(), self.settings.downloads.when);
        self.fresh = s.fresh && when != Show::Behind;
        self.turn.runs(Downloads, s.loads.runs(), now);
        if let Some(at) = s.begun { self.turn.begins(Downloads, at, now); }
        match (s.news, when) { (Some(at), Show::Front) => self.turn.came(Downloads, at, now), (Some(at), Show::Brief) => self.turn.news(Downloads, at, now), _ => {} }
        self.settle()
    }

    pub fn set_phone(&mut self, s: &exchange::Shown) -> Result<()> {
        let Some(p) = &mut self.phone else { return Ok(()) };
        p.set_shown(s)?;
        self.is_told(Phone);
        self.ring_up();
        self.settle()
    }

    /// Whether files are being held over the cards, and what the phones want.
    fn ring_up(&mut self) {
        let (now, none) = (self.now(), exchange::Shown::default());
        let s = self.phone.as_ref().map_or(&none, |p| p.shown());
        let (over, empty, runs, news, begun) = (s.over.is_some(), s.is_empty(), s.moves.is_some(), s.news, s.begun);
        self.turn.over(Phone, over, now);
        self.turn.spare(Phone, empty, now);
        self.turn.runs(Phone, runs, now);
        if let Some(at) = begun { self.turn.begins(Phone, at, now); }
        if let Some(at) = news { self.turn.came(Phone, at, now); }
    }

    /// The user has dropped files here.
    pub fn given(&mut self) -> Result<()> { self.turn.given(Phone, self.now()); self.settle() }

    /// The program of this card has just said what there is to show. That counts again once it knows that it was wiped away.
    fn is_told(&mut self, w: Which) { if self.owed.is_none() { self.swept.take_if(|s| *s == w); } }

    /// Whether a timer counts, or is over.
    fn count(&mut self) {
        let (now, state) = (self.now(), self.timer.as_ref().map_or(State::Idle, |d| d.state()));
        self.turn.runs(Timer, state == State::Runs, now);
        self.turn.calls(Timer, state == State::Over, now);
        self.turn.spare(Timer, state == State::Idle, now);
    }

    pub fn set_style(&mut self, s: &Settings, light: bool) -> Result<()> {
        (self.settings, self.light) = (s.clone(), light);
        self.turn.set_stays(self.stays());
        self.all(|c| c.set_style(s, light))?;
        self.sign.restyle();
        self.make_room();
        self.settle()
    }

    /// Another place: more or less room, or none at all. Everything the cards show just goes on. `most`: the widest a card
    /// may be there. `soft`: they appear there softly instead of jumping.
    pub fn set_place(&mut self, slot: Slot, most: f32, scale: f32, soft: bool) -> Result<()> {
        // On the other side of the icons they appear softly as well, instead of sliding over them.
        let across = slot.to <= self.x || slot.from >= self.x + self.wide();
        (self.most, self.slot, self.scale) = (most, slot, scale);
        self.make_room();
        if soft || across { self.leave()?; self.disappear()?; }
        self.all(|c| c.set_scale(scale))?;
        self.settle()
    }

    /// Keeps the place beside the card free, so that no card has to get smaller when the sign comes.
    fn make_room(&mut self) {
        let (room, spot) = place::with_sign(self.slot.room(), self.settings.form.sign, &self.settings.music);
        (self.room, self.spot) = (room.min(self.most), spot);
    }

    /// The width a card would like. 0: it has nothing to show.
    fn wants(&self, w: Which) -> f32 {
        if self.swept == Some(w) || w == Timer && self.hidden { return 0.0 }
        // Without a timer the card only offers to start one, and the window above does that as well.
        if w == Timer && !self.settings.timer.always && self.timer.as_ref().is_some_and(|d| d.state() == State::Idle) { return 0.0 }
        self.card(w).map_or(0.0, |c| c.wants(self.room))
    }

    /// The card that comes when the front one goes up (-1) or down (1). One that needs the user is always the next.
    fn beside(&self, way: f32) -> Option<Which> {
        let (all, at) = (Which::ALL, self.front as usize);
        let others = (1..all.len()).map(|n| all[(at + if way < 0.0 { n } else { all.len() - n }) % all.len()]).filter(|w| self.wants(*w) > 0.0);
        // And the one that can be seen behind the front card really is the next one.
        let behind = self.sign.behind().map(|b| b.who).filter(|w| self.aside != Some(*w));
        others.clone().find(|w| self.turn.is_calling(*w)).or(others.clone().find(|w| behind == Some(*w))).or(others.clone().next())
    }

    fn view(&self) -> Option<&View> { self.claude.as_ref().map(|a| a.view()) }

    /// Brings everything in line with what the cards have to show.
    fn settle(&mut self) -> Result<()> {
        if self.room == 0.0 {
            // Behind a full-screen app: gone at once, without a fade over somebody's game.
            self.leave()?;
            self.disappear()?;
            self.span = None;
            return self.wake()
        }
        // Until it is over nothing else moves, and nothing gets wider or narrower.
        if self.wipes && (self.switching || self.pulling()) { self.wake()?; return self.show_sign() }
        if !self.pulling() { self.pick()?; }
        let to = self.wants(self.front);
        // Whichever card needs more decides for both, also while it is behind.
        if to > 0.0 { self.fit(Which::ALL.into_iter().fold(self.settings.form.least.min(self.room), |most, w| most.max(self.wants(w))))?; }
        if (to > 0.0) != self.shown {
            self.shown = to > 0.0;
            if self.shown { self.timers.stop(GONE) } else { self.timers.set(GONE, 200) }
            self.paint.motion.spring(&self.visual, h!("Opacity"), self.shown as u8 as f32, if self.shown { FX } else { FX_FAST })?;
        }
        self.wake()?;
        self.show_sign()?;
        if !self.switching && self.pull.is_none() { self.arrange([self.beside(-1.0), self.beside(1.0)])?; }
        Ok(())
    }

    /// Lets the cards know which of them come when the front one goes up or down.
    fn arrange(&mut self, sides: [Option<Which>; 2]) -> Result<()> {
        let pose = Pose { sides, behind: self.sign.behind(), solid: self.end_color().is_some(), wide: self.wide() };
        if pose == self.pose { return Ok(()) }
        self.pose = pose;
        self.assign()
    }

    fn pulling(&self) -> bool { self.pull.as_ref().is_some_and(|p| p.way().is_some()) }

    /// Only what can be seen counts and scrolls.
    fn wake(&mut self) -> Result<()> {
        for w in Which::ALL {
            let seen = self.shown && (self.front == w || self.switching || self.pull.is_some());
            self.card_mut(w).map_or(Ok(()), |c| c.set_seen(seen))?;
        }
        Ok(())
    }

    /// Brings the card to the front that belongs there now.
    fn pick(&mut self) -> Result<()> {
        let now = self.now();
        for w in Which::ALL { self.turn.there(w, self.wants(w) > 0.0); }
        self.turn.runs(Music, self.music.as_ref().is_some_and(|p| p.playing()), now);
        let (to, again) = self.turn.pick(self.front, now);
        if again != self.again {
            self.again = again;
            // A little later than asked for, because Windows' timers may be early.
            match again { Some(at) => self.timers.set(TURN, (at - now) as u32 + 20), None => self.timers.stop(TURN) }
        }
        if to == self.front { return Ok(()) }
        // Nothing to look at yet, so nothing to move either.
        if !self.shown || self.wants(self.front) == 0.0 { self.front = to; return self.seat() }
        self.switch(to, -1.0, 0.0)
    }

    /// Puts another card in front, because the user moved it there.
    fn take(&mut self, to: Which, way: f32, push: f32) -> Result<()> {
        self.aside = Some(self.front);
        self.glances(|g, _| g.leave());
        self.knows(self.front, self.newest(self.front));
        self.turn.choose(to, self.now());
        self.switch(to, way, push)
    }

    /// Sends the front card away, up (-1) or down (1), and brings another one to the front. `push`: its speed, see there.
    fn switch(&mut self, to: Which, way: f32, push: f32) -> Result<()> {
        self.arrive()?;
        self.leave()?;
        self.arrange([Some(to); 2])?;
        self.sign.follow(None)?;
        // From here on only its width may still change.
        self.wipes = false;
        (self.front, self.switching) = (to, true);
        self.lock(to)?;
        self.paint.motion.spring_from(&self.pulled, h!("Y"), way * TRAVEL, GLIDE, 0, push)?;
        self.timers.set(SWITCHED, SWITCH);
        Ok(())
    }

    /// So that nobody presses a button on a card that has only just come.
    fn lock(&mut self, w: Which) -> Result<()> {
        match w { Claude => self.claude.as_mut().map_or(Ok(()), |a| a.lock()), _ => Ok(()) }
    }

    /// The card that would be in front without the one that is there now.
    fn after(&self) -> Option<Which> {
        let mut t = self.turn.clone();
        for w in Which::ALL { t.there(w, w != self.front && self.wants(w) > 0.0); }
        Some(t.pick(self.front, self.now()).0).filter(|w| *w != self.front)
    }

    /// Wipes the front card away, to the left (-1) or right (1).
    fn sweep(&mut self, way: f32, at: f32, speed: f32) -> Result<()> {
        let gone = self.front;
        self.owed = Some(match gone { Timer => Act::Timer(Count::Hide), Phone => Act::Phone(exchange::Cmd::Hide), _ => Act::File(downloads::Cmd::Hide) });
        (self.swept, self.switching) = (Some(gone), true);
        self.sign.follow(None)?;
        if let Some(to) = self.next { self.front = to; }
        self.lock(self.front)?;
        let to = way * Way::Aside.far(self.wide());
        self.paint.motion.spring_from(&self.pulled, axis(Way::Aside), to, GLIDE, 0, push(speed, to - at))?;
        self.timers.set(SWITCHED, WIPE);
        self.timers.set(OWED, WIPE);
        Ok(())
    }

    /// The switch is over: the front card gets the seat that follows the pull.
    fn arrive(&mut self) -> Result<()> {
        if !std::mem::replace(&mut self.switching, false) { return Ok(()) }
        self.timers.stop(SWITCHED);
        self.seat()?;
        // There was no other card, so nothing is left to be seen.
        if self.swept == Some(self.front) { self.vanish()?; self.timers.set(GONE, 1); }
        Ok(())
    }

    fn seat(&mut self) -> Result<()> {
        // A new one every time. An animation leaves the old one at its last value, and setting it back to 0 does
        // nothing, because our side still thinks that it is 0.
        self.pulled = self.paint.c.CreatePropertySet()?;
        for way in [Way::Switch, Way::Aside] { self.pulled.InsertScalar(axis(way), 0.0)?; }
        (self.wipes, self.next, self.back) = (false, None, None);
        self.sign.follow(None)?;
        self.pose = Pose::default();
        self.arrange([self.beside(-1.0), self.beside(1.0)])?;
        let (all, front) = (self.cards.Children()?, &self.seats[self.front as usize]);
        all.Remove(front)?;
        Ok(all.InsertAtTop(front)?)
    }

    /// Tells every seat how it follows the pull.
    fn assign(&mut self) -> Result<()> {
        if let Some(v) = self.veil.take() { v.Parent()?.Children()?.Remove(&v)?; }
        let rule = |on: &CompositionObject, what: &HSTRING, rule: &str| -> Result<()> {
            let e = self.paint.c.CreateExpressionAnimationWithExpression(&HSTRING::from(rule.replace("away", &format!("Clamp(Abs(p.Y) / {TRAVEL:.1}, 0.0, 1.0)"))))?;
            e.SetReferenceParameter(h!("p"), &self.pulled)?;
            Ok(on.StartAnimation(what, &e)?)
        };
        let wide = self.wide();
        // At the edge of the screen it simply leaves. Everywhere else there are the icons, so it has to fade before it gets there.
        let fade = |to: &str, free: f32| format!(" * (1.0 - Square(Clamp({to}p.X / {:.1}, 0.0, 1.0)))", free.clamp(FADE, wide.max(FADE)));
        let mut fades = String::new();
        if self.wipes { fades += &fade("", self.slot.to - self.x - wide); }
        if self.wipes && !self.slot.open { fades += &fade("-", self.x - self.slot.from); }
        // They come from behind only where they also lie there.
        let ruler = self.sign.ruler().filter(|_| self.spot == Spot::Behind);
        let radius = Look::music(&self.settings, self.light).radius;
        let mut veil = None;
        for w in Which::ALL {
            let [up, down] = self.pose.sides.map(|s| s == Some(w));
            let front = w == self.front;
            let come = match (up, down) { (true, true) => "away", (true, false) => "(p.Y < 0.0 ? away : 0.0)", (false, true) => "(p.Y > 0.0 ? away : 0.0)", _ => "0.0" };
            let (seat, s) = (&self.seats[w as usize], &self.seats[w as usize].cast()?);
            for (axis, at) in [(h!("Offset.X"), "p.X"), (h!("Offset.Y"), "p.Y")] { rule(s, axis, if front { at } else { "0.0" })?; }
            if self.next == Some(w) {
                // It lies still, and only the part the front card has left can be seen. So their texts never lie on each other.
                let hole = rounded(&self.paint.c, seat, (0.0, HEIGHT), radius)?.cast()?;
                rule(&hole, h!("Offset.X"), &format!("p.X < 0.0 ? Max({wide:.1} + p.X + {APART:.1}, 0.0) : 0.0"))?;
                rule(&hole, h!("Size.X"), &format!("Clamp(Abs(p.X) - {APART:.1}, 0.0, {wide:.1})"))?;
                rule(s, h!("Opacity"), &format!("Clamp((Abs(p.X) - {APART:.1}) / {FADE:.1}, 0.0, 1.0)"))?;
            } else if let Some(ruler) = ruler.filter(|_| !front && (up || down)) {
                let end = self.pose.behind.filter(|b| b.who == w);
                let rise = Rise::new(wide, INSET[0], end.map_or(0.0, |b| b.out), if self.pose.solid { 2.0 * radius } else { 0.0 });
                let hole = rounded(&self.paint.c, seat, (0.0, HEIGHT), radius)?.cast::<CompositionObject>()?;
                let width = self.paint.c.CreateExpressionAnimationWithExpression(h!("cards.Size.X"))?;
                width.SetReferenceParameter(h!("cards"), ruler)?;
                hole.StartAnimation(h!("Size.X"), &width)?;
                let (from, high) = rise.hole();
                for (on, what, how) in [(&hole, h!("Offset.Y"), from), (&hole, h!("Size.Y"), high), (s, h!("Offset.Y"), rise.low()), (s, h!("Scale.X"), rise.size()), (s, h!("Scale.Y"), rise.size())] { rule(on, what, &how)?; }
                // Without a pull its end is only a picture, see `Peek`.
                rule(s, h!("Opacity"), &format!("(p.Y < -0.01 ? {:.1} : (p.Y > 0.01 ? {:.1} : 0.0))", up as u8 as f32, down as u8 as f32))?;
                if let Some(b) = end {
                    let v = self.paint.c.CreateSpriteVisual()?;
                    v.SetSize(v2(crate::shell::WIDEST, HEIGHT))?;
                    v.SetBrush(&self.paint.c.CreateColorBrushWithColor(b.color)?)?;
                    rule(&v.cast()?, h!("Opacity"), "Clamp(1.0 - 1.6 * away, 0.0, 1.0)")?;
                    seat.Children()?.InsertAtTop(&v)?;
                    veil = Some(v);
                }
                continue
            } else {
                seat.SetClip(None)?;
                // A card that lies behind would shine through, so the front one fades only once it is almost gone.
                let far = if ruler.is_some() { "Square(Square(Square(away)))" } else { "away * away" };
                rule(s, h!("Opacity"), &if front { format!("(1.0 - {far}){fades}") } else { come.into() })?;
            }
            for axis in [h!("Scale.X"), h!("Scale.Y")] { rule(s, axis, if front || self.next == Some(w) { "1.0" } else { "0.94 + 0.06 * away" })?; }
        }
        self.veil = veil;
        Ok(())
    }

    fn fit(&mut self, to: f32) -> Result<()> {
        let how = if !self.shown { self.width = Spring::rest(to as f64); Go::Jump }
            else if to as f64 != self.width.target { 
                let now = self.clock.elapsed().as_secs_f64();
                let way = to - self.width.at(now).0 as f32;
                Go::Glide(push(self.width.retarget(now, to as f64, GLIDE) as f32, way))
            }
            else { Go::Glide(0.0) };
        self.all(|c| c.fit(to, how))?;
        // They grow and shrink around their middle when one comes up behind the other.
        for s in &self.seats { s.SetCenterPoint(v3(to / 2.0, HEIGHT / 2.0))?; }
        self.sign.set_width(to, how)?;
        // On whole pixels, so that text stays sharp. It moves the way the width changes, so the end that rests stays where it is.
        let x = (self.slot.x(to, if self.spot == Spot::Beside { disc::WIDE } else { 0.0 }) * self.scale).floor() / self.scale;
        if x != self.x || how == Go::Jump { self.x = x; self.paint.motion.go(&self.visual, h!("Offset.X"), x, GLIDE, how)?; }
        self.cover();
        Ok(())
    }

    /// Where the cards and the sign are, or are on their way to.
    fn place(&self) -> (f32, f32) { (self.x, self.x + self.wide() + self.sign.reach()) }

    /// Keeps the room they still move through, and gives it back a little later.
    fn cover(&mut self) {
        let is = self.place();
        let all = self.span.map_or(is, |was| (was.0.min(is.0), was.1.max(is.1)));
        self.span = Some(all);
        if all != is { self.timers.set(SETTLE, 500); }
    }

    /// What the cards behind the front one have to tell.
    pub fn notes(&self) -> Vec<Note> {
        let s = &self.settings;
        let mut all = vec![];
        // Also while the mouse keeps a card from coming to the front.
        if let Some(v) = self.view().filter(|_| self.front != Claude) && let Some(m) = v.front.filter(|_| self.turn.is_calling(Claude)).or(v.edge) {
            let color = s.claude.edge.get(m);
            let tells = if m.waits() { Tells::Calls } else if m.lasts() { Tells::Runs } else { Tells::News };
            let used = || v.session.max(v.week).map(|n| n as f32 / 100.0);
            let (ink, tint) = if m.waits() { (Ink::Glyph(agent::icon(m)), color) } else { (Ink::Logo, s.claude.color) };
            all.push(Note { who: Claude, tells, share: if m == Moment::Tight { used() } else { None }, good: matches!(m, Moment::Finished | Moment::Reset), color, ink, tint });
        }
        if let Some(d) = self.timer.as_ref().filter(|_| self.front != Timer && !self.hidden) {
            let color = s.timer.color;
            let note = |tells, share, glyph| Note { who: Timer, tells, share, good: tells == Tells::Calls, color, ink: Ink::Glyph(glyph), tint: color };
            if self.turn.is_calling(Timer) { all.push(note(Tells::Calls, None, dial::BELL)); } else if let Some((share, _)) = d.passed() { all.push(note(Tells::Runs, Some(share), dial::WATCH)); }
        }
        if let Some(d) = self.downloads.as_ref().map(|p| p.shown()).filter(|_| self.front != Downloads && s.downloads.when != Show::Behind && self.wants(Downloads) > 0.0) {
            let color = s.downloads.color;
            let ink = |p: Option<&std::sync::Arc<crate::song::Picture>>| p.map_or(Ink::Glyph(parcel::PAGE), |p| Ink::Picture(p.clone()));
            let load = d.loads.all.iter().find_map(|l| l.share().map(|share| (l, share)));
            if let Some(f) = d.first.as_ref().filter(|_| self.fresh && !self.is_known(Downloads)) { all.push(Note { who: Downloads, tells: Tells::News, share: None, good: true, color, ink: ink(f.photo.as_ref().or(f.icon.as_ref())), tint: color }); }
            else if let Some((l, share)) = load { all.push(Note { who: Downloads, tells: Tells::Runs, share: Some(share), good: false, color, ink: ink(l.icon.as_ref()), tint: color }); }
        }
        if let Some(c) = self.phone.as_ref().map(|c| c.shown()).filter(|_| self.front != Phone && self.wants(Phone) > 0.0) {
            let color = s.phone.color;
            let glyph = || Ink::Glyph(courier::PHONE);
            let note = |tells, share, ink| Note { who: Phone, tells, share, good: tells == Tells::News, color, ink, tint: color };
            if self.turn.is_calling(Phone) { all.push(note(Tells::Calls, None, glyph())); }
            else if let Some(m) = &c.moves { all.push(note(Tells::Runs, Some(m.share), glyph())); }
            else if c.fresh && !self.is_known(Phone) { all.push(note(Tells::News, None, c.files.first().and_then(|f| f.photo.as_ref().or(f.icon.as_ref())).map_or_else(glyph, |p| Ink::Picture(p.clone())))); }
        }
        notes::sorted(all)
    }

    /// The same in words, for the list of all of them.
    pub fn told(&self) -> Vec<Item> {
        self.sign.notes().iter().map(|n| {
            let (title, does) = match n.who {
                Claude => ("Claude".into(), self.view().and_then(|v| v.front.filter(|_| n.tells == Tells::Calls).or(v.edge)).map_or("", says).into()),
                Timer => self.timer.as_ref().map(|d| d.says()).unwrap_or_default(),
                Downloads => self.downloads.as_ref().map(|p| p.shown()).map(|s| match n.share {
                    Some(share) => (s.loads.all.iter().find(|l| l.share().is_some()).map(|l| l.title()).unwrap_or_default(), format!("{:.0}%", share * 100.0)),
                    None => (s.first.as_ref().map(|f| f.name.clone()).unwrap_or_default(), "Finished".into()),
                }).unwrap_or_default(),
                Phone => self.phone.as_ref().map(|c| courier::says(c.shown())).unwrap_or_default(),
                Music => Default::default(),
            };
            Item { id: n.who as u64, art: Art::Ink(n.ink.clone(), n.tint), title, does }
        }).collect()
    }

    fn show_sign(&mut self) -> Result<()> {
        let new = if self.shown { self.notes() } else { vec![] };
        match self.timer.as_ref().and_then(|d| d.passed()).and_then(|p| p.1).filter(|_| new.iter().any(|n| n.who == Timer && n.tells == Tells::Runs)) { Some(ms) => self.timers.set(RING, ms), None => self.timers.stop(RING) }
        let from = if new.is_empty() == self.sign.notes().is_empty() { None } else { self.end_color() };
        // It has something new to say, so it is the next one again.
        let is_new = |w| new.iter().any(|n| n.who == w) && self.sign.notes().iter().all(|n| n.who != w);
        if !self.switching && self.aside.is_some_and(is_new) { self.aside = None; }
        self.sign.show(new, self.spot, (&self.settings, self.light, self.scale), Look::music(&self.settings, self.light).radius, || from)?;
        if self.shown { self.cover(); }
        let up = self.sign.lift(self.scale);
        if std::mem::replace(&mut self.up, up) != up { self.paint.motion.go(&self.body, h!("Offset.Y"), -up, GLIDE, if self.spot == Spot::Behind && !self.switching { Go::Jump } else { Go::Glide(0.0) })?; }
        Ok(())
    }

    /// The colour of the front card at the end where the drop comes out of it.
    fn end_color(&self) -> Option<Color> {
        if self.front == Music { return self.music.as_ref().and_then(|p| p.end_color()) }
        let look = Look::of(self.front, &self.settings, self.light);
        (look.background == Background::Own).then(|| solid(look.color))
    }

    /// Invisible at once. The next update fades it in again if it should be seen.
    fn disappear(&mut self) -> Result<()> {
        self.arrive()?;
        self.vanish()
    }

    fn vanish(&mut self) -> Result<()> {
        self.shown = false;
        self.visual.StopAnimation(h!("Opacity"))?;
        Ok(self.visual.SetOpacity(0.0)?)
    }

    fn leave(&mut self) -> Result<()> {
        self.pull = None;
        self.all(|c| c.leave())
    }

    /// Puts a card in front as if the user had pulled it.
    pub fn choose(&mut self, to: Which) -> Result<()> {
        if self.front != to { self.take(to, -1.0, 0.0)?; }
        self.settle()
    }

    /// The finished download on the front card, if the user can take it off.
    fn file(&self) -> Option<&File> { self.downloads.as_ref().filter(|_| self.front == Downloads && !self.fixed).and_then(|p| p.file()) }

    /// What the user can take off the front card by holding it: the finished download, or everything on the phone card.
    fn loose(&self) -> Vec<PathBuf> {
        if let Some(f) = self.file() { return vec![f.path.clone()] }
        self.phone.as_ref().filter(|p| self.front == Phone && !self.fixed && p.is_loose()).map_or(vec![], |p| p.shown().files.iter().map(|f| f.path.clone()).collect())
    }

    /// The newest file on this card, if it is there for the user.
    fn newest(&self, w: Which) -> Option<u64> {
        match w {
            Downloads => self.downloads.as_ref()?.shown().first.as_ref().map(|f| f.at),
            Phone => { let c = self.phone.as_ref()?.shown(); c.files.iter().map(|f| f.at).max().filter(|_| matches!(c.lies, exchange::Lies::From(_))) }
            _ => None,
        }
    }

    fn knows(&mut self, w: Which, at: Option<u64>) { let k = &mut self.known[w as usize]; *k = (*k).max(at.unwrap_or(0)); }

    /// The user has seen everything on this card, so it is no news any more.
    pub fn is_known(&self, w: Which) -> bool { self.newest(w).is_some_and(|at| at <= self.known[w as usize]) }

    /// Which news lies on the front card.
    fn passing(&self) -> Option<u64> {
        let on = match self.front { Downloads => self.file().is_some(), Phone => !self.fixed && self.phone.as_ref().is_some_and(|c| c.is_loose()), _ => false };
        self.newest(self.front).filter(|_| on)
    }

    /// Whether it goes by itself once it has been seen.
    fn goes(&self, w: Which) -> bool { if w == Phone { self.settings.phone.seen } else { self.settings.downloads.seen } }

    /// Tells what the mouse does, and counts down to when the card may go.
    fn glances(&mut self, tell: impl FnOnce(&mut Glance, u64)) {
        let (was, now) = (self.glance.due(), self.now());
        // What has been seen of another card is none of this one's business.
        if self.glanced != self.front && self.passing().is_some() { (self.glance, self.glanced) = (Glance::default(), self.front); }
        tell(&mut self.glance, now);
        self.knows(self.glanced, self.glance.seen());
        match self.glance.due() {
            due if due == was => {}
            Some(at) => self.timers.set(SEEN, at.saturating_sub(now) as u32),
            None => self.timers.stop(SEEN),
        }
    }

    /// The user has put this card back. It lies in front again at once, as if it had never been away.
    pub fn put_back(&mut self, w: Which) -> Result<()> {
        self.arrive()?;
        self.turn.choose(w, self.now());
        self.front = w;
        self.seat()?;
        self.settle()
    }

    /// Forgets everything that has happened, so that the preview can play the same news again.
    pub fn forget(&mut self) { self.turn = Turn::new(self.stays()); }

    /// Something that belongs to the front card is open above it. Until it is closed no card moves by itself.
    pub fn hold(&mut self, on: bool) -> Result<()> {
        let now = self.now();
        self.turn.hold(on, now);
        self.glances(|g, now| g.hold(on, now));
        self.settle()
    }

    /// Lifts the front card for a moment, to show that there is one behind it.
    pub fn nudge(&self) -> Result<()> {
        if self.switching || self.pull.is_some() || !self.several() { return Ok(()) }
        self.give_way()?;
        self.paint.motion.hop(&self.pulled, h!("Y"), -17.0, 0.45)
    }

    fn hand(&mut self, p: Pointer) -> Result<Option<Act>> {
        // The strip between the card and the edge of the screen belongs to the card.
        let on = |x: f32| if (-EDGE..0.0).contains(&x) { 0.0 } else { x };
        let p = match p { Pointer::Move(x, y) => Pointer::Move(on(x), y), Pointer::Down(x, y) => Pointer::Down(on(x), y), Pointer::Up(x, y) => Pointer::Up(on(x), y), other => other };
        self.card_mut(self.front).map_or(Ok(None), |c| c.pointer(p))
    }

    /// There is another card with something to show.
    fn several(&self) -> bool { self.beside(-1.0).is_some() }

    /// The user is about to answer a request, so only a real device counts.
    pub fn asks(&self) -> bool { self.front == Claude && self.view().is_some_and(|v| v.ask.is_some()) }

    /// The phone card always stays, only its files can be wiped away.
    fn can_go(&self) -> bool { self.front.can_go() && !self.fixed && (self.front != Phone || self.phone.as_ref().is_some_and(|c| !c.shown().is_empty())) }

    /// Whether the mouse has moved so far with the button down that this is a pull.
    fn begin(&mut self, x: f32, y: f32) -> Result<()> {
        let (switches, goes, wide, now) = (self.several(), self.can_go(), self.wide(), self.seconds());
        let Some(pull) = &mut self.pull else { return Ok(()) };
        let Some(way) = pull.begin((x, y), |w| if w == Way::Switch { switches } else { goes }, wide, self.back, now) else { return Ok(()) };
        self.timers.stop(HOLD);
        self.pulled.StopAnimation(axis(way))?;
        self.back.take_if(|b| b.0 == way);
        let (goes, next) = if way == Way::Aside && goes { (true, self.after()) } else { (false, None) };
        if (self.wipes, self.next) != (goes, next) { (self.wipes, self.next) = (goes, next); self.assign()?; }
        self.hand(Pointer::Leave)?;
        self.give_way()?;
        if way == Way::Aside {
            let far = if goes { wide } else { way.give() };
            self.span = Some(((self.x - far).max(self.slot.from), (self.x + wide + far).min(self.slot.to)));
        }
        self.wake()
    }

    pub fn pointer(&mut self, p: Pointer) -> Result<Option<Act>> {
        let (now, up) = (self.now(), self.up);
        let p = match p { Pointer::Move(x, y) => Pointer::Move(x, y + up), Pointer::Down(x, y) => Pointer::Down(x, y + up), Pointer::Up(x, y) => Pointer::Up(x, y + up), other => other };
        let (what, used) = (self.passing(), matches!(p, Pointer::Down(..)));
        if p == Pointer::Leave { self.turn.mouse_off(now); self.glances(Glance::mouse_off); } else { self.turn.mouse_on(now); self.glances(|g, now| g.mouse_on(what, used, now)); }
        if matches!(p, Pointer::Up(..) | Pointer::Leave) { self.timers.stop(HOLD); }
        if let Some(act) = self.on_sign(p)? { return Ok(act) }
        match p {
            Pointer::Down(x, y) => {
                self.arrive()?;
                self.pull = Some(Pull::new((x, y)));
                if !self.loose().is_empty() { self.timers.set(HOLD, HOLDS); }
            }
            Pointer::Move(x, y) => {
                self.begin(x, y)?;
                let now = self.seconds();
                if let Some((way, at)) = self.pull.as_mut().and_then(|p| p.follow((x, y), now)) { self.pulled.InsertScalar(axis(way), at)?; return Ok(None) }
            }
            Pointer::Up(..) => if let Some(end) = self.pull.take().and_then(|p| p.end(self.seconds())) {
                let act = match (end.way, end.goes, self.beside(end.at)) {
                    (Way::Aside, Some(way), _) => { self.sweep(way, end.at, end.speed)?; None }
                    (Way::Switch, Some(way), Some(w)) => { self.take(w, way, push(end.speed, way * TRAVEL - end.at))?; Some(Act::Chosen(w)) }
                    _ => { self.give_back(end)?; None }
                };
                self.settle()?;
                return Ok(act)
            },
            // Only if the pull was taken away from us; with the button down the mouse may be anywhere.
            Pointer::Leave => if let Some(end) = self.pull.take().and_then(|p| p.end(self.seconds())) { self.give_back(End { speed: 0.0, ..end })?; },
            _ => {}
        }
        let act = self.hand(p)?;
        self.settle()?;
        Ok(act)
    }

    /// The mouse on the sign is none of the card's business. Some: it is done with that.
    fn on_sign(&mut self, p: Pointer) -> Result<Option<Option<Act>>> {
        let on = match p { Pointer::Move(x, y) | Pointer::Down(x, y) | Pointer::Up(x, y) => self.sign.has(x, y), _ => false } && !self.pulling();
        self.sign.hover(on)?;
        let was = match p { Pointer::Up(..) | Pointer::Leave => std::mem::take(&mut self.pressed), _ => self.pressed };
        if !on { return Ok(was.then_some(None)) }
        match p {
            Pointer::Down(..) => self.pressed = true,
            Pointer::Move(..) => { self.hand(Pointer::Leave)?; }
            Pointer::Up(..) if was => return match self.sign.notes() {
                [] => Ok(Some(None)),
                [one] => {
                    let w = one.who;
                    self.fetch(w)?;
                    let what = self.passing();
                    self.glances(|g, now| g.mouse_on(what, true, now));
                    Ok(Some(Some(Act::Chosen(w))))
                }
                _ => Ok(Some(Some(Act::Pick))),
            },
            _ => {}
        }
        Ok(Some(None))
    }

    /// Brings the card the sign speaks of to the front.
    pub fn fetch(&mut self, w: Which) -> Result<()> {
        if let Some(mark) = self.card(w).and_then(|c| c.mark()) { self.sign.fly(w, mark)?; }
        self.choose(w)
    }

    /// The end that looks out from behind goes as soon as its card can be seen itself.
    fn give_way(&self) -> Result<()> {
        let Some(who) = self.pose.behind.map(|b| b.who) else { return Ok(()) };
        let stays = self.pose.sides.map(|s| if s == Some(who) { "0.0" } else { "1.0" });
        // Downwards the front card itself lies over it before that.
        let aside = if self.next == Some(who) { format!(" * (1.0 - Clamp((Abs(p.X) - {APART:.1}) / {FADE:.1}, 0.0, 1.0))") } else { String::new() };
        self.sign.follow(Some((&self.pulled, &format!("(p.Y < -0.01 ? {} : (p.Y > {:.1} ? {} : 1.0)){aside}", stays[0], APART, stays[1]))))
    }

    /// The card comes back to its place.
    fn give_back(&mut self, End { way, at, speed, .. }: End) -> Result<()> {
        self.back = Some((way, Spring::moving(self.seconds(), at, speed, 0.0, GLIDE)));
        // Back to the size of the card.
        self.timers.set(SETTLE, 500);
        self.paint.motion.spring_from(&self.pulled, axis(way), 0.0, GLIDE, 0, push(speed, -at))
    }

    /// The mouse wheel, up (positive) or down.
    pub fn wheel(&mut self, steps: f32) -> Result<Option<Act>> {
        let way = if steps > 0.0 { -1.0 } else { 1.0 };
        let Some(to) = self.beside(way).filter(|_| !self.switching && steps != 0.0) else { return Ok(None) };
        self.take(to, way, 0.0)?;
        let what = self.passing();
        self.glances(|g, now| g.mouse_on(what, false, now));
        self.settle()?;
        Ok(Some(Act::Chosen(to)))
    }

    /// One of our timers is due, counted from `Timers::first`.
    pub fn timer(&mut self, id: usize) -> Result<Option<Act>> {
        let act = match id {
            SIGN..PLAYER => { self.sign.timer(id - SIGN)?; None }
            PLAYER.. => {
                let (w, first) = [(Phone, COURIER), (Downloads, PARCEL), (Timer, DIAL), (Claude, AGENT), (Music, PLAYER)].into_iter().find(|(_, first)| id >= *first).unwrap_or((Music, PLAYER));
                self.card_mut(w).map_or(Ok(None), |c| c.timer(id - first))?
            }
            _ => {
                self.timers.stop(id);
                match id {
                    SETTLE => if self.shown && !self.pulling() && !self.switching { self.span = Some(self.place()); },
                    GONE => if !self.shown { self.span = None; return Ok(None) },
                    SWITCHED => self.arrive()?,
                    TURN => self.again = None,
                    RING => {}
                    SEEN => if let Some(at) = self.glance.take() && self.goes(self.glanced) { return Ok(Some(if self.glanced == Phone { Act::Phone(exchange::Cmd::Seen(at)) } else { Act::File(downloads::Cmd::Seen(at)) })) },
                    HOLD => if self.pull.is_some() && !self.pulling() && let files = self.loose() && !files.is_empty() {
                        self.leave()?;
                        // What is under it has not been looked at yet.
                        self.glance = Glance::default();
                        return Ok(Some(Act::Lift(self.front, files, [0.0, 0.0, self.wide(), HEIGHT])))
                    },
                    OWED => { self.arrive()?; let act = self.owed.take(); self.settle()?; return Ok(act) }
                    _ => {}
                }
                None
            }
        };
        self.settle()?;
        Ok(act)
    }
}

fn says(m: Moment) -> &'static str {
    match m {
        Moment::Command => "Asks for permission",
        Moment::Question => "Asks a question",
        Moment::Account => "Sign-in or payment",
        Moment::Finished => "Finished",
        Moment::Failed => "Stopped with an error",
        Moment::Tight => "Almost at the limit",
        Moment::Reached => "Limit reached",
        Moment::Reset => "Limit started over",
        Moment::Working => "Working",
        Moment::Idle => "Ready",
    }
}

impl Drop for Stack { fn drop(&mut self) { for id in 0..PLAYER { self.timers.stop(id); } } }
