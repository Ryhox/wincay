//! Lays out a page from its rows: groups, names, controls, and the part under "Advanced".
use journal::Result;
use crate::faces::*;
use crate::model::Model;
use crate::picture::small_timers;
use crate::rows::{self, Colors, Edge, Group, Here, One, Own, Part, Row, Tile};
use crate::small::Small;
use crate::spot::*;
use crate::ui::*;
use kit::look::solid;
use kit::screens::Monitor;
use kit::settings::{self, Form, Kind, Rgb, Settings, Sign};
use kit::spring::{FX, GLIDE};
use kit::stack::Which;
use std::rc::Rc;
use windows::UI::Color;
use windows::UI::Composition::*;
use windows::Win32::Foundation::HWND;
use windows::core::*;

const PAD: f32 = 16.0;
const REVERT: f32 = 28.0;
const DOT: f32 = 28.0;
/// Between two groups.
const GAP: f32 = 16.0;
/// Height of a choice: the card in small and its name.
const TILE: f32 = 56.0 + 24.0;

pub struct Sheet {
    pub visual: ContainerVisual,
    pub page: Page,
    pub spots: Vec<Spot>,
    /// Where each row lies, in the order of `rows`.
    pub rows: Vec<At>,
    /// The state of Claude each row is about.
    pub states: Vec<Option<&'static str>>,
    /// Rows with a colour for the edge: which one, and where its dot is.
    pub edges: Vec<(Edge, usize, Rect)>,
    pub cards: Vec<Small>,
    /// With every "Advanced" open.
    pub height: f32,
    pub folds: Vec<Fold>,
}

/// A place on the page. Rectangles count as if every "Advanced" were open.
#[derive(Clone, Copy)]
pub struct At { pub rect: Rect, pub after: usize, pub inside: Option<usize>, pub extra: bool }

/// The "Advanced" of one section. Opening it makes the card of the section longer and moves everything below down.
pub struct Fold {
    clip: InsetClip,
    /// The card it is part of, how wide that is, and how high while closed.
    card: CompositionRoundedRectangleGeometry,
    wide: f32,
    shut: f32,
    /// Everything below it on the page.
    tail: ContainerVisual,
    arrow: SpriteVisual,
    pub height: f32,
    pub open: bool,
    /// The last rows, which are only there while a setting asks for them: how high, when, and whether now.
    extra: f32,
    pub when: Option<fn(&Model) -> bool>,
    pub more: bool,
    /// The second tone behind the rows, with its size.
    panel: CompositionRoundedRectangleGeometry,
    panel_size: (f32, f32),
}

impl Fold {
    /// How much of it cannot be seen.
    fn hidden(&self) -> f32 { if !self.open { self.height } else if self.more { 0.0 } else { self.extra } }

    pub fn set(&mut self, ui: &Ui, open: bool, soft: bool) -> Result<()> {
        self.open = open;
        let turned = if open { 180.0 } else { 0.0 };
        let hidden = self.hidden();
        let panel = self.panel_size.1 - if self.more { 0.0 } else { self.extra };
        let card = self.shut + self.height - hidden;
        if !soft {
            self.panel.SetSize(v2(self.panel_size.0, panel))?;
            self.card.SetSize(v2(self.wide, card))?;
            self.clip.SetBottomInset(hidden)?;
            self.tail.SetOffset(v3(0.0, -hidden))?;
            return Ok(self.arrow.SetRotationAngleInDegrees(turned)?);
        }
        ui.spring(&self.panel, h!("Size.Y"), panel, GLIDE)?;
        ui.spring(&self.card, h!("Size.Y"), card, GLIDE)?;
        ui.spring(&self.clip, h!("BottomInset"), hidden, GLIDE)?;
        ui.spring(&self.tail, h!("Offset.Y"), -hidden, GLIDE)?;
        ui.spring(&self.arrow, h!("RotationAngleInDegrees"), turned, GLIDE)
    }
}

impl Sheet {
    fn hidden(&self, f: &[Fold]) -> f32 { f.iter().map(Fold::hidden).sum() }
    /// How much higher something stands because of closed parts above it.
    pub fn shift(&self, after: usize) -> f32 { self.hidden(&self.folds[..after.min(self.folds.len())]) }
    pub fn shows(&self, inside: Option<usize>, extra: bool) -> bool { inside.is_none_or(|i| self.folds.get(i).is_some_and(|f| f.open && (!extra || f.more))) }
    /// Where it can be seen right now. None: it is closed away.
    pub fn lies(&self, at: At) -> Option<Rect> { self.shows(at.inside, at.extra).then(|| at.rect.moved(0.0, -self.shift(at.after))) }
    pub fn full_height(&self) -> f32 { self.height - self.hidden(&self.folds) }
}

