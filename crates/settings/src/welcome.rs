//! The first start: one scene, one choice, the legal part in plain words. Instead of a tutorial the user switches the
//! cards once, because trying teaches more than reading.
use journal::Result;
use crate::faces::Lock;
use crate::model::Model;
use crate::sheet::{Pen, Sheet, arrive};
use crate::spot::{Act, Face, Feel, Go, Layer, Page, Role, Spot, State};
use crate::ui::*;
use kit::stack::Which;
use std::cell::Cell;
use std::rc::Rc;
use windows::UI::Composition::ContainerVisual;

pub const DOES: &str = "Wincay puts a window of its own into the taskbar and asks Windows which song is playing. It changes no Windows files, does not touch your games, needs no account and collects nothing. It only goes online to look for updates on GitHub, which sees your IP address then, as every website does. You can switch that off. For the Claude card it asks the Claude Code on your PC for your plan usage, and for the downloads card it sees which new files appear and which program writes them. The phone card can only be reached from your own network, and only after you have allowed it.";
pub const LICENCE: &str = "Free software under the GPL, version 3 or later. It comes without any warranty, so you use it at your own risk.";

/// When each part of the scene begins, in milliseconds. The desktop is there from the start.
pub const CARD: i64 = 450;
const WORDS: i64 = 850;
const CHOICE: i64 = 1050;

/// Width of the choice.
const TILES: f32 = 490.0;
/// Height of everything below the picture, to centre the scene in the window.
pub const TALL: f32 = 446.0;

/// What the user has done so far, and the sentence that belongs to it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Step { #[default] Fresh, Claude, Music }

const STEPS: [Step; 3] = [Step::Fresh, Step::Claude, Step::Music];

impl Step {
    pub fn to(card: Which) -> Self { if card == Which::Claude { Self::Claude } else { Self::Music } }
    fn text(self) -> &'static str {
        match self {
            Self::Fresh => "The cards share this place in your taskbar. Pull the card up, or turn the mouse wheel over it.",
            Self::Claude => "This one shows what Claude Code is doing and how much of your plan is used. Switch back the same way.",
            Self::Music => "This one shows the song that is playing. Its buttons already work.",
        }
    }
}

/// The sentences lie on top of each other, and only one can be seen.
struct Says(Vec<ContainerVisual>);

impl Face for Says {
    fn show(&mut self, ui: &Ui, state: &State, _: Feel, first: bool) -> Result<()> {
        for (v, step) in self.0.iter().zip(STEPS) {
            let on = *state == State::Text(step.text().into());
            if first { v.SetOpacity(on as u8 as f32)? } else { ui.fade(v, on)? }
        }
        Ok(())
    }
}

pub fn sheet(mut pen: Pen, m: &Model, step: Rc<Cell<Step>>, soft: bool) -> Result<Sheet> {
    let (ui, all) = (pen.ui, pen.to.clone());
    let part = |pen: &mut Pen, delay: i64, draw: &mut dyn FnMut(&mut Pen) -> Result<()>| -> Result<()> {
        pen.to = ui.group((0.0, 0.0))?;
        draw(pen)?;
        add(&all, &[&pen.to])?;
        if soft { arrive(ui, &pen.to, delay)?; }
        Ok(())
    };
    part(&mut pen, WORDS, &mut |pen| {
        pen.spot(Spot::read("Hello.", Role::Heading, Layer::Sheet, Rect::new(0.0, 0.0, pen.w, 52.0)));
        centred(pen, &pen.to, "Hello.", HELLO, 0.0, ui.theme.text)?;
        let texts = STEPS.iter().map(|s| { let on = ui.group((0.0, 0.0))?; centred(pen, &on, s.text(), BODY, 56.0, ui.theme.quiet)?; add(&pen.to, &[&on])?; Ok(on) }).collect::<Result<Vec<_>>>()?;
        let step = step.clone();
        pen.spot(Spot::new("", Role::Text, Layer::Sheet, 0, Rect::new(0.0, 56.0, pen.w, 20.0), Act::Nothing, Says(texts)).state(move |_| State::Text(step.get().text().into())));
        Ok(())
    })?;
    part(&mut pen, CHOICE, &mut |pen| {
        // Two tiles in the middle, wide enough for the whole card.
        let (w, y) = (pen.w, 96.0);
        let inner = ui.group(((w - TILES) / 2.0, 0.0))?;
        let outer = std::mem::replace(&mut pen.to, inner);
        let first = pen.spots.len();
        (pen.w, pen.y) = (TILES, y);
        pen.styles(m)?;
        for s in &mut pen.spots[first..] { s.rect.x += (w - TILES) / 2.0; }
        add(&outer, &[&pen.to])?;
        (pen.to, pen.w) = (outer, w);

        let mut y = pen.y + 4.0;
        for text in [DOES, LICENCE] {
            pen.spot(Spot::read(text, Role::Text, Layer::Sheet, Rect::new((w - 520.0) / 2.0, y, 520.0, 32.0)));
            for line in lines(ui, text, 520.0)? { centred(pen, &pen.to, &line, SMALL, y, ui.theme.quiet)?; y += 16.0; }
            y += 8.0;
        }
        let start = ui.wide("Start", BODY)? + 72.0;
        let r = Rect::new((w - start) / 2.0, y + 12.0, start, 36.0);
        let (face, group, step) = (Lock::new(ui, &pen.to, "Start", r)?, pen.next_group(), step.clone());
        pen.spot(Spot::new("Start", Role::Button, Layer::Sheet, group, r, Act::Go(Go::Start), face).state(move |_| if step.get() == Step::Fresh { State::Locked } else { State::Plain }));
        pen.y = r.y + r.h;
        Ok(())
    })?;
    pen.to = all;
    let height = pen.y;
    Ok(pen.finish(Page::Welcome, vec![], height))
}

fn centred(pen: &Pen, on: &ContainerVisual, text: &str, font: kit::look::Font, y: f32, color: windows::UI::Color) -> Result<()> {
    let w = pen.ui.wide(text, font)?;
    add(on, &[&pen.ui.text(text, font, color, Rect::new((pen.w - w) / 2.0, y, w, font.line))?])
}

/// Breaks a text into lines of at most this width.
fn lines(ui: &Ui, text: &str, width: f32) -> Result<Vec<String>> {
    let mut all = vec![String::new()];
    for word in text.split(' ') {
        let last = all.last_mut().unwrap();
        let longer = if last.is_empty() { word.to_string() } else { format!("{last} {word}") };
        if ui.wide(&longer, SMALL)? <= width { *last = longer } else { all.push(word.to_string()) }
    }
    Ok(all)
}
