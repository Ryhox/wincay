//! The downloads card: what is downloading right now, or the newest finished download with buttons to open it and to
//! show it in its folder. It is only there while there is one of both.
use journal::Result;
use crate::downloads::{Cmd, File, Shown, size};
use crate::loads::Load;
use crate::meter::SMALL_STEP;
use crate::song::Picture;
use crate::draw::{Painter, Span};
use crate::keys::{Dress, Key, Keys, Rack};
use crate::lines::{self, Change, Flow, Lines, Row};
use crate::look::{Face, Font, Look, solid};
use crate::place::COVER_ONLY;
use crate::settings::{self, Background, Downloads, Settings};
use crate::shell::{BESIDE, HEIGHT, MARK, Shell, TEXT_X, only_newest, rounded, v2, v3};
use crate::spring::*;
use crate::speeds::{self, Graph, Piece};
use crate::stack::{Act, Pointer, Which};
use crate::timers::Timers;
use std::rc::Rc;
use windows::UI::Composition::*;
use windows::core::*;

/// The buttons.
pub const SIDE: f32 = 28.0;
/// A longer name scrolls, so that it makes the other cards no wider.
pub const NAME: f32 = 150.0;
/// With less room than this the name is worth more than the buttons.
pub const MIN_TEXT: f32 = 60.0;

pub const OPEN: &str = "\u{E8E5}";
pub const FOLDER: &str = "\u{E838}";
pub const PAGE: &str = "\u{E8A5}";
const ARROW: &str = "\u{E896}";
pub const VISIT: &str = "\u{E8A7}";
/// How strong the icon of a paused download is, like the cover of paused music.
const RESTS: f32 = 0.55;
/// What the button of a running download does, said while the mouse is on it.
pub const VISITS: &str = "Show download";
/// With less room than this the speed is worth more than the button.
const MIN_NUMBERS: f32 = 90.0;

const SETTLE: usize = 0;
const LINES: usize = 1;
pub const TIMERS: usize = LINES + lines::TIMERS;

/// What the card is about.
enum What<'a> { Nothing, Load(&'a Load), File(&'a File) }

/// A download that has just been finished goes before those that are still running.
fn what(s: &Shown) -> What<'_> {
    match (&s.first, s.loads.all.first()) { (Some(f), l) if s.news.is_some() || l.is_none() => What::File(f), (_, Some(l)) => What::Load(l), _ => What::Nothing }
}

