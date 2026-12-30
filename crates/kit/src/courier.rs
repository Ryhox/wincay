//! The phone card. Files that are dropped on it go to a phone, and files that a phone has sent lie on it and can be taken off.
//! While files are held over it, it takes a colour, and while something is on its way it fills up.
use journal::Result;
use crate::draw::{Painter, Span};
use crate::exchange::{self, Lies, MOST, Moves, Shown, Whom, count};
use crate::lines::{self, Change, Flow, Lines, Row};
use crate::look::{Face, Font, Look, solid};
use crate::meter::SMALL_STEP;
use crate::parcel::NAME;
use crate::pile;
use crate::place::COVER_ONLY;
use crate::settings::{self, Background, Settings};
use crate::shell::{BESIDE, HEIGHT, MARK, Shell, TEXT_X, v2, v3};
use crate::spring::*;
use crate::stack::{Act, Pointer, Which};
use crate::timers::Timers;
use std::rc::Rc;
use windows::UI::Composition::*;
use windows::core::*;

/// What stands for a phone.
pub const PHONE: &str = "\u{E8EA}";
/// The picture comes a little towards the files that are held over it.
const REACH: f32 = 1.12;

const SETTLE: usize = 0;
const LINES: usize = 1;
pub const TIMERS: usize = LINES + lines::TIMERS;

/// What the card is about. Whatever the user is just doing goes first.
#[derive(Debug, PartialEq)]
enum What<'a> { Over(usize, bool), Moves(&'a Moves), Files, Idle }

fn what(s: &Shown) -> What<'_> {
    match (s.over, &s.moves) { (Some((n, room)), _) => What::Over(n, room), (_, Some(m)) => What::Moves(m), _ if s.files.is_empty() => What::Idle, _ => What::Files }
}

pub struct Courier {
    paint: Rc<Painter>,
    timers: Timers,
    phone: settings::Phone,
    look: Look,
    scale: f32,
    shell: Shell,
    /// The colour while files are held over the card, or as far as they have come.
    fill: SpriteVisual,
    share: f32,
    filled: bool,
    art: ContainerVisual,
    lines: Lines,
    shown: Shown,
    /// Width of the text without a limit, and what there is room for.
    text: f32,
    area: f32,
    pending: Option<Change>,
    width: f32,
    hover: bool,
    /// The mouse was pressed here.
    down: bool,
}

impl Courier {
    pub fn new(paint: Rc<Painter>, timers: Timers, s: &Settings, light: bool, scale: f32) -> Result<Self> {
        let c = paint.c.clone();
        let look = Look::phone(s, light);
        let shell = Shell::new(paint.clone(), &look)?;
        let fill = c.CreateSpriteVisual()?;
        fill.SetRelativeSizeAdjustment(v2(1.0, 1.0))?;
        fill.SetOpacity(0.0)?;
        shell.under.Children()?.InsertAtTop(&fill)?;
        let art = c.CreateContainerVisual()?;
        art.SetSize(v2(MARK, MARK))?;
        art.SetOffset(v3((HEIGHT - MARK) / 2.0, (HEIGHT - MARK) / 2.0))?;
        art.SetCenterPoint(v3(MARK / 2.0, MARK / 2.0))?;
        let lines = Lines::new(paint.clone(), timers.from(LINES), Flow { always: false, pace: 32.0, rest: 2.5 })?;
        lines.visual.SetOffset(v3(TEXT_X.0, 0.0))?;
        shell.fill(&[art.cast()?, lines.visual.cast()?])?;
        let mut p = Self {
            paint, timers, phone: s.phone.clone(), look, scale, shell, fill, share: 1.0, filled: false, art, lines, shown: Shown::default(), text: 0.0, area: 0.0, pending: Some(Change::First), width: 0.0, 
            hover: false, down: false,
        };
        p.draw_ground()?;
        p.redraw()?;
        Ok(p)
    }

