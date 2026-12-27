//! The Claude card: the logo, what the sessions do or want, and how much of the plan is used. News put their own icon
//! in place of the logo, in the colour the edge has for them. Like the music card it has no window of its own.
use crate::answers::{self, Answers};
use crate::draw::{Painter, Span};
use crate::lines::{self, Change, Flow, Lines, Row};
use crate::logo;
use crate::look::{Face, Font, Look, solid};
use crate::meter::Gauge;
use crate::numbers::{self, Entry, Numbers};
use crate::place::COVER_ONLY;
use crate::settings::{Background, Claude, Meter, Moment, Settings};
use crate::shell::{HEIGHT, Shell, only_newest, v2, v3};
use crate::spring::*;
use crate::stack::{Act, Pointer};
use crate::timers::Timers;
use crate::words::View;
use claude::line::Answer;
use std::rc::Rc;
use windows::UI::Composition::*;
use windows::core::*;

/// The logo has the place the album has on the music card.
const MARK: f32 = 32.0;
const RINGS: [(f32, f32); 2] = [(32.0, 3.0), (23.0, 2.5)];
/// Where the text begins beside the rings and beside the smaller logo, so that the gap is as wide as on the music card.
const TEXT_X: (f32, f32) = (46.0, 40.0);
const MIN_TEXT: f32 = 60.0;
/// Even short text gets this much room.
const TEXT: f32 = 110.0;
/// Up to the right end of the card.
const END: f32 = 12.0;
const BUTTON: f32 = 28.0;
/// Between the text and the buttons, and behind them.
const BESIDE: (f32, f32) = (8.0, 6.0);

const SETTLE: usize = 0;
const ANSWERS: usize = 1;
const TITLE: usize = ANSWERS + answers::TIMERS;
const LINE: usize = TITLE + lines::TIMERS;
pub const TIMERS: usize = LINE + lines::TIMERS;

/// One row of text. Each changes on its own: the name stays while the work goes on.
struct Text { lines: Lines, wide: f32, pending: Option<Change> }

pub struct Agent {
    paint: Rc<Painter>,
    timers: Timers,
    claude: Claude,
    look: Look,
    scale: f32,
    shell: Shell,
    mark: ContainerVisual,
    rings: [Gauge; 2],
    entries: Vec<Entry>,
    numbers: Numbers,
    /// Their width.
    side: f32,
    /// Where they are, if there is room for them.
    numbers_at: Option<f32>,
    title: Text,
    line: Text,
    answers: Answers,
    view: View,
    width: f32,
    area: f32,
    /// Shown instead of the note while the mouse is on a button.
    hint: Option<&'static str>,
    hover: bool,
    /// The mouse was pressed beside the buttons.
    beside: bool,
}

/// The text and what is beside it. The text needs some room, then the numbers, then the buttons.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Fit { area: f32, side: bool, keys: bool }

/// `from`: where the text begins.
fn plan(width: f32, from: f32, side: f32, keys: f32) -> Fit {
    for (side, keys) in [(side, keys), (0.0, keys), (0.0, 0.0)] {
        let tail = if side > 0.0 { END + side } else { 0.0 } + if keys > 0.0 { BESIDE.0 + keys + BESIDE.1 } else { END };
        let area = width - from - tail;
        if area >= MIN_TEXT { return Fit { area, side: side > 0.0, keys: keys > 0.0 } }
    }
    Fit { area: 0.0, side: false, keys: false }
}

