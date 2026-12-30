//! The timer card. Two layouts: a large time on a card that is filled with what is left, or a ring that is also the
//! pause button. It is drawn again once a second, and only while it can be seen.
use journal::Result;
use crate::clock::{self, Clock, Cmd, Reading, State};
use crate::draw::{Painter, Span};
use crate::keys::{Dress, Key, Keys, Rack};
use crate::lines::{self, Change, Flow, Lines, Row};
use crate::look::{Face, Font, Look, solid};
use crate::meter::{Gauge, SMALL_STEP};
use crate::numbers;
use crate::place::COVER_ONLY;
use crate::settings::{self, Background, Settings, Timer};
use crate::shell::{BESIDE, HEIGHT, MARK, Shell, TEXT_X, only_newest, swap, v2, v3};
use crate::spring::*;
use crate::stack::{Act, Pointer, Which};
use crate::timers::Timers;
use crate::words;
use std::rc::Rc;
use windows::UI::Composition::*;
use windows::core::*;

const STROKE: f32 = 3.0;
/// The button inside the ring.
const HOLE: f32 = MARK - 2.0 * STROKE;
/// The time, if there is no ring.
const LARGE: Font = Font::new(Face::Display, 20.0, 26.0, true);
const LARGE_X: f32 = 10.0;
const SIDE: f32 = 28.0;
const GAP: f32 = 4.0;
/// A longer name scrolls.
const NAME: f32 = 130.0;

pub const WATCH: &str = "\u{E916}";
pub const BELL: &str = "\u{EA8F}";
const CHECK: &str = "\u{E73E}";
const PAUSE: &str = "\u{F8AE}";
const PLAY: &str = "\u{F5B0}";
const STOP: &str = "\u{EE95}";

const SETTLE: usize = 0;
const TICK: usize = 1;
const LINE: usize = 2;
pub const TIMERS: usize = LINE + lines::TIMERS;

/// What the mouse is on.
#[derive(Clone, Copy, PartialEq)]
enum Hit { Ring, Key(usize) }

/// A button and what it does. `last`: the higher, the longer it stays when there is little room.
#[derive(Clone, Debug, PartialEq)]
struct Offer { ink: &'static str, font: Font, dress: Dress, cmd: Cmd, last: u8 }

pub struct Dial {
    paint: Rc<Painter>,
    timers: Timers,
    timer: Timer,
    look: Look,
    scale: f32,
    shell: Shell,
    fill: SpriteVisual,
    ring: Gauge,
    /// The button inside the ring.
    toggle: Keys,
    /// A bell, or a stopwatch if there is no time to show or no room for it.
    mark: ContainerVisual,
    marked: Option<&'static str>,
    /// The time, or what there is to say instead.
    title: ContainerVisual,
    /// The text, its width, where it is, and whether it is quiet.
    said: (String, f32, (f32, f32), bool),
    line: Lines,
    below: String,
    pending: Option<Change>,
    keys: Keys,
    offers: Vec<Offer>,
    /// Colours or sizes are different, so everything has to be drawn again.
    stale: bool,
    clock: Clock,
    /// It stands still at this time, for pictures.
    still: Option<u64>,
    reading: Reading,
    share: f32,
    seen: bool,
    width: f32,
    /// Room for the line. None: there was none yet.
    area: Option<f32>,
    /// The line is below the title, not beside it.
    under: bool,
    hover: bool,
    down: Option<Hit>,
    /// The mouse was pressed beside the buttons.
    beside: bool,
}

impl Dial {
    pub fn new(paint: Rc<Painter>, timers: Timers, s: &Settings, light: bool, scale: f32) -> Result<Self> {
        let c = paint.c.clone();
        let look = Look::timer(s, light);
        let shell = Shell::new(paint.clone(), &look)?;
        let fill = c.CreateSpriteVisual()?;
        fill.SetRelativeSizeAdjustment(v2(1.0, 1.0))?;
        fill.SetScale(v3(0.0, 1.0))?;
        shell.under.Children()?.InsertAtTop(&fill)?;
        let ring = Gauge::ring(paint.clone(), MARK, STROKE)?;
        let (mark, title) = (c.CreateContainerVisual()?, c.CreateContainerVisual()?);
        let line = Lines::new(paint.clone(), timers.from(LINE), Flow { always: false, pace: 32.0, rest: 2.5 })?;
        let (keys, mut toggle) = (Keys::new(paint.clone())?, Keys::new(paint.clone())?);
        toggle.place((HEIGHT - HOLE) / 2.0, Go::Jump)?;
        mark.SetOpacity(0.0)?;
        for v in [&ring.visual, &mark.cast()?] { v.SetOffset(v3((HEIGHT - MARK) / 2.0, (HEIGHT - MARK) / 2.0))?; }
        shell.fill(&[toggle.visual.cast()?, ring.visual.clone(), mark.cast()?, title.cast()?, line.visual.cast()?, keys.visual.cast()?])?;
        let mut d = Self {
            paint, timers, timer: s.timer.clone(), look, scale, shell, fill, ring, toggle, mark, marked: None, title, said: Default::default(), line, below: String::new(), pending: None, keys, offers: vec![], stale: true, clock: Clock::default(), still: None,
            reading: Reading::default(), share: 0.0, seen: false, width: 0.0, area: None, under: false, hover: false, down: None, beside: false,
        };
        d.draw_ground()?;
        d.redraw()?;
        Ok(d)
    }