pub struct Parcel {
    paint: Rc<Painter>,
    timers: Timers,
    downloads: Downloads,
    look: Look,
    scale: f32,
    shell: Shell,
    /// How much of it is there, if that is known.
    fill: SpriteVisual,
    share: f32,
    /// How fast it has been, if its size is not known.
    graph: Graph,
    /// Amount and speed of what is downloading. Only drawn while they can be seen.
    numbers: ContainerVisual,
    said: (Vec<Piece>, f32, Option<&'static str>),
    seen: bool,
    art: ContainerVisual,
    shape: CompositionRoundedRectangleGeometry,
    lines: Lines,
    keys: Keys,
    shown: Shown,
    /// Width of the text without a limit, and what there is room for.
    text: f32,
    area: f32,
    pending: Option<Change>,
    width: f32,
    hint: Option<&'static str>,
    hover: bool,
    /// The mouse was pressed beside the buttons.
    beside: bool,
}

/// The buttons, and what each of them says and does.
fn buttons(s: &Shown) -> Vec<(&'static str, &'static str, Cmd)> {
    match what(s) {
        What::File(f) => vec![(OPEN, "Open", Cmd::Open(f.path.clone())), (FOLDER, "Show in folder", Cmd::Show(f.path.clone()))],
        What::Load(l) => l.home.iter().map(|h| (VISIT, VISITS, Cmd::Visit(h.clone()))).collect(),
        What::Nothing => vec![],
    }
}

impl Parcel {
    pub fn new(paint: Rc<Painter>, timers: Timers, s: &Settings, light: bool, scale: f32) -> Result<Self> {
        let c = paint.c.clone();
        let look = Look::downloads(s, light);
        let shell = Shell::new(paint.clone(), &look)?;
        let (fill, numbers) = (c.CreateSpriteVisual()?, c.CreateContainerVisual()?);
        fill.SetRelativeSizeAdjustment(v2(1.0, 1.0))?;
        fill.SetScale(v3(0.0, 1.0))?;
        fill.SetBrush(&c.CreateColorBrushWithColor(look.wash(s.downloads.color))?)?;
        let graph = Graph::new(paint.clone())?;
        for v in [&fill.cast::<Visual>()?, &graph.visual.cast()?] { shell.under.Children()?.InsertAtTop(v)?; }
        numbers.SetOffset(v3(TEXT_X.0, 21.0))?;
        let art = c.CreateContainerVisual()?;
        art.SetSize(v2(MARK, MARK))?;
        art.SetOffset(v3((HEIGHT - MARK) / 2.0, (HEIGHT - MARK) / 2.0))?;
        let shape = rounded(&c, &art, (MARK, MARK), 0.0)?;
        let lines = Lines::new(paint.clone(), timers.from(LINES), Flow { always: false, pace: 32.0, rest: 2.5 })?;
        lines.visual.SetOffset(v3(TEXT_X.0, 0.0))?;
        let keys = Keys::new(paint.clone())?;
        shell.fill(&[art.cast()?, lines.visual.cast()?, numbers.cast()?, keys.visual.cast()?])?;
        let mut p = Self { paint, timers, downloads: s.downloads.clone(), look, scale, shell, fill, share: 0.0, graph, numbers, said: Default::default(), seen: false, art, shape, lines, keys, shown: Shown::default(), text: 0.0, area: 0.0, pending: None, width: 0.0, hint: None, hover: false, beside: false };
        p.draw_ground()?;
        p.draw_keys(true)?;
        Ok(p)
    }

    pub fn visual(&self) -> &ContainerVisual { &self.shell.body }
    pub fn shown(&self) -> &Shown { &self.shown }
    /// The finished download it shows. The user can take that one off the card.
    pub fn file(&self) -> Option<&File> { match what(&self.shown) { What::File(f) => Some(f), _ => None } }
    pub fn mark(&self) -> Option<(&ContainerVisual, f32)> { Some((&self.art, MARK)) }

    fn row(&self) -> f32 { if self.downloads.parcel == settings::Parcel::Buttons { buttons(&self.shown).len() as f32 * SIDE } else { 0.0 } }

    /// The width it would like. 0: there is nothing to show.
    pub fn wants(&self, room: f32) -> f32 {
        if self.shown.is_empty() || room < COVER_ONLY { return 0.0 }
        let row = self.row();
        (TEXT_X.0 + self.text + BESIDE.0 + row + BESIDE.1).min(room)
    }

    /// Takes the width the stack has decided on. The buttons give way to the name if there is little room.
    pub fn fit(&mut self, width: f32, how: Go) -> Result<()> {
        if width != self.width { self.width = width; self.shell.set_width(width, how)?; }
        let row = self.row();
        let all = width - TEXT_X.0 - BESIDE.0 - BESIDE.1;
        let keys = row > 0.0 && all - row >= if matches!(what(&self.shown), What::Load(_)) { MIN_NUMBERS } else { MIN_TEXT };
        self.keys.place(width - BESIDE.1 - row, how)?;
        self.keys.show(keys, how)?;
        let area = (all - if keys { row } else { 0.0 }).max(0.0);
        if area != self.area { self.lines.set_area(area, if self.area == 0.0 { Go::Jump } else { how })?; self.pending.get_or_insert(Change::Refit); }
        self.area = area;
        let title = |text| Row { y: 3.0, spans: vec![Span { text, font: self.look.title, color: self.look.text }], middle: false };
        if let Some(change) = self.pending.take() {
            match what(&self.shown) {
                What::Nothing => {}
                What::Load(l) => self.lines.show(&[title(&l.title())], area, how, change, self.scale)?,
                What::File(f) => self.lines.show(&rows(f, &below(f, self.shown.more, self.hint), &self.look), area, how, change, self.scale)?,
            }
        }
        self.count()
    }

