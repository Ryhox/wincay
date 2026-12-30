//! How the spots look and move. Sizes and behaviour follow Windows 11's own controls.
use journal::Result;
use crate::spot::{Face, Feel, State};
use crate::ui::*;
use kit::look::solid;
use kit::settings::Rgb;
use kit::spring::{FX, FX_FAST, GLIDE, PRESS, QUICK};
use std::cell::Cell;
use std::rc::Rc;
use windows::UI::Color;
use windows::UI::Composition::*;
use windows::core::*;

/// How visible the plate under the mouse is.
fn plate(feel: Feel) -> f32 { if feel.down { 0.6 } else if feel.hover { 1.0 } else { 0.0 } }

/// Buttons, tiles and links: a plate appears under the mouse, and something may show that it is chosen.
pub struct Flat { pub hover: Plate, pub chosen: Option<Visual> }

impl Flat {
    pub fn new(ui: &Ui, on: &ContainerVisual, r: Rect, radius: f32) -> Result<Self> {
        let hover = ui.plate(r, radius, ui.theme.hover)?;
        hover.visual.SetOpacity(0.0)?;
        add(on, &[&hover.visual])?;
        Ok(Self { hover, chosen: None })
    }
    pub fn chosen(mut self, v: &impl Interface) -> Result<Self> { self.chosen = Some(v.cast()?); Ok(self) }
}

impl Face for Flat {
    fn show(&mut self, ui: &Ui, state: &State, feel: Feel, first: bool) -> Result<()> {
        ui.spring(&self.hover.visual, h!("Opacity"), plate(feel), FX_FAST)?;
        let Some(v) = &self.chosen else { return Ok(()) };
        let on = *state == State::On(true);
        if first { Ok(v.SetOpacity(on as u8 as f32)?) } else { ui.fade(v, on) }
    }
}

/// A small round colour that opens a choice of colours.
pub struct Dot { flat: Flat, on: ContainerVisual, r: Rect }

impl Dot {
    pub fn new(ui: &Ui, on: &ContainerVisual, r: Rect) -> Result<Self> {
        let colour = ui.group((0.0, 0.0))?;
        let flat = Flat::new(ui, on, r, 4.0)?;
        add(on, &[&colour])?;
        Ok(Self { flat, on: colour, r })
    }
}

impl Face for Dot {
    fn show(&mut self, ui: &Ui, state: &State, feel: Feel, first: bool) -> Result<()> {
        if let State::Text(t) = state && let Ok(c) = Rgb::try_from(t.clone()) {
            self.on.Children()?.RemoveAll()?;
            add(&self.on, &[&ui.plate(self.r.inset(6.0), self.r.h / 2.0 - 6.0, solid(c))?.visual])?;
        }
        self.flat.show(ui, state, feel, first)
    }
}

/// The one button that matters. Grey until it may be used.
pub struct Lock { flat: Flat, open: ContainerVisual }

impl Lock {
    pub fn new(ui: &Ui, on: &ContainerVisual, name: &str, r: Rect) -> Result<Self> {
        let (t, x) = (&ui.theme, r.x + (r.w - ui.wide(name, BODY)?) / 2.0);
        let open = ui.group((0.0, 0.0))?;
        for (to, back, ink) in [(on, t.control, t.quiet), (&open, t.accent, t.on_accent)] { add(to, &[&ui.plate(r, 4.0, back)?.visual])?; add(to, &[&ui.label(name, BODY, ink, x, r.y + r.h / 2.0)?])?; }
        add(on, &[&open])?;
        Ok(Self { flat: Flat::new(ui, on, r, 4.0)?, open })
    }
}

impl Face for Lock {
    fn show(&mut self, ui: &Ui, state: &State, feel: Feel, first: bool) -> Result<()> {
        let on = *state != State::Locked;
        if first { self.open.SetOpacity(on as u8 as f32)? } else { ui.fade(&self.open, on)? }
        self.flat.show(ui, state, if on { feel } else { Feel::default() }, first)
    }
}

/// The plate behind the chosen one of several. It glides from one to the next.
pub struct Marker { plate: Plate, owner: Cell<Option<usize>> }

impl Marker {
    /// `area` is where it may go.
    pub fn new(ui: &Ui, on: &ContainerVisual, area: Rect, height: f32, radius: f32, color: Color) -> Result<Rc<Self>> {
        let plate = ui.plate(Rect { h: height, ..area }, radius, color)?;
        plate.visual.SetSize(v2(area.w, area.h))?;
        plate.visual.SetOpacity(0.0)?;
        add(on, &[&plate.visual])?;
        Ok(Rc::new(Self { plate, owner: Cell::new(None) }))
    }
}

/// One of several, of which one is chosen.
pub struct OneOf {
    hover: Plate,
    marker: Rc<Marker>,
    /// Where the marker goes, counted from its area.
    at: (f32, f32, f32),
    number: usize,
}