    pub fn visual(&self) -> &ContainerVisual { &self.shell.body }
    pub fn state(&self) -> State { self.reading.state }

    /// Its name, and what is left.
    pub fn says(&self) -> (String, String) {
        let r = self.clock.read(self.now());
        (if r.name.is_empty() { "Timer".into() } else { r.name }, if r.state == State::Over { "Time is up".into() } else { r.digits })
    }

    /// How much of the timer is over, and in how many milliseconds one can see that it is more. None: nothing is timed.
    pub fn passed(&self) -> Option<(f32, Option<u32>)> {
        let r = self.clock.read(self.now());
        let steps = (r.state == State::Runs && self.still.is_none()).then_some((r.total / 150).clamp(1000, 60_000) as u32);
        (matches!(r.state, State::Runs | State::Paused) && !r.stopwatch).then_some((1.0 - r.share, steps))
    }

    fn now(&self) -> u64 { self.still.unwrap_or_else(clock::now) }

    /// Without a timer both layouts look the same.
    fn rings(&self) -> bool { self.timer.dial == settings::Dial::Ring && self.reading.state != State::Idle }
    fn idle(&self) -> bool { self.reading.state == State::Idle }
    /// Two lines of text. Only the large time has its name beside it.
    fn two(&self) -> bool { self.rings() || self.idle() }
    fn text_x(&self) -> f32 { if self.idle() { TEXT_X.1 } else if self.rings() { TEXT_X.0 } else { LARGE_X } }
    fn font(&self) -> Font { if self.two() { self.look.title } else { LARGE } }

    /// The width it would like. 0: there is no room.
    pub fn wants(&self, room: f32) -> f32 {
        if room < COVER_ONLY { return 0.0 }
        let (time, line) = (self.wide(&title(&self.reading, &self.timer)), self.wide_line().min(NAME));
        let text = if self.two() { time.max(line) } else { time + BESIDE.0 + line };
        (self.text_x() + text + BESIDE.0 + self.row(&offers(&self.reading, &self.timer)) + BESIDE.1).min(room)
    }

    /// As wide as with any other digits, so nothing moves while it counts.
    fn wide(&self, title: &str) -> f32 { self.paint.measure(&title.replace(|c: char| c.is_ascii_digit(), "0"), self.font()).map_or(0.0, |w| w.ceil() + 1.0) }
    fn wide_line(&self) -> f32 { self.paint.measure(&self.below, Font::SMALL).map_or(0.0, f32::ceil) }

    fn key(&self, o: &Offer) -> Key {
        Key { ink: o.ink.into(), font: o.font, w: SIDE, dress: o.dress, on: true }
    }

    fn row(&self, all: &[Offer]) -> f32 { all.iter().map(|o| self.key(o).w + GAP).sum::<f32>() - if all.is_empty() { 0.0 } else { GAP } }

    /// Takes the width the stack has decided on.
    pub fn fit(&mut self, width: f32, how: Go) -> Result<()> {
        if width != self.width { self.width = width; self.shell.set_width(width, how)?; }
        self.arrange(how)
    }

