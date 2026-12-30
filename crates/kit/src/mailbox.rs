//! The window above the phone card. It says whether a phone is connected, how files get from one to the other, and it has the list
//! of them, and nothing is explained. Without a phone and without files the code is there at once. The buttons beside its name turn it to its other sides: the code for the phone's camera, and the phone's screen.
use journal::Result;
use crate::code;
use crate::courier::PHONE;
use crate::downloads::size;
use crate::draw::Painter;
use crate::exchange::{Cmd, Exchange, Side, Way, count};
use crate::files::{ART, BUTTON, Did, Entry, Files, REMOVE, ROW, TEXT};
use crate::glyph;
use crate::keys::{Dress, Key, Keys, Rack};
use crate::look::{Face, Font, Look};
use crate::meter::Gauge;
use crate::numbers::track;
use crate::panel::{IN, PAD, Panel, STRONG, TITLE};
use crate::settings::Settings;
use crate::shell::{rounded, v2, v3};
use crate::spring::*;
use crate::stack::{Act, Pointer, Which};
use phone::{Gate, Known, Moving};
use std::borrow::Cow;
use std::rc::Rc;
use windows::UI::Composition::*;

pub const WIDE: f32 = 380.0;
/// Where everything below the head begins.
const FROM: f32 = 44.0;
const ALL: f32 = WIDE - 2.0 * IN;
/// The side of the code.
pub const SIDE: f32 = 266.0;
const LINE: f32 = Font::SMALL.line;
/// Between two parts, and between two buttons.
const GAP: f32 = 14.0;
const BETWEEN: f32 = 6.0;
/// One transfer with its bar.
const MOVE: f32 = 54.0;
const BAR: f32 = 3.0;
const DOWN: &str = "\u{E896}";
const BACK: &str = "\u{E72B}";
const CODE: &str = "\u{ED14}";
/// Where the files go, for whoever wonders before scanning it.
const DIRECT: [&str; 2] = ["Don't worry, it's peer to peer", "Straight between phone and PC, never over the internet"];

/// Everything above the list that is not only a number. As long as it is the same, nothing is drawn again.
/// `only`: there is no other side to go back to.
#[derive(Clone, PartialEq)]
struct Plan { side: Side, only: bool, gate: Gate, code: Option<String>, here: Vec<Known>, known: Vec<Known>, coming: Vec<(u64, String, usize)>, empty: bool }

impl Plan {
    fn of(e: &Exchange, side: Side, code: Option<&str>) -> Self {
        let b = e.board();
        let (here, known): (Vec<Known>, Vec<Known>) = b.phones.iter().cloned().partition(|p| p.here);
        match side {
            // Which files there are changes nothing here.
            Side::Code | Side::Screen => Self { side, only: side == Side::Code && e.is_idle(), gate: b.gate, code: code.map(String::from), here: vec![], known, coming: vec![], empty: false },
            Side::Files => Self {
                side, only: true, gate: b.gate, code: None, here, known,
                coming: b.coming.iter().map(|m| (m.id, m.phone.clone(), m.what.count)).collect(), empty: e.is_empty() && b.coming.is_empty(),
            },
        }
    }
}

/// A button in the list, and where it is.
struct Spot { keys: Keys, area: [f32; 4], does: Cmd }

struct Coming { id: u64, text: ContainerVisual, bar: Gauge, y: f32, said: String }

pub struct Mailbox {
    paint: Rc<Painter>,
    settings: Settings,
    look: Look,
    scale: f32,
    pub panel: Panel,
    /// The name of this side, or of the button under the mouse, and the buttons beside it.
    title: ContainerVisual,
    named: &'static str,
    head: Keys,
    does: Vec<Cmd>,
    /// Cuts everything below the head off.
    view: ContainerVisual,
    list: ContainerVisual,
    body: ContainerVisual,
    plan: Plan,
    spots: Vec<Spot>,
    coming: Vec<Coming>,
    /// Height of everything above the files.
    above: f32,
    files: Files,
    /// Greatest height of the window.
    most: f32,
    scroll: f32,
    mouse: Option<(f32, f32)>,
}

