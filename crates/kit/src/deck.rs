//! The small player above the music card: the cover, where the song is, and a button for everything the music app can
//! do. What it cannot do is not there. Below are the other sources, if there are any. The apps are asked in `media.rs`.
use journal::Result;
use crate::draw::{Painter, Span};
use crate::keys::{Dress, Key, Keys, Rack};
use crate::list::{Item, List};
use crate::lines::{Change, Lines, Row};
use crate::look::{Face, Font, Look, solid};
use crate::media::Cmd;
use crate::panel::{IN, PAD, Panel};
use crate::player::{NEXT, NOTE, PAUSE, PLAY, PREVIOUS, flow};
use crate::progress::{self, Progress};
use crate::settings::{Background, Settings};
use crate::shell::{only_newest, rounded, swap, v2, v3};
use crate::song::{Cover, Repeat, Song};
use crate::spring::*;
use crate::stack::{Act, Pointer};
use crate::timers::Timers;
use std::rc::Rc;
use windows::UI::Composition::*;
use windows::Win32::UI::Input::KeyboardAndMouse::{VK_LEFT, VK_RIGHT, VK_SPACE};
use windows::core::*;

pub const WIDE: f32 = 360.0;
/// The cover is closer to the edge than everything else.
const EDGE: f32 = 12.0;
pub const ART: f32 = 72.0;
const TEXT: f32 = EDGE + ART + 14.0;
/// The icon of the music app, and the plate behind it.
const APP: f32 = 20.0;
const PLATE: f32 = 32.0;
/// Room for the title and the artist.
const AREA: f32 = WIDE - TEXT - 2.0 * PAD - PLATE;
const TITLE: Font = Font::new(Face::Display, 18.0, 24.0, true);
const ARTIST: Font = Font::new(Face::Text, 14.0, 20.0, false);
/// Below the cover come the line and then the buttons.
const LINE: f32 = EDGE + ART + 18.0;
const BIG: f32 = 44.0;
const SMALL: f32 = 36.0;
const GAP: f32 = 8.0;

const SHUFFLE: &str = "\u{E8B1}";
const REPEAT: &str = "\u{E8EE}";
const REPEAT_ONE: &str = "\u{E8ED}";
const BACK: &str = "\u{ED3C}";
const FORWARD: &str = "\u{ED3D}";
/// How far these two jump, in milliseconds, and one press of an arrow key.
const JUMPS: (i64, i64) = (-10_000, 30_000);
const ARROW: i64 = 5000;

const TICK: usize = 0;
const ASKED: usize = 1;
const SETTLE: usize = 2;
const LINES: usize = 3;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Does { Ask(Cmd), By(i64) }

/// `on`: it is switched on, like shuffle.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Button { ink: &'static str, on: bool, does: Does }

/// The buttons left of play, play itself, and those right of it. An app that cannot skip, like most videos and podcasts,
/// jumps instead.
fn buttons(s: &Song) -> [Vec<Button>; 3] {
    let one = |ink, on, does| Some(Button { ink, on, does });
    let jumps = !s.can_previous && !s.can_next && s.time.is_some_and(|t| t.can_jump);
    let skip = |can: bool, ink, c, jump, by| if can { one(ink, false, Does::Ask(c)) } else if jumps { one(jump, false, Does::By(by)) } else { None };
    let shuffle = s.shuffle.and_then(|on| one(SHUFFLE, on, Does::Ask(Cmd::Shuffle)));
    let repeat = s.repeat.and_then(|r| one(if r == Repeat::One { REPEAT_ONE } else { REPEAT }, r != Repeat::Off, Does::Ask(Cmd::Repeat)));
    let play = if s.can_toggle { one(if s.playing { PAUSE } else { PLAY }, false, Does::Ask(Cmd::Toggle)) } else { None };
    [vec![shuffle, skip(s.can_previous, PREVIOUS, Cmd::Previous, BACK, JUMPS.0)], vec![play], vec![skip(s.can_next, NEXT, Cmd::Next, FORWARD, JUMPS.1), repeat]].map(|all| all.into_iter().flatten().collect())
}