    /// Shares the width out: first the time, then as many buttons as there is room for.
    fn arrange(&mut self, how: Go) -> Result<()> {
        if self.width == 0.0 { return Ok(()) }
        let (from, rings, two, title) = (self.text_x(), self.rings(), self.two(), title(&self.reading, &self.timer));
        let wide = self.wide(&title);
        let mut offers = offers(&self.reading, &self.timer);
        let free = self.width - from - BESIDE.1 - wide - BESIDE.0;
        while self.row(&offers) > free { let Some(least) = offers.iter().map(|o| o.last).min() else { break }; offers.retain(|o| o.last != least); }
        let row = self.row(&offers);
        let stale = std::mem::take(&mut self.stale);
        if stale || offers != self.offers {
            let keys: Vec<_> = offers.iter().map(|o| self.key(o)).collect();
            // Pause and play are the same button, so it stays.
            let same = offers.len() == self.offers.len() && offers.iter().zip(&self.offers).all(|(a, b)| a.cmd == b.cmd);
            if !same { self.keys.show(false, Go::Jump)?; }
            self.keys.set(&keys, Rack { top: (HEIGHT - SIDE) / 2.0, high: SIDE, from: f32::MIN, gap: GAP }, &self.look, self.scale, stale)?;
            self.offers = offers;
            self.keys.show(true, Go::Glide(0.0))?;
        }
        self.keys.place(self.width - BESIDE.1 - row, how)?;
        let area = self.width - from - BESIDE.1 - if row > 0.0 { row + BESIDE.0 } else { 0.0 };
        // Without room for the time only a symbol is left, and a click opens the window.
        let bare = area < wide;
        let toggle = toggle(&self.reading).filter(|_| rings && !bare);
        if let Some((ink, _)) = &toggle {
            // Round, whatever the corners of the card are.
            let look = Look { inner_radius: HOLE, ..self.look };
            let key = Key { ink: (*ink).into(), font: Font::new(Face::Icon, 12.0, 12.0, false), w: HOLE, dress: Dress::Bare, on: true };
            self.toggle.set(&[key], Rack { top: (HEIGHT - HOLE) / 2.0, high: HOLE, from: f32::MIN, gap: 0.0 }, &look, self.scale, stale)?;
        }
        self.toggle.show(toggle.is_some(), Go::Glide(0.0))?;
        let over = self.reading.state == State::Over;
        self.draw_mark(if over && (rings || bare) { Some(BELL) } else if bare || self.idle() { Some(WATCH) } else { None }, stale)?;

        let font = self.font();
        // A time that does not count is quiet, unless a ring says so already.
        let quiet = !rings && self.reading.state == State::Paused;
        self.say(if bare { String::new() } else { title }, wide, (from, if two { 3.0 } else { (HEIGHT - font.line) / 2.0 }), quiet, Go::Glide(0.0))?;
        // Below the time, or beside it on the same line.
        let (x, y, area) = if two { (from, 21.0, area) } else { (from + wide + BESIDE.0, (HEIGHT - font.line) / 2.0 + font.base() - Font::SMALL.base(), area - wide - BESIDE.0) };
        let area = if bare { 0.0 } else { area.max(0.0) };
        self.line.visual.SetOffset(v3(x, 0.0))?;
        if std::mem::replace(&mut self.under, two) != two && self.area.is_some() {
            // Somewhere else, so the old words must not be seen moving there.
            self.pending = Some(Change::First);
            self.line.visual.SetOpacity(0.0)?;
            self.paint.motion.spring(&self.line.visual, h!("Opacity"), 1.0, FX)?;
        }
        if self.area != Some(area) { self.line.set_area(area, if self.area.is_none() { Go::Jump } else { how })?; self.pending.get_or_insert(Change::Refit); }
        self.area = Some(area);
        if let Some(change) = self.pending.take() {
            let row = Row { y, spans: vec![Span { text: &self.below, font: Font::SMALL, color: self.look.quiet }], middle: false };
            self.line.show(&[row], area, how, change, self.scale)?;
        }
        Ok(())
    }

    /// Writes the title. While it only counts, the digits change without a transition.
    fn say(&mut self, text: String, wide: f32, at: (f32, f32), quiet: bool, how: Go) -> Result<()> {
        if (&text, wide, at, quiet) == (&self.said.0, self.said.1, self.said.2, self.said.3) { return Ok(()) }
        let counts = |t: &str| t.starts_with(|c: char| c.is_ascii_digit());
        let quick = how == Go::Jump || counts(&text) && counts(&self.said.0) || self.said.0.is_empty();
        let font = self.font();
        self.said = (text, wide, at, quiet);
        let new = self.paint.label(&self.said.0, font, if quiet { self.look.quiet } else { self.look.text }, (wide.max(1.0), font.line), self.scale)?;
        new.SetOffset(v3(at.0, at.1))?;
        if !quick { self.timers.set(SETTLE, 500); }
        swap(&self.paint.motion, &self.title, &new, if quick { Go::Jump } else { how })
    }

