//! A list of files in a window above a card. A click opens one of them, and it can be dragged out of the window, shown in its
//! folder or taken off the list.
use journal::Result;
use crate::downloads::File;
use crate::draw::Painter;
use crate::keys::{Dress, Key, Keys, Rack};
use crate::look::{Face, Font, Look};
use crate::panel::{IN, PAD, Panel};
use crate::parcel::{FOLDER, art};
use crate::shell::{rounded, v2, v3};
use crate::spring::*;
use crate::stack::Pointer;
use std::path::PathBuf;
use std::rc::Rc;
use windows::UI::Composition::*;
use windows::core::*;

/// The height of one file.
pub const ROW: f32 = 48.0;
pub const ART: f32 = 32.0;
/// Where the text of a line begins.
pub const TEXT: f32 = IN + ART + 12.0;
pub const BUTTON: f32 = 28.0;
/// So far the mouse has to move before a click becomes a drag.
const SLACK: f32 = 5.0;
pub const REMOVE: &str = "\u{E8BB}";

/// A file, and what is said about it.
#[derive(Clone, PartialEq)]
pub struct Entry { pub file: File, pub below: String }

/// What the user wants with one of them. `Lift`: take it into the hand, from this place in the list.
#[derive(Debug, PartialEq)]
pub enum Did { Open(PathBuf), Show(PathBuf), Remove(PathBuf), Lift(PathBuf, [f32; 4]) }

struct Item { entry: Entry, visual: ContainerVisual, below: ContainerVisual, plate: SpriteVisual, keys: Keys }

pub struct Files {
    paint: Rc<Painter>,
    look: Look,
    scale: f32,
    wide: f32,
    /// Pictures are shown themselves.
    photos: bool,
    pub visual: ContainerVisual,
    items: Vec<Item>,
    hot: Option<usize>,
    /// The one the mouse was pressed on, and where.
    down: Option<(usize, (f32, f32))>,
}

impl Files {
    pub fn new(paint: Rc<Painter>, look: Look, scale: f32, wide: f32, photos: bool) -> Result<Self> {
        Ok(Self { visual: paint.c.CreateContainerVisual()?, paint, look, scale, wide, photos, items: vec![], hot: None, down: None })
    }

    pub fn is_empty(&self) -> bool { self.items.is_empty() }
    pub fn height(&self) -> f32 { self.items.len() as f32 * ROW }

    /// Those that are still there glide to their new place. `first`: the window is only being made, so nothing moves.
    pub fn set(&mut self, panel: &Panel, new: Vec<Entry>, first: bool) -> Result<()> {
        if new.iter().map(|e| &e.file).eq(self.items.iter().map(|i| &i.entry.file)) {
            // Then nothing may happen to a button that is just being clicked.
            for (i, e) in self.items.iter_mut().zip(new) { if i.entry.below != e.below { i.entry = e; write(panel, i, &self.look, self.wide)?; } }
            return Ok(())
        }
        let mut old = std::mem::take(&mut self.items);
        (self.hot, self.down) = (None, None);
        for (n, e) in new.into_iter().enumerate() {
            let y = n as f32 * ROW;
            let item = match old.iter().position(|i| i.entry.file == e.file) {
                Some(i) => {
                    let mut i = old.remove(i);
                    self.paint.motion.spring(&i.visual, h!("Offset.Y"), y, GLIDE)?;
                    if i.entry.below != e.below { i.entry = e; write(panel, &i, &self.look, self.wide)?; }
                    i
                }
                None => self.item(panel, e, y, first)?,
            };
            self.items.push(item);
        }
        for i in old { self.visual.Children()?.Remove(&i.visual)?; }
        Ok(())
    }