pub struct Pen<'a> {
    pub ui: &'a Ui,
    pub window: HWND,
    pub here: &'a Here,
    /// Width of the column.
    pub w: f32,
    pub y: f32,
    pub to: ContainerVisual,
    pub spots: Vec<Spot>,
    pub cards: Vec<Small>,
    states: Vec<Option<&'static str>>,
    edges: Vec<(Edge, usize, Rect)>,
    group: usize,
    folds: Vec<Fold>,
    inside: Option<usize>,
    extra: bool,
    /// How far rows are moved to the right, so that advanced ones are seen to belong to their "Advanced".
    indent: f32,
}

impl<'a> Pen<'a> {
    pub fn new(ui: &'a Ui, window: HWND, here: &'a Here, w: f32) -> Result<Self> {
        Ok(Self { ui, window, here, w, y: 0.0, to: ui.group((0.0, 0.0))?, spots: vec![], cards: vec![], states: vec![], edges: vec![], group: 100, folds: vec![], inside: None, extra: false, indent: 0.0 })
    }

    /// Everything until the next call belongs together for the arrow keys.
    pub fn next_group(&mut self) -> usize { self.group += 1; self.group }

    pub fn spot(&mut self, mut s: Spot) { (s.after, s.inside, s.extra) = (self.folds.len(), self.inside, self.extra); self.spots.push(s); }