impl OneOf {
    pub fn new(ui: &Ui, on: &ContainerVisual, r: Rect, radius: f32, marker: Rc<Marker>, area: Rect, number: usize) -> Result<Self> {
        let hover = ui.plate(r, radius, ui.theme.hover)?;
        hover.visual.SetOpacity(0.0)?;
        add(on, &[&hover.visual])?;
        Ok(Self { hover, marker, at: (ui.snap(r.x) - ui.snap(area.x), ui.snap(r.y) - ui.snap(area.y), r.w), number })
    }
}

impl Face for OneOf {
    fn show(&mut self, ui: &Ui, state: &State, feel: Feel, _: bool) -> Result<()> {
        let (on, m) = (*state == State::On(true), &self.marker);
        // On the marker there is nothing left to point out.
        ui.spring(&self.hover.visual, h!("Opacity"), if on { 0.0 } else { plate(feel) }, FX_FAST)?;
        let mine = m.owner.get() == Some(self.number);
        if on && !mine {
            m.plate.visual.SetOpacity(1.0)?;
            let (x, y, w) = self.at;
            if m.owner.replace(Some(self.number)).is_none() {
                for what in [h!("Offset.X"), h!("Offset.Y"), h!("Size.X")] { m.plate.shape.StopAnimation(what)?; }
                m.plate.shape.SetOffset(v2(x, y))?;
                m.plate.shape.SetSize(v2(w, m.plate.shape.Size()?.y))?;
            } else {
                for (what, to) in [(h!("Offset.X"), x), (h!("Offset.Y"), y), (h!("Size.X"), w)] { ui.spring(&m.plate.shape, what, to, GLIDE)?; }
            }
        } else if !on && mine {
            // Another one takes over in the same moment. A value set by hand is none of them, and nothing is marked.
            m.plate.visual.SetOpacity(0.0)?;
            m.owner.set(Some(usize::MAX));
        }
        Ok(())
    }
}

/// Windows' switch: 40 x 20.
pub struct Switch { on: Plate, knob: ContainerVisual, dots: [Plate; 2] }

impl Switch {
    pub fn new(ui: &Ui, to: &ContainerVisual, r: Rect) -> Result<Self> {
        let t = &ui.theme;
        let off = ui.ring(r, 10.0, 1.0, t.outline)?;
        let on = ui.plate(r, 10.0, t.accent)?;
        let knob = ui.group((r.x, r.y))?;
        knob.SetSize(v2(20.0, 20.0))?;
        knob.SetCenterPoint(v3(10.0, 10.0))?;
        let dot = |c| ui.plate(Rect::new(4.0, 4.0, 12.0, 12.0), 6.0, c);
        let dots = [dot(t.quiet)?, dot(t.on_accent)?];
        add(&knob, &[&dots[0].visual, &dots[1].visual])?;
        add(to, &[&off.visual, &on.visual])?;
        add(to, &[&knob])?;
        Ok(Self { on, knob, dots })
    }
}

impl Face for Switch {
    fn show(&mut self, ui: &Ui, state: &State, feel: Feel, first: bool) -> Result<()> {
        let on = *state == State::On(true);
        let x = ui.snap(self.on.visual.Offset()?.x + if on { 20.0 } else { 0.0 });
        let shown = |v: &Visual, yes: bool| if first { v.SetOpacity(yes as u8 as f32).map_err(Into::into) } else { ui.spring(v, h!("Opacity"), yes as u8 as f32, FX) };
        shown(&self.on.visual.cast()?, on)?;
        shown(&self.dots[1].visual.cast()?, on)?;
        shown(&self.dots[0].visual.cast()?, !on)?;
        let to = self.knob.Offset()?;
        if first { self.knob.SetOffset(v3(x, to.y))? } else { ui.spring(&self.knob, h!("Offset.X"), x, QUICK)? }
        let (w, h) = if feel.down { (17.0 / 12.0, 14.0 / 12.0) } else if feel.hover { (14.0 / 12.0, 14.0 / 12.0) } else { (1.0, 1.0) };
        ui.spring(&self.knob, h!("Scale.X"), w, PRESS)?;
        ui.spring(&self.knob, h!("Scale.Y"), h, PRESS)
    }
}

/// The track is `r`, 4 high. The value stands left of it.
pub struct Slider { r: Rect, fill: Plate, thumb: ContainerVisual, dot: Plate, value: ContainerVisual, text: String }

pub const THUMB: f32 = 20.0;
const VALUE: f32 = 64.0;

