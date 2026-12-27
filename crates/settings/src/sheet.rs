//! Lays out a page from its rows: groups, names, controls, and the part under "More".
use crate::faces::*;
use crate::model::Model;
use crate::picture::small_timers;
use crate::rows::{self, Colors, Edge, Group, One, Own, Part, Row};
use crate::small::Small;
use crate::spot::*;
use crate::ui::*;
use kit::look::solid;
use kit::screens::Monitor;
use kit::settings::{self, CLAUDE, Finished, MUSIC, Rgb, Settings};
use kit::spring::{FX, GLIDE};
use kit::stack::Which;
use windows::UI::Color;
use windows::UI::Composition::*;
use windows::Win32::Foundation::HWND;
use windows::core::*;

const PAD: f32 = 16.0;
const REVERT: f32 = 28.0;
const DOT: f32 = 28.0;
/// Between two groups.
const GAP: f32 = 16.0;

pub struct Sheet {
    pub visual: ContainerVisual,
    pub spots: Vec<Spot>,
    /// Where each row lies, in the order of `rows`.
    pub rows: Vec<Rect>,
    /// The state of Claude each row is about.
    pub states: Vec<Option<&'static str>>,
    /// Rows with a colour for the edge: which one, and where its dot is.
    pub edges: Vec<(Edge, usize, Rect)>,
    pub cards: Vec<Small>,
    /// Without the part under "More".
    pub height: f32,
    pub more: Option<More>,
}

/// The part that opens. It lies at the end, so nothing else changes its place.
pub struct More { clip: InsetClip, arrow: SpriteVisual, pub height: f32, pub open: bool }

impl More {
    pub fn set(&mut self, ui: &Ui, open: bool, soft: bool) -> Result<()> {
        self.open = open;
        let (hidden, turned) = if open { (0.0, 180.0) } else { (self.height, 0.0) };
        if !soft { self.clip.SetBottomInset(hidden)?; return self.arrow.SetRotationAngleInDegrees(turned) }
        ui.spring(&self.clip, h!("BottomInset"), hidden, GLIDE)?;
        ui.spring(&self.arrow, h!("RotationAngleInDegrees"), turned, GLIDE)
    }
}

impl Sheet {
    pub fn full_height(&self) -> f32 { self.height + self.more.as_ref().filter(|m| m.open).map_or(0.0, |m| m.height) }
}

pub struct Pen<'a> {
    pub ui: &'a Ui,
    pub window: HWND,
    pub monitors: &'a [Monitor],
    /// Width of the column.
    pub w: f32,
    pub y: f32,
    pub to: ContainerVisual,
    pub spots: Vec<Spot>,
    pub cards: Vec<Small>,
    states: Vec<Option<&'static str>>,
    edges: Vec<(Edge, usize, Rect)>,
    group: usize,
    more: bool,
}

impl<'a> Pen<'a> {
    pub fn new(ui: &'a Ui, window: HWND, monitors: &'a [Monitor], w: f32) -> Result<Self> {
        Ok(Self { ui, window, monitors, w, y: 0.0, to: ui.group((0.0, 0.0))?, spots: vec![], cards: vec![], states: vec![], edges: vec![], group: 100, more: false })
    }

    /// Everything until the next call belongs together for the arrow keys.
    pub fn next_group(&mut self) -> usize { self.group += 1; self.group }

    pub fn spot(&mut self, mut s: Spot) { s.more = self.more; self.spots.push(s); }

    pub fn finish(self, rows: Vec<Rect>, height: f32, more: Option<More>) -> Sheet { Sheet { visual: self.to, spots: self.spots, rows, states: self.states, edges: self.edges, cards: self.cards, height, more } }

    pub fn heading(&mut self, text: &str, note: &str) -> Result<()> {
        let (ui, middle) = (self.ui, self.y + 10.0);
        add(&self.to, &[&ui.label(text, STRONG, ui.theme.text, 0.0, middle)?])?;
        if !note.is_empty() { add(&self.to, &[&ui.label(note, SMALL, ui.theme.quiet, ui.wide(text, STRONG)? + 12.0, middle)?])?; }
        self.spot(Spot::read(text, Role::Heading, Layer::Sheet, Rect::new(0.0, self.y, self.w, 20.0)));
        self.y += 28.0;
        Ok(())
    }

