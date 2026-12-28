//! Everything that can be clicked is a spot: a name, a place, a state and what it does. Mouse, keyboard and
//! screen readers all work with the same list, so none of them can miss something.
use crate::model::Model;
use crate::ui::{Rect, Ui};
use windows::core::Result;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Role { Button, Switch, Choice, Check, Slider, Tab, Field, Heading, Text }

#[derive(Clone, Debug, PartialEq)]
pub enum State {
    Plain,
    On(bool),
    /// Something else has to be done first.
    Locked,
    /// Where a slider stands, from 0 to 1, and how that reads.
    Share(f32, String),
    Text(String),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Page { Welcome, Overview, Music, Claude, General }

/// Which layer of the window a spot lies on. Its rectangle counts from that layer's corner.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Layer { Nav, Head, Sheet,
    /// The card in the preview. The mouse uses it directly, so its spot is only for the keyboard and screen readers.
    Card }

/// What a spot does that is not a change of a setting.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Go {
    To(Page),
    /// A setting that was searched for.
    Row(Page, usize),
    /// Opens or closes the "Advanced" of a section.
    Advanced(usize),
    /// Opens the colours for the edge of a state, or closes them.
    Colors(usize),
    ResetPage,
    ResetAll,
    /// The next card in the preview.
    Switch,
    /// Ends the welcome screen.
    Start,
    Licence,
    Credits,
}

/// Changes the settings.
pub type Change = Box<dyn Fn(&mut Model)>;
/// Changes the settings to a share from 0 to 1.
pub type Slide = Box<dyn Fn(&mut Model, f32)>;
/// Takes what was typed. False: not understood, so nothing changes.
pub type Take = Box<dyn Fn(&mut Model, &str) -> bool>;

pub enum Act {
    Go(Go),
    Set(Change),
    /// The number is one step with the arrow keys.
    Slide(Slide, f32),
    Type(Take),
    /// Opens the search field.
    Search,
    /// Only to read.
    Nothing,
}

/// What the mouse is doing to a spot.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Feel { pub hover: bool, pub down: bool }

/// How a spot looks. Called only when something about it changed.
pub trait Face { fn show(&mut self, ui: &Ui, state: &State, feel: Feel, first: bool) -> Result<()>; }

/// Already drawn, and never changes.
pub struct Still;
impl Face for Still { fn show(&mut self, _: &Ui, _: &State, _: Feel, _: bool) -> Result<()> { Ok(()) } }

pub struct Spot {
    /// What a screen reader says, and the explanation it can add.
    pub name: String,
    pub help: String,
    pub role: Role,
    pub layer: Layer,
    /// Arrow keys move inside a group, Tab from one group to the next.
    pub group: usize,
    pub rect: Rect,
    /// How many "Advanced" parts lie above it on the page. While they are closed it stands higher.
    pub after: usize,
    /// The "Advanced" part it lies in.
    pub inside: Option<usize>,
    /// Belongs to the rows there that are only shown while a setting asks for them.
    pub extra: bool,
    pub get: Box<dyn Fn(&Model) -> State>,
    pub act: Act,
    pub face: Box<dyn Face>,
    shown: Option<(State, Feel)>,
}

impl Spot {
    pub fn new(name: impl Into<String>, role: Role, layer: Layer, group: usize, rect: Rect, act: Act, face: impl Face + 'static) -> Self {
        Self { name: name.into(), help: String::new(), role, layer, group, rect, after: 0, inside: None, extra: false, get: Box::new(|_| State::Plain), act, face: Box::new(face), shown: None }
    }

    pub fn state(mut self, get: impl Fn(&Model) -> State + 'static) -> Self { self.get = Box::new(get); self }

    /// Text that a screen reader can read out.
    pub fn read(text: impl Into<String>, role: Role, layer: Layer, rect: Rect) -> Self { Self::new(text, role, layer, 0, rect, Act::Nothing, Still) }

    /// Can be reached with mouse and keyboard.
    pub fn works(&self) -> bool { !matches!(self.act, Act::Nothing) }

    /// True: the state is not what it was before.
    pub fn show(&mut self, ui: &Ui, m: &Model, feel: Feel) -> Result<bool> {
        let now = ((self.get)(m), feel);
        if self.shown.as_ref() == Some(&now) { return Ok(false) }
        self.face.show(ui, &now.0, feel, self.shown.is_none())?;
        let new = self.shown.as_ref().is_some_and(|s| s.0 != now.0);
        self.shown = Some(now);
        Ok(new)
    }
}