pub struct Deck {
    paint: Rc<Painter>,
    timers: Timers,
    settings: Settings,
    look: Look,
    scale: f32,
    pub panel: Panel,
    ground: ContainerVisual,
    art: ContainerVisual,
    app: ContainerVisual,
    /// Behind the icon of the app, while the mouse is on it.
    plate: SpriteVisual,
    lines: Lines,
    progress: Progress,
    rows: [Keys; 3],
    does: [Vec<Button>; 3],
    others: List,
    song: Song,
    /// What the app says, while we still show what it was asked for.
    latest: Song,
    asked: bool,
    /// Direction of the last skip, so the new title comes from that side.
    skipped: f32,
    high: f32,
    mouse: Option<(f32, f32)>,
    /// The mouse was pressed on the icon of the app.
    down: bool,
}

impl Deck {
    pub fn new(paint: Rc<Painter>, timers: Timers, settings: &Settings, light: bool, scale: f32, song: &Song) -> Result<Self> {
        let c = paint.c.clone();
        let look = Look::deck(settings, light);
        let panel = Panel::new(paint.clone(), look, scale, WIDE)?;
        let (ground, frame, art, app, plate) = (c.CreateContainerVisual()?, c.CreateContainerVisual()?, c.CreateContainerVisual()?, c.CreateContainerVisual()?, c.CreateSpriteVisual()?);
        frame.SetSize(v2(ART, ART))?;
        frame.SetOffset(v3(EDGE, EDGE))?;
        rounded(&c, &frame, (ART, ART), look.album)?;
        frame.Children()?.InsertAtTop(&art)?;
        let back = c.CreateContainerVisual()?;
        back.SetSize(v2(PLATE, PLATE))?;
        back.SetOffset(v3(WIDE - PAD - PLATE, PAD))?;
        rounded(&c, &back, (PLATE, PLATE), look.inner_radius.min(8.0))?;
        plate.SetSize(v2(PLATE, PLATE))?;
        plate.SetBrush(&c.CreateColorBrushWithColor(look.hover)?)?;
        plate.SetOpacity(0.0)?;
        app.SetOffset(v3((PLATE - APP) / 2.0, (PLATE - APP) / 2.0))?;
        for v in [plate.cast::<Visual>()?, app.cast()?] { back.Children()?.InsertAtTop(&v)?; }
        let lines = Lines::new(paint.clone(), timers.from(LINES), flow(&settings.music, song.playing))?;
        lines.visual.SetOffset(v3(TEXT, EDGE))?;
        lines.set_area(AREA, Go::Jump)?;
        let progress = Progress::new(paint.clone(), look, scale, WIDE - 2.0 * IN)?;
        progress.visual.SetOffset(v3(IN, LINE))?;
        let rows = [Keys::new(paint.clone())?, Keys::new(paint.clone())?, Keys::new(paint.clone())?];
        let others = List::new(paint.clone(), look, scale, WIDE)?;
        for v in [&ground, &frame, &lines.visual, &progress.visual, &back, &others.visual, &rows[0].visual, &rows[1].visual, &rows[2].visual] { panel.visual.Children()?.InsertAtTop(v)?; }
        let mut d = Self {
            paint, timers, settings: settings.clone(), look, scale, panel, ground, art, app, plate, lines, progress, rows, does: Default::default(), others, song: song.clone(), latest: song.clone(), asked: false, skipped: 0.0, high: 0.0, mouse: None, down: false,
        };
        d.write(Change::First)?;
        d.progress.set(song.time, song.playing)?;
        d.build(true)?;
        d.draw_art(Go::Jump)?;
        d.draw_app(Go::Jump)?;
        d.tick()?;
        Ok(d)
    }

    pub fn height(&self) -> f32 { self.high }

    /// Made with these settings, so it still looks right.
    pub fn is_for(&self, s: &Settings, light: bool) -> bool { self.settings == *s && self.look.light == light }

    /// What the app says now. Right after a click it may still say the old thing.
    pub fn set_song(&mut self, new: &Song) -> Result<()> {
        self.latest = new.clone();
        let mut new = new.clone();
        if self.asked && new.key == self.song.key { (new.playing, new.shuffle, new.repeat, new.time) = (self.song.playing, self.song.shuffle, self.song.repeat, self.song.time); }
        self.show(new)
    }