    /// Rows on one common plate.
    fn rows(&mut self, rows: Vec<Row>) -> Result<Vec<Rect>> {
        let from = self.y;
        self.y += 4.0;
        let places = rows.into_iter().map(|r| self.row(r)).collect::<Result<Vec<_>>>()?;
        self.y += 4.0;
        let plate = self.ui.plate(Rect::new(0.0, from, self.w, self.y - from), 8.0, self.ui.theme.group)?;
        self.to.Children()?.InsertAtBottom(&plate.visual)?;
        self.y += GAP;
        Ok(places)
    }

    fn row(&mut self, r: Row) -> Result<Rect> {
        let ui = self.ui;
        let (cw, ch) = self.size(&r.part)?;
        self.states.push(r.state);
        let dot = if r.edge.is_some() { 4.0 + DOT } else { 0.0 };
        let right = cw + dot + if r.own.is_some() { 8.0 + REVERT } else { 0.0 };
        let beside = self.w - 2.0 * PAD - right - if right > 0.0 { 16.0 } else { 0.0 };
        // If the name has no room beside the control, the control goes below it.
        let stacked = cw > 0.0 && beside < ui.wide(r.title, BODY)?.max(150.0);
        let tw = if stacked { self.w - 2.0 * PAD - REVERT - 8.0 } else { beside };
        let hint = if r.hint.is_empty() { 0.0 } else { ui.paint.height(r.hint, SMALL, tw)?.ceil() };
        let text = 20.0 + hint;
        let h = if stacked { 12.0 + text + 8.0 + ch + 12.0 } else { (text.max(ch) + 20.0).max(52.0) };
        let place = Rect::new(0.0, self.y, self.w, h);
        let ty = self.y + if stacked { 12.0 } else { (h - text) / 2.0 };
        add(&self.to, &[&ui.text(r.title, BODY, ui.theme.text, Rect::new(PAD, ty, tw, 20.0))?])?;
        if hint > 0.0 { add(&self.to, &[&ui.text(r.hint, SMALL, ui.theme.quiet, Rect::new(PAD, ty + 20.0, tw, hint))?])?; }
        let at = if stacked { Rect::new(PAD, self.y + h - 12.0 - ch, cw, ch) } else { Rect::new(self.w - PAD - dot - cw, self.y + (h - ch) / 2.0, cw, ch) };
        let first = self.spots.len();
        if matches!(r.part, Part::Note) { self.spot(Spot::read(format!("{}. {}", r.title, r.hint), Role::Text, Layer::Sheet, place)); }
        self.part(r.title, r.part, at)?;
        if let Some(e) = r.edge {
            let d = Rect::new(at.x + at.w + 4.0, at.y + (at.h - DOT) / 2.0, DOT, DOT);
            let (face, g, get) = (Dot::new(ui, &self.to, d)?, self.next_group(), e.colors.get);
            self.spot(Spot::new(format!("{}: colour of the edge", r.title), Role::Button, Layer::Sheet, g, d, Act::Go(Go::Colors(self.edges.len())), face).state(move |m| State::Text(get(m).into())));
            self.edges.push((e, self.states.len() - 1, d));
        }
        for s in &mut self.spots[first..] { s.help = r.hint.into(); }
        if let Some(Own { changed, reset }) = r.own {
            let b = Rect::new(if stacked { self.w - PAD - REVERT } else { at.x - 8.0 - REVERT }, if stacked { self.y + 8.0 } else { self.y + (h - REVERT) / 2.0 }, REVERT, REVERT);
            let face = Revert::new(ui, &self.to, b)?;
            let g = self.next_group();
            self.spot(Spot::new(format!("Reset {}", r.title), Role::Button, Layer::Sheet, g, b, Act::Set(Box::new(reset)), face).state(move |m| State::On(changed(m))));
        }
        self.y += h;
        Ok(place)
    }

    fn size(&self, p: &Part) -> Result<(f32, f32)> {
        let sum = |all: Result<Vec<f32>>, gap: f32| all.map(|w| w.iter().sum::<f32>() + gap * w.len().saturating_sub(1) as f32);
        Ok(match p {
            Part::Switch(..) => (40.0, 20.0),
            Part::Choice(all) => (sum(all.iter().map(|o| self.option(&o.name)).collect(), 0.0)? + 6.0, 34.0),
            Part::Slider { .. } => (200.0 + 76.0, 32.0),
            Part::Colors(c) => (c.some.len() as f32 * 36.0 + 92.0, 32.0),
            Part::Monitors(_) => { let (w, h, _) = self.map(); (w, h) }
            Part::Buttons(all) => (sum(all.iter().map(|b| Ok(self.ui.wide(b.0, BODY)? + 32.0)).collect(), 8.0)?, 32.0),
            Part::Note => (0.0, 0.0),
        })
    }