    pub fn visual(&self) -> &ContainerVisual { &self.shell.body }
    pub fn shown(&self) -> &Shown { &self.shown }
    pub fn mark(&self) -> Option<(&ContainerVisual, f32)> { Some((&self.art, MARK)) }
    /// The files on it are what it is about, so the user can take them off.
    pub fn is_loose(&self) -> bool { what(&self.shown) == What::Files }

    /// The width it would like. Whether it is there at all the stack decides.
    pub fn wants(&self, room: f32) -> f32 {
        if room < COVER_ONLY { return 0.0 }
        (TEXT_X.0 + self.text + BESIDE.0 + BESIDE.1).min(room)
    }

    /// Takes the width the stack has decided on.
    pub fn fit(&mut self, width: f32, how: Go) -> Result<()> {
        if width != self.width { self.width = width; self.shell.set_width(width, how)?; }
        let area = (width - TEXT_X.0 - BESIDE.0 - BESIDE.1).max(0.0);
        if area != self.area { self.lines.set_area(area, if self.area == 0.0 { Go::Jump } else { how })?; self.pending.get_or_insert(Change::Refit); }
        self.area = area;
        let Some(change) = self.pending.take() else { return Ok(()) };
        let (title, below) = says(&self.shown);
        self.lines.show(&rows(&title, &below, &self.look), area, how, change, self.scale)
    }

    pub fn set_seen(&mut self, on: bool) -> Result<()> { self.lines.set_seen(on) }

    pub fn set_scale(&mut self, scale: f32) -> Result<()> {
        if scale == self.scale { return Ok(()) }
        self.scale = scale;
        self.redraw()
    }

    pub fn set_style(&mut self, s: &Settings, light: bool) -> Result<()> {
        let look = Look::phone(s, light);
        let (old, was) = (std::mem::replace(&mut self.phone, s.phone.clone()), std::mem::replace(&mut self.look, look));
        if old == self.phone && look == was { return Ok(()) }
        self.shell.set_look(&look, &was)?;
        if (look.background, look.color) != (was.background, was.color) { self.draw_ground()?; }
        self.redraw()
    }

    fn redraw(&mut self) -> Result<()> {
        self.pending.get_or_insert(Change::Refit);
        self.fill.SetBrush(&self.paint.c.CreateColorBrushWithColor(self.look.wash(self.phone.color))?)?;
        self.draw_art(Go::Jump)?;
        self.measure()
    }

    fn measure(&mut self) -> Result<()> {
        // A longer name scrolls, so that it makes the other cards no wider.
        let (title, below) = says(&self.shown);
        self.text = lines::wants(&self.paint, &rows(&title, &below, &self.look))?.min(NAME);
        Ok(())
    }

    pub fn set_shown(&mut self, new: &Shown) -> Result<()> {
        if *new == self.shown { return Ok(()) }
        let old = std::mem::replace(&mut self.shown, new.clone());
        self.show_fill()?;
        let (is, was) = (what(new), what(&old));
        if matches!(is, What::Over(..)) != matches!(was, What::Over(..)) {
            for axis in [h!("Scale.X"), h!("Scale.Y")] { self.paint.motion.spring(&self.art, axis, if matches!(is, What::Over(..)) { REACH } else { 1.0 }, GLIDE)?; }
        }
        if (pictured(new), &new.files) != (pictured(&old), &old.files) { self.draw_art(Go::Glide(0.0))?; }
        let same = says(new) == says(&old);
        // Only the number has gone on.
        let counts = matches!((is, was), (What::Moves(a), What::Moves(b)) if (&a.phone, a.comes, a.count) == (&b.phone, b.comes, b.count));
        if !same { self.pending = Some(if counts { Change::Refit } else { Change::New(0.0) }); }
        self.measure()
    }