impl Slider {
    pub fn new(ui: &Ui, to: &ContainerVisual, r: Rect) -> Result<Self> {
        let t = &ui.theme;
        let middle = r.y + r.h / 2.0;
        let line = Rect::new(r.x, middle - 2.0, r.w, 4.0);
        let back = ui.plate(line, 2.0, t.outline)?;
        let fill = ui.plate(line, 2.0, t.accent)?;
        add(to, &[&back.visual, &fill.visual])?;
        let thumb = ui.group((r.x, middle - THUMB / 2.0))?;
        thumb.SetSize(v2(THUMB, THUMB))?;
        // A soft edge, so the thumb is visible on any colour.
        let edge = ui.plate(Rect::new(-1.0, -1.0, THUMB + 2.0, THUMB + 2.0), THUMB / 2.0 + 1.0, kit::look::grey(0x30, 0))?;
        let round = ui.plate(Rect::new(0.0, 0.0, THUMB, THUMB), THUMB / 2.0, t.thumb)?;
        let dot = ui.plate(Rect::new(4.0, 4.0, 12.0, 12.0), 6.0, t.accent)?;
        dot.visual.SetCenterPoint(v3(6.0, 6.0))?;
        add(&thumb, &[&edge.visual, &round.visual, &dot.visual])?;
        let value = ui.group((r.x - VALUE - 12.0, middle - 10.0))?;
        add(to, &[&thumb, &value])?;
        Ok(Self { r, fill, thumb, dot, value, text: String::new() })
    }
}

impl Face for Slider {
    fn show(&mut self, ui: &Ui, state: &State, feel: Feel, first: bool) -> Result<()> {
        let State::Share(share, text) = state else { return Ok(()) };
        let x = share * (self.r.w - THUMB);
        let from = ui.snap(self.r.x);
        if first {
            self.thumb.SetOffset(v3(from + x, self.thumb.Offset()?.y))?;
            self.fill.shape.SetSize(v2(x + THUMB / 2.0, 4.0))?;
        } else {
            ui.spring(&self.thumb, h!("Offset.X"), from + x, FX_FAST)?;
            ui.spring(&self.fill.shape, h!("Size.X"), x + THUMB / 2.0, FX_FAST)?;
        }
        let dot = if feel.down { 0.8 } else if feel.hover { 1.15 } else { 1.0 };
        for axis in [h!("Scale.X"), h!("Scale.Y")] { ui.spring(&self.dot.visual, axis, dot, PRESS)?; }
        if *text != self.text {
            self.text.clone_from(text);
            self.value.Children()?.RemoveAll()?;
            let w = ui.wide(text, BODY)?;
            add(&self.value, &[&ui.text(text, BODY, ui.theme.quiet, Rect::new(VALUE - w, 0.0, w, 20.0))?])?;
        }
        Ok(())
    }
}

/// Takes one setting back. Only there while the setting differs from its default, but its place is always kept.
pub struct Revert { hover: Plate, icon: SpriteVisual }

impl Revert {
    pub fn new(ui: &Ui, to: &ContainerVisual, r: Rect) -> Result<Self> {
        let hover = ui.plate(r, 4.0, ui.theme.hover)?;
        let icon = ui.text("\u{E7A7}", ICON, ui.theme.quiet, r)?;
        add(to, &[&hover.visual])?;
        add(to, &[&icon])?;
        Ok(Self { hover, icon })
    }
}

impl Face for Revert {
    fn show(&mut self, ui: &Ui, state: &State, feel: Feel, first: bool) -> Result<()> {
        let there = *state == State::On(true);
        ui.spring(&self.hover.visual, h!("Opacity"), if there { plate(feel) } else { 0.0 }, FX_FAST)?;
        if first { Ok(self.icon.SetOpacity(there as u8 as f32)?) } else { ui.fade(&self.icon, there) }
    }
}

/// A box with text that can be typed over. The typing itself happens in Windows' own text field, see edit.rs.
pub struct Field { hover: Plate, text: ContainerVisual, r: Rect, shown: String }

impl Field {
    pub fn new(ui: &Ui, to: &ContainerVisual, r: Rect) -> Result<Self> {
        let back = ui.plate(r, 4.0, ui.theme.control)?;
        let hover = ui.plate(r, 4.0, ui.theme.hover)?;
        hover.visual.SetOpacity(0.0)?;
        let text = ui.group((r.x, r.y))?;
        add(to, &[&back.visual, &hover.visual])?;
        add(to, &[&text])?;
        Ok(Self { hover, text, r, shown: String::new() })
    }
}

impl Face for Field {
    fn show(&mut self, ui: &Ui, state: &State, feel: Feel, _: bool) -> Result<()> {
        ui.spring(&self.hover.visual, h!("Opacity"), plate(feel), FX_FAST)?;
        if let State::Text(t) = state && *t != self.shown {
            self.shown.clone_from(t);
            self.text.Children()?.RemoveAll()?;
            add(&self.text, &[&ui.label(t, BODY, ui.theme.text, 10.0, self.r.h / 2.0)?])?;
        }
        Ok(())
    }
}