    fn option(&self, name: &str) -> Result<f32> { Ok(self.ui.wide(name, BODY)? + 24.0) }

    fn part(&mut self, title: &str, part: Part, at: Rect) -> Result<()> {
        let (ui, group) = (self.ui, self.next_group());
        match part {
            Part::Switch(get, set) => self.switch(title, at, get, set)?,
            Part::Choice(all) => self.choice(title, all, at, group)?,
            Part::Slider { range: (min, max), step, get, set, text } => {
                let line = Rect::new(at.x + 76.0, at.y, at.w - 76.0, at.h);
                let face = Slider::new(ui, &self.to, line)?;
                let share = move |v: f32| (v - min) / (max - min);
                let act = Act::Slide(Box::new(move |m, s| set(m, (((min + s * (max - min)) / step).round() * step).clamp(min, max))), step / (max - min));
                self.spot(Spot::new(title, Role::Slider, Layer::Sheet, group, line, act, face).state(move |m| State::Share(share(get(m)), text(get(m)))));
            }
            Part::Colors(Colors { some, get, set, used }) => {
                for (i, &(name, c)) in some.iter().enumerate() {
                    let b = Rect::new(at.x + i as f32 * 36.0, at.y + 2.0, 28.0, 28.0);
                    self.disc(&format!("{title}: {name}"), b, Rgb(c), group, move |m| set(m, Rgb(c)), move |m| used(m) && get(m) == Rgb(c))?;
                }
                let b = Rect::new(at.x + at.w - 88.0, at.y, 88.0, 32.0);
                let face = Field::new(ui, &self.to, b)?;
                let act = Act::Type(Box::new(move |m, t| Rgb::try_from(t.to_string()).map(|c| set(m, c)).is_ok()));
                let g = self.next_group();
                self.spot(Spot::new(format!("{title} as a number"), Role::Field, Layer::Sheet, g, b, act, face).state(move |m| State::Text(get(m).into())));
            }
            Part::Monitors(list) => {
                let (_, _, tiles) = self.map();
                for (t, m) in tiles.into_iter().zip(self.monitors) { self.monitor(t.moved(at.x, at.y), m, group, list)?; }
            }
            Part::Buttons(all) => {
                let mut x = at.x;
                for (name, go) in all {
                    let w = ui.wide(name, BODY)? + 32.0;
                    self.button(name, Rect::new(x, at.y, w, 32.0), go, false)?;
                    x += w + 8.0;
                }
            }
            Part::Note => {}
        }
        Ok(())
    }

    pub fn switch(&mut self, name: &str, r: Rect, get: fn(&Model) -> bool, set: fn(&mut Model, bool)) -> Result<()> {
        let face = Switch::new(self.ui, &self.to, r)?;
        let g = self.next_group();
        // Easier to hit than it looks.
        self.spot(Spot::new(name, Role::Switch, Layer::Sheet, g, r.inset(-8.0), Act::Set(Box::new(move |m| { let on = get(m); set(m, !on) })), face).state(move |m| State::On(get(m))));
        Ok(())
    }

    pub fn button(&mut self, name: &str, r: Rect, go: Go, strong: bool) -> Result<()> {
        let (ui, t) = (self.ui, &self.ui.theme);
        let (back, ink) = if strong { (t.accent, t.on_accent) } else { (t.control, t.text) };
        add(&self.to, &[&ui.plate(r, 4.0, back)?.visual])?;
        let face = Flat::new(ui, &self.to, r, 4.0)?;
        add(&self.to, &[&ui.label(name, BODY, ink, r.x + (r.w - ui.wide(name, BODY)?) / 2.0, r.y + r.h / 2.0)?])?;
        let g = self.next_group();
        self.spot(Spot::new(name, Role::Button, Layer::Sheet, g, r, Act::Go(go), face));
        Ok(())
    }