impl Agent {
    pub fn new(paint: Rc<Painter>, timers: Timers, s: &Settings, light: bool, scale: f32) -> Result<Self> {
        let c = paint.c.clone();
        let look = Look::claude(s, light);
        let shell = Shell::new(paint.clone(), &look)?;
        let rings = [Gauge::ring(paint.clone(), RINGS[0].0, RINGS[0].1)?, Gauge::ring(paint.clone(), RINGS[1].0, RINGS[1].1)?];
        for (r, (side, _)) in rings.iter().zip(RINGS) { r.visual.SetOffset(v3((HEIGHT - side) / 2.0, (HEIGHT - side) / 2.0))?; }
        let text = |first: usize| -> Result<Text> { Ok(Text { lines: Lines::new(paint.clone(), timers.from(first), Flow { always: false, pace: 32.0, rest: 2.5 })?, wide: 0.0, pending: None }) };
        let (mark, numbers, title, line) = (c.CreateContainerVisual()?, Numbers::new(paint.clone())?, text(TITLE)?, text(LINE)?);
        mark.SetSize(v2(MARK, MARK))?;
        mark.SetOffset(v3(4.0, 4.0))?;
        let answers = Answers::new(paint.clone(), timers.from(ANSWERS), (HEIGHT - BUTTON) / 2.0)?;
        shell.fill(&[rings[0].visual.clone(), rings[1].visual.clone(), mark.cast()?, title.lines.visual.cast()?, line.lines.visual.cast()?, numbers.visual.cast()?, answers.visual().cast()?])?;
        let mut a = Self {
            paint, timers, claude: s.claude.clone(), look, scale, shell, mark, rings, entries: vec![], numbers, side: 0.0, numbers_at: None, title, line, answers,
            view: View::default(), width: 0.0, area: 0.0, hint: None, hover: false, beside: false,
        };
        a.draw_ground()?;
        a.redraw()?;
        Ok(a)
    }

    pub fn visual(&self) -> &ContainerVisual { &self.shell.body }
    pub fn view(&self) -> &View { &self.view }

    /// The width it would like. 0: nothing to show.
    pub fn wants(&self, room: f32) -> f32 {
        if !self.view.open && !self.claude.idle || self.view.title.is_empty() || room < COVER_ONLY { return 0.0 }
        // The name, and what the user has to read. What Claude is doing changes too often, so that scrolls instead.
        let (keys, side) = self.beside();
        let text = if keys > 0.0 || self.view.front || self.view.sign.is_some() { self.title.wide.max(self.line.wide) } else { self.title.wide };
        (self.text_x() + text.max(TEXT) + if keys > 0.0 { BESIDE.0 + keys + BESIDE.1 } else if side > 0.0 { END + side + END } else { END }).min(room)
    }

    /// Width of the buttons and of the numbers. Buttons take the place of the numbers, and so does a question, which
    /// needs all the room there is.
    fn beside(&self) -> (f32, f32) { if self.view.ask.is_some() { (answers::WIDE, 0.0) } else { (0.0, if self.view.waits { 0.0 } else { self.side }) } }

    fn text_x(&self) -> f32 { if self.claude.meter == Meter::Rings { TEXT_X.0 } else { TEXT_X.1 } }

    /// Takes the width the stack has decided on.
    pub fn fit(&mut self, width: f32, how: Go) -> Result<()> {
        if width != self.width { self.width = width; self.shell.set_width(width, how)?; }
        let (was, (keys, side)) = (self.numbers_at, self.beside());
        let Fit { area, side, keys } = plan(width, self.text_x(), side, keys);
        self.numbers_at = side.then_some(width - END - self.side);
        if was != self.numbers_at {
            let m = &self.paint.motion;
            if let Some(x) = self.numbers_at { m.go(&self.numbers.visual, h!("Offset.X"), x, GLIDE, if was.is_none() { Go::Jump } else { how })?; }
            m.go(&self.numbers.visual, h!("Opacity"), self.numbers_at.is_some() as u8 as f32, FX, how)?;
        }
        self.answers.set_cut(self.line.wide > area);
        self.answers.place(width - answers::WIDE - BESIDE.1, keys, how)?;
        let rows = rows(&self.view, self.hint, &self.look);
        for (t, row) in [&mut self.title, &mut self.line].into_iter().zip(&rows) {
            if area != self.area { t.lines.set_area(area, if self.area == 0.0 { Go::Jump } else { how })?; t.pending.get_or_insert(if self.area == 0.0 { Change::New(0.0) } else { Change::Refit }); }
            if let Some(change) = t.pending.take() { t.lines.show(std::slice::from_ref(row), area, how, change, self.scale)?; }
        }
        self.area = area;
        Ok(())
    }

    pub fn set_scale(&mut self, scale: f32) -> Result<()> {
        if scale == self.scale { return Ok(()) }
        self.scale = scale;
        self.redraw()
    }