    fn show(&mut self, new: Song) -> Result<()> {
        let old = std::mem::replace(&mut self.song, new);
        if (&old.key.title, &old.key.artist) != (&self.song.key.title, &self.song.key.artist) { let side = std::mem::take(&mut self.skipped); self.write(Change::New(side))?; }
        if old.playing != self.song.playing { self.lines.flow = flow(&self.settings.music, self.song.playing); self.lines.scroll()?; }
        // While a new cover is on its way, the old one stays.
        if old.cover != self.song.cover && self.song.cover != Cover::Waiting { self.draw_art(Go::Glide(0.0))?; self.draw_ground(Go::Glide(0.0))?; }
        if old.icon != self.song.icon { self.draw_app(Go::Glide(0.0))?; }
        self.progress.set(self.song.time, self.song.playing)?;
        self.build(false)?;
        self.tick()
    }

    /// The buttons, and the height that follows from them.
    fn build(&mut self, first: bool) -> Result<()> {
        let (all, line) = (buttons(&self.song), self.song.time.is_some());
        let y = if line { LINE + progress::HIGH + 4.0 } else { EDGE + ART + 10.0 };
        let any = all.iter().any(|r| !r.is_empty());
        let high = if any { y + BIG + IN } else if line { LINE + progress::HIGH + EDGE } else { ART + 2.0 * EDGE };
        self.others.set(&self.song.others.iter().map(Item::from).collect::<Vec<_>>(), first)?;
        self.others.place(high - if any { PAD } else { 0.0 })?;
        let high = if self.song.others.is_empty() { high } else { high - if any { PAD } else { 0.0 } + self.others.height() };
        self.progress.visual.SetIsVisible(line)?;
        if first || high != self.high {
            self.high = high;
            self.panel.set_height(high)?;
            self.draw_ground(Go::Jump)?;
        }
        for (n, row) in all.iter().enumerate() {
            let (side, icon) = if n == 1 { (BIG, 18.0) } else { (SMALL, 16.0) };
            let keys: Vec<_> = row.iter().map(|b| Key { ink: b.ink.into(), font: Font::new(Face::Icon, icon, icon, false), w: side, dress: if n == 1 { Dress::Strong } else if b.on { Dress::Soft } else { Dress::Bare }, on: true }).collect();
            let keep = &mut self.rows[n];
            keep.set(&keys, Rack { top: y + (BIG - side) / 2.0, high: side, from: f32::MIN, gap: GAP }, &self.look, self.scale, first)?;
            keep.place(WIDE / 2.0 + match n { 0 => -BIG / 2.0 - GAP - keep.row(), 1 => -BIG / 2.0, _ => BIG / 2.0 + GAP }, Go::Jump)?;
            keep.show(true, Go::Jump)?;
        }
        self.does = all;
        // Other buttons do not know yet that the mouse is on them.
        self.feel()
    }

    fn write(&mut self, change: Change) -> Result<()> {
        let k = &self.song.key;
        let row = |y, text, font, color| Row { y, spans: vec![Span { text, font, color }], middle: false };
        let title = |y| row(y, &k.title, TITLE, self.look.text);
        let all = if k.artist.is_empty() { vec![title((ART - TITLE.line) / 2.0)] } else { vec![title(12.0), row(37.0, &k.artist, ARTIST, self.look.quiet)] };
        self.lines.show(&all, AREA, Go::Jump, change, self.scale)
    }

    fn sprite(&self, side: f32, brush: impl Interface) -> Result<SpriteVisual> {
        let v = self.paint.c.CreateSpriteVisual()?;
        v.SetSize(v2(side, side))?;
        v.SetBrush(&brush.cast::<CompositionBrush>()?)?;
        Ok(v)
    }

    fn draw_art(&self, how: Go) -> Result<()> {
        self.timers.set(SETTLE, 500);
        let new = if let Cover::Ready(p) = &self.song.cover { self.sprite(ART, self.paint.picture(p, ART, self.scale)?)? } else {
            let v = self.sprite(ART, self.paint.c.CreateColorBrushWithColor(self.look.tile)?)?;
            v.Children()?.InsertAtTop(&self.paint.label(NOTE, Font::new(Face::Icon, 28.0, 28.0, false), self.look.quiet, (ART, ART), self.scale)?)?;
            v
        };
        swap(&self.paint.motion, &self.art, &new, how)
    }

