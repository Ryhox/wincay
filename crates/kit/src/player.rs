//! The music card: cover, title, artist and buttons. It has no window of its own, so the taskbar and the settings
//! app show the very same card. We set targets; dwm.exe does all the moving.
use journal::Result;
use crate::draw::{Painter, Span};
use crate::keys::{Dress, Key, Keys, Rack};
use crate::list;
use crate::lines::{self, Change, Flow, Lines, Row};
use crate::look::{ALBUM, Face, Font, Look, solid};
use crate::media::Cmd;
use crate::backdrop;
use crate::place::{self, TEXT_X};
use crate::settings::{Arrange, Background, Badge, Click, Music, Scroll, Settings};
use crate::shell::{HEIGHT, Shell, bend, only_newest, rounded, v2, v3};
use crate::song::{Cover, Song};
use crate::spring::*;
use crate::stack::{Act, Pointer, Which};
use crate::timers::Timers;
use std::rc::Rc;
use std::time::Instant;
use windows::UI::Color;
use windows::UI::Composition::*;
use windows::core::*;

pub const PREVIOUS: &str = "\u{F8AC}";
pub const PLAY: &str = "\u{F5B0}";
pub const PAUSE: &str = "\u{F8AE}";
pub const NEXT: &str = "\u{F8AD}";
pub const NOTE: &str = "\u{EC4F}";

/// The icon of the app on the corner of the cover, and how far it reaches over its edge.
const APP: f32 = 16.0;
const OVER: f32 = 2.0;
const AT: f32 = 4.0 + ALBUM + OVER - APP;

const SETTLE: usize = 0;
const EXPECT: usize = 1;
const PAUSED: usize = 2;
const LINES: usize = 3;
pub const TIMERS: usize = LINES + lines::TIMERS;

pub struct Player {
    paint: Rc<Painter>,
    timers: Timers,
    /// The widest the settings allow; backgrounds are drawn this wide.
    widest: f32,
    music: Music,
    look: Look,
    scale: f32,
    shell: Shell,
    art: ContainerVisual,
    art_shape: CompositionRoundedRectangleGeometry,
    /// Where the music comes from, while something else could be shown as well.
    app: ContainerVisual,
    lines: Lines,
    keys: Keys,
    width: f32,
    /// Width of the text if there were no limit, and what there is room for.
    text: f32,
    area: f32,
    /// The text has to be drawn again as soon as the width is known.
    pending: Option<Change>,
    song: Option<Song>,
    /// Paused for so long that the card went away.
    away: bool,
    hover: bool,
    /// Direction of the last skip, so the new title comes from that side.
    skipped: Option<(f32, Instant)>,
    /// What we just asked the music app to do. Shown at once, checked shortly after.
    expected: Option<bool>,
}

pub fn flow(m: &Music, playing: bool) -> Flow { Flow { always: m.scroll == Scroll::Always && playing, pace: m.pace, rest: m.rest } }

impl Player {
    pub fn new(paint: Rc<Painter>, timers: Timers, s: &Settings, light: bool, scale: f32) -> Result<Self> {
        let c = paint.c.clone();
        let look = Look::music(s, light);
        let shell = Shell::new(paint.clone(), &look)?;
        let art = c.CreateContainerVisual()?;
        art.SetSize(v2(ALBUM, ALBUM))?;
        art.SetOffset(v3(4.0, 4.0))?;
        let art_shape = rounded(&c, &art, (ALBUM, ALBUM), look.album)?;
        let app = c.CreateContainerVisual()?;
        app.SetSize(v2(APP, APP))?;
        app.SetOffset(v3(AT, AT))?;
        app.SetCenterPoint(v3(APP / 2.0, APP / 2.0))?;
        app.SetOpacity(0.0)?;
        let lines = Lines::new(paint.clone(), timers.from(LINES), flow(&s.music, false))?;
        lines.visual.SetOffset(v3(TEXT_X, 0.0))?;
        let keys = Keys::new(paint.clone())?;
        shell.fill(&[art.cast()?, app.cast()?, lines.visual.cast()?, keys.visual.cast()?])?;
        let mut player = Self {
            paint, timers, widest: s.form.width, music: s.music.clone(), look, scale, shell, art, art_shape, app, lines, keys, width: 0.0, text: 0.0, area: 0.0, pending: None,
            song: None, away: false, hover: false, skipped: None, expected: None,
        };
        player.draw_keys(true)?;
        player.draw_ground()?;
        Ok(player)
    }

    pub fn visual(&self) -> &ContainerVisual { &self.shell.body }
    pub fn set_seen(&mut self, on: bool) -> Result<()> { self.lines.set_seen(on) }
    /// Music never has news.
    pub fn mark(&self) -> Option<(&ContainerVisual, f32)> { None }