    /// How much of the card has the colour.
    fn show_fill(&mut self) -> Result<()> {
        let to = match what(&self.shown) { What::Over(..) => Some(1.0), What::Moves(m) => Some(m.share), _ => None };
        let was = std::mem::replace(&mut self.filled, to.is_some());
        if was != self.filled { self.paint.motion.spring(&self.fill, h!("Opacity"), self.filled as u8 as f32, FX)?; }
        let Some(to) = to else { return Ok(()) };
        let step = (to - std::mem::replace(&mut self.share, to)).abs();
        if was && step >= SMALL_STEP { return self.paint.motion.spring(&self.fill, h!("Scale.X"), to, 2.0 * GLIDE) }
        self.fill.StopAnimation(h!("Scale.X"))?;
        Ok(self.fill.SetScale(v3(to, 1.0))?)
    }

    fn draw_ground(&self) -> Result<()> {
        self.timers.set(SETTLE, 500);
        self.shell.set_ground(if self.look.background == Background::Own { Some(self.paint.c.CreateColorBrushWithColor(solid(self.look.color))?.cast()?) } else { None })
    }

    fn draw_art(&self, how: Go) -> Result<()> {
        let photos = self.phone.photos;
        let new = if pictured(&self.shown) { pile::fan(&self.paint, &self.shown.files, photos, &self.look, MARK, self.scale)? }
            else { sign(&self.paint, &self.look, self.scale)? };
        let (m, layers) = (&self.paint.motion, self.art.Children()?);
        self.only_newest()?;
        if how == Go::Jump { layers.RemoveAll()?; } else {
            if let Ok(old) = layers.First()?.Current() { m.spring(&old, h!("Opacity"), 0.0, FX_FAST)?; }
            new.SetOpacity(0.0)?;
            m.spring(&new, h!("Opacity"), 1.0, FX)?;
            self.timers.set(SETTLE, 500);
        }
        Ok(layers.InsertAtTop(&new)?)
    }

    fn only_newest(&self) -> Result<()> { crate::shell::only_newest(&self.art.Children()?) }

    pub fn leave(&mut self) -> Result<()> {
        self.down = false;
        if !std::mem::replace(&mut self.hover, false) { return Ok(()) }
        self.shell.hover(false)
    }

    pub fn pointer(&mut self, p: Pointer) -> Result<Option<Act>> {
        match p {
            Pointer::Move(..) => if !std::mem::replace(&mut self.hover, true) { self.shell.hover(true)?; self.lines.read()?; return Ok(Some(Act::Look(Which::Phone))) },
            Pointer::Leave => self.leave()?,
            Pointer::Down(..) => self.down = true,
            Pointer::Up(..) => if std::mem::take(&mut self.down) { return Ok(Some(Act::Above(Which::Phone))) },
            Pointer::Middle => {}
        }
        Ok(None)
    }

    pub fn timer(&mut self, id: usize) -> Result<Option<Act>> {
        match id {
            LINES.. => self.lines.timer(id - LINES)?,
            _ => { self.timers.stop(id); self.shell.tidy()?; self.only_newest()?; }
        }
        Ok(None)
    }
}

impl Drop for Courier { fn drop(&mut self) { self.timers.stop(SETTLE); } }

/// The files themselves are to be seen, and not the sign for a phone.
fn pictured(s: &Shown) -> bool { !s.files.is_empty() && matches!(what(s), What::Over(..) | What::Files) }