impl Mailbox {
    pub fn new(paint: Rc<Painter>, settings: &Settings, light: bool, scale: f32, most: f32, (e, side, code): (&Exchange, Side, Option<&str>)) -> Result<Self> {
        let c = paint.c.clone();
        let look = Look::above(Which::Phone, settings, light);
        let panel = Panel::new(paint.clone(), look, scale, WIDE)?;
        let (view, list, body, title) = (c.CreateContainerVisual()?, c.CreateContainerVisual()?, c.CreateContainerVisual()?, c.CreateContainerVisual()?);
        let head = Keys::new(paint.clone())?;
        view.SetOffset(v3(0.0, FROM))?;
        view.SetClip(&c.CreateInsetClip()?)?;
        let files = Files::new(paint.clone(), look, scale, WIDE, settings.phone.photos)?;
        for v in [&body, &files.visual] { list.Children()?.InsertAtTop(v)?; }
        view.Children()?.InsertAtTop(&list)?;
        for v in [&view, &title, &head.visual] { panel.visual.Children()?.InsertAtTop(v)?; }
        let mut m = Self { plan: Plan::of(e, side, code), paint, settings: settings.clone(), look, scale, panel, title, named: "", head, does: vec![], view, list, body, spots: vec![], coming: vec![], above: 0.0, files, most, scroll: 0.0, mouse: None };
        m.build()?;
        m.follow(e, true)?;
        Ok(m)
    }

    /// Made with these settings, so it still looks right.
    pub fn is_for(&self, s: &Settings, light: bool) -> bool { self.settings == *s && self.look.light == light }
    pub fn side(&self) -> Side { self.plan.side }
    pub fn height(&self) -> f32 { (FROM + self.all() + PAD).min(self.most) }
    fn all(&self) -> f32 { self.above + self.files.height() }
    fn seen(&self) -> f32 { self.height() - FROM - PAD }

    pub fn set(&mut self, e: &Exchange, side: Side, code: Option<&str>) -> Result<()> {
        let new = Plan::of(e, side, code);
        if new != self.plan {
            let turned = new.side != self.plan.side;
            self.plan = new;
            if turned { self.scroll = 0.0; self.paint.motion.go(&self.list, windows::core::h!("Offset.Y"), 0.0, GLIDE, Go::Jump)?; }
            self.build()?;
            if turned { self.body.SetOpacity(0.0)?; self.paint.motion.spring(&self.body, windows::core::h!("Opacity"), 1.0, FX)?; }
        }
        self.follow(e, false)
    }

    /// Draws everything above the files.
    fn build(&mut self) -> Result<()> {
        self.body.Children()?.RemoveAll()?;
        self.spots.clear();
        self.coming.clear();
        let plan = self.plan.clone();
        let icon = |ink: &str, size, dress| Key { ink: ink.to_string().into(), font: Font::new(Face::Icon, size, size, false), w: BUTTON, dress, on: true };
        let mut all = vec![];
        if plan.only {
            if plan.side == Side::Files && !plan.empty { all.push((self.word("Clear", Dress::Bare)?, Cmd::Clear)); }
            // The code stands out as long as there is no other way on.
            if plan.gate == Gate::Open && plan.side == Side::Files { all.push((icon(CODE, 16.0, if plan.here.is_empty() { Dress::Strong } else { Dress::Soft }), Cmd::Turn(Side::Code))); }
            if plan.gate == Gate::Open { all.push((icon(glyph::CAST, glyph::SIDE, Dress::Soft), Cmd::Turn(Side::Screen))); }
        } else { all.push((icon(BACK, 14.0, Dress::Bare), Cmd::Turn(Side::Files))); }
        let (keys, does): (Vec<_>, Vec<_>) = all.into_iter().unzip();
        self.does = does;
        self.head.set(&keys, Rack { top: 8.0, high: BUTTON, from: f32::MIN, gap: BETWEEN }, &self.look, self.scale, true)?;
        self.head.place(if plan.only { WIDE - PAD - self.head.row() } else { PAD }, Go::Jump)?;
        self.head.show(!keys.is_empty(), Go::Jump)?;
        self.named = "";
        self.name()?;
        let mut y = 4.0;
        match plan.side { Side::Code => self.build_code(&plan, &mut y)?, Side::Screen => self.build_screen(&mut y)?, Side::Files => self.build_files(&plan, &mut y)? }
        self.above = y;
        Ok(())
    }