    /// The width it would like. 0: there is nothing to show.
    pub fn wants(&self, room: f32) -> f32 { if self.song.is_none() || self.away { 0.0 } else { place::layout(room, self.text, self.music.buttons, self.music.arrange).width } }

    /// Takes the width the stack has decided on. Everything follows the same spring, so the edges stay together.
    pub fn fit(&mut self, width: f32, how: Go) -> Result<()> {
        let l = place::layout(width, self.text, self.music.buttons, self.music.arrange);
        let area = if l.text > 0.0 { l.text + width - l.width } else { 0.0 };
        if width != self.width { self.width = width; self.shell.set_width(width, how)?; }
        self.keys.place(place::buttons_x(width, self.music.buttons, self.music.arrange), how)?;
        self.keys.show(l.buttons, how)?;
        if area != self.area { self.area = area; self.lines.set_area(area, how)?; self.pending.get_or_insert(Change::Refit); }
        if let (Some(change), Some(s)) = (self.pending.take(), &self.song) { self.lines.show(&rows(s, &self.music, &self.look), area, how, change, self.scale)?; }
        Ok(())
    }

    /// Another monitor can have another scale. Everything the card shows just goes on.
    pub fn set_scale(&mut self, scale: f32) -> Result<()> {
        if scale == self.scale { return Ok(()) }
        self.scale = scale;
        self.pending.get_or_insert(Change::Refit);
        self.draw_keys(true)?;
        self.art.Children()?.RemoveAll()?;
        self.draw_art()?;
        self.draw_app(None)?;
        self.draw_ground()
    }

    /// Shows changed settings. Only what is different is drawn again.
    pub fn set_style(&mut self, s: &Settings, light: bool) -> Result<()> {
        let look = Look::music(s, light);
        let (old, was) = (std::mem::replace(&mut self.music, s.music.clone()), std::mem::replace(&mut self.look, look));
        let wider = std::mem::replace(&mut self.widest, s.form.width) != s.form.width;
        self.shell.set_look(&look, &was)?;
        if look.album != was.album { bend(&self.paint.motion, &self.art_shape, look.album)?; }
        self.draw_keys(look != was)?;
        if (look.tile, look.quiet) != (was.tile, was.quiet) && !matches!(self.song.as_ref().map(|s| &s.cover), Some(Cover::Ready(_))) { self.draw_art()?; }
        if (look.background, look.color) != (was.background, was.color) || light != was.light || wider { self.draw_ground()?; }
        if self.music.badge != old.badge || (look.color, look.tile, look.text) != (was.color, was.tile, was.text) { let had = self.song.as_ref().is_some_and(|s| shows_app(s, &old)); self.draw_app(Some(had))?; }
        self.lines.flow = flow(&self.music, self.playing());
        if (look.title, look.text, look.quiet) != (was.title, was.text, was.quiet) || self.music.artist != old.artist || self.music.arrange != old.arrange || self.music.pace != old.pace { self.measure()?; self.pending.get_or_insert(Change::Refit); }
        else if (self.music.scroll, self.music.rest) != (old.scroll, old.rest) { self.lines.scroll()?; }
        if self.music.paused != old.paused { self.away = false; self.wait_for_music(); }
        Ok(())
    }

    pub fn playing(&self) -> bool { self.song.as_ref().is_some_and(|s| s.playing) }

    fn draw_keys(&mut self, all: bool) -> Result<()> {
        let b = self.music.buttons;
        let icon = Font::new(Face::Icon, b.icon(), b.icon(), false);
        let can = self.song.as_ref().map_or([true; 3], |s| [s.can_previous, s.can_toggle, s.can_next]);
        let key = |i: usize| Key { ink: [PREVIOUS, if self.playing() { PAUSE } else { PLAY }, NEXT][i].into(), font: icon, w: b.side(), dress: Dress::Bare, on: can[i] };
        let rack = match self.music.arrange {
            Arrange::Beside => Rack { top: (HEIGHT - b.side()) / 2.0, high: b.side(), from: f32::MIN, gap: 0.0 },
            Arrange::Below => Rack { top: 20.0, high: 18.0, from: 19.0, gap: 0.0 },
        };
        self.keys.set(&[key(0), key(1), key(2)], rack, &self.look, self.scale, all)
    }

    /// The colour of the card at its right end. None: it has no background.
    pub fn end_color(&self) -> Option<Color> {
        match (self.look.background, self.song.as_ref().map(|s| &s.cover)) {
            (Background::Own, _) => Some(solid(self.look.color)),
            (kind @ (Background::Cover | Background::CoverColor), Some(Cover::Ready(p))) => backdrop::paint(kind, p, self.look.light, 24, 1).as_chunks::<4>().0.last().map(|&[b, g, r, _]| Color { A: 255, R: r, G: g, B: b }),
            _ => None,
        }
    }