    /// Colours to choose from, on a plate of their own above the page. `right` and `top` are its upper corner.
    pub fn palette(mut self, title: &str, c: Colors, right: f32, top: f32) -> Result<(ContainerVisual, Vec<Spot>, Rect)> {
        let part = Part::Colors(c);
        let (w, h) = self.size(&part)?;
        let r = Rect::new((right - w - 24.0).max(0.0), top, w + 24.0, h + 24.0);
        add(&self.to, &[&self.ui.plate(r, 8.0, self.ui.theme.above)?.visual])?;
        // Apart from every group of the page.
        self.group = 10_000;
        self.part(title, part, r.inset(12.0))?;
        Ok((self.to, self.spots, r))
    }

    fn disc(&mut self, name: &str, r: Rect, color: Rgb, group: usize, set: impl Fn(&mut Model) + 'static, on: impl Fn(&Model) -> bool + 'static) -> Result<()> {
        let ui = self.ui;
        add(&self.to, &[&ui.plate(r.inset(1.0), 13.0, solid(color))?.visual])?;
        let ring = ui.ring(r.inset(-3.0), 17.0, 2.0, ui.theme.accent)?;
        add(&self.to, &[&ring.visual])?;
        let face = Flat::new(ui, &self.to, r.inset(1.0), 13.0)?.chosen(&ring.visual)?;
        self.spot(Spot::new(name, Role::Choice, Layer::Sheet, group, r, Act::Set(Box::new(set)), face).state(move |m| State::On(on(m))));
        Ok(())
    }

    /// The monitors as they stand on the desk, in small.
    fn map(&self) -> (f32, f32, Vec<Rect>) {
        let all = || self.monitors.iter().map(|m| m.rect);
        let (l, t) = (all().map(|r| r.left).min().unwrap_or(0), all().map(|r| r.top).min().unwrap_or(0));
        let (w, h) = ((all().map(|r| r.right).max().unwrap_or(1) - l) as f32, (all().map(|r| r.bottom).max().unwrap_or(1) - t) as f32);
        let k = (260.0 / w).min(92.0 / h);
        let tiles = all().map(|r| Rect::new((r.left - l) as f32 * k, (r.top - t) as f32 * k, (r.right - r.left) as f32 * k, (r.bottom - r.top) as f32 * k).inset(2.0)).collect();
        ((w * k).ceil(), (h * k).ceil(), tiles)
    }

    fn monitor(&mut self, r: Rect, m: &Monitor, group: usize, list: fn(&mut Model) -> &mut Vec<settings::Monitor>) -> Result<()> {
        let (ui, t) = (self.ui, &self.ui.theme);
        add(&self.to, &[&ui.plate(r, 4.0, t.control)?.visual])?;
        let on = ui.group((0.0, 0.0))?;
        add(&on, &[&ui.plate(r, 4.0, t.accent)?.visual])?;
        let number = m.number.to_string();
        let x = r.x + (r.w - ui.wide(&number, STRONG)?) / 2.0;
        add(&self.to, &[&ui.label(&number, STRONG, t.text, x, r.y + r.h / 2.0)?])?;
        add(&self.to, &[&on])?;
        add(&on, &[&ui.label(&number, STRONG, t.on_accent, x, r.y + r.h / 2.0)?])?;
        let face = Flat::new(ui, &self.to, r, 4.0)?.chosen(&on)?;
        let all: Vec<_> = self.monitors.iter().map(|m| (settings::Monitor { id: m.id, name: m.name.clone() }, m.main)).collect();
        let (id, main) = (m.id, m.main);
        let name = format!("{} {}", rows::monitor_name(m), m.name);
        self.spot(Spot::new(name.trim(), Role::Check, Layer::Sheet, group, r, Act::Set(Box::new(move |m| choose(list(m), &all, id))), face)
            .state(move |m| { let mut m = m.clone(); let c = list(&mut m); State::On(if c.is_empty() { main } else { c.iter().any(|c| c.id == id) }) }));
        Ok(())
    }