    pub fn set_scale(&mut self, scale: f32) -> Result<()> {
        if scale == self.scale { return Ok(()) }
        self.scale = scale;
        self.redraw()?;
        self.arrange(Go::Jump)
    }

    pub fn set_style(&mut self, s: &Settings, light: bool) -> Result<()> {
        let look = Look::timer(s, light);
        let (old, was) = (std::mem::replace(&mut self.timer, s.timer.clone()), std::mem::replace(&mut self.look, look));
        if old == self.timer && look == was { return Ok(()) }
        self.shell.set_look(&look, &was)?;
        if (look.background, look.color) != (was.background, was.color) { self.draw_ground()?; }
        self.below = line(&self.reading, self.now());
        self.redraw()
    }

    /// `at`: the time at which it stands still, for pictures. None: it goes on.
    pub fn set_clock(&mut self, c: &Clock, at: Option<u64>) -> Result<()> {
        if (c, at) == (&self.clock, self.still) && self.clock.state(self.now()) == self.reading.state { return Ok(()) }
        (self.clock, self.still) = (c.clone(), at);
        self.read()
    }

    /// Only a card that can be seen has to count.
    pub fn set_seen(&mut self, on: bool) -> Result<()> {
        self.line.set_seen(on)?;
        if std::mem::replace(&mut self.seen, on) == on { return Ok(()) }
        if on { self.read() } else { self.timers.stop(TICK); Ok(()) }
    }

    /// Looks at the clock again and shows what is different.
    fn read(&mut self) -> Result<()> {
        let now = self.now();
        let old = std::mem::replace(&mut self.reading, self.clock.read(now));
        let new = &self.reading;
        let below = line(new, now);
        if below != self.below { (self.pending, self.below) = (Some(if self.below.is_empty() { Change::First } else { Change::New(0.0) }), below); }
        let (was, halted) = (old.state == State::Paused, new.state == State::Paused);
        if was != halted { self.paint.motion.spring(&self.fill, h!("Opacity"), if halted { 0.5 } else { 1.0 }, FX)?; }
        self.show_share()?;
        self.arrange(Go::Glide(0.0))?;
        match self.reading.next.filter(|_| self.seen && self.still.is_none()) { Some(ms) => self.timers.set(TICK, ms as u32), None => self.timers.stop(TICK) }
        Ok(())
    }

    fn redraw(&mut self) -> Result<()> {
        self.pending.get_or_insert(Change::Refit);
        (self.said, self.stale) = (Default::default(), true);
        self.ring.color(self.look.line(self.timer.color), numbers::track(&self.look))?;
        self.fill.SetBrush(&self.paint.c.CreateColorBrushWithColor(self.look.wash(self.timer.color))?)?;
        if self.below.is_empty() { self.below = line(&self.reading, self.now()); }
        self.show_share()
    }

    /// The ring or the filling. When the time is over, all of it is lit.
    fn show_share(&mut self) -> Result<()> {
        let ring = self.rings();
        let share = match self.reading.state { State::Idle => 0.0, State::Over => 1.0, _ => self.reading.share };
        self.paint.motion.spring(&self.ring.visual, h!("Opacity"), ring as u8 as f32, FX)?;
        self.ring.set(if ring { share } else { 0.0 })?;
        let to = if ring { 0.0 } else { share };
        let step = (to - std::mem::replace(&mut self.share, to)).abs();
        if step == 0.0 { return Ok(()) }
        if step >= SMALL_STEP { return self.paint.motion.spring(&self.fill, h!("Scale.X"), to, 2.0 * GLIDE) }
        self.fill.StopAnimation(h!("Scale.X"))?;
        Ok(self.fill.SetScale(v3(to, 1.0))?)
    }

    fn draw_ground(&self) -> Result<()> {
        self.timers.set(SETTLE, 500);
        self.shell.set_ground(if self.look.background == Background::Own { Some(self.paint.c.CreateColorBrushWithColor(solid(self.look.color))?.cast()?) } else { None })
    }

    fn mark_side(&self) -> f32 { if self.rings() { 14.0 } else { 20.0 } }
    pub fn mark(&self) -> Option<(&ContainerVisual, f32)> { Some((&self.mark, self.mark_side())) }