    fn draw_ground(&self) -> Result<()> {
        self.timers.set(SETTLE, 500);
        self.shell.set_ground(match (self.look.background, self.song.as_ref().map(|s| &s.cover)) {
            (Background::Own, _) => Some(self.paint.c.CreateColorBrushWithColor(solid(self.look.color))?.cast()?),
            (kind @ (Background::Cover | Background::CoverColor), Some(Cover::Ready(p))) => Some(self.paint.backdrop(kind, p, self.look.light, (self.widest, HEIGHT), self.scale)?.cast()?),
            _ => None,
        })
    }

    fn draw_art(&self) -> Result<()> {
        if let Some(Cover::Ready(p)) = self.song.as_ref().map(|s| &s.cover) { return self.change_art(self.paint.picture(p, ALBUM, self.scale)?.cast()?, None) }
        let note = self.paint.text(NOTE, Font::ICON, self.look.quiet, (ALBUM, ALBUM), self.scale)?;
        self.change_art(self.paint.c.CreateColorBrushWithColor(self.look.tile)?.cast()?, Some(note))
    }

    /// `had`: whether the icon was there before. Without it nothing moves.
    fn draw_app(&self, had: Option<bool>) -> Result<()> {
        let song = self.song.as_ref().filter(|s| shows_app(s, &self.music));
        if let Some(s) = song {
            let layers = self.app.Children()?;
            layers.RemoveAll()?;
            layers.InsertAtTop(&list::icon(&self.paint, &s.icon, &self.look, APP, self.scale)?)?;
        }
        let (on, m) = (song.is_some(), &self.paint.motion);
        if had == Some(on) { return Ok(()) }
        let how = if had.is_some() { Go::Glide(0.0) } else { Go::Jump };
        m.go(&self.app, h!("Opacity"), on as u8 as f32, FX, how)?;
        for axis in [h!("Scale.X"), h!("Scale.Y")] { m.go(&self.app, axis, if on { 1.0 } else { 0.6 }, GLIDE, how)?; }
        Ok(())
    }

    fn change_art(&self, brush: CompositionBrush, note: Option<CompositionSurfaceBrush>) -> Result<()> {
        let layers = self.art.Children()?;
        only_newest(&layers)?;
        let new = self.paint.c.CreateContainerVisual()?;
        for b in [Some(brush), note.map(|n| n.cast()).transpose()?].into_iter().flatten() {
            let v = self.paint.c.CreateSpriteVisual()?;
            v.SetSize(v2(ALBUM, ALBUM))?;
            v.SetBrush(&b)?;
            new.Children()?.InsertAtTop(&v)?;
        }
        // The old cover stays opaque underneath, so there is no dark dip.
        if layers.Count()? > 0 {
            new.SetOpacity(0.0)?;
            self.paint.motion.spring(&new, h!("Opacity"), 1.0, FX)?;
        }
        layers.InsertAtTop(&new)?;
        self.timers.set(SETTLE, 500);
        Ok(())
    }

    fn measure(&mut self) -> Result<()> {
        if let Some(s) = &self.song { self.text = lines::wants(&self.paint, &rows(s, &self.music, &self.look))?; }
        Ok(())
    }

    /// Starts to count the minutes a paused card stays.
    fn wait_for_music(&self) {
        if self.song.is_none() || self.playing() || self.music.paused == 0 || self.away { self.timers.stop(PAUSED) } else { self.timers.set(PAUSED, self.music.paused * 60_000) }
    }

    /// Says whether another song has begun.
    pub fn set_song(&mut self, song: Option<Song>) -> Result<bool> {
        let Some(mut new) = song else { self.song = None; return Ok(false) };
        if let Some(playing) = self.expected { new.playing = playing; }
        let old = self.song.replace(new.clone());
        let changed = |f: fn(&Song, &Song) -> bool| old.as_ref().is_none_or(|o| f(o, &new));
        let other = changed(|a, b| (&a.key.title, &a.key.artist) != (&b.key.title, &b.key.artist));
        if other {
            let side = self.skipped.take().filter(|(_, t)| t.elapsed().as_secs() < 3).map_or(0.0, |(d, _)| d);
            self.pending = Some(if old.is_some() { Change::New(side) } else { Change::First });
            self.measure()?;
        }
        // While a new cover is on its way, the old one stays.
        if changed(|a, b| a.cover != b.cover) && !(new.cover == Cover::Waiting && old.is_some()) {
            self.draw_art()?;
            self.draw_ground()?;
        }
        let had = old.as_ref().map(|o| shows_app(o, &self.music));
        if had != Some(shows_app(&new, &self.music)) || changed(|a, b| a.icon != b.icon) { self.draw_app(had)?; }
        if changed(|a, b| a.playing != b.playing) {
            self.paint.motion.spring(&self.art, h!("Opacity"), if new.playing { 1.0 } else { 0.55 }, FX)?;
            if new.playing { self.away = false; }
            self.lines.flow = flow(&self.music, new.playing);
            self.lines.scroll()?;
            self.wait_for_music();
        }
        self.draw_keys(false)?;
        Ok(other && old.is_some() && new.playing)
    }