    pub fn set_style(&mut self, s: &Settings, light: bool) -> Result<()> {
        let look = Look::claude(s, light);
        let (old, was) = (std::mem::replace(&mut self.claude, s.claude.clone()), std::mem::replace(&mut self.look, look));
        if old == self.claude && look == was { return Ok(()) }
        self.shell.set_look(&look, &was)?;
        if (look.background, look.color) != (was.background, was.color) { self.draw_ground()?; }
        self.redraw()
    }

    fn redraw(&mut self) -> Result<()> {
        for t in [&mut self.title, &mut self.line] { t.pending.get_or_insert(Change::Refit); }
        self.measure()?;
        self.draw_mark(Go::Jump)?;
        self.draw_plan()?;
        self.answers.set(self.view.ask, &self.look, self.scale)
    }

    fn measure(&mut self) -> Result<()> {
        let [title, line] = rows(&self.view, self.hint, &self.look).map(|r| lines::wants(&self.paint, &[r]));
        (self.title.wide, self.line.wide) = (title?, line?);
        Ok(())
    }

    pub fn set_view(&mut self, new: View) -> Result<()> {
        if new == self.view { return Ok(()) }
        let old = std::mem::replace(&mut self.view, new);
        let first = old.title.is_empty();
        let changed = |t: &mut Text, on: bool| if on { t.pending = Some(if first { Change::First } else { Change::New(0.0) }); };
        changed(&mut self.title, (&old.title, &old.note) != (&self.view.title, &self.view.note));
        changed(&mut self.line, old.line != self.view.line);
        for t in [&mut self.title, &mut self.line] { t.lines.flow.always = self.view.ask.is_some(); }
        if self.view.ask != old.ask { self.hint = None; self.answers.set(self.view.ask, &self.look, self.scale)?; }
        if self.view.sign != old.sign { self.draw_mark(Go::Glide(0.0))?; }
        self.measure()?;
        if (old.session, old.week) != (self.view.session, self.view.week) { self.draw_plan()?; }
        Ok(())
    }

    /// Does not react for a moment.
    pub fn lock(&mut self) -> Result<()> { self.answers.lock() }

    fn draw_ground(&self) -> Result<()> {
        self.timers.set(SETTLE, 500);
        self.shell.set_ground(if self.look.background == Background::Own { Some(self.paint.c.CreateColorBrushWithColor(solid(self.look.color))?.cast()?) } else { None })
    }

    /// The logo or the icon of the news, large on its own and small inside the rings.
    fn draw_mark(&self, how: Go) -> Result<()> {
        let small = self.claude.meter == Meter::Rings;
        for t in [&self.title, &self.line] { t.lines.visual.SetOffset(v3(self.text_x(), 0.0))?; }
        let (side, brush) = if let Some(m) = self.view.sign {
            let side = if small { 12.0 } else { 20.0 };
            (side, self.paint.text(icon(m), Font::new(Face::Icon, side, side, false), self.look.line(self.claude.edge.get(m)), (side, side), self.scale)?)
        } else {
            let side = if small { 13.0 } else { 22.0 };
            (side, self.paint.outline(&logo::CLAUDE, logo::BOX, self.look.line(self.claude.color), side, self.scale)?)
        };
        let new = self.paint.c.CreateSpriteVisual()?;
        new.SetSize(v2(side, side))?;
        let at = (MARK - side) / 2.0;
        new.SetOffset(v3(at, at))?;
        new.SetBrush(&brush)?;
        let layers = self.mark.Children()?;
        only_newest(&layers)?;
        if how == Go::Jump { layers.RemoveAll()?; } else {
            if let Ok(old) = layers.First()?.Current() { self.paint.motion.spring(&old, h!("Opacity"), 0.0, FX_FAST)?; }
            new.SetOpacity(0.0)?;
            self.paint.motion.spring(&new, h!("Opacity"), 1.0, FX)?;
            self.timers.set(SETTLE, 500);
        }
        layers.InsertAtTop(&new)
    }