/// Both lines of the card.
pub fn says(s: &Shown) -> (String, String) {
    match what(s) {
        What::Over(n, true) => ("Drop to send".into(), count(n)),
        What::Over(_, false) => ("Too many".into(), format!("{MOST} files at most")),
        What::Moves(m) => (format!("{} {}", if m.comes { "From" } else { "To" }, m.phone), format!("{}, {:.0}%", count(m.count), (m.share * 100.0).floor())),
        What::Files => (exchange::title(&s.files), match (&s.lies, &s.whom) {
            (Lies::From(p), _) => format!("From {p}, {}", exchange::below(&s.files)),
            (Lies::Sent(p), _) => format!("Sent to {p}"),
            (_, Whom::Here(p)) => format!("Ready on {p}"),
            (_, Whom::Known(p)) => format!("Waits for {p}"),
            (_, Whom::Several) => "Waits for your phone".into(),
            (_, Whom::Nobody) => "Click to connect a phone".into(),
        }),
        What::Idle => match &s.whom {
            Whom::Here(p) => (p.clone(), "Connected, drop files here".into()),
            // It gets them as soon as its page is open again, so nothing is missing here.
            Whom::Known(p) => (p.clone(), "Drop files here".into()),
            Whom::Several | Whom::Nobody => ("Phone".into(), "Drop files here".into()),
        },
    }
}

fn rows<'a>(title: &'a str, below: &'a str, look: &Look) -> [Row<'a>; 2] {
    [Row { y: 3.0, spans: vec![Span { text: title, font: look.title, color: look.text }], middle: false }, Row { y: 21.0, spans: vec![Span { text: below, font: Font::SMALL, color: look.quiet }], middle: false }]
}

fn sign(paint: &Painter, look: &Look, scale: f32) -> Result<ContainerVisual> {
    let v = paint.c.CreateSpriteVisual()?;
    v.SetSize(v2(MARK, MARK))?;
    v.SetBrush(&paint.text(PHONE, Font::new(Face::Icon, 20.0, 20.0, false), look.text, (MARK, MARK), scale)?)?;
    Ok(v.cast()?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::downloads::{File, Whose};

    fn file(name: &str) -> File { File { name: name.into(), path: name.into(), size: 2048, at: 1, icon: None, photo: None, folder: None, whose: Whose::Card } }

    #[test]
    fn says_what_would_happen() {
        let s = |over| says(&Shown { over, ..Shown::default() });
        assert_eq!(s(None), ("Phone".into(), "Drop files here".into()));
        assert_eq!(says(&Shown { whom: Whom::Here("iPhone".into()), ..Shown::default() }), ("iPhone".into(), "Connected, drop files here".into()));
        assert_eq!(says(&Shown { whom: Whom::Known("iPhone".into()), ..Shown::default() }), ("iPhone".into(), "Drop files here".into()), "it only has its page closed");
        assert_eq!(s(Some((1, true))), ("Drop to send".into(), "1 file".into()));
        assert_eq!(s(Some((3, true))).1, "3 files");
        assert_eq!(s(Some((400, false))).1, "100 files at most");
    }

    #[test]
    fn says_where_the_files_are() {
        let s = |lies, whom| says(&Shown { files: vec![file("a.txt")], lies, whom, ..Shown::default() }).1;
        assert_eq!(s(Lies::Waits, Whom::Nobody), "Click to connect a phone");
        assert_eq!(s(Lies::Waits, Whom::Known("iPhone".into())), "Waits for iPhone");
        assert_eq!(s(Lies::Waits, Whom::Several), "Waits for your phone");
        assert_eq!(s(Lies::Waits, Whom::Here("iPhone".into())), "Ready on iPhone");
        assert_eq!(s(Lies::Sent("iPhone".into()), Whom::Nobody), "Sent to iPhone");
        assert_eq!(s(Lies::From("iPhone".into()), Whom::Nobody), "From iPhone, 2 KB");
    }

    #[test]
    fn what_the_user_does_goes_before_what_is_on_its_way() {
        let moves = Moves { phone: "iPhone".into(), comes: true, count: 3, size: 9, share: 0.459 };
        let s = Shown { files: vec![file("a.txt")], moves: Some(moves), ..Shown::default() };
        assert_eq!(says(&s), ("From iPhone".into(), "3 files, 45%".into()));
        assert_eq!(says(&s.with(Some(2))).0, "Drop to send");
    }
}