    /// Options side by side with one plate that glides between them.
    fn choice(&mut self, title: &str, all: Vec<One>, at: Rect, group: usize) -> Result<()> {
        let ui = self.ui;
        add(&self.to, &[&ui.plate(at, 6.0, ui.theme.control)?.visual])?;
        let area = at.inset(3.0);
        let marker = Marker::new(ui, &self.to, area, area.h, 4.0, ui.theme.chosen)?;
        let mut x = area.x;
        for (i, One { name, on, set }) in all.into_iter().enumerate() {
            let r = Rect::new(x, area.y, self.option(&name)?, area.h);
            let face = OneOf::new(ui, &self.to, r, 4.0, marker.clone(), area, i)?;
            add(&self.to, &[&ui.label(&name, BODY, ui.theme.text, r.x + 12.0, r.y + r.h / 2.0)?])?;
            self.spot(Spot::new(format!("{title}: {name}"), Role::Choice, Layer::Sheet, group, r, Act::Set(set), face).state(move |m| State::On(on(m))));
            x += r.w;
        }
        Ok(())
    }

    /// A real card in small, on a piece of taskbar.
    pub fn small(&mut self, r: Rect, which: Which, m: &Model, style: impl Fn(&Settings) -> Settings + 'static) -> Result<()> {
        let ui = self.ui;
        add(&self.to, &[&ui.plate(r, 8.0, Color { A: 255, ..ui.theme.bar })?.visual])?;
        self.cards.push(Small::new(ui, small_timers(self.window, self.cards.len()), &self.to, r, which, m, style)?);
        Ok(())
    }

    pub fn looks(&mut self, which: Which, all: &'static [Finished], m: &Model) -> Result<()> {
        let (ui, group) = (self.ui, self.next_group());
        let (gap, tall) = (10.0, 56.0 + 24.0 + 8.0);
        let row = all.len().min(3);
        let w = (self.w - gap * (row - 1) as f32) / row as f32;
        for (i, look) in all.iter().enumerate() {
            let name = look.name;
            let r = Rect::new((i % row) as f32 * (w + gap), self.y + (i / row) as f32 * tall, w, 56.0);
            self.small(r, which, m, move |s| look.on(s))?;
            let ring = ui.ring(r.inset(-3.0), 11.0, 2.0, ui.theme.accent)?;
            add(&self.to, &[&ring.visual])?;
            let face = Flat::new(ui, &self.to, r, 8.0)?.chosen(&ring.visual)?;
            add(&self.to, &[&ui.label(name, SMALL, ui.theme.text, r.x + (r.w - ui.wide(name, SMALL)?) / 2.0, r.y + r.h + 14.0)?])?;
            self.spot(Spot::new(format!("Finished look: {name}"), Role::Choice, Layer::Sheet, group, Rect { h: r.h + 24.0, ..r }, Act::Set(Box::new(move |m| m.settings = look.on(&m.settings))), face)
                .state(move |m| State::On(look.is(&m.settings))));
        }
        self.y += all.len().div_ceil(row) as f32 * tall + GAP - 8.0;
        Ok(())
    }
}

/// Turns one monitor on or off. The last one stays on, because the card has its own switch.
/// `all`: every connected monitor, and whether it is the main one.
fn choose(chosen: &mut Vec<settings::Monitor>, all: &[(settings::Monitor, bool)], id: settings::Id) {
    let main = all.iter().find(|a| a.1).map(|a| &a.0);
    // An empty list means the main monitor, whichever that is.
    if chosen.is_empty() { chosen.extend(main.cloned()); }
    if let Some(i) = chosen.iter().position(|c| c.id == id) {
        let others = chosen.iter().any(|c| c.id != id && all.iter().any(|a| a.0.id == c.id));
        if others { chosen.remove(i); }
    } else {
        chosen.extend(all.iter().find(|a| a.0.id == id).map(|a| a.0.clone()));
    }
    if let ([one], Some(main)) = (&chosen[..], main) && one.id == main.id { chosen.clear(); }
}