    /// Writes the name of this side. An icon under the mouse says there what it does.
    fn name(&mut self) -> Result<()> {
        let hot = self.head.hot().and_then(|i| self.does.get(i));
        let new = match (hot, self.plan.side) { (Some(Cmd::Turn(Side::Code)), _) => "Show the QR code", (Some(Cmd::Turn(Side::Screen)), _) => "Your phone's screen", _ if self.plan.only => "Phone", (_, Side::Files) => "Phone", (_, Side::Code) => "QR code", (_, Side::Screen) => "Screen" };
        if std::mem::replace(&mut self.named, new) == new { return Ok(()) }
        self.title.Children()?.RemoveAll()?;
        self.panel.text(&self.title, new, TITLE, self.look.text, (if self.plan.only { IN } else { PAD + BUTTON + PAD }, 12.0), (200.0, TITLE.line))
    }

    fn word(&self, ink: &'static str, dress: Dress) -> Result<Key> { Ok(Key { ink: ink.into(), font: Font::SMALL, w: self.paint.measure(ink, Font::SMALL)?.ceil() + 2.0 * PAD, dress, on: true }) }

    /// Text that may need several lines. Returns where it ends.
    fn tell(&self, text: &str, strong: bool, (x, y): (f32, f32), wide: f32) -> Result<f32> {
        let (font, color) = if strong { (STRONG, self.look.text) } else { (Font::SMALL, self.look.quiet) };
        let high = self.paint.height(text, font, wide)?.ceil();
        self.panel.text(&self.body, text, font, color, (x, y), (wide, high))?;
        Ok(y + high)
    }

    /// One line in the middle.
    fn middle(&self, text: &str, (font, color): (Font, windows::UI::Color), y: f32) -> Result<f32> {
        let w = self.paint.measure(text, font)?.ceil().min(ALL);
        self.panel.text(&self.body, text, font, color, (((WIDE - w) / 2.0).round(), y), (w, font.line))?;
        Ok(y + font.line)
    }

    /// A sign at the beginning of a part, as wide as the picture of a file.
    fn sign(&self, ink: &str, y: f32) -> Result<()> { self.panel.text(&self.body, ink, Font::new(Face::Icon, 20.0, 20.0, false), self.look.text, (IN + (ART - 20.0) / 2.0, y), (20.0, 20.0)) }

    /// A button on its own.
    fn spot(&mut self, key: Key, at: (f32, f32), high: f32, does: Cmd) -> Result<()> {
        let mut keys = Keys::new(self.paint.clone())?;
        let area = [at.0, at.1, key.w, high];
        keys.set(&[key], Rack { top: at.1, high, from: f32::MIN, gap: 0.0 }, &self.look, self.scale, true)?;
        keys.place(at.0, Go::Jump)?;
        keys.show(true, Go::Jump)?;
        self.body.Children()?.InsertAtTop(&keys.visual)?;
        self.spots.push(Spot { keys, area, does });
        Ok(())
    }

    /// What keeps phones out, if anything does.
    fn build_gate(&mut self, plan: &Plan, y: &mut f32) -> Result<()> {
        match plan.gate {
            Gate::Shut => {
                *y = self.tell("Windows does not let phones in yet", true, (IN, *y), ALL)? + 2.0;
                *y = self.tell("Windows asks you once whether Wincay may change its firewall. After that only devices in your own network can reach Wincay, and nobody from the internet.", false, (IN, *y), ALL)? + 10.0;
                let key = self.word("Let phones in", Dress::Strong)?;
                self.spot(Key { w: key.w + 2.0 * PAD, ..key }, (IN, *y), 32.0, Cmd::Allow)?;
                *y += 32.0 + GAP;
            }
            Gate::Blocked => {
                *y = self.tell("Windows still blocks phones", true, (IN, *y), ALL)? + 2.0;
                *y = self.tell("You have let them in, but another setting of Windows' firewall is stronger. Look there whether it blocks all incoming connections, or ask whoever looks after this PC.", false, (IN, *y), ALL)? + 10.0;
                let key = self.word("Try again", Dress::Strong)?;
                self.spot(Key { w: key.w + 2.0 * PAD, ..key }, (IN, *y), 32.0, Cmd::Allow)?;
                *y += 32.0 + GAP;
            }
            Gate::NoNetwork => {
                *y = self.tell("This PC is in no network", true, (IN, *y), ALL)? + 2.0;
                *y = self.tell("Connect it to the same Wi-Fi or router as your phone. A cable is fine as well.", false, (IN, *y), ALL)? + GAP;
            }
            Gate::Unknown | Gate::Open => {}
        }
        Ok(())
    }

    /// The code, and only what is needed to scan it.
    fn build_code(&mut self, plan: &Plan, y: &mut f32) -> Result<()> {
        self.build_gate(plan, y)?;
        let Some(text) = plan.code.as_ref().filter(|_| plan.gate == Gate::Open) else { return Ok(()) };
        let c = self.paint.c.clone();
        let frame = c.CreateContainerVisual()?;
        frame.SetSize(v2(SIDE, SIDE))?;
        frame.SetOffset(v3((WIDE - SIDE) / 2.0, *y))?;
        rounded(&c, &frame, (SIDE, SIDE), self.look.inner_radius.clamp(4.0, 16.0))?;
        frame.Children()?.InsertAtTop(&code::draw(&self.paint, text, SIDE, self.scale)?)?;
        self.body.Children()?.InsertAtTop(&frame)?;
        let quiet = (Font::SMALL, self.look.quiet);
        let (first, then) = match again(&plan.known) {
            Some((name, what)) => (format!("Open the {what} on {name}"), "Or scan this with the camera of a phone"),
            None => ("Scan it with the camera of your phone".into(), "Phone and PC have to be in the same network"),
        };
        *y = self.middle(&first, (TITLE, self.look.text), *y + SIDE + GAP)? + 2.0;
        *y = self.middle(then, quiet, *y)? + GAP;
        for line in DIRECT { *y = self.middle(line, quiet, *y)?; }
        *y += PAD;
        Ok(())
    }

    /// The screen of the phone.
    fn build_screen(&mut self, y: &mut f32) -> Result<()> {
        *y = self.middle("Your phone's screen in a window", (TITLE, self.look.text), *y + GAP)? + 2.0;
        *y = self.middle("This is being built and comes with one of the next versions", (Font::SMALL, self.look.quiet), *y)? + GAP;
        Ok(())
    }

    /// Whether a phone is connected right now. Whoever is can be sent away here.
    fn build_state(&mut self, plan: &Plan, y: &mut f32) -> Result<()> {
        for p in &plan.here {
            let key = self.word("Disconnect", Dress::Soft)?;
            let w = key.w;
            self.state(&p.name, "Connected", w + PAD, *y)?;
            self.spot(key, (WIDE - IN - w, *y + (ROW - BUTTON) / 2.0), BUTTON, Cmd::Leave(p.id.clone()))?;
            *y += ROW;
        }
        if !plan.here.is_empty() { return Ok(()) }
        // One that is known only has its page closed, so there is nothing wrong and nothing to scan.
        match again(&plan.known) {
            Some((_, what)) => self.state(match &plan.known[..] { [p] => &p.name, _ => "Your phones" }, &format!("Open the {what} on it to connect"), 0.0, *y)?,
            None => self.state("No phone yet", "Scan the QR code", 0.0, *y)?,
        }
        *y += ROW;
        Ok(())
    }

    /// Both lines about a phone. `room`: what they leave free on the right.
    fn state(&self, name: &str, state: &str, room: f32, y: f32) -> Result<()> {
        self.sign(PHONE, y + (ROW - 20.0) / 2.0)?;
        let wide = WIDE - TEXT - IN - room;
        self.panel.text(&self.body, name, self.look.title, self.look.text, (TEXT, y + 6.0), (wide, self.look.title.line))?;
        self.panel.text(&self.body, state, Font::SMALL, self.look.quiet, (TEXT, y + 25.0), (wide, LINE))
    }

    fn build_files(&mut self, plan: &Plan, y: &mut f32) -> Result<()> {
        self.build_gate(plan, y)?;
        if plan.gate == Gate::Open { self.build_state(plan, y)?; }
        for (id, ..) in &plan.coming {
            let text = self.paint.c.CreateContainerVisual()?;
            let mut bar = Gauge::bar(self.paint.clone(), BAR)?;
            bar.set_wide(WIDE - TEXT - IN)?;
            bar.color(self.look.line(self.settings.phone.color), track(&self.look))?;
            bar.visual.SetOffset(v3(TEXT, *y + 40.0))?;
            self.sign(DOWN, *y + 10.0)?;
            self.body.Children()?.InsertAtTop(&text)?;
            self.body.Children()?.InsertAtTop(&bar.visual)?;
            self.spot(Key { ink: REMOVE.into(), font: Font::new(Face::Icon, 10.0, 10.0, false), w: BUTTON, dress: Dress::Bare, on: true }, (WIDE - IN - BUTTON + 4.0, *y + 4.0), BUTTON, Cmd::Stop(*id))?;
            self.coming.push(Coming { id: *id, text, bar, y: *y, said: String::new() });
            *y += MOVE;
        }
        Ok(())
    }

    /// Everything that only goes on: the numbers, and the list.
    fn follow(&mut self, e: &Exchange, first: bool) -> Result<()> {
        for c in &mut self.coming {
            let Some(m) = e.board().coming.iter().find(|m| m.id == c.id) else { continue };
            let said = progress(m);
            c.bar.set(share(m))?;
            if c.said == said { continue }
            c.text.Children()?.RemoveAll()?;
            let wide = WIDE - TEXT - IN - BUTTON - PAD;
            self.panel.text(&c.text, &format!("From {}", m.phone), self.look.title, self.look.text, (TEXT, c.y + 2.0), (wide, self.look.title.line))?;
            self.panel.text(&c.text, &said, Font::SMALL, self.look.quiet, (TEXT, c.y + 20.0), (wide, LINE))?;
            c.said = said;
        }
        let all = if self.plan.side == Side::Files { e.all().iter().map(|i| Entry { file: i.file.clone(), below: about(i.file.folder, i.file.size, &i.way, e.board().going.iter().find(|m| m.id == i.id)) }).collect() } else { vec![] };
        self.files.set(&self.panel, all, first)?;
        self.files.visual.SetOffset(v3(0.0, self.above))?;
        self.panel.set_height(self.height())?;
        self.view.SetSize(v2(WIDE, self.seen()))?;
        self.scroll_to(self.scroll)?;
        if let Some((x, y)) = self.mouse { self.pointer(Pointer::Move(x, y))?; }
        Ok(())
    }

    pub fn pointer(&mut self, p: Pointer) -> Result<Option<Act>> {
        let place = match p { Pointer::Move(x, y) | Pointer::Down(x, y) | Pointer::Up(x, y) => Some((x, y)), _ => None };
        self.mouse = place;
        let head = place.and_then(|(x, y)| self.head.at(x, y).filter(|_| self.head.level(y)));
        self.head.hover(head)?;
        self.name()?;
        let on = place.is_some_and(|(_, y)| y >= FROM && y < FROM + self.seen());
        let below = FROM - self.scroll;
        let inside = |[x, y, w, h]: [f32; 4]| place.is_some_and(|p| on && p.0 >= x && p.0 < x + w && p.1 - below >= y && p.1 - below < y + h);
        for s in &mut self.spots { s.keys.hover(inside(s.area).then_some(0))?; }
        let moved = |by: f32| match p { Pointer::Move(x, y) => Pointer::Move(x, y - by), Pointer::Down(x, y) => Pointer::Down(x, y - by), Pointer::Up(x, y) => Pointer::Up(x, y - by), other => other };
        let top = below + self.above;
        if let Some(did) = self.files.pointer(moved(top), on)? {
            return Ok(Some(match did {
                Did::Open(f) => Act::Phone(Cmd::Open(f)), Did::Show(f) => Act::Phone(Cmd::Show(f)), Did::Remove(f) => Act::Phone(Cmd::Remove(f)),
                Did::Lift(f, [x, y, w, h]) => Act::Lift(Which::Phone, vec![f], [x, y + top, w, h]),
            }))
        }
        match p {
            Pointer::Down(..) => { self.head.press(head)?; for s in &mut self.spots { s.keys.press(inside(s.area).then_some(0))?; } }
            Pointer::Up(..) => {
                let mut does = head.filter(|_| self.head.down() == head).and_then(|i| self.does.get(i)).cloned();
                self.head.press(None)?;
                for s in &mut self.spots { if s.keys.down().is_some() && inside(s.area) { does = Some(s.does.clone()); } s.keys.press(None)?; }
                return Ok(does.map(Act::Phone))
            }
            Pointer::Leave => { self.head.press(None)?; for s in &mut self.spots { s.keys.press(None)?; } }
            _ => {}
        }
        Ok(None)
    }

    /// Up (positive) or down.
    pub fn wheel(&mut self, steps: f32) -> Result<()> {
        self.scroll_to(self.scroll - steps * ROW)?;
        if let Some((x, y)) = self.mouse { self.pointer(Pointer::Move(x, y))?; }
        Ok(())
    }

    fn scroll_to(&mut self, y: f32) -> Result<()> {
        let to = y.clamp(0.0, (self.all() - self.seen()).max(0.0));
        if std::mem::replace(&mut self.scroll, to) == to { return Ok(()) }
        self.paint.motion.spring(&self.list, windows::core::h!("Offset.Y"), -to, GLIDE)
    }
}

fn share(m: &Moving) -> f32 { if m.what.size == 0 { 0.0 } else { (m.done as f64 / m.what.size as f64).min(1.0) as f32 } }

fn progress(m: &Moving) -> String {
    let what: Cow<str> = if m.what.count == 1 { m.what.name.as_str().into() } else { count(m.what.count).into() };
    format!("{what}, {:.0}% of {}", (share(m) * 100.0).floor(), size(m.what.size))
}

/// "4.2 MB, from iPhone".
fn about(folder: Option<u32>, bytes: u64, way: &Way, going: Option<&Moving>) -> String {
    let much = match folder { Some(n) => format!("{}, {}", count(n as usize), size(bytes)), None => size(bytes) };
    match (going, way) {
        (Some(m), _) => format!("{much}, {:.0}% on {}", (share(m) * 100.0).floor(), m.phone),
        (_, Way::Waits) => format!("{much}, waits for your phone"),
        (_, Way::Sent(p, _)) => format!("{much}, sent to {p}"),
        (_, Way::From(p)) => format!("{much}, from {p}"),
    }
}

/// How a phone that is known comes back: which one, and what has to be opened on it.
fn again(known: &[Known]) -> Option<(&str, &'static str)> {
    let what = if known.iter().all(|p| p.home) { "app" } else { "page" };
    match known { [] => None, [p] => Some((&p.name, what)), _ => Some(("your phone", what)) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use phone::What;

    #[test]
    fn says_where_a_file_is() {
        let m = Moving { id: 1, phone: "iPhone".into(), what: What { name: "a.zip".into(), count: 1, size: 4096 }, done: 1024 };
        assert_eq!(about(None, 2048, &Way::Waits, None), "2 KB, waits for your phone");
        assert_eq!(about(Some(1), 2048, &Way::Sent("iPhone".into(), 1), None), "1 file, 2 KB, sent to iPhone");
        assert_eq!(about(None, 2048, &Way::Waits, Some(&m)), "2 KB, 25% on iPhone");
        assert_eq!(progress(&m), "a.zip, 25% of 4 KB");
        assert_eq!(progress(&Moving { what: What { count: 3, size: 0, ..m.what.clone() }, ..m }), "3 files, 0% of 0 bytes");
    }
}
