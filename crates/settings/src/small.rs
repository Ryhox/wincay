//! A real card in small: in the picture choices, on the welcome screen and on the overview. It stands still and only shows how it looks.
use journal::Result;
use crate::model::Model;
use crate::ui::*;
use kit::clock::{Clock, now};
use kit::disc;
use kit::downloads::{self, Shown};
use kit::exchange;
use kit::icon;
use kit::settings::{Moment, Scroll, Settings, Show, Sign};
use kit::shell::HEIGHT;
use kit::slot::Slot;
use kit::song::Song;
use kit::stack::{Stack, Which};
use kit::timers::Timers;
use std::sync::OnceLock;
use windows::UI::Composition::*;

pub struct Small {
    stack: Stack,
    which: Which,
    /// Another card is finished, so the sign for news is there.
    news: bool,
    /// Turns the user's settings into the ones to show.
    style: Box<dyn Fn(&Settings) -> Settings>,
    at: ContainerVisual,
    area: Rect,
    zoom: f32,
}

/// Which card has the news.
fn other(front: Which) -> Which { if front == Which::Claude { Which::Downloads } else { Which::Claude } }

/// How Claude looks in this state, with made-up numbers.
pub fn claude(state: &str, s: &Settings) -> kit::words::View { kit::words::samples(&s.claude, now()).into_iter().find(|v| v.0 == state).map(|v| v.1).unwrap_or_default() }

/// A made-up download that has long been seen, with the icon Windows has for its kind.
pub fn download() -> Shown {
    static ONE: OnceLock<Shown> = OnceLock::new();
    let one = ONE.get_or_init(|| {
        let mut s = downloads::samples(now()).shown(now());
        if let Some(f) = &mut s.first { f.icon = icon::of(&f.path, f.size)[0].clone(); }
        Shown { more: 0, news: None, fresh: false, ..s }
    });
    one.clone()
}

/// Made-up files that a phone has just sent.
pub fn phone() -> exchange::Shown {
    static ALL: OnceLock<exchange::Shown> = OnceLock::new();
    let all = ALL.get_or_init(|| {
        let mut s = exchange::samples(now()).shown(now());
        for f in &mut s.files { f.icon = icon::of(&f.path, f.size)[0].clone(); }
        exchange::Shown { news: None, fresh: false, ..s }
    });
    all.clone()
}

impl Small {
    /// In the middle of `area`, and smaller if it would not fit.
    pub fn new(ui: &Ui, timers: Timers, on: &ContainerVisual, area: Rect, (which, news): (Which, bool), m: &Model, style: impl Fn(&Settings) -> Settings + 'static) -> Result<Self> {
        let mut stack = Stack::new(ui.paint.clone(), timers, &m.settings, ui.theme.light_bar, ui.scale)?;
        // Every card has the width of the music card, so that one is always there.
        stack.set_cards(&if news { vec![Which::Music, which, other(which)] } else { vec![Which::Music, which] })?;
        let at = ui.group((0.0, 0.0))?;
        add(&at, &[&stack.visual])?;
        add(on, &[&at])?;
        Ok(Self { stack, which, news, style: Box::new(style), at, area, zoom: 0.0 })
    }

    pub fn show(&mut self, ui: &Ui, m: &Model, song: &Song) -> Result<()> {
        let mut s = (self.style)(&m.settings);
        (s.music.scroll, s.music.paused, s.claude.idle, s.form.stays) = (Scroll::Once, 0, true, true);
        if self.news { (s.claude.when.finished, s.downloads.when) = (Show::Edge, Show::Edge); }
        self.stack.set_style(&s, ui.theme.light_bar)?;
        let room = Slot::left(s.form.width + disc::WIDE);
        if self.zoom == 0.0 { self.stack.set_place(room, s.form.width, ui.scale, false)?; }
        if self.which == Which::Claude { self.stack.set_view(kit::words::View { front: Some(Moment::Working), ..claude("working", &s) })?; }
        if self.which == Which::Timer { let t = now(); self.stack.set_clock(&Clock::sample(t), Some(t))?; }
        if self.which == Which::Downloads { self.stack.set_downloads(&download())?; }
        if self.which == Which::Phone { self.stack.set_phone(&phone())?; }
        self.stack.set_song(Some(song.clone()))?;
        self.stack.choose(self.which)?;
        if self.news {
            match other(self.which) {
                Which::Claude => self.stack.set_view(kit::words::View { brief: None, ..claude("finished", &s) })?,
                _ => self.stack.set_downloads(&Shown { fresh: true, ..download() })?,
            }
        }
        // The width depends on the place and the text, so only now it is known how much smaller it has to be.
        let wide = self.stack.wide();
        let all = wide + if self.news && s.form.sign == Sign::Beside { disc::WIDE } else { 0.0 };
        let zoom = ((self.area.w - 12.0) / all).min(1.0);
        if zoom != self.zoom {
            self.zoom = zoom;
            // Drawn in the size it is seen in, so that small text stays sharp.
            self.stack.set_place(room, s.form.width, ui.scale * zoom, false)?;
            self.at.SetScale(windows_numerics::Vector3 { x: zoom, y: zoom, z: 1.0 })?;
        }
        Ok(self.at.SetOffset(v3(ui.snap(self.area.x + (self.area.w - all * zoom) / 2.0), ui.snap(self.area.y + (self.area.h - HEIGHT * zoom) / 2.0)))?)
    }

    pub fn timer(&mut self, id: usize) -> Result<()> { self.stack.timer(id).map(|_| ()) }
}