    fn draw_app(&self, how: Go) -> Result<()> {
        self.timers.set(SETTLE, 500);
        let new = match &self.song.icon {
            Cover::Ready(p) => self.sprite(APP, self.paint.picture(p, APP, self.scale)?)?,
            _ => self.sprite(APP, self.paint.text(OPEN, Font::new(Face::Icon, 14.0, 14.0, false), self.look.text, (APP, APP), self.scale)?)?,
        };
        swap(&self.paint.motion, &self.app, &new, how)
    }

    /// The same background as the card has.
    fn draw_ground(&self, how: Go) -> Result<()> {
        self.timers.set(SETTLE, 500);
        let v = self.paint.c.CreateSpriteVisual()?;
        v.SetSize(v2(WIDE, self.high))?;
        match (self.look.background, &self.song.cover) {
            (kind @ (Background::Cover | Background::CoverColor), Cover::Ready(p)) => v.SetBrush(&self.paint.backdrop(kind, p, self.look.light, (WIDE, self.high), self.scale)?)?,
            _ => v.SetBrush(&self.paint.c.CreateColorBrushWithColor(solid(self.look.color))?)?,
        }
        swap(&self.paint.motion, &self.ground, &v, how)
    }

    fn tick(&mut self) -> Result<()> {
        match self.progress.tick()? { Some(ms) => self.timers.set(TICK, ms), None => self.timers.stop(TICK) }
        Ok(())
    }

    /// Shows at once what the app was asked for, and checks a little later whether it did it.
    fn ask(&mut self, c: Cmd) -> Result<Option<Act>> {
        let mut s = self.song.clone();
        match c {
            Cmd::Toggle => { s.time = s.time.map(|t| t.stopped(s.playing, crate::clock::now())); s.playing = !s.playing; }
            Cmd::Shuffle => s.shuffle = s.shuffle.map(|on| !on),
            Cmd::Repeat => s.repeat = s.repeat.map(Repeat::next),
            Cmd::Jump(to) => s.time = s.time.map(|t| t.jumped(to, crate::clock::now())),
            Cmd::Next => self.skipped = 1.0,
            Cmd::Previous => self.skipped = -1.0,
            _ => {}
        }
        if !matches!(c, Cmd::Next | Cmd::Previous) { self.asked = true; self.timers.set(ASKED, 1000); }
        self.show(s)?;
        Ok(Some(Act::Music(c)))
    }

    fn jump(&mut self, by: i64) -> Result<Option<Act>> {
        let Some(t) = self.song.time.filter(|t| t.can_jump) else { return Ok(None) };
        self.ask(Cmd::Jump(self.progress.place().saturating_add_signed(by).min(t.all)))
    }

    /// Space, and the arrows to the left and right.
    pub fn key(&mut self, key: u16) -> Result<Option<Act>> {
        match key {
            k if k == VK_SPACE.0 && self.song.can_toggle => self.ask(Cmd::Toggle),
            k if k == VK_LEFT.0 => self.jump(-ARROW),
            k if k == VK_RIGHT.0 => self.jump(ARROW),
            _ => Ok(None),
        }
    }

    fn button(&self, n: usize) -> Option<usize> { let (x, y) = self.mouse?; self.rows[n].at(x, y).filter(|_| self.rows[n].level(y)) }
    fn on_app(&self) -> bool { self.mouse.is_some_and(|(x, y)| (WIDE - PAD - PLATE..WIDE - PAD).contains(&x) && (PAD..PAD + PLATE).contains(&y)) }
    fn on_line(&self) -> bool { self.mouse.is_some_and(|(x, y)| self.progress.at(x - IN, y - LINE)) }

    /// Shows what the mouse is on.
    fn feel(&mut self) -> Result<()> {
        for n in 0..self.rows.len() {
            let at = self.button(n);
            self.rows[n].hover(at)?;
            if self.rows[n].down().is_some() && self.rows[n].down() != at { self.rows[n].press(None)?; }
        }
        let (line, app) = (self.on_line() || self.progress.is_pulled(), self.on_app());
        self.progress.hover(line)?;
        self.others.feel(self.mouse)?;
        self.paint.motion.spring(&self.plate, h!("Opacity"), app as u8 as f32, FX_FAST)
    }