    pub fn leave(&mut self) -> Result<()> {
        if !std::mem::replace(&mut self.hover, false) { return Ok(()) }
        self.keys.press(None)?;
        self.keys.hover(None)?;
        self.shell.hover(false)
    }

    /// Shows the result of a command at once and remembers it until the player has answered.
    fn command(&mut self, c: Cmd) -> Result<Option<Cmd>> {
        let Some(s) = self.song.clone() else { return Ok(None) };
        let can = match c { Cmd::Previous => s.can_previous, Cmd::Next => s.can_next, _ => s.can_toggle };
        if !can { return Ok(None) }
        match c {
            Cmd::Next => self.skipped = Some((1.0, Instant::now())),
            Cmd::Previous => self.skipped = Some((-1.0, Instant::now())),
            _ => {
                self.expected = Some(!s.playing);
                self.timers.set(EXPECT, 800);
                self.set_song(Some(s))?;
            }
        }
        Ok(Some(c))
    }

    pub fn pointer(&mut self, p: Pointer) -> Result<Option<Act>> {
        match p {
            Pointer::Move(x, y) => {
                let hot = self.keys.at(x, y);
                self.keys.hover(hot)?;
                if !std::mem::replace(&mut self.hover, true) {
                    self.shell.hover(true)?;
                    self.lines.read()?;
                    return Ok(Some(Act::Music(Cmd::Read)))
                }
                if self.keys.down().is_some() && hot != self.keys.down() { self.keys.press(None)?; }
            }
            Pointer::Leave => self.leave()?,
            Pointer::Down(x, y) => { let k = self.keys.at(x, y); self.keys.press(k)?; }
            Pointer::Up(x, y) => {
                let (down, at) = (self.keys.down(), self.keys.at(x, y));
                self.keys.press(None)?;
                return match (down, at) {
                    (Some(d), Some(i)) if d == i => Ok(self.command([Cmd::Previous, Cmd::Toggle, Cmd::Next][i])?.map(Act::Music)),
                    (None, None) if self.music.click == Click::Player || self.on_app(x, y) => Ok(self.song.is_some().then_some(Act::Above(Which::Music))),
                    (None, None) => Ok(self.song.as_ref().map(|s| Act::Source { app: s.key.app.clone(), title: s.key.title.clone() })),
                    _ => Ok(None),
                }
            }
            Pointer::Middle => return Ok(self.command(Cmd::Toggle)?.map(Act::Music)),
        }
        Ok(None)
    }

    fn on_app(&self, x: f32, y: f32) -> bool { [x, y].iter().all(|v| (AT..AT + APP).contains(v)) && self.song.as_ref().is_some_and(|s| shows_app(s, &self.music)) }

    pub fn timer(&mut self, id: usize) -> Result<Option<Act>> {
        if id >= LINES { self.lines.timer(id - LINES)?; return Ok(None) }
        self.timers.stop(id);
        match id {
            SETTLE => { only_newest(&self.art.Children()?)?; self.shell.tidy()?; }
            EXPECT => { self.expected = None; return Ok(Some(Act::Music(Cmd::Read))) }
            PAUSED => self.away = true,
            _ => {}
        }
        Ok(None)
    }
}

fn shows_app(s: &Song, m: &Music) -> bool { match m.badge { Badge::Always => true, Badge::Several => !s.others.is_empty(), Badge::Never => false } }

fn rows<'a>(s: &'a Song, m: &Music, look: &Look) -> Vec<Row<'a>> {
    let title = Span { text: &s.key.title, font: look.title, color: look.text };
    let artist = Span { text: if m.artist { &s.key.artist } else { "" }, font: Font::SMALL, color: look.quiet };
    match m.arrange {
        Arrange::Below => vec![Row { y: 2.0, spans: vec![title, artist], middle: true }],
        Arrange::Beside if artist.text.is_empty() => vec![Row { y: 11.0, spans: vec![title], middle: false }],
        Arrange::Beside => vec![Row { y: 3.0, spans: vec![title], middle: false }, Row { y: 21.0, spans: vec![artist], middle: false }],
    }
}

impl Drop for Player { fn drop(&mut self) { for id in 0..LINES { self.timers.stop(id); } } }