    pub fn finish(self, page: Page, rows: Vec<At>, height: f32) -> Sheet { Sheet { visual: self.to, page, spots: self.spots, rows, states: self.states, edges: self.edges, cards: self.cards, height, folds: self.folds } }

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
        let places = self.items(rows)?;
        self.y += 4.0;
        self.card(from)?;
        self.y += GAP;
        Ok(places)
    }

    fn items(&mut self, rows: Vec<Row>) -> Result<Vec<Rect>> { rows.into_iter().map(|r| self.row(r)).collect() }

    /// The plate of a section, from `from` to here, below what is already drawn.
    fn card(&mut self, from: f32) -> Result<Plate> {
        let plate = self.ui.plate(Rect::new(0.0, from, self.w, self.y - from), 8.0, self.ui.theme.group)?;
        self.to.Children()?.InsertAtBottom(&plate.visual)?;
        Ok(plate)
    }

    fn row(&mut self, r: Row) -> Result<Rect> {
        let ui = self.ui;
        let (cw, ch) = self.size(&r.part)?;
        self.states.push(r.state);
        let dot = if r.edge.is_some() { 4.0 + DOT } else { 0.0 };
        let right = cw + dot + if r.own.is_some() { 8.0 + REVERT } else { 0.0 };
        let left = PAD + self.indent;
        let beside = self.w - left - PAD - right - if right > 0.0 { 16.0 } else { 0.0 };
        // If the name has no room beside the control, the control goes below it.
        let stacked = cw > 0.0 && beside < ui.wide(&r.title, BODY)?.max(150.0);
        let tw = if stacked { self.w - left - PAD - REVERT - 8.0 } else { beside };
        let hint = if r.hint.is_empty() { 0.0 } else { ui.paint.height(&r.hint, SMALL, tw)?.ceil() };
        let text = 20.0 + hint;
        let h = if stacked { 12.0 + text + 8.0 + ch + 12.0 } else { (text.max(ch) + 20.0).max(52.0) };
        let place = Rect::new(0.0, self.y, self.w, h);
        let ty = self.y + if stacked { 12.0 } else { (h - text) / 2.0 };
        add(&self.to, &[&ui.text(&r.title, BODY, ui.theme.text, Rect::new(left, ty, tw, 20.0))?])?;
        if hint > 0.0 { add(&self.to, &[&ui.text(&r.hint, SMALL, ui.theme.quiet, Rect::new(left, ty + 20.0, tw, hint))?])?; }
        let at = if stacked { Rect::new(left, self.y + h - 12.0 - ch, cw, ch) } else { Rect::new(self.w - PAD - dot - cw, self.y + (h - ch) / 2.0, cw, ch) };
        let first = self.spots.len();
        if matches!(r.part, Part::Note) { self.spot(Spot::read(format!("{}. {}", r.title, r.hint), Role::Text, Layer::Sheet, place)); }
        self.part(&r.title, r.part, at)?;
        if let Some(e) = r.edge {
            let d = Rect::new(at.x + at.w + 4.0, at.y + (at.h - DOT) / 2.0, DOT, DOT);
            let (face, g, get) = (Dot::new(ui, &self.to, d)?, self.next_group(), e.colors.get);
            self.spot(Spot::new(format!("{}: colour of the sign", r.title), Role::Button, Layer::Sheet, g, d, Act::Go(Go::Colors(self.edges.len())), face).state(move |m| State::Text(get(m).into())));
            self.edges.push((e, self.states.len() - 1, d));
        }
        for s in &mut self.spots[first..] { s.help = r.hint.to_string(); }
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
            Part::Typed(w, ..) => (*w, 32.0),
            Part::Keys(..) | Part::Folder(_) => (208.0, 32.0),
            Part::Note | Part::Tiles(_) => (0.0, 0.0),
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
                for (t, m) in tiles.into_iter().zip(&self.here.monitors) { self.monitor(t.moved(at.x, at.y), m, group, list)?; }
            }
            Part::Buttons(all) => {
                let mut x = at.x;
                for (name, go) in all {
                    let w = ui.wide(name, BODY)? + 32.0;
                    self.button(name, Rect::new(x, at.y, w, 32.0), go, false)?;
                    x += w + 8.0;
                }
            }
            Part::Typed(_, get, set) => {
                let face = Field::new(ui, &self.to, at)?;
                self.spot(Spot::new(title, Role::Field, Layer::Sheet, group, at, Act::Type(Box::new(set)), face).state(move |m| State::Text(get(m))));
            }
            Part::Keys(get, set) => {
                let face = Field::new(ui, &self.to, at)?;
                self.spot(Spot::new(title, Role::Field, Layer::Sheet, group, at, Act::Keys(Box::new(set)), face).state(move |m| State::Text(get(m).map_or("None".into(), String::from))));
            }
            Part::Folder(get) => {
                let face = Field::new(ui, &self.to, at)?;
                self.spot(Spot::new(title, Role::Field, Layer::Sheet, group, at, Act::Go(Go::Folder), face).state(move |m| State::Text(get(m))));
            }
            // Has no row of its own, see `tiles`.
            Part::Note | Part::Tiles(_) => {}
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
        let all = || self.here.monitors.iter().map(|m| m.rect);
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
        let all: Vec<_> = self.here.monitors.iter().map(|m| (settings::Monitor { id: m.id, name: m.name.clone() }, m.main)).collect();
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

    /// A real card in small, on a piece of taskbar. `news`: see `Tile`.
    pub fn small(&mut self, r: Rect, (which, news): (Which, bool), m: &Model, style: impl Fn(&Settings) -> Settings + 'static) -> Result<()> {
        let ui = self.ui;
        add(&self.to, &[&ui.plate(r, 8.0, Color { A: 255, ..ui.theme.bar })?.visual])?;
        self.cards.push(Small::new(ui, small_timers(self.window, self.cards.len()), &self.to, r, (which, news), m, style)?);
        Ok(())
    }

    pub fn at(&self, rect: Rect) -> At { At { rect, after: self.folds.len(), inside: self.inside, extra: self.extra } }

    /// The "Advanced" of a section: the last row of its card, and below it, in the same card, rows that are cut off
    /// while it is closed. `top` is where the card begins, `holds` says what is in there.
    fn fold(&mut self, section: &str, holds: &str, top: f32, rows: Vec<Row>, m: &Model, open: bool) -> Result<Vec<At>> {
        let (ui, number) = (self.ui, self.folds.len());
        let button = Rect::new(4.0, self.y, self.w - 8.0, 44.0);
        let face = Flat::new(ui, &self.to, button, 4.0)?;
        let middle = button.y + button.h / 2.0;
        add(&self.to, &[&ui.label("Advanced", BODY, ui.theme.text, PAD, middle)?])?;
        add(&self.to, &[&ui.label(holds, SMALL, ui.theme.quiet, PAD + ui.wide("Advanced", BODY)? + 12.0, middle)?])?;
        let arrow = ui.text("\u{E70D}", ICON, ui.theme.quiet, Rect::new(self.w - PAD - 24.0, middle - 12.0, 24.0, 24.0))?;
        arrow.SetCenterPoint(v3(12.0, 12.0))?;
        add(&self.to, &[&arrow])?;
        let g = self.next_group();
        self.spot(Spot::new(format!("Advanced {section}").trim(), Role::Button, Layer::Sheet, g, button, Act::Go(Go::Advanced(number)), face));
        self.y += button.h;

        let (from, shut) = (self.y, self.y + 4.0 - top);
        let outer = std::mem::replace(&mut self.to, ui.group((0.0, 0.0))?);
        (self.inside, self.indent) = (Some(number), 16.0);
        self.y += 4.0;
        let (some, always): (Vec<Row>, Vec<Row>) = rows.into_iter().partition(|r| r.when.is_some());
        let when = some.first().and_then(|r| r.when);
        let mut places: Vec<At> = self.items(always)?.into_iter().map(|r| self.at(r)).collect();
        let before = self.y;
        self.extra = true;
        for r in self.items(some)? { places.push(self.at(r)); }
        self.extra = false;
        let extra = self.y - before;
        self.y += 4.0;
        (self.inside, self.indent) = (None, 0.0);
        let panel = ui.plate(Rect::new(4.0, from, self.w - 8.0, self.y - from), 4.0, ui.theme.control)?;
        self.to.Children()?.InsertAtBottom(&panel.visual)?;
        let clip = ui.paint.c.CreateInsetClip()?;
        self.to.SetSize(v2(self.w, self.y))?;
        self.to.SetClip(&clip)?;
        let layer = std::mem::replace(&mut self.to, outer);
        let height = self.y - from;
        self.y += 4.0;
        let card = self.card(top)?.shape;
        let tail = ui.group((0.0, 0.0))?;
        add(&self.to, &[&layer])?;
        add(&self.to, &[&tail])?;
        self.to = tail.clone();
        let more = when.is_none_or(|when| when(m));
        let (panel_size, panel) = ((self.w - 8.0, panel.shape.Size()?.y), panel.shape);
        let mut fold = Fold { clip, card, wide: self.w, shut, tail, arrow, height, open, extra, when, more, panel, panel_size };
        fold.set(ui, open, false)?;
        self.folds.push(fold);
        self.y += GAP;
        Ok(places)
    }

    /// One of the two choices on top of a card's page: its name, and the real card in small for every option.
    fn tiles(&mut self, r: Row, m: &Model) -> Result<Rect> {
        let (ui, group, from) = (self.ui, self.next_group(), self.y);
        self.states.push(None);
        add(&self.to, &[&ui.label(&r.title, BODY, ui.theme.text, PAD, from + 10.0)?])?;
        add(&self.to, &[&ui.label(&r.hint, SMALL, ui.theme.quiet, PAD + ui.wide(&r.title, BODY)? + 12.0, from + 10.0)?])?;
        let mut heading = Spot::read(r.title.to_string(), Role::Heading, Layer::Sheet, Rect::new(PAD, from, self.w - 2.0 * PAD - REVERT, 20.0));
        heading.help = r.hint.to_string();
        self.spot(heading);
        if let Some(Own { changed, reset }) = r.own {
            let b = Rect::new(self.w - PAD - REVERT, from - 4.0, REVERT, REVERT);
            let face = Revert::new(ui, &self.to, b)?;
            let g = self.next_group();
            self.spot(Spot::new(format!("Reset {}", r.title), Role::Button, Layer::Sheet, g, b, Act::Set(Box::new(reset)), face).state(move |m| State::On(changed(m))));
        }
        self.y += 16.0;
        let Part::Tiles(all) = r.part else { return Ok(Rect::new(0.0, from, self.w, 20.0)) };
        let gap = 12.0;
        let w = (self.w - 24.0 - gap * (all.len() - 1) as f32) / all.len() as f32;
        for (i, Tile { one: One { name, on, set }, which, news }) in all.into_iter().enumerate() {
            let at = Rect::new(12.0 + i as f32 * (w + gap), self.y + 12.0, w, 56.0);
            let spoken = format!("{}: {name}", r.title);
            let set: Rc<dyn Fn(&mut Model)> = set.into();
            let put = set.clone();
            // What the card would look like if this were chosen.
            let style = move |s: &Settings| { let mut m = Model { settings: s.clone(), ..Default::default() }; put(&mut m); m.settings };
            self.picture(&spoken, &name, at, (which, news), m, group, style, on, Box::new(move |m| set(m)))?;
        }
        self.y += TILE + 24.0;
        Ok(Rect::new(0.0, from, self.w, self.y - from))
    }

    /// A choice shown as the real card in small, with its name below. `r` is the card.
    #[allow(clippy::too_many_arguments)]
    fn picture(&mut self, spoken: &str, name: &str, r: Rect, which: (Which, bool), m: &Model, group: usize, style: impl Fn(&Settings) -> Settings + 'static, on: Box<dyn Fn(&Model) -> bool>, set: Box<dyn Fn(&mut Model)>) -> Result<()> {
        let ui = self.ui;
        self.small(r, which, m, style)?;
        let ring = ui.ring(r.inset(-3.0), 11.0, 2.0, ui.theme.accent)?;
        add(&self.to, &[&ring.visual])?;
        let face = Flat::new(ui, &self.to, r, 8.0)?.chosen(&ring.visual)?;
        add(&self.to, &[&ui.label(name, SMALL, ui.theme.text, r.x + (r.w - ui.wide(name, SMALL)?) / 2.0, r.y + r.h + 14.0)?])?;
        self.spot(Spot::new(spoken, Role::Choice, Layer::Sheet, group, Rect { h: r.h + 24.0, ..r }, Act::Set(set), face).state(move |m| State::On(on(m))));
        Ok(())
    }

    /// The first choices there are: our own style or Windows' style, and where a card behind says that it has news.
    pub fn styles(&mut self, m: &Model) -> Result<()> {
        self.pair([(Kind::Own, "Our own style"), (Kind::Windows, "Windows style")], false, m, |f| &mut f.kind)?;
        self.pair([(Sign::Beside, "News beside the card"), (Sign::Behind, "News behind the card")], true, m, |f| &mut f.sign)
    }

    fn pair<T: Copy + PartialEq + 'static>(&mut self, two: [(T, &str); 2], news: bool, m: &Model, field: fn(&mut Form) -> &mut T) -> Result<()> {
        let group = self.next_group();
        let gap = 10.0;
        let w = (self.w - gap) / 2.0;
        for (i, (value, name)) in two.into_iter().enumerate() {
            let r = Rect::new(i as f32 * (w + gap), self.y, w, 56.0);
            let style = move |s: &Settings| { let mut s = s.clone(); *field(&mut s.form) = value; s };
            self.picture(name, name, r, (Which::Music, news), m, group, style, Box::new(move |m| *field(&mut m.settings.form.clone()) == value), Box::new(move |m| *field(&mut m.settings.form) = value))?;
        }
        self.y += TILE + GAP;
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