    /// Writes the numbers and fills the card, once a second while something is downloading.
    fn count(&mut self) -> Result<()> {
        if !self.seen { return Ok(()) }
        let (all, to, trail) = match what(&self.shown) {
            What::Load(l) => (speeds::fitting(&self.paint, speeds::pieces(l, &self.shown.loads), &speeds::SMALL, self.area), l.share().unwrap_or(0.0), if l.share().is_none() && !l.paused { &self.shown.loads.trail[..] } else { &[] }),
            What::File(_) => (vec![], 0.0, &[][..]),
            What::Nothing => return Ok(()),
        };
        let color = self.downloads.color;
        self.graph.show(trail, &self.look, color, true, (self.width, HEIGHT), self.scale)?;
        let hint = self.hint.filter(|_| matches!(what(&self.shown), What::Load(_)));
        if (&all, self.area, hint) != (&self.said.0, self.said.1, self.said.2) {
            self.said = (all, self.area, hint);
            let new = match hint {
                Some(h) => self.paint.label(h, Font::SMALL, self.look.quiet, (self.area.max(1.0), Font::SMALL.line), self.scale)?,
                None => speeds::row(&self.paint, &self.said.0, &self.look, color, &speeds::SMALL, self.area, self.scale)?,
            };
            crate::shell::swap(&self.paint.motion, &self.numbers, &new, Go::Jump)?;
        }
        let step = (to - std::mem::replace(&mut self.share, to)).abs();
        if step == 0.0 { return Ok(()) }
        if step >= SMALL_STEP { return self.paint.motion.spring(&self.fill, h!("Scale.X"), to, 2.0 * GLIDE) }
        self.fill.StopAnimation(h!("Scale.X"))?;
        Ok(self.fill.SetScale(v3(to, 1.0))?)
    }

    /// Whether anybody can see the card.
    pub fn set_seen(&mut self, on: bool) -> Result<()> { self.lines.set_seen(on)?; if std::mem::replace(&mut self.seen, on) != on && on { self.count() } else { Ok(()) } }

    pub fn set_scale(&mut self, scale: f32) -> Result<()> {
        if scale == self.scale { return Ok(()) }
        self.scale = scale;
        self.redraw()
    }

    pub fn set_style(&mut self, s: &Settings, light: bool) -> Result<()> {
        let look = Look::downloads(s, light);
        let (old, was) = (std::mem::replace(&mut self.downloads, s.downloads.clone()), std::mem::replace(&mut self.look, look));
        if old == self.downloads && look == was { return Ok(()) }
        self.shell.set_look(&look, &was)?;
        if (look.background, look.color) != (was.background, was.color) { self.draw_ground()?; }
        self.redraw()
    }

    fn redraw(&mut self) -> Result<()> {
        self.pending.get_or_insert(Change::Refit);
        self.said = Default::default();
        self.graph.forget();
        self.fill.SetBrush(&self.paint.c.CreateColorBrushWithColor(self.look.wash(self.downloads.color))?)?;
        self.draw_keys(true)?;
        self.draw_art(Go::Jump)?;
        self.measure()
    }