    fn item(&self, panel: &Panel, entry: Entry, y: f32, first: bool) -> Result<Item> {
        let (c, look, f) = (&self.paint.c, self.look, &entry.file);
        let (visual, below, back, plate) = (c.CreateContainerVisual()?, c.CreateContainerVisual()?, c.CreateContainerVisual()?, c.CreateSpriteVisual()?);
        visual.SetSize(v2(self.wide, ROW))?;
        visual.SetOffset(v3(0.0, y))?;
        let wide = self.wide - 2.0 * PAD;
        back.SetSize(v2(wide, ROW))?;
        back.SetOffset(v3(PAD, 0.0))?;
        rounded(c, &back, (wide, ROW), (look.radius - PAD).max(4.0))?;
        plate.SetSize(v2(wide, ROW))?;
        plate.SetBrush(&c.CreateColorBrushWithColor(look.hover)?)?;
        plate.SetOpacity(0.0)?;
        back.Children()?.InsertAtTop(&plate)?;
        let frame = c.CreateContainerVisual()?;
        frame.SetSize(v2(ART, ART))?;
        frame.SetOffset(v3(IN, (ROW - ART) / 2.0))?;
        if f.photo.is_some() && self.photos { rounded(c, &frame, (ART, ART), look.inner_radius.min(8.0))?; }
        frame.Children()?.InsertAtTop(&art(&self.paint, f, self.photos, &look, ART, self.scale)?)?;
        for v in [&back, &frame, &below] { visual.Children()?.InsertAtTop(v)?; }
        panel.text(&visual, &f.name, look.title, look.text, (TEXT, 6.0), (room(self.wide), look.title.line))?;
        let mut keys = Keys::new(self.paint.clone())?;
        let key = |ink: &'static str, size| Key { ink: ink.into(), font: Font::new(Face::Icon, size, size, false), w: BUTTON, dress: Dress::Bare, on: true };
        keys.set(&[key(FOLDER, 14.0), key(REMOVE, 10.0)], Rack { top: (ROW - BUTTON) / 2.0, high: BUTTON, from: f32::MIN, gap: 0.0 }, &look, self.scale, true)?;
        keys.place(self.wide - IN - 2.0 * BUTTON + 4.0, Go::Jump)?;
        keys.show(true, Go::Jump)?;
        visual.Children()?.InsertAtTop(&keys.visual)?;
        if !first { visual.SetOpacity(0.0)?; self.paint.motion.spring(&visual, h!("Opacity"), 1.0, FX)?; }
        self.visual.Children()?.InsertAtTop(&visual)?;
        let item = Item { entry, visual, below, plate, keys };
        write(panel, &item, &look, self.wide)?;
        Ok(item)
    }

    /// `p`: counted from the upper left corner of the list. `on`: the list can be seen at this place.
    pub fn pointer(&mut self, p: Pointer, on: bool) -> Result<Option<Did>> {
        let place = match p { Pointer::Move(x, y) | Pointer::Down(x, y) | Pointer::Up(x, y) => Some((x, y)), _ => None };
        let at = place.filter(|p| on && p.1 >= 0.0).and_then(|(x, y)| {
            let (i, y) = ((y / ROW) as usize, y % ROW);
            self.items.get(i).map(|item| (i, item.keys.at(x, y).filter(|_| item.keys.level(y))))
        });
        let hot = at.map(|a| a.0);
        if hot != self.hot {
            for (i, to, how) in [(self.hot, 0.0, FX), (hot, 1.0, FX_FAST)] { if let Some(i) = i.and_then(|i| self.items.get(i)) { self.paint.motion.spring(&i.plate, h!("Opacity"), to, how)?; } }
            self.hot = hot;
        }
        let key = |n| at.filter(|a| a.0 == n).and_then(|a| a.1);
        for (n, i) in self.items.iter_mut().enumerate() { i.keys.hover(key(n))?; }
        match p {
            Pointer::Down(..) => {
                if let Some((i, key)) = at { self.items[i].keys.press(key)?; }
                self.down = at.filter(|a| a.1.is_none()).map(|a| a.0).zip(place);
            }
            Pointer::Up(..) => {
                let mut did = None;
                for (n, i) in self.items.iter_mut().enumerate() {
                    let (down, up) = (i.keys.down(), key(n));
                    i.keys.press(None)?;
                    if down.is_some() && down == up { let path = i.entry.file.path.clone(); did = Some(if up == Some(0) { Did::Show(path) } else { Did::Remove(path) }); }
                }
                if let (Some((d, _)), Some((i, None))) = (self.down.take(), at) && d == i { did = Some(Did::Open(self.items[i].entry.file.path.clone())); }
                return Ok(did)
            }
            Pointer::Move(x, y) => if let Some((i, _)) = self.down.take_if(|(_, from)| (x - from.0).hypot(y - from.1) > SLACK) && let Some(item) = self.items.get(i) {
                return Ok(Some(Did::Lift(item.entry.file.path.clone(), [IN, i as f32 * ROW + (ROW - ART) / 2.0, ART, ART])))
            },
            Pointer::Leave => self.down = None,
            _ => {}
        }
        Ok(None)
    }
}

/// For the text of a line, beside its two buttons.
fn room(wide: f32) -> f32 { wide - TEXT - IN - 2.0 * BUTTON }

fn write(panel: &Panel, i: &Item, look: &Look, wide: f32) -> Result<()> {
    i.below.Children()?.RemoveAll()?;
    panel.text(&i.below, &i.entry.below, Font::SMALL, look.quiet, (TEXT, 25.0), (room(wide), Font::SMALL.line))
}