/// A page with settings. `open` says which "Advanced" parts were open before.
pub fn page(mut pen: Pen, page: Page, m: &Model, open: &[bool]) -> Result<Sheet> {
    let mut groups: Vec<(Group, Vec<Row>)> = vec![];
    for r in rows::rows(page, pen.here) { match groups.last_mut() { Some((g, all)) if *g == r.group => all.push(r), _ => groups.push((r.group, vec![r])) } }
    let root = pen.to.clone();
    let mut places = vec![];
    for (group, all) in groups {
        let (rare, common): (Vec<Row>, Vec<Row>) = all.into_iter().partition(|r| r.advanced);
        if let Some((text, note)) = group.heading(page) { pen.heading(text, note)?; }
        let choice = matches!(common.first(), Some(Row { part: Part::Tiles(_), .. }));
        // A section without anything rare is drawn in one go.
        if rare.is_empty() && !choice {
            for rect in pen.rows(common)? { places.push(pen.at(rect)); }
            continue;
        }
        let holds = if group == Group::States { "What each state does".to_string() } else { rare.iter().filter(|r| r.when.is_none()).map(|r| &*r.title).collect::<Vec<_>>().join(", ") };
        let section = group.heading(page).map(|h| h.0).unwrap_or_default();
        let top = pen.y;
        if choice {
            // The pictures come first, plain rows below them.
            pen.y += 12.0;
            let (pictures, plain): (Vec<Row>, Vec<Row>) = common.into_iter().partition(|r| matches!(r.part, Part::Tiles(_)));
            for r in pictures { let rect = pen.tiles(r, m)?; places.push(pen.at(rect)); }
            for rect in pen.items(plain)? { places.push(pen.at(rect)); }
            pen.y += 4.0;
        } else {
            pen.y += 4.0;
            for rect in pen.items(common)? { places.push(pen.at(rect)); }
        }
        if rare.is_empty() {
            pen.card(top)?;
            pen.y += GAP;
            continue;
        }
        let was = open.get(pen.folds.len()).copied().unwrap_or(false);
        places.extend(pen.fold(section, &holds, top, rare, m, was)?);
    }
    if page != Page::General {
        let w = pen.ui.wide("Reset this page", BODY)? + 32.0;
        pen.button("Reset this page", Rect::new(0.0, pen.y, w, 32.0), Go::ResetPage, false)?;
        pen.y += 32.0 + GAP;
    }
    let height = pen.y;
    pen.to = root;
    let sheet = pen.finish(page, places, height);
    Ok(sheet)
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