    fn measure(&mut self) -> Result<()> {
        // The hint never makes the card wider.
        // A longer name scrolls, so that it makes the other cards no wider.
        match what(&self.shown) {
            What::File(f) => self.text = lines::wants(&self.paint, &rows(f, &below(f, self.shown.more, None), &self.look))?.min(NAME),
            What::Load(l) => self.text = self.paint.measure(&l.title(), self.look.title)?.min(NAME).max(speeds::longest(&self.paint, &speeds::pieces(l, &self.shown.loads), &speeds::SMALL)).ceil(),
            What::Nothing => {}
        }
        Ok(())
    }

    pub fn set_shown(&mut self, new: &Shown) -> Result<()> {
        if *new == self.shown { return Ok(()) }
        let old = std::mem::replace(&mut self.shown, new.clone());
        let (same, small) = match (what(&old), what(new)) {
            (_, What::Nothing) => return Ok(()),
            // Only the numbers are different, and the stack asks for those with every new width.
            (What::Load(a), What::Load(b)) => (a.title() == b.title() && a.icon.is_some() == b.icon.is_some() && a.home == b.home, a.paused == b.paused),
            (What::File(a), What::File(b)) => (a == b, old.more == new.more),
            _ => (false, false),
        };
        if same && small { return Ok(()) }
        let first = old.is_empty();
        self.pending = Some(if first { Change::First } else if same { Change::Refit } else { Change::New(0.0) });
        self.draw_keys(false)?;
        self.show_hint();
        if !same { self.draw_art(if first { Go::Jump } else { Go::Glide(0.0) })?; }
        self.paint.motion.spring(&self.art, h!("Opacity"), if matches!(what(new), What::Load(l) if l.paused) { RESTS } else { 1.0 }, FX)?;
        self.measure()
    }

    fn draw_ground(&self) -> Result<()> {
        self.timers.set(SETTLE, 500);
        self.shell.set_ground(if self.look.background == Background::Own { Some(self.paint.c.CreateColorBrushWithColor(solid(self.look.color))?.cast()?) } else { None })
    }

    fn draw_keys(&mut self, all: bool) -> Result<()> {
        let key = |ink: &'static str| Key { ink: ink.into(), font: Font::new(Face::Icon, 14.0, 14.0, false), w: SIDE, dress: Dress::Bare, on: true };
        let keys: Vec<_> = buttons(&self.shown).iter().map(|b| key(b.0)).collect();
        self.keys.set(&keys, Rack { top: (HEIGHT - SIDE) / 2.0, high: SIDE, from: f32::MIN, gap: 0.0 }, &self.look, self.scale, all)
    }

    fn draw_art(&self, how: Go) -> Result<()> {
        let (photo, new) = match what(&self.shown) {
            What::Nothing => return Ok(()),
            What::Load(l) => (false, icon(&self.paint, l.icon.as_deref(), ARROW, &self.look, MARK, self.scale)?),
            What::File(f) => (self.downloads.photos && f.photo.is_some(), art(&self.paint, f, self.downloads.photos, &self.look, MARK, self.scale)?),
        };
        self.shape.SetCornerRadius(v2(1.0, 1.0) * if photo { self.look.inner_radius } else { 0.0 })?;
        if how != Go::Jump { self.timers.set(SETTLE, 500); }
        crate::shell::swap(&self.paint.motion, &self.art, &new, how)
    }

    fn show_hint(&mut self) {
        let hint = self.keys.hot().and_then(|i| buttons(&self.shown).get(i).map(|b| b.1));
        if std::mem::replace(&mut self.hint, hint) != hint { self.pending.get_or_insert(Change::Refit); }
    }

    pub fn leave(&mut self) -> Result<()> {
        if !std::mem::replace(&mut self.hover, false) { return Ok(()) }
        self.keys.press(None)?;
        self.keys.hover(None)?;
        self.show_hint();
        self.shell.hover(false)
    }

