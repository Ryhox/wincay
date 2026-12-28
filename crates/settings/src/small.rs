//! A real card in small: in the picture choices, on the welcome screen and on the overview. It stands still and only shows how it looks.
use crate::model::Model;
use crate::ui::*;
use kit::settings::{Scroll, Settings};
use kit::shell::HEIGHT;
use kit::song::Song;
use kit::stack::{Stack, Which};
use kit::timers::Timers;
use std::time::{SystemTime, UNIX_EPOCH};
use windows::UI::Composition::*;
use windows::core::*;

pub struct Small {
    stack: Stack,
    which: Which,
    /// Turns the user's settings into the ones to show.
    style: Box<dyn Fn(&Settings) -> Settings>,
    at: ContainerVisual,
    area: Rect,
    zoom: f32,
}

/// Milliseconds since 1970.
pub fn now() -> u64 { SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64) }

/// How Claude looks in this state, with made-up numbers.
pub fn claude(state: &str, s: &Settings) -> kit::words::View { kit::words::samples(&s.claude, now()).into_iter().find(|v| v.0 == state).map(|v| v.1).unwrap_or_default() }

impl Small {
    /// In the middle of `area`, and smaller if it would not fit.
    pub fn new(ui: &Ui, timers: Timers, on: &ContainerVisual, area: Rect, which: Which, m: &Model, style: impl Fn(&Settings) -> Settings + 'static) -> Result<Self> {
        let mut stack = Stack::new(ui.paint.clone(), timers, &m.settings, ui.theme.light_bar, ui.scale)?;
        // The Claude card has the width of the music card, so that one is always there.
        stack.set_cards(true, which == Which::Claude)?;
        let at = ui.group((0.0, 0.0))?;
        add(&at, &[&stack.visual])?;
        add(on, &[&at])?;
        Ok(Self { stack, which, style: Box::new(style), at, area, zoom: 0.0 })
    }

    pub fn show(&mut self, ui: &Ui, m: &Model, song: &Song) -> Result<()> {
        let mut s = (self.style)(&m.settings);
        (s.music.scroll, s.music.paused, s.claude.idle) = (Scroll::Once, 0, true);
        self.stack.set_style(&s, ui.theme.light_bar)?;
        if self.zoom == 0.0 { self.stack.set_place(s.form.width, ui.scale, false)?; }
        if self.which == Which::Claude { self.stack.set_view(kit::words::View { front: true, ..claude("working", &s) })?; }
        self.stack.set_song(Some(song.clone()))?;
        // The width depends on the place and the text, so only now it is known how much smaller it has to be.
        let wide = self.stack.wide();
        let zoom = ((self.area.w - 12.0) / wide).min(1.0);
        if zoom != self.zoom {
            self.zoom = zoom;
            // Drawn in the size it is seen in, so that small text stays sharp.
            self.stack.set_place(s.form.width, ui.scale * zoom, false)?;
            self.at.SetScale(windows_numerics::Vector3 { x: zoom, y: zoom, z: 1.0 })?;
        }
        self.at.SetOffset(v3(ui.snap(self.area.x + (self.area.w - wide * zoom) / 2.0), ui.snap(self.area.y + (self.area.h - HEIGHT * zoom) / 2.0)))
    }

    pub fn timer(&mut self, id: usize) -> Result<()> { self.stack.timer(id).map(|_| ()) }
}
