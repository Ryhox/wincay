//! The window above the sign when several cards have something to say: one line for each, and a click brings it to the front.
use journal::Result;
use crate::draw::Painter;
use crate::list::{Item, List};
use crate::look::Look;
use crate::panel::{PAD, Panel};
use crate::settings::{Ground, Settings};
use crate::stack::{Act, Pointer, Which};
use std::rc::Rc;

pub const WIDE: f32 = 288.0;

pub struct Choice { pub panel: Panel, look: Look, list: List, mouse: Option<(f32, f32)> }

fn look(s: &Settings, light: bool) -> Look { Look::panel(&s.form, Ground::Grey, s.claude.back, light) }

impl Choice {
    pub fn new(paint: Rc<Painter>, s: &Settings, light: bool, scale: f32, all: &[Item]) -> Result<Self> {
        let look = look(s, light);
        let panel = Panel::new(paint.clone(), look, scale, WIDE)?;
        let mut list = List::new(paint, look, scale, WIDE)?;
        list.place(PAD)?;
        list.set(all, true)?;
        panel.visual.Children()?.InsertAtTop(&list.visual)?;
        let c = Self { panel, look, list, mouse: None };
        c.panel.set_height(c.height())?;
        Ok(c)
    }

    pub fn is_for(&self, s: &Settings, light: bool) -> bool { look(s, light) == self.look }

    pub fn height(&self) -> f32 { PAD + self.list.height() }

    pub fn set(&mut self, all: &[Item]) -> Result<()> {
        self.list.set(all, false)?;
        self.list.feel(self.mouse)?;
        self.panel.set_height(self.height())
    }

    pub fn pointer(&mut self, p: Pointer) -> Result<Option<Act>> {
        self.mouse = match p { Pointer::Move(x, y) | Pointer::Down(x, y) | Pointer::Up(x, y) => Some((x, y)), Pointer::Leave => None, Pointer::Middle => self.mouse };
        self.list.feel(self.mouse)?;
        match p {
            Pointer::Down(..) => self.list.press(self.mouse),
            Pointer::Up(..) => return Ok(self.list.release(self.mouse).and_then(|id| Which::ALL.get(id as usize).copied()).map(Act::Fetch)),
            _ => {}
        }
        Ok(None)
    }
}