    pub fn pointer(&mut self, p: Pointer) -> Result<Option<Act>> {
        match p {
            Pointer::Move(x, y) => {
                let hot = self.keys.at(x, y);
                self.keys.hover(hot)?;
                self.show_hint();
                if self.keys.down().is_some() && hot != self.keys.down() { self.keys.press(None)?; }
                if !std::mem::replace(&mut self.hover, true) { self.shell.hover(true)?; self.lines.read()?; return Ok(Some(Act::Look(Which::Downloads))) }
            }
            Pointer::Leave => self.leave()?,
            Pointer::Down(x, y) => { let k = self.keys.at(x, y); self.beside = k.is_none(); self.keys.press(k)?; }
            Pointer::Up(x, y) => {
                let (down, up) = (self.keys.down(), self.keys.at(x, y));
                self.keys.press(None)?;
                if std::mem::take(&mut self.beside) && up.is_none() { return Ok(Some(Act::Above(Which::Downloads))) }
                return Ok(up.filter(|_| down == up).and_then(|i| buttons(&self.shown).into_iter().nth(i)).map(|b| Act::File(b.2)))
            }
            Pointer::Middle => {}
        }
        Ok(None)
    }

    pub fn timer(&mut self, id: usize) -> Result<Option<Act>> {
        if id >= LINES { self.lines.timer(id - LINES)?; return Ok(None) }
        self.timers.stop(id);
        self.shell.tidy()?;
        only_newest(&self.art.Children()?)?;
        Ok(None)
    }
}

impl Drop for Parcel { fn drop(&mut self) { self.timers.stop(SETTLE); } }

/// The picture itself, the icon of its kind, or a page if there is neither.
pub fn art(paint: &Painter, f: &File, photos: bool, look: &Look, side: f32, scale: f32) -> Result<SpriteVisual> {
    icon(paint, f.photo.as_deref().filter(|_| photos).or(f.icon.as_deref()), PAGE, look, side, scale)
}

/// The picture, or the sign if there is none.
fn icon(paint: &Painter, picture: Option<&Picture>, sign: &str, look: &Look, side: f32, scale: f32) -> Result<SpriteVisual> {
    let v = paint.c.CreateSpriteVisual()?;
    v.SetSize(v2(side, side))?;
    v.SetBrush(&match picture { Some(p) => paint.picture(p, side, scale)?, None => paint.text(sign, Font::new(Face::Icon, 20.0, 20.0, false), look.text, (side, side), scale)? })?;
    Ok(v)
}

/// What stands for a download that is running.
pub fn load_art(paint: &Painter, l: &Load, look: &Look, side: f32, scale: f32) -> Result<SpriteVisual> { icon(paint, l.icon.as_deref(), ARROW, look, side, scale) }

/// "3.4 MB, 2 more".
fn below(f: &File, more: usize, hint: Option<&str>) -> String {
    match (hint, more) { (Some(h), _) => h.into(), (_, 0) => size(f.size), (_, n) => format!("{}, {n} more", size(f.size)) }
}

fn rows<'a>(f: &'a File, below: &'a str, look: &Look) -> [Row<'a>; 2] {
    [Row { y: 3.0, spans: vec![Span { text: &f.name, font: look.title, color: look.text }], middle: false }, Row { y: 21.0, spans: vec![Span { text: below, font: Font::SMALL, color: look.quiet }], middle: false }]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_was_just_finished_goes_before_what_is_running() {
        let mut s = crate::downloads::samples(1_800_000_000_000).shown(1_800_000_000_000);
        s.loads = crate::downloads::running();
        s.news = None;
        assert!(matches!(what(&s), What::Load(_)));
        s.news = Some(1);
        assert!(matches!(what(&s), What::File(_)));
    }

    #[test]
    fn says_how_large_it_is_and_how_many_there_are() {
        let d = crate::downloads::samples(1_800_000_000_000);
        let f = &d.all()[0];
        assert_eq!(below(f, 0, None), "3.2 MB");
        assert_eq!(below(f, 2, None), "3.2 MB, 2 more");
        assert_eq!(below(f, 2, Some("Show in folder")), "Show in folder");
    }
}