    /// A symbol, small inside the ring and larger without one. None: there is something better to see.
    fn draw_mark(&mut self, ink: Option<&'static str>, again: bool) -> Result<()> {
        if ink == self.marked && !again { return Ok(()) }
        self.marked = ink;
        self.paint.motion.spring(&self.mark, h!("Opacity"), ink.is_some() as u8 as f32, FX)?;
        let Some(ink) = ink else { return Ok(()) };
        let side = self.mark_side();
        let new = self.paint.label(ink, Font::new(Face::Icon, side, side, false), if ink == BELL { self.look.line(self.timer.color) } else { self.look.text }, (side, side), self.scale)?;
        let at = (MARK - side) / 2.0;
        new.SetOffset(v3(at, at))?;
        swap(&self.paint.motion, &self.mark, &new, Go::Jump)
    }

    /// What is under the mouse. The whole left end of the card belongs to the ring, so it is easy to hit.
    fn at(&self, x: f32, y: f32) -> Option<Hit> {
        if self.toggle.shown() && x < TEXT_X.0 { Some(Hit::Ring) } else { self.keys.at(x, y).map(Hit::Key) }
    }

    fn press(&mut self, on: Option<Hit>) -> Result<()> {
        self.down = on;
        self.toggle.press((on == Some(Hit::Ring)).then_some(0))?;
        self.keys.press(if let Some(Hit::Key(i)) = on { Some(i) } else { None })
    }

    fn light(&mut self, on: Option<Hit>) -> Result<()> {
        self.toggle.hover((on == Some(Hit::Ring)).then_some(0))?;
        self.keys.hover(if let Some(Hit::Key(i)) = on { Some(i) } else { None })
    }

    pub fn leave(&mut self) -> Result<()> {
        if !std::mem::replace(&mut self.hover, false) { return Ok(()) }
        self.press(None)?;
        self.light(None)?;
        self.shell.hover(false)
    }

    pub fn pointer(&mut self, p: Pointer) -> Result<Option<Act>> {
        match p {
            Pointer::Move(x, y) => {
                let hot = self.at(x, y);
                self.light(hot)?;
                if !std::mem::replace(&mut self.hover, true) { self.shell.hover(true)?; self.line.read()?; }
                if self.down.is_some() && hot != self.down { self.press(None)?; }
            }
            Pointer::Leave => self.leave()?,
            Pointer::Down(x, y) => { let on = self.at(x, y); self.beside = on.is_none(); self.press(on)?; }
            Pointer::Up(x, y) => {
                let (down, up) = (self.down, self.at(x, y));
                self.press(None)?;
                if std::mem::take(&mut self.beside) && up.is_none() {
                    // A click anywhere says that it was heard.
                    return Ok(Some(if self.reading.state == State::Over { Act::Timer(Cmd::Stop) } else { Act::Above(Which::Timer) }))
                }
                let cmd = match up.filter(|_| down == up) {
                    Some(Hit::Ring) => toggle(&self.reading).map(|t| t.1),
                    Some(Hit::Key(i)) => self.offers.get(i).map(|o| o.cmd.clone()),
                    None => None,
                };
                return Ok(cmd.map(Act::Timer))
            }
            Pointer::Middle => {}
        }
        Ok(None)
    }