    pub fn pointer(&mut self, p: Pointer) -> Result<Option<Act>> {
        self.mouse = match p { Pointer::Move(x, y) | Pointer::Down(x, y) | Pointer::Up(x, y) => Some((x, y)), Pointer::Leave => None, Pointer::Middle => self.mouse };
        match p {
            Pointer::Down(x, _) => {
                for n in 0..self.rows.len() { let at = self.button(n); self.rows[n].press(at)?; }
                self.down = self.on_app();
                self.others.press(self.mouse);
                if self.on_line() { self.progress.pull(x - IN)?; self.tick()?; }
            }
            Pointer::Move(x, _) if self.progress.is_pulled() => { self.progress.pull(x - IN)?; self.tick()?; }
            Pointer::Up(..) => {
                if let Some(to) = self.progress.release() { let act = self.ask(Cmd::Jump(to))?; self.feel()?; return Ok(act) }
                for n in 0..self.rows.len() {
                    let (down, up) = (self.rows[n].down(), self.button(n));
                    self.rows[n].press(None)?;
                    if let Some(b) = up.filter(|_| down == up).and_then(|i| self.does[n].get(i)).copied() { return match b.does { Does::Ask(c) => self.ask(c), Does::By(ms) => self.jump(ms) } }
                }
                if let Some(id) = self.others.release(self.mouse) { return Ok(Some(Act::Music(Cmd::Pick(id)))) }
                if std::mem::take(&mut self.down) && self.on_app() { return Ok(Some(Act::Source { app: self.song.key.app.clone(), title: self.song.key.title.clone() })) }
            }
            Pointer::Leave => { self.progress.cancel()?; self.tick()?; }
            Pointer::Middle if self.song.can_toggle => return self.ask(Cmd::Toggle),
            _ => {}
        }
        self.feel()?;
        Ok(None)
    }

    pub fn timer(&mut self, id: usize) -> Result<()> {
        if id >= LINES { return self.lines.timer(id - LINES) }
        self.timers.stop(id);
        match id {
            TICK => self.tick(),
            ASKED => { self.asked = false; self.show(self.latest.clone()) }
            _ => { for v in [&self.art, &self.app, &self.ground] { only_newest(&v.Children()?)?; } Ok(()) }
        }
    }
}

/// Stands in for the icon of an app that has none.
const OPEN: &str = "\u{E8A7}";

impl Drop for Deck { fn drop(&mut self) { for id in 0..LINES { self.timers.stop(id); } } }

#[cfg(test)]
mod tests {
    use super::*;
    use crate::song::{Time, sample};

    fn inks(s: &Song) -> [Vec<&'static str>; 3] { buttons(s).map(|r| r.iter().map(|b| b.ink).collect()) }
    const TIME: Time = Time { at: 0, all: 60_000, since: 0, rate: 1.0, can_jump: true };

    #[test]
    fn only_what_the_app_offers_is_there() {
        let none = Song { can_previous: false, can_next: false, can_toggle: false, shuffle: None, repeat: None, time: None, ..sample() };
        assert!(inks(&none).iter().all(|r| r.is_empty()));
        let radio = Song { can_toggle: true, ..none.clone() };
        assert_eq!(inks(&radio), [vec![], vec![PAUSE], vec![]]);
        let all = Song { shuffle: Some(true), repeat: Some(Repeat::One), time: Some(TIME), ..sample() };
        assert_eq!(inks(&all), [vec![SHUFFLE, PREVIOUS], vec![PAUSE], vec![NEXT, REPEAT_ONE]]);
        assert_eq!(buttons(&all).map(|r| r.iter().map(|b| b.on).collect::<Vec<_>>()), [vec![true, false], vec![false], vec![false, true]]);
    }

    #[test]
    fn a_video_jumps_instead_of_skipping() {
        let video = Song { can_previous: false, can_next: false, shuffle: None, repeat: None, time: Some(TIME), ..sample() };
        assert_eq!(inks(&video), [vec![BACK], vec![PAUSE], vec![FORWARD]]);
        assert_eq!(inks(&Song { can_next: true, ..video.clone() }), [vec![], vec![PAUSE], vec![NEXT]]);
        assert_eq!(inks(&Song { time: Some(Time { can_jump: false, ..TIME }), ..video }), [vec![], vec![PAUSE], vec![]]);
    }
}