    fn draw_plan(&mut self) -> Result<()> {
        self.entries = numbers::entries(&self.view, &self.claude);
        self.side = self.numbers.wide(&self.entries, self.claude.meter)?;
        self.numbers.draw(&self.entries, self.claude.meter, &self.look, self.scale)?;
        for (i, r) in self.rings.iter_mut().enumerate() {
            let on = self.claude.meter == Meter::Rings && (i == 0 || self.entries.len() > 1);
            r.visual.SetOpacity(on as u8 as f32)?;
            let (share, color) = self.entries.get(i).map_or((0.0, self.look.text), |e| (e.share, self.look.line(e.tone)));
            r.color(color, numbers::track(&self.look))?;
            r.set(share)?;
        }
        Ok(())
    }

    pub fn leave(&mut self) -> Result<()> {
        if !std::mem::replace(&mut self.hover, false) { return Ok(()) }
        self.answers.leave()?;
        self.show_hint()?;
        self.shell.hover(false)
    }

    fn show_hint(&mut self) -> Result<()> {
        let hint = self.answers.hint();
        if std::mem::replace(&mut self.hint, hint) != hint { self.title.pending.get_or_insert(Change::Refit); self.measure()?; }
        Ok(())
    }

    fn said(a: Option<(u64, Answer)>) -> Option<Act> { a.map(|(id, a)| Act::Answer(id, a)) }

    pub fn pointer(&mut self, p: Pointer) -> Result<Option<Act>> {
        let answer = Self::said(self.answers.pointer(p)?);
        self.show_hint()?;
        if answer.is_some() { return Ok(answer) }
        match p {
            Pointer::Move(..) => {
                if !std::mem::replace(&mut self.hover, true) {
                    self.shell.hover(true)?;
                    self.title.lines.read()?;
                    self.line.lines.read()?;
                    return Ok(Some(Act::Look))
                }
            }
            Pointer::Leave => self.leave()?,
            Pointer::Down(x, y) => self.beside = !self.answers.at(x, y),
            Pointer::Up(x, y) => if std::mem::take(&mut self.beside) && !self.answers.at(x, y) { return Ok(Some(Act::Overview)) },
            Pointer::Middle => {}
        }
        Ok(None)
    }

    pub fn timer(&mut self, id: usize) -> Result<Option<Act>> {
        match id {
            LINE.. => self.line.lines.timer(id - LINE)?,
            TITLE.. => self.title.lines.timer(id - TITLE)?,
            ANSWERS.. => return Ok(Self::said(self.answers.timer(id - ANSWERS)?)),
            _ => {
                self.timers.stop(id);
                self.shell.tidy()?;
                only_newest(&self.mark.Children()?)?;
            }
        }
        Ok(None)
    }
}

/// What news look like. A speech bubble, a lock, a check in a circle, a triangle, a gauge, a stop sign, an arrow that starts over.
fn icon(m: Moment) -> &'static str {
    match m {
        Moment::Command | Moment::Question => "\u{E8BD}",
        Moment::Account => "\u{E72E}",
        Moment::Finished => "\u{E930}",
        Moment::Failed => "\u{E7BA}",
        Moment::Tight => "\u{EC49}",
        Moment::Reached => "\u{E733}",
        Moment::Reset => "\u{E72C}",
        Moment::Working | Moment::Idle => "",
    }
}

fn rows<'a>(v: &'a View, hint: Option<&'a str>, look: &Look) -> [Row<'a>; 2] {
    let quiet = |text| Span { text, font: Font::SMALL, color: look.quiet };
    [Row { y: 3.0, spans: vec![Span { text: &v.title, font: look.title, color: look.text }, quiet(hint.unwrap_or(&v.note))], middle: false }, Row { y: 21.0, spans: vec![quiet(&v.line)], middle: false }]
}

impl Drop for Agent { fn drop(&mut self) { for id in 0..ANSWERS { self.timers.stop(id); } } }

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_numbers_give_way_first_then_the_buttons() {
        let f = |width, side, keys| { let f = plan(width, 46.0, side, keys); (f.area, f.side, f.keys) };
        assert_eq!(f(250.0, 72.0, 0.0), (108.0, true, false));
        assert_eq!(f(250.0, 0.0, 60.0), (130.0, false, true));
        assert_eq!(f(190.0, 72.0, 0.0), (132.0, false, false));
        assert_eq!(f(150.0, 0.0, 60.0), (92.0, false, false));
        assert_eq!(f(60.0, 72.0, 0.0), (0.0, false, false));
    }
}