    pub fn timer(&mut self, id: usize) -> Result<Option<Act>> {
        match id {
            LINE.. => self.line.timer(id - LINE)?,
            TICK => { self.timers.stop(TICK); self.read()? }
            _ => {
                self.timers.stop(id);
                self.shell.tidy()?;
                for layers in [&self.mark, &self.title] { only_newest(&layers.Children()?)?; }
            }
        }
        Ok(None)
    }
}

impl Drop for Dial { fn drop(&mut self) { for id in 0..LINE { self.timers.stop(id); } } }

/// The button that pauses and goes on: its icon, and what a click does.
fn toggle(r: &Reading) -> Option<(&'static str, Cmd)> {
    match r.state {
        State::Runs => Some((PAUSE, Cmd::Toggle)),
        State::Paused => Some((PLAY, Cmd::Toggle)),
        State::Idle | State::Over => None,
    }
}

/// The buttons on the right. In the ring layout the ring itself is the button that pauses.
fn offers(r: &Reading, t: &Timer) -> Vec<Offer> {
    let icon = |ink: &'static str, dress, cmd, last| Offer { ink, font: Font::new(Face::Icon, 12.0, 12.0, false), dress, cmd, last };
    let toggle = toggle(r).filter(|_| t.dial == settings::Dial::Fill).map(|(ink, cmd)| icon(ink, Dress::Bare, cmd, 2));
    match r.state { State::Idle => vec![], State::Over => vec![icon(CHECK, Dress::Strong, Cmd::Stop, 1)], _ => toggle.into_iter().chain([icon(STOP, Dress::Bare, Cmd::Stop, 1)]).collect() }
}

fn title(r: &Reading, t: &Timer) -> String {
    match r.state {
        State::Idle => "Timer".into(),
        State::Over if t.dial == settings::Dial::Ring => "Time is up".into(),
        _ => r.digits.clone(),
    }
}

/// Next to the time: its name, or when it will be over.
fn line(r: &Reading, now: u64) -> String {
    let named = |rest: &str| if r.name.is_empty() { rest.to_string() } else { r.name.clone() };
    match r.state {
        State::Idle => "Click to start one".into(),
        State::Over => named(&clock::spoken(r.total)),
        State::Paused if r.stopwatch => "Stopwatch, paused".into(),
        State::Paused if r.name.is_empty() => "Paused".into(),
        State::Paused => format!("{}, paused", r.name),
        State::Runs if r.stopwatch => "Stopwatch".into(),
        State::Runs => named(&until(r, now)),
    }
}

/// "until 15:42".
pub fn until(r: &Reading, now: u64) -> String { r.end.map_or(String::new(), |end| format!("until {}", words::clock(end / 1000, now / 1000))) }

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clock::MINUTE;

    const T: u64 = 1_800_000_000_000;

    fn after(all: &[Cmd], later: u64) -> Reading {
        let mut c = Clock::default();
        for cmd in all { c.apply(cmd.clone(), T); }
        c.read(T + later)
    }

    fn start(name: &str) -> Cmd { Cmd::Start { ms: 5 * MINUTE, name: name.into() } }

    #[test]
    fn says_what_there_is_to_know() {
        let on = |dial, all: &[Cmd], later| { let (r, t) = (after(all, later), Timer { dial, ..Timer::default() }); (title(&r, &t), line(&r, T + later)) };
        let says = |all: &[Cmd], later| on(settings::Dial::Ring, all, later);
        assert_eq!(on(settings::Dial::Fill, &[start("Tea"), Cmd::Stop], 0), ("Timer".into(), "Click to start one".into()));
        assert_eq!(on(settings::Dial::Fill, &[start("Tea")], 6 * MINUTE), ("0:00".into(), "Tea".into()));
        assert_eq!(says(&[], 0), ("Timer".into(), "Click to start one".into()));
        assert_eq!(says(&[start("Tea")], 1000), ("4:59".into(), "Tea".into()));
        assert!(says(&[start("")], 0).1.starts_with("until "));
        assert_eq!(says(&[start("Tea"), Cmd::Toggle], 0), ("5:00".into(), "Tea, paused".into()));
        assert_eq!(says(&[start("Tea")], 6 * MINUTE), ("Time is up".into(), "Tea".into()));
        assert_eq!(says(&[start("")], 6 * MINUTE).1, "5 min");
        assert_eq!(says(&[Cmd::Stopwatch], 61_000), ("1:01".into(), "Stopwatch".into()));
    }

    #[test]
    fn every_state_has_its_buttons() {
        let has = |dial, all: &[Cmd], later| offers(&after(all, later), &Timer { dial, ..Timer::default() }).into_iter().map(|o| o.ink).collect::<Vec<_>>();
        let (paused, watch) = ([start(""), Cmd::Toggle], [Cmd::Stopwatch]);
        for (all, later, large, ring) in [(&[][..], 0, vec![], vec![]), (&[start("")], 0, vec![PAUSE, STOP], vec![STOP]), (&paused, 0, vec![PLAY, STOP], vec![STOP]), (&watch, 0, vec![PAUSE, STOP], vec![STOP]), (&[start("")], 5 * MINUTE, vec![CHECK], vec![CHECK])] {
            assert_eq!((has(settings::Dial::Fill, all, later), has(settings::Dial::Ring, all, later)), (large, ring));
        }
        assert_eq!(toggle(&after(&paused, 0)), Some((PLAY, Cmd::Toggle)), "the button inside the ring");
    }
}