/// A page with settings.
pub fn page(pen: Pen, page: Page, m: &Model, open: bool) -> Result<Sheet> {
    let mut pen = pen;
    let (mut places, mut rest) = (vec![], vec![]);
    let mut groups: Vec<(Group, Vec<Row>)> = vec![];
    for r in rows::rows(page, pen.monitors) { match groups.last_mut() { Some((g, all)) if *g == r.group => all.push(r), _ => groups.push((r.group, vec![r])) } }
    for (group, all) in groups {
        if group == Group::More { rest = all; continue }
        if group == Group::Form {
            pen.heading("Finished looks", "They change the arrangement and the corners. Your colours stay")?;
            if page == Page::Claude { pen.looks(Which::Claude, &CLAUDE, m)? } else { pen.looks(Which::Music, &MUSIC, m)? }
        }
        if let Some((text, note)) = group.heading(page) { pen.heading(text, note)?; }
        places.extend(pen.rows(all)?);
    }
    if rest.is_empty() { let h = pen.y; return Ok(pen.finish(places, h, None)) }

    let ui = pen.ui;
    let bar = Rect::new(0.0, pen.y, pen.w, 44.0);
    add(&pen.to, &[&ui.plate(bar, 8.0, ui.theme.group)?.visual])?;
    let face = Flat::new(ui, &pen.to, bar, 8.0)?;
    add(&pen.to, &[&ui.label("More", BODY, ui.theme.text, PAD, bar.y + 22.0)?])?;
    let arrow = ui.text("\u{E70D}", ICON, ui.theme.quiet, Rect::new(pen.w - PAD - 24.0, bar.y + 10.0, 24.0, 24.0))?;
    arrow.SetCenterPoint(v3(12.0, 12.0))?;
    add(&pen.to, &[&arrow])?;
    let g = pen.next_group();
    pen.spot(Spot::new("More settings", Role::Button, Layer::Sheet, g, bar, Act::Go(Go::More), face));
    pen.y += 44.0 + 8.0;

    // The rest is drawn into its own layer, which is cut off below while it is closed.
    let height = pen.y;
    let all = std::mem::replace(&mut pen.to, ui.group((0.0, 0.0))?);
    pen.more = true;
    places.extend(pen.rows(rest)?);
    let w = ui.wide("Reset this page", BODY)? + 32.0;
    pen.button("Reset this page", Rect::new(0.0, pen.y, w, 32.0), Go::ResetPage, false)?;
    let end = pen.y + 32.0 + GAP;
    let clip = ui.paint.c.CreateInsetClip()?;
    pen.to.SetSize(v2(pen.w, end))?;
    pen.to.SetClip(&clip)?;
    add(&all, &[&pen.to])?;
    pen.to = all;
    let mut more = More { clip, arrow, height: end - height, open };
    more.set(ui, open, false)?;
    Ok(pen.finish(places, height, Some(more)))
}

/// Fades a part of the page in, a little from below.
pub fn arrive(ui: &Ui, v: &ContainerVisual, delay: i64) -> Result<()> {
    let to = v.Offset()?;
    v.SetOpacity(0.0)?;
    v.SetOffset(v3(to.x, to.y + 8.0))?;
    ui.paint.motion.spring_from(v, h!("Opacity"), 1.0, FX, delay, 0.0)?;
    ui.paint.motion.spring_from(v, h!("Offset.Y"), to.y, GLIDE, delay, 0.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use settings::Id;

    fn ids(list: &[settings::Monitor]) -> Vec<u64> { list.iter().map(|m| m.id.0).collect() }
    fn some(n: &[u64]) -> Vec<settings::Monitor> { n.iter().map(|&n| settings::Monitor { id: Id(n), name: String::new() }).collect() }
    /// The first one is the main monitor.
    fn all(n: &[u64]) -> Vec<(settings::Monitor, bool)> { some(n).into_iter().enumerate().map(|(i, m)| (m, i == 0)).collect() }

    #[test]
    fn monitors_go_on_and_off() {
        let (screens, mut c) = (all(&[1, 2, 3]), vec![]);
        choose(&mut c, &screens, Id(1));
        assert_eq!(c, [], "the last one stays, and the main monitor alone is the default");
        choose(&mut c, &screens, Id(3));
        assert_eq!(ids(&c), [1, 3]);
        choose(&mut c, &screens, Id(1));
        assert_eq!(ids(&c), [3]);
        choose(&mut c, &screens, Id(3));
        assert_eq!(ids(&c), [3], "the last one stays");
        choose(&mut c, &screens, Id(1));
        choose(&mut c, &screens, Id(3));
        assert_eq!(c, [], "back to the default");
    }

    #[test]
    fn an_unplugged_monitor_is_kept_but_does_not_count_as_the_last_one() {
        let mut c = some(&[1, 9]);
        choose(&mut c, &all(&[1, 2]), Id(1));
        assert_eq!(ids(&c), [1, 9]);
        choose(&mut c, &all(&[1, 2]), Id(2));
        choose(&mut c, &all(&[1, 2]), Id(1));
        assert_eq!(ids(&c), [9, 2]);
    }
}
