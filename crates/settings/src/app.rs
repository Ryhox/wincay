//! The window's content: puts the layers together, and turns mouse and keys into changes that show at once,
//! here and on the real taskbar.
use journal::{Noted, Result};
use crate::access::News;
use crate::faces::{Field, Flat, Marker, OneOf, THUMB};
use crate::model::{History, Model};
use crate::picture::{self, FIRST_TIMER, Picture, Play, TALL, Wallpaper, colours, moves};
use crate::release::{self, Release};
use crate::rows::{self, Edge, Found, Here, PAGES};
use crate::sheet::{self, Pen, Sheet, arrive};
use crate::spot::*;
use crate::theme::Theme;
use crate::ui::*;
use crate::welcome::{self, Step};
use crate::{autostart, folder, log};
use claude::connect::{self, Want};
use kit::edit::{self, Edit};
use kit::hotkey;
use kit::look::grey;
use kit::draw::Painter;
use kit::media::{Cmd, Media};
use kit::screens;
use kit::settings::{Corners, Settings};
use kit::shortcut::Shortcut;
use kit::song::{Cover, Song, sample};
use kit::spring::GLIDE;
use kit::stack::{Act as Wish, Pointer, TIMERS, Which};
use kit::store::{self, Store};
use std::cell::Cell;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::mpsc::{Receiver, channel};
use update::told::Told;
use windows::UI::Composition::Desktop::DesktopWindowTarget;
use windows::UI::Composition::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::ScreenToClient;
use windows::Win32::System::WinRT::Composition::ICompositorDesktopInterop;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::*;

pub const M_SONG: u32 = WM_APP + 1;
pub const M_WALLPAPER: u32 = WM_APP + 2;
pub const M_FOLDER: u32 = WM_APP + 3;
const M_RELEASE: u32 = WM_APP + 4;
const T_SAVE: usize = 1;
const T_LIVE: usize = 2;
const T_PLAY: usize = 3;
const T_NUDGE: usize = 4;
/// The page has something new to say, but the user is typing.
const T_RELEASE: usize = 5;

/// Width of the list on the left.
const NAV: f32 = 264.0;
const SEARCH: Rect = Rect::new(12.0, 8.0, 240.0, 36.0);
/// Width of the settings, in a roomy and in a small window.
const COLUMN: (f32, f32) = (680.0, 540.0);
/// Smallest content of the window.
pub const LEAST: (f32, f32) = (NAV + COLUMN.1 + 32.0, 544.0);

/// Where the parts of a page lie in the window.
#[derive(Clone, Copy, PartialEq)]
struct Place { x: f32, w: f32, picture: Option<f32>, top: f32 }

impl Place {
    fn of(page: Page, (cw, ch): (f32, f32)) -> Self {
        let left = if page == Page::Welcome { 0.0 } else { NAV };
        // The same on every page, so the picture can glide from one to the next.
        let w = if cw - NAV >= COLUMN.0 + 48.0 { COLUMN.0 } else { COLUMN.1 };
        let (picture, top) = match page {
            // A little above the middle, where the eye expects it.
            Page::Welcome => { let y = ((ch - TALL - 32.0 - welcome::TALL) * 0.42).max(16.0); (Some(y), y + TALL + 32.0) }
            Page::Overview | Page::General => (None, 64.0),
            _ => (Some(64.0), 64.0 + TALL + 20.0),
        };
        Self { x: left + ((cw - left - w) / 2.0).max(16.0), w, picture, top }
    }
}

/// What the text field is open for.
#[derive(Clone, Copy, PartialEq)]
enum Typing { Search, Spot(usize) }

struct Open { edit: Edit, what: Typing, around: ContainerVisual }

/// The colours for an edge, above the page. Their spots are the last ones.
struct Palette { number: usize, edge: Edge, row: usize, visual: ContainerVisual, rect: Rect, first: usize }

pub struct App {
    pub hwnd: HWND,
    ui: Ui,
    _target: DesktopWindowTarget,
    root: ContainerVisual,
    nav: ContainerVisual,
    head: ContainerVisual,
    /// Cuts the sheet off at its upper edge.
    view: ContainerVisual,
    thumb: Option<Plate>,
    picture: Picture,
    sheet: Option<Sheet>,
    pub page: Page,
    place: Place,
    size: (f32, f32),
    scroll: f32,
    pub spots: Vec<Spot>,
    hover: Option<usize>,
    down: Option<usize>,
    play: Option<Play>,
    palette: Option<Palette>,
    /// How far the user is on the welcome page, and how often the card has already shown that it can be moved.
    step: Rc<Cell<Step>>,
    nudges: u32,
    /// The mouse went down on the card in the preview.
    pulling: bool,
    /// The state before a slider was taken.
    before: Option<Model>,
    focus: Option<(usize, Plate)>,
    pub model: Model,
    history: History,
    open: Option<Open>,
    /// The spot that waits for a keyboard shortcut.
    catching: Option<usize>,
    query: String,
    found: Vec<(String, Found)>,
    /// Position in `found` that Enter takes.
    pick: Rc<Cell<usize>>,
    here: Here,
    /// What the update program says.
    release: Option<Receiver<Told>>,
    media: Option<Media>,
    wallpaper: Option<Receiver<Wallpaper>>,
    /// The folder the user is just picking.
    folder: Option<Receiver<PathBuf>>,
    /// None in the developer modes: nothing is saved, and the real cards are left alone.
    store: Option<Store>,
    /// What the file and Windows say, as far as we know. Only differences are written.
    saved: Model,
    /// How the settings were when the window opened, for the log.
    opened: Settings,
    /// The real cards were just told; there may be something newer.
    told: bool,
    newer: bool,
    /// Counts how often the spots were made anew.
    pub round: u32,
    pub news: News,
}

impl App {
    pub fn new(hwnd: HWND, scale: f32, size: (f32, f32), theme: Theme, store: Option<Store>, page: Option<Page>) -> Result<Self> {
        let paint = Rc::new(Painter::new()?);
        let ui = Ui { paint, theme, scale };
        let target = unsafe { ui.paint.c.cast::<ICompositorDesktopInterop>()?.CreateDesktopWindowTarget(hwnd, false)? };
        let root = ui.paint.c.CreateContainerVisual()?;
        target.SetRoot(&root)?;
        if store.is_some() { autostart::renew(); }
        let model = Model { settings: store.as_ref().map_or_else(Settings::default, Store::load), autostart: autostart::on(), connected: store.is_some() && connect::is_on() };
        let page = page.unwrap_or(if model.settings.welcomed { Page::Overview } else { Page::Welcome });
        let place = Place::of(page, size);
        let layer = || ui.group((0.0, 0.0));
        let mut app = Self {
            hwnd, _target: target, root, nav: layer()?, head: layer()?, view: layer()?, thumb: None, picture: Picture::new(&ui, hwnd, &model, place.w)?, sheet: None,
            page, place, size, scroll: 0.0, spots: vec![], hover: None, down: None, play: None, palette: None, step: Rc::default(), nudges: 0, pulling: false, before: None, focus: None, opened: model.settings.clone(), saved: model.clone(), model, history: History::default(),
            open: None, catching: None, query: String::new(), found: vec![], pick: Rc::default(), here: Here { copied: false, monitors: screens::all(), release: Release::default() }, release: store.is_some().then(|| release::waiting(hwnd, M_RELEASE)),
            media: store.is_some().then(|| { let m = Media::start(hwnd, M_SONG); m.send(Cmd::Icon(true)); m }), wallpaper: None, folder: None, store, told: false, newer: false, round: 0, news: News::default(), ui,
        };
        app.build()?;
        if page == Page::Welcome { app.picture.enter(&app.ui, welcome::CARD)?; }
        app.start_cards();
        Ok(app)
    }

    // ---- Building ----

    /// Everything anew: at the start, and after a change of scale, colours or width.
    fn build(&mut self) -> Result<()> {
        self.close_field()?;
        let s = self.ui.scale;
        self.root.SetScale(windows_numerics::Vector3 { x: s, y: s, z: 1.0 })?;
        self.root.Children()?.RemoveAll()?;
        self.place = Place::of(self.page, self.size);
        (self.sheet, self.thumb) = (None, None);
        self.picture = Picture::new(&self.ui, self.hwnd, &self.model, self.place.w)?;
        let layer = || self.ui.group((0.0, 0.0));
        (self.nav, self.head, self.view) = (layer()?, layer()?, layer()?);
        self.view.SetClip(&self.ui.paint.c.CreateInsetClip()?)?;
        add(&self.root, &[&self.view, &self.picture.visual, &self.head, &self.nav])?;
        self.read_wallpaper();
        let soft = self.page == Page::Welcome;
        self.turn(soft, false)
    }

    fn read_wallpaper(&mut self) {
        let (tx, rx) = channel();
        let (w, scale, window) = (self.place.w, self.ui.scale, self.hwnd.0 as usize);
        self.wallpaper = Some(rx);
        std::thread::spawn(move || {
            let Ok(p) = picture::wallpaper(w, scale) else { return };
            let _ = tx.send(p);
            unsafe { let _ = PostMessageW(Some(HWND(window as _)), M_WALLPAPER, WPARAM(0), LPARAM(0)); }
        });
    }

    pub fn go(&mut self, page: Page) -> Result<()> {
        if page == self.page { return self.scroll_to(0.0, true) }
        let (was, had) = (self.page, self.place.picture.is_some());
        self.here.copied = false;
        self.page = page;
        self.scroll = 0.0;
        let place = Place::of(page, self.size);
        if place.w != self.place.w { return self.build() }
        self.place = place;
        self.turn(true, had)?;
        if was == Page::Welcome { arrive(&self.ui, &self.nav, 80)?; }
        Ok(())
    }

    /// Draws the page. The old one is gone at once; the new one fades in.
    fn turn(&mut self, soft: bool, had_picture: bool) -> Result<()> {
        self.close_field()?;
        (self.hover, self.down, self.focus, self.play, self.palette, self.catching) = (None, None, None, None, None, None);
        let open: Vec<bool> = self.sheet.as_ref().filter(|s| s.page == self.page).map_or_else(Vec::new, |s| s.folds.iter().map(|f| f.open).collect());
        // The old cards have to go first, because the new ones take over their timers.
        self.sheet = None;
        self.view.Children()?.RemoveAll()?;
        self.head.Children()?.RemoveAll()?;
        let pen = || Pen::new(&self.ui, self.hwnd, &self.here, self.place.w);
        let mut head = pen()?;
        head.to = self.head.clone();
        if self.page != Page::Welcome {
            let title = rows::title(self.page);
            add(&self.head, &[&self.ui.label(title, TITLE, self.ui.theme.text, 0.0, 34.0)?])?;
            head.spot(Spot::read(title, Role::Heading, Layer::Head, Rect::new(0.0, 16.0, 300.0, 36.0)));
        }
        if self.page.is_card() {
            let (_, (get, set)) = card(self.page);
            head.switch(&format!("{} card", rows::title(self.page)), Rect::new(self.place.w - 40.0, 24.0, 40.0, 20.0), get, set)?;
            let words = "On the taskbar";
            add(&self.head, &[&self.ui.label(words, BODY, self.ui.theme.quiet, self.place.w - 52.0 - self.ui.wide(words, BODY)?, 34.0)?])?;
        }
        let mut sheet = match self.page {
            Page::Welcome => welcome::sheet(pen()?, &self.model, self.step.clone(), soft)?,
            Page::Overview => overview(pen()?, &self.model)?,
            page => sheet::page(pen()?, page, &self.model, &open)?,
        };
        self.spots = std::mem::take(&mut head.spots);
        for s in &mut self.spots { s.layer = Layer::Head; }
        if self.page == Page::Welcome {
            let mut s = Spot::new("Switch the card", Role::Button, Layer::Card, 0, Rect::default(), Act::Go(Go::Switch), Still);
            s.help = "Shows the next card".into();
            self.spots.push(s);
            self.timer(T_NUDGE, 2800);
        }
        self.spots.append(&mut sheet.spots);
        add(&self.view, &[&sheet.visual])?;
        self.sheet = Some(sheet);
        self.draw_nav()?;
        self.arrange(soft && had_picture)?;
        if soft && self.page != Page::Welcome {
            if let Some(s) = &self.sheet { arrive(&self.ui, &s.visual, 0)?; }
            arrive(&self.ui, &self.head, 0)?;
        }
        if self.place.picture.is_none() { self.picture.rest()?; }
        self.ui.fade(&self.picture.visual, self.place.picture.is_some())?;
        self.show_all()
    }

    /// Puts the layers where they belong in a window of this size.
    fn arrange(&mut self, soft: bool) -> Result<()> {
        let (ui, p, (cw, ch)) = (&self.ui, self.place, self.size);
        self.head.SetOffset(v3(ui.snap(p.x), 0.0))?;
        self.view.SetOffset(v3(0.0, ui.snap(p.top)))?;
        self.view.SetSize(v2(cw, (ch - p.top).max(0.0)))?;
        if let Some(y) = p.picture { self.picture.go(ui, (p.x, y), soft)?; }
        if let Some(t) = self.thumb.take() { self.root.Children()?.Remove(&t.visual)?; }
        if self.longest() > 0.0 {
            let (seen, all) = (ch - p.top, ch - p.top + self.longest());
            let t = ui.plate(Rect::new(cw - 9.0, p.top, 3.0, (seen * seen / all).max(32.0)), 1.5, ui.theme.outline)?;
            add(&self.root, &[&t.visual])?;
            self.thumb = Some(t);
        }
        self.scroll_to(self.scroll, false)
    }

    /// How far the page can scroll.
    fn longest(&self) -> f32 {
        let all = self.sheet.as_ref().map_or(0.0, Sheet::full_height) + 24.0;
        (all - (self.size.1 - self.place.top)).max(0.0)
    }

    fn scroll_to(&mut self, y: f32, soft: bool) -> Result<()> {
        let most = self.longest();
        self.scroll = self.ui.snap(y.clamp(0.0, most));
        let ui = &self.ui;
        let Some(s) = &self.sheet else { return Ok(()) };
        let seen = self.size.1 - self.place.top;
        let thumb = self.thumb.as_ref().map(|t| Ok::<_, Error>((&t.visual, self.place.top + if most > 0.0 { self.scroll / most * (seen - t.visual.Size()?.y) } else { 0.0 }))).transpose()?;
        if soft {
            ui.spring(&s.visual, h!("Offset.Y"), -self.scroll, GLIDE)?;
            if let Some((t, y)) = thumb { ui.spring(t, h!("Offset.Y"), y, GLIDE)?; }
        } else {
            s.visual.StopAnimation(h!("Offset.Y"))?;
            s.visual.SetOffset(v3(ui.snap(self.place.x), -self.scroll))?;
            if let Some((t, y)) = thumb { t.SetOffset(v3(self.size.0 - 9.0, y))?; }
        }
        Ok(())
    }

    /// The list on the left: search, then the pages or what was found.
    fn draw_nav(&mut self) -> Result<()> {
        let old = self.spots.iter().take_while(|s| s.layer == Layer::Nav).count();
        self.spots.drain(..old);
        (self.hover, self.down, self.focus) = (None, None, None);
        self.nav.Children()?.RemoveAll()?;
        if self.page == Page::Welcome { return Ok(()) }
        let (ui, t, mut spots) = (&self.ui, &self.ui.theme, vec![]);
        let text = if self.query.is_empty() { "Find a setting" } else { &self.query };
        let field = Field::new(ui, &self.nav, SEARCH)?;
        add(&self.nav, &[&ui.text("\u{E721}", ICON, t.quiet, Rect::new(SEARCH.x + SEARCH.w - 34.0, SEARCH.y, 32.0, SEARCH.h))?])?;
        let words = text.to_string();
        spots.push(Spot::new("Find a setting", Role::Field, Layer::Nav, 1, SEARCH, Act::Search, field).state(move |_| State::Text(words.clone())));

        let searching = !self.query.trim().is_empty();
        // What was found also says on which page it is.
        let tall = if searching { 52.0 } else { 40.0 };
        let area = Rect::new(12.0, 56.0, 240.0, 480.0);
        let marker = Marker::new(ui, &self.nav, area, tall, 6.0, t.hover)?;
        let mut y = area.y;
        // `inside`: it belongs to the page above it.
        let mut item = |glyph: &str, name: &str, below: &str, inside: bool, act: Go, on: Box<dyn Fn(&Model) -> State>| -> Result<()> {
            let (r, x) = (Rect::new(area.x, y, area.w, tall), if inside { 28.0 } else { 0.0 });
            let face = OneOf::new(ui, &self.nav, r, 6.0, marker.clone(), area, spots.len())?;
            add(&self.nav, &[&ui.text(glyph, ICON, t.text, Rect::new(r.x + 8.0 + x, r.y, 32.0, r.h))?])?;
            let text = Rect::new(r.x + 48.0 + x, r.y + if searching { 8.0 } else { 10.0 }, r.w - 56.0 - x, 20.0);
            add(&self.nav, &[&ui.text(name, BODY, t.text, text)?])?;
            if searching { add(&self.nav, &[&ui.text(below, SMALL, t.quiet, Rect { y: text.y + 20.0, h: 16.0, ..text })?])?; }
            spots.push(Spot::new(name, Role::Tab, Layer::Nav, 2, r, Act::Go(act), face).state(on));
            y += tall + 4.0;
            Ok(())
        };
        if !searching {
            for page in PAGES {
                let here = page == self.page;
                item(glyph(page), rows::title(page), "", page.is_card(), Go::To(page), Box::new(move |_| State::On(here)))?;
            }
        } else {
            for (i, (name, f)) in self.found.iter().enumerate() {
                let pick = self.pick.clone();
                let go = f.row.map_or(Go::To(f.page), |r| Go::Row(f.page, r));
                item(glyph(f.page), name, if f.row.is_some() { rows::title(f.page) } else { "Page" }, false, go, Box::new(move |_| State::On(pick.get() == i)))?;
            }
            if self.found.is_empty() {
                add(&self.nav, &[&ui.text("Nothing found. Try another word for it.", SMALL, t.quiet, Rect::new(24.0, area.y + 4.0, 216.0, 40.0))?])?;
            }
        }
        spots.append(&mut self.spots);
        self.spots = spots;
        self.round += 1;
        self.news = News { rebuilt: true, ..Default::default() };
        self.show_spots()
    }

    // ---- Showing ----

    fn show_spots(&mut self) -> Result<()> {
        let (ui, model, hover, down) = (&self.ui, &self.model, self.hover, self.down);
        for (i, s) in self.spots.iter_mut().enumerate() {
            if s.show(ui, model, Feel { hover: hover == Some(i), down: down == Some(i) })? { self.news.changed.push(i); }
        }
        Ok(())
    }

    fn song(&self) -> Song { self.media.as_ref().and_then(|m| m.song()).unwrap_or_else(sample) }

    /// Brings everything on the page in line with the settings.
    fn show_all(&mut self) -> Result<()> {
        self.show_spots()?;
        let song = self.song();
        // The small cards show the current cover, but a short title that never moves.
        let still = Song { cover: if song.cover == Cover::Waiting { sample().cover } else { song.cover.clone() }, icon: song.icon.clone(), ..sample() };
        if self.place.picture.is_some() { self.picture.show(&self.ui, &self.model, song, self.page, self.play.as_ref())?; }
        for card in self.sheet.iter_mut().flat_map(|s| &mut s.cards) { card.show(&self.ui, &self.model, &still)?; }
        Ok(())
    }

    /// A setting was changed: show it here and on the real cards, and save it soon.
    fn changed(&mut self, before: Model) -> Result<()> {
        if before == self.model { return Ok(()) }
        self.history.changed(before);
        self.apply()
    }

    fn apply(&mut self) -> Result<()> {
        self.follow_rows()?;
        self.show_all()?;
        if self.store.is_none() { return Ok(()) }
        if self.told { self.newer = true } else { self.tell() }
        self.timer(T_SAVE, 400);
        Ok(())
    }

    /// Some rows are only there while a setting asks for them. They slide in and out, like an "Advanced".
    fn follow_rows(&mut self) -> Result<()> {
        let mut changed = false;
        for f in self.sheet.iter_mut().flat_map(|s| &mut s.folds) {
            let more = f.when.is_none_or(|when| when(&self.model));
            if more != f.more { f.more = more; f.set(&self.ui, f.open, true)?; changed = true; }
        }
        if changed { self.arrange(true)? }
        Ok(())
    }

    /// At most once per 16 ms, because every message makes the cards draw something.
    fn tell(&mut self) {
        (self.told, self.newer) = (true, false);
        if let Some(s) = &self.store { s.show_live(self.hwnd, &self.model.settings); }
        self.timer(T_LIVE, 16);
    }

    fn save(&mut self) {
        let Some(store) = &self.store else { return };
        if self.model == self.saved { return }
        let kept = self.model.settings == self.saved.settings || store.save(&self.model.settings).noted("The settings could not be saved").is_some();
        let listed = self.model.autostart == self.saved.autostart || beside("wincay.exe").is_some_and(|cards| autostart::set(self.model.autostart, &cards).noted("Starting with Windows could not be changed").is_some());
        let linked = link(&self.model) == link(&self.saved) || beside("claude-hook.exe").is_some_and(|hook| connect::set(link(&self.model), &hook, &store.file("claude-settings-backup.json")).noted("The connection with Claude Code could not be changed").is_some());
        // Tried again with the next change and when the window closes.
        if kept && listed && linked { self.saved = self.model.clone(); }
        let title = if kept && listed && linked { w!("Wincay") } else { w!("Wincay (could not be saved)") };
        unsafe { let _ = SetWindowTextW(self.hwnd, title); }
        self.start_cards();
    }

    /// The cards are a program of their own. Starts it if a card is wanted and it is not running.
    fn start_cards(&self) {
        if self.store.is_none() || !self.model.settings.welcomed || !self.model.settings.any_card() || unsafe { FindWindowW(store::CARDS, None).is_ok() } { return }
        if let Some(cards) = beside("wincay.exe") { std::thread::spawn(move || { std::process::Command::new(cards).spawn().noted("The cards could not be started"); }); }
    }

    fn timer(&self, id: usize, ms: u32) { unsafe { SetTimer(Some(self.hwnd), id, ms, None); } }

    // ---- Doing ----

    pub fn activate(&mut self, i: usize) -> Result<()> {
        let before = self.model.clone();
        match &self.spots[i].act {
            Act::Set(f) => { f(&mut self.model); self.changed(before) }
            Act::Go(go) => { let go = *go; self.follow(go) }
            Act::Search => self.open_field(Typing::Search),
            Act::Type(_) => self.open_field(Typing::Spot(i)),
            Act::Keys(_) => self.catch(Some(i), "Press the new keys"),
            Act::Slide(..) | Act::Nothing => Ok(()),
        }
    }

    fn follow(&mut self, go: Go) -> Result<()> {
        let before = self.model.clone();
        match go {
            Go::To(page) => { self.query.clear(); if page == self.page { self.draw_nav()?; } self.go(page) }
            Go::Row(page, row) => self.find_row(page, row),
            Go::Advanced(n) => {
                let button = (0..self.spots.len()).find(|&i| matches!(self.spots[i].act, Act::Go(Go::Advanced(m)) if m == n)).map(|i| self.on_sheet(i));
                let Some((button, fold)) = button.zip(self.sheet.as_mut().and_then(|s| s.folds.get_mut(n))) else { return Ok(()) };
                let (open, tall) = (!fold.open, fold.height);
                fold.set(&self.ui, open, true)?;
                let from = self.scroll;
                self.arrange(true)?;
                // As far as needed to see what opened, without losing the button that closes it again.
                let seen = self.size.1 - self.place.top;
                let down = if open { (button.y + button.h + tall - seen).min(button.y - 8.0).max(from) } else { from };
                self.scroll_to(down, true)
            }
            Go::Colors(n) => self.open_palette(n),
            // The switch of the card stays as it is, because it is not a matter of taste.
            Go::ResetPage => {
                let (s, d) = (&mut self.model.settings, Settings::default());
                if self.page == Page::Cards { s.form = d.form; s.set_corners(Corners::Soft); return self.changed(before) }
                match card(self.page).0 {
                    Which::Music => s.music = kit::settings::Music { on: s.music.on, ..d.music },
                    Which::Claude => s.claude = kit::settings::Claude { on: s.claude.on, ..d.claude },
                    Which::Timer => s.timer = kit::settings::Timer { on: s.timer.on, ..d.timer },
                    Which::Downloads => s.downloads = kit::settings::Downloads { on: s.downloads.on, ..d.downloads },
                    Which::Phone => s.phone = kit::settings::Phone { on: s.phone.on, ..d.phone },
                }
                self.changed(before)
            }
            Go::ResetAll => { self.model.settings = Settings { welcomed: true, ..Default::default() }; self.model.connected = false; self.changed(before) }
            Go::Switch => {
                let to = if self.picture.stack.front() == Which::Music { Which::Claude } else { Which::Music };
                self.picture.stack.choose(to)?;
                self.did(Some(Wish::Chosen(to)))
            }
            // Shows once more what has to be done first.
            Go::Start if self.step.get() == Step::Fresh => self.picture.stack.nudge(),
            Go::Start => {
                self.model.settings.welcomed = true;
                self.save();
                self.go(Page::Overview)
            }
            Go::Licence => { open_file("LICENSE.txt"); Ok(()) }
            Go::Credits => { open_file("CREDITS.txt"); Ok(()) }
            Go::ShowLog => { if let Some(file) = log::write(&self.model.settings) { open(&HSTRING::from(file.as_path())); } Ok(()) }
            Go::CopyLog => { self.here.copied = log::copy(self.hwnd, &self.model.settings); self.renew_page() }
            Go::Search | Go::Update if self.here.release.is_busy() => Ok(()),
            Go::Search => { self.release = Some(release::search(self.hwnd, M_RELEASE)); self.set_release(Release::Searching) }
            Go::Update => { self.save(); self.release = Some(release::swap(self.hwnd, M_RELEASE)); self.set_release(Release::Swapping) }
            Go::Get => { open(&format!("{}/latest", update::RELEASES).into()); Ok(()) }
            Go::Folder => { self.folder = Some(folder::pick(self.hwnd, M_FOLDER, if self.page == Page::Phone { "Folder for files from phones" } else { "Folder for downloads" })); Ok(()) }
            // Nobody can connect a phone while the card is off.
            Go::Code => { self.model.settings.phone.on = true; self.changed(before)?; if let Some(s) = &self.store { s.ask(store::CODE); } Ok(()) }
            Go::Forget => { if let Some(s) = &self.store { s.ask(store::FORGET); } Ok(()) }
            Go::Install => { open(h!("https://code.claude.com/docs/en/setup")); Ok(()) }
        }
    }

    /// Says on the page what is known about new versions.
    pub fn set_release(&mut self, new: Release) -> Result<()> {
        let old = std::mem::replace(&mut self.here.release, new);
        if self.page != Page::General || (old.says(), old.newer()) == (new.says(), new.newer()) { return Ok(()) }
        self.renew_page()
    }

    /// Draws the page anew where it is, without taking the keyboard away from anybody.
    fn renew_page(&mut self) -> Result<()> {
        if self.open.is_some() { self.timer(T_RELEASE, 300); return Ok(()) }
        let focus = self.focused().and_then(|i| self.spots.get(i)).map(|s| s.name.clone());
        self.turn(false, false)?;
        match focus.and_then(|name| self.spots.iter().position(|s| s.name == name)) { Some(i) => self.set_focus(Some(i)), None => Ok(()) }
    }

    fn open_palette(&mut self, number: usize) -> Result<()> {
        let (keys, open) = (self.focus.is_some(), self.palette.as_ref().map(|p| p.number));
        self.close_palette()?;
        let Some((sheet, &(edge, row, dot))) = self.sheet.as_ref().and_then(|s| Some((s, s.edges.get(number)?))) else { return Ok(()) };
        let dot = dot.moved(0.0, -sheet.shift(sheet.rows[row].after));
        if open == Some(number) { return Ok(()) }
        let pen = Pen::new(&self.ui, self.hwnd, &self.here, self.place.w)?;
        let (visual, spots, rect) = pen.palette("Colour of the sign", edge.colors, dot.x + dot.w + 8.0, dot.y + dot.h + 6.0)?;
        add(&sheet.visual, &[&visual])?;
        arrive(&self.ui, &visual, 0)?;
        let first = self.spots.len();
        self.palette = Some(Palette { number, edge, row, visual, rect, first });
        self.spots.extend(spots);
        (self.round, self.news.rebuilt) = (self.round + 1, true);
        self.show_spots()?;
        if keys { self.set_focus((first..self.spots.len()).find(|&i| self.is_on(i)).or(Some(first)))?; }
        Ok(())
    }

    fn close_palette(&mut self) -> Result<()> {
        let Some(p) = self.palette.take() else { return Ok(()) };
        if self.open.is_some() { self.finish_field()?; }
        if self.focused().is_some_and(|i| i >= p.first) {
            let dot = self.spots.iter().position(|s| matches!(s.act, Act::Go(Go::Colors(n)) if n == p.number));
            self.set_focus(dot)?;
        }
        self.spots.truncate(p.first);
        for i in [&mut self.hover, &mut self.down] { *i = i.filter(|&i| i < p.first); }
        (self.round, self.news.rebuilt) = (self.round + 1, true);
        if let Ok(on) = p.visual.Parent() { on.Children()?.Remove(&p.visual)?; }
        // A colour that was only tried does not stay in the preview.
        if let Some(play) = &mut self.play { (play.with.claude.edge, play.with.downloads.color) = colours(&self.model.settings); self.show_all()?; }
        Ok(())
    }

    /// Opens the page, brings the row into view and marks it for a moment.
    fn find_row(&mut self, page: Page, row: usize) -> Result<()> {
        self.query.clear();
        if page == self.page { self.draw_nav()?; } else { self.go(page)?; }
        let Some(s) = &mut self.sheet else { return Ok(()) };
        // A row that is left out leads to the choice before it, which brings it.
        let row = if s.rows.get(row).is_some_and(|at| at.extra && at.inside.is_some_and(|i| !s.folds[i].more)) { row - 1 } else { row };
        let Some(&at) = s.rows.get(row) else { return Ok(()) };
        if let Some(i) = at.inside && !s.folds[i].open { s.folds[i].set(&self.ui, true, false)?; }
        let Some(r) = s.lies(at) else { return Ok(()) };
        let mark = self.ui.plate(r.inset(4.0), 6.0, self.ui.theme.accent)?;
        mark.visual.SetOpacity(0.0)?;
        // Below the text, above the plate of the group.
        s.visual.Children()?.InsertAtBottom(&mark.visual)?;
        let a = self.ui.paint.c.CreateScalarKeyFrameAnimation()?;
        for (at, v) in [(0.0, 0.0), (0.12, 0.35), (0.6, 0.35), (1.0, 0.0)] { a.InsertKeyFrame(at, v)?; }
        a.SetDuration(windows::Foundation::TimeSpan::from_millis(1800))?;
        mark.visual.StartAnimation(h!("Opacity"), &a)?;
        self.arrange(false)?;
        let seen = self.size.1 - self.place.top;
        self.scroll_to(r.y - (seen - r.h) / 2.0, true)?;
        Ok(())
    }

    fn undo(&mut self, back: bool) -> Result<()> {
        let to = if back { self.history.undo(&self.model) } else { self.history.redo(&self.model) };
        let Some(m) = to else { return Ok(()) };
        self.model = m;
        self.apply()
    }

    // ---- The text field ----

    fn open_field(&mut self, what: Typing) -> Result<()> {
        self.close_field()?;
        self.set_focus(None)?;
        let i = match what { Typing::Search => 0, Typing::Spot(i) => i };
        let Some(s) = self.spots.get(i) else { return Ok(()) };
        let (layer, name) = (s.layer, s.name.clone());
        let r = if layer == Layer::Sheet { self.on_sheet(i) } else { s.rect };
        let around = self.ui.group((0.0, 0.0))?;
        add(&around, &[&self.ui.plate(r, 4.0, self.ui.theme.input)?.visual])?;
        add(&around, &[&self.ui.plate(Rect::new(r.x + 2.0, r.y + r.h - 2.0, r.w - 4.0, 2.0), 1.0, self.ui.theme.accent)?.visual])?;
        add(&self.layer(layer), &[&around])?;
        let text = match (what, (s.get)(&self.model)) { (Typing::Search, _) => self.query.clone(), (_, State::Text(t)) => t, _ => String::new() };
        let (at, theme) = (self.on_window(i), &self.ui.theme);
        let edit = Edit::open(self.hwnd, (at.x, at.y, at.w, at.h), self.ui.scale, (if theme.light { grey(255, 0x1A) } else { grey(255, 255) }, theme.input), &text, &name)?;
        edit.show();
        self.open = Some(Open { edit, what, around });
        Ok(())
    }

    fn close_field(&mut self) -> Result<()> {
        let Some(o) = self.open.take() else { return Ok(()) };
        if let Ok(p) = o.around.Parent() { p.Children()?.Remove(&o.around)?; }
        // The keyboard comes back here only if it still was in the field, not if someone clicked another program.
        let mine = unsafe { GetFocus() } == o.edit.hwnd;
        drop(o);
        if mine { unsafe { let _ = SetFocus(Some(self.hwnd)); } }
        Ok(())
    }

    /// Takes over what was typed, if it makes sense.
    fn finish_field(&mut self) -> Result<()> {
        let Some(o) = &self.open else { return Ok(()) };
        let (what, text) = (o.what, o.edit.text());
        self.close_field()?;
        let Typing::Spot(i) = what else { return Ok(()) };
        self.put(i, &text)
    }

    /// Writes a text into a field, if it makes sense there.
    pub fn put(&mut self, i: usize, text: &str) -> Result<()> {
        let before = self.model.clone();
        match self.spots.get(i).map(|s| &s.act) {
            Some(Act::Type(f)) if f(&mut self.model, text) => self.changed(before),
            Some(Act::Keys(_)) => match Shortcut::try_from(text.to_string()) { Ok(s) => self.take_keys(i, s), Err(_) => Ok(()) },
            _ => Ok(()),
        }
    }

    // ---- A keyboard shortcut ----

    /// The spot waits for keys and says something in place of its value. None: it no longer waits.
    fn catch(&mut self, i: Option<usize>, says: &'static str) -> Result<()> {
        if let Some(s) = self.catching.take().and_then(|i| self.spots.get_mut(i)) { s.says = None; }
        if let Some(i) = i {
            if self.focused() != Some(i) { self.set_focus(Some(i))?; }
            (self.catching, self.spots[i].says) = (Some(i), Some(says));
        }
        self.show_spots()
    }

    /// Every key goes here while a spot waits for a shortcut.
    fn caught(&mut self, i: usize, key: VIRTUAL_KEY) -> Result<()> {
        let held = |k: VIRTUAL_KEY| unsafe { GetKeyState(k.0 as i32) < 0 };
        let (ctrl, alt, shift, win) = (held(VK_CONTROL), held(VK_MENU), held(VK_SHIFT), held(VK_LWIN) || held(VK_RWIN));
        match key {
            VK_CONTROL | VK_MENU | VK_SHIFT | VK_LWIN | VK_RWIN => Ok(()),
            VK_ESCAPE => self.catch(None, ""),
            VK_TAB => { self.catch(None, "")?; self.step_group(!shift) }
            VK_BACK | VK_DELETE if !(ctrl || alt || shift || win) => {
                let before = self.model.clone();
                if let Act::Keys(f) = &self.spots[i].act { f(&mut self.model, None); }
                self.catch(None, "")?;
                self.changed(before)
            }
            _ => match Shortcut::new(ctrl, alt, shift, win, key.0) {
                Some(s) => self.take_keys(i, s),
                None => self.catch(Some(i), "Hold two keys, like Ctrl+Alt"),
            },
        }
    }

    fn take_keys(&mut self, i: usize, s: Shortcut) -> Result<()> {
        // The cards already have the shortcut that is set, so it only looks as if it were taken.
        let same = (self.spots[i].get)(&self.model) == State::Text(s.into());
        if !same && let Some(why) = hotkey::problem(self.hwnd, s) { return self.catch(Some(i), why) }
        let before = self.model.clone();
        if let Act::Keys(f) = &self.spots[i].act { f(&mut self.model, Some(s)); }
        self.catch(None, "")?;
        self.changed(before)
    }

    /// Sets a slider, from 0 to 1.
    pub fn set_share(&mut self, i: usize, share: f32) -> Result<()> {
        let before = self.model.clone();
        if let Act::Slide(f, _) = &self.spots[i].act { f(&mut self.model, share.clamp(0.0, 1.0)); }
        self.changed(before)
    }

    fn typed(&mut self) -> Result<()> {
        let Some(o) = &self.open else { return Ok(()) };
        if o.what != Typing::Search { return Ok(()) }
        self.query = o.edit.text();
        self.found = rows::find(&self.query, &self.here);
        self.pick.set(0);
        // The field stays open while the list below it changes.
        let around = o.around.clone();
        self.draw_nav()?;
        add(&self.nav, &[&around])
    }

    fn field_key(&mut self, key: VIRTUAL_KEY) -> Result<()> {
        let Some(o) = &self.open else { return Ok(()) };
        let search = o.what == Typing::Search;
        match key {
            VK_ESCAPE => {
                self.close_field()?;
                if search { self.query.clear(); self.draw_nav()?; }
            }
            VK_UP | VK_DOWN if search && !self.found.is_empty() => {
                let n = self.found.len();
                self.pick.set((self.pick.get() + if key == VK_DOWN { 1 } else { n - 1 }) % n);
                self.show_spots()?;
            }
            VK_RETURN if search => {
                let Some((_, f)) = self.found.get(self.pick.get()).cloned() else { return Ok(()) };
                self.close_field()?;
                self.follow(f.row.map_or(Go::To(f.page), |r| Go::Row(f.page, r)))?;
                // Straight to the setting itself.
                let row = f.row.and_then(|r| Some(self.sheet.as_ref()?.rows.get(r)?.rect));
                let first = |r: Rect| (0..self.spots.len()).find(|&i| self.useful(i) && self.spots[i].layer == Layer::Sheet && r.has(self.spots[i].rect.x, self.spots[i].rect.y));
                if let Some(i) = row.and_then(first) { self.set_focus(Some(i))?; }
            }
            VK_RETURN => self.finish_field()?,
            VK_TAB => { let i = if let Typing::Spot(i) = o.what { i } else { 0 }; self.finish_field()?; self.set_focus(Some(i))?; self.next_group()?; }
            _ => {}
        }
        Ok(())
    }

    // ---- Mouse ----

    fn layer(&self, l: Layer) -> ContainerVisual {
        match l { Layer::Nav => self.nav.clone(), Layer::Head => self.head.clone(), Layer::Card => self.picture.visual.clone(), Layer::Sheet => self.sheet.as_ref().map_or_else(|| self.view.clone(), |s| s.visual.clone()) }
    }

    /// Where a spot lies in the window right now.
    pub fn on_window(&self, i: usize) -> Rect {
        let s = &self.spots[i];
        match s.layer { Layer::Nav => s.rect, Layer::Head => s.rect.moved(self.place.x, 0.0), Layer::Card => self.picture.card().moved(self.place.x, self.place.picture.unwrap_or(0.0)), Layer::Sheet => self.on_sheet(i).moved(self.place.x, self.place.top - self.scroll) }
    }

    /// Can be reached right now, by mouse or keyboard.
    fn there(&self, i: usize) -> bool { self.sheet.as_ref().is_none_or(|s| s.shows(self.spots[i].inside, self.spots[i].extra)) }

    /// Where a spot of the page lies on it right now.
    fn on_sheet(&self, i: usize) -> Rect {
        let s = &self.spots[i];
        s.rect.moved(0.0, -self.sheet.as_ref().map_or(0.0, |p| p.shift(s.after)))
    }

    /// What can be clicked at this place.
    fn hit(&self, x: f32, y: f32) -> Option<usize> { self.under(x, y).filter(|&i| self.spots[i].works() && self.spots[i].layer != Layer::Card) }

    pub fn under(&self, x: f32, y: f32) -> Option<usize> {
        let at = |&i: &usize| self.there(i) && self.on_window(i).has(x, y) && (self.spots[i].layer != Layer::Sheet || y >= self.place.top);
        // Nothing below the colours can be hit through them.
        let from = self.palette.as_ref().filter(|p| p.rect.has(x - self.place.x, y - self.place.top + self.scroll)).map_or(0, |p| p.first);
        let all = || (from..self.spots.len()).rev().filter(at);
        all().find(|&i| self.spots[i].works()).or_else(|| all().next())
    }

    /// Lies in the visible part of the window.
    pub fn seen(&self, i: usize) -> bool {
        let r = self.on_window(i);
        r.y < self.size.1 && r.y + r.h > if self.spots[i].layer == Layer::Sheet { self.place.top } else { 0.0 }
    }

    pub fn scale(&self) -> f32 { self.ui.scale }

    pub fn dip(&self, p: POINT) -> (f32, f32) { (p.x as f32 / self.ui.scale, p.y as f32 / self.ui.scale) }

    fn slide(&mut self, i: usize, x: f32) -> Result<()> {
        let r = self.on_window(i);
        let share = ((x - r.x - THUMB / 2.0) / (r.w - THUMB)).clamp(0.0, 1.0);
        let old = self.model.clone();
        if let Act::Slide(f, _) = &self.spots[i].act { f(&mut self.model, share); }
        if old != self.model { self.apply()? } else { self.show_spots()? }
        Ok(())
    }

    fn media(&self, c: Option<Cmd>) { if let (Some(m), Some(c)) = (&self.media, c) { m.send(c); } }

    /// The cards in the preview work like the real ones. Only the music is really controlled.
    fn try_card(&mut self, p: Pointer) -> Result<()> {
        let to = match p {
            Pointer::Move(x, y) | Pointer::Down(x, y) | Pointer::Up(x, y) => {
                let (x, y, on) = self.picture.on_card(x, y);
                // While a card is pulled, the mouse may be anywhere.
                match p {
                    Pointer::Move(..) if self.pulling || on && self.down.is_none() => Pointer::Move(x, y),
                    Pointer::Down(..) if on => { self.pulling = true; Pointer::Down(x, y) }
                    Pointer::Up(..) if std::mem::take(&mut self.pulling) => Pointer::Up(x, y),
                    _ => Pointer::Leave,
                }
            }
            other => other,
        };
        let wish = self.picture.stack.pointer(to)?;
        self.did(wish)
    }

    /// A card in the preview was used.
    fn did(&mut self, wish: Option<Wish>) -> Result<()> {
        match wish {
            Some(Wish::Music(c)) => { self.media(Some(c)); Ok(()) }
            Some(Wish::Chosen(card)) => { self.step.set(Step::to(card)); self.show_spots() }
            Some(Wish::Timer(c)) => self.picture.count(c),
            _ => Ok(()),
        }
    }

    /// The preview plays the row at this place of the sheet, with the option `on` as if it were chosen. It goes on with it
    /// until another one comes.
    fn point_at(&mut self, x: f32, y: f32, on: Option<usize>) -> Result<()> {
        let Some(s) = &self.sheet else { return Ok(()) };
        // Rows that are closed away have no place.
        let palette = self.palette.as_ref().filter(|p| p.rect.has(x, y));
        let row = || s.rows.iter().position(|&at| s.lies(at).is_some_and(|r| r.has(x, y)));
        let Some(i) = palette.map(|p| p.row).or_else(row) else { return Ok(()) };
        let mut m = self.model.clone();
        let option = on.map(|i| &self.spots[i]).filter(|s| s.role == Role::Choice);
        if let Some(Act::Set(f)) = option.map(|s| &s.act) { f(&mut m); }
        if let Some(p) = palette { (p.edge.seen)(&mut m); }
        let (with, rests) = (m.settings, option.is_none() && palette.is_none());
        match (&mut self.play, s.states[i]) {
            (None, None) => return Ok(()),
            (Some(p), Some(state)) if p.state == state && (rests || (moves(&p.with), colours(&p.with)) == (moves(&with), colours(&with))) => return Ok(()),
            // Only another colour, so there is no need to play everything again.
            (Some(p), Some(state)) if p.state == state && moves(&p.with) == moves(&with) => { p.with = with; return self.show_all() }
            (_, state) => self.play = state.map(|state| Play { state, with, begun: false }),
        }
        if self.play.is_some() {
            // First the music card alone, long enough to see it.
            self.timer(T_PLAY, if self.picture.stack.front() == Which::Music { 500 } else { 850 });
            self.picture.stack.forget();
            self.picture.stack.choose(Which::Music)?;
        }
        self.show_all()
    }

    pub fn mouse(&mut self, p: Pointer) -> Result<()> {
        if self.place.picture.is_some() { self.try_card(p)?; }
        match p {
            Pointer::Move(x, y) => {
                if let Some(i) = self.down.filter(|&i| matches!(self.spots[i].act, Act::Slide(..))) { return self.slide(i, x) }
                self.hover = self.hit(x, y);
                if self.down.is_none() && y >= self.place.top { self.point_at(x - self.place.x, y - self.place.top + self.scroll, self.hover)?; }
            }
            Pointer::Leave => self.hover = None,
            Pointer::Down(x, y) => {
                self.hover = self.hit(x, y);
                let on = (x - self.place.x, y - self.place.top + self.scroll);
                let dot = self.hover.is_some_and(|i| matches!(self.spots[i].act, Act::Go(Go::Colors(_))));
                if self.palette.as_ref().is_some_and(|p| !p.rect.has(on.0, on.1)) && !dot { self.close_palette()?; }
                self.down = self.hover;
                if self.open.is_some() { self.finish_field()?; }
                if self.catching.is_some() { self.catch(None, "")?; }
                self.set_focus(None)?;
                unsafe { SetCapture(self.hwnd); }
                if let Some(i) = self.down && matches!(self.spots[i].act, Act::Slide(..)) {
                    self.before = Some(self.model.clone());
                    return self.slide(i, x)
                }
            }
            Pointer::Up(x, y) => {
                unsafe { let _ = ReleaseCapture(); }
                let (down, hit) = (self.down.take(), self.hit(x, y));
                if let Some(b) = self.before.take() { if b != self.model { self.history.changed(b); } }
                else if let Some(i) = down.filter(|_| down == hit) { self.activate(i)?; }
            }
            Pointer::Middle => {}
        }
        self.show_spots()
    }

    // ---- Keyboard ----

    /// Moves the keyboard to a spot and shows a ring around it.
    pub fn set_focus(&mut self, to: Option<usize>) -> Result<()> {
        if let Some((_, ring)) = self.focus.take() && let Ok(p) = ring.visual.Parent() { p.Children()?.Remove(&ring.visual)?; }
        let Some(i) = to.filter(|&i| i < self.spots.len()) else { return Ok(()) };
        let layer = self.spots[i].layer;
        let r = match layer { Layer::Card => self.picture.card().inset(4.0), Layer::Sheet => self.on_sheet(i), _ => self.spots[i].rect };
        let ring = self.ui.ring(r.inset(-3.0), 7.0, 2.0, self.ui.theme.text)?;
        add(&self.layer(layer), &[&ring.visual])?;
        self.focus = Some((i, ring));
        self.news.focus = Some(i);
        if layer == Layer::Sheet {
            let seen = self.size.1 - self.place.top;
            if r.y - self.scroll < 8.0 { self.scroll_to(r.y - 40.0, true)?; }
            else if r.y + r.h - self.scroll > seen - 8.0 { self.scroll_to(r.y + r.h - seen + 40.0, true)?; }
            self.point_at(r.x + r.w / 2.0, r.y + r.h / 2.0, Some(i))?;
        }
        Ok(())
    }

    pub fn focused(&self) -> Option<usize> { self.focus.as_ref().map(|f| f.0) }

    fn is_on(&self, i: usize) -> bool { (self.spots[i].get)(&self.model) == State::On(true) }

    /// A reset button of a setting that is at its default cannot be seen, so it cannot be reached either.
    pub fn useful(&self, i: usize) -> bool { self.spots[i].works() && self.readable(i) }

    /// A screen reader may read it. The same, and all the text.
    pub fn readable(&self, i: usize) -> bool { self.there(i) && !(self.spots[i].role == Role::Button && (self.spots[i].get)(&self.model) == State::On(false)) }

    fn next_group(&mut self) -> Result<()> { self.step_group(true) }

    fn step_group(&mut self, forward: bool) -> Result<()> {
        let mut groups: Vec<(Layer, usize)> = vec![];
        for i in (0..self.spots.len()).filter(|&i| self.useful(i)) { let g = (self.spots[i].layer, self.spots[i].group); if !groups.contains(&g) { groups.push(g); } }
        if groups.is_empty() { return Ok(()) }
        let now = self.focused().and_then(|i| groups.iter().position(|g| *g == (self.spots[i].layer, self.spots[i].group)));
        let n = groups.len();
        let to = groups[match now { Some(at) => (at + if forward { 1 } else { n - 1 }) % n, None => if forward { 0 } else { n - 1 } }];
        let all: Vec<usize> = (0..self.spots.len()).filter(|&i| self.useful(i) && (self.spots[i].layer, self.spots[i].group) == to).collect();
        // Into a choice at the option that is chosen.
        self.set_focus(all.iter().find(|&&i| self.is_on(i)).or(all.first()).copied())
    }

    pub fn key(&mut self, key: VIRTUAL_KEY) -> Result<()> {
        let held = |k: VIRTUAL_KEY| unsafe { GetKeyState(k.0 as i32) < 0 };
        self.key_with(key, held(VK_CONTROL), held(VK_SHIFT))
    }

    pub fn key_with(&mut self, key: VIRTUAL_KEY, ctrl: bool, shift: bool) -> Result<()> {
        let page = self.size.1 - self.place.top - 48.0;
        match (key, self.focused()) {
            (VK_Z, _) if ctrl => self.undo(!shift),
            (VK_Y, _) if ctrl => self.undo(false),
            (VK_F, _) if ctrl && self.page != Page::Welcome => self.open_field(Typing::Search),
            (VK_ESCAPE, _) if self.palette.is_some() => self.close_palette(),
            (VK_TAB, _) => self.step_group(!shift),
            (VK_RETURN | VK_SPACE, Some(i)) => {
                self.activate(i)?;
                // On a new page the keyboard stays where the page was chosen.
                if self.focus.is_none() && self.open.is_none() { self.set_focus((0..self.spots.len()).find(|&i| self.spots[i].role == Role::Tab && self.is_on(i)))?; }
                Ok(())
            }
            (VK_LEFT | VK_RIGHT | VK_UP | VK_DOWN, Some(i)) => self.arrow(i, matches!(key, VK_RIGHT | VK_DOWN), key),
            (VK_DOWN, None) => self.scroll_to(self.scroll + 60.0, true),
            (VK_UP, None) => self.scroll_to(self.scroll - 60.0, true),
            (VK_NEXT, _) => self.scroll_to(self.scroll + page, true),
            (VK_PRIOR, _) => self.scroll_to(self.scroll - page, true),
            (VK_HOME, _) => self.scroll_to(0.0, true),
            (VK_END, _) => self.scroll_to(f32::MAX, true),
            _ => Ok(()),
        }
    }

    fn arrow(&mut self, i: usize, forward: bool, key: VIRTUAL_KEY) -> Result<()> {
        if let (Act::Slide(f, step), State::Share(share, _)) = (&self.spots[i].act, (self.spots[i].get)(&self.model)) {
            let before = self.model.clone();
            // Up means more, as on every slider.
            let more = matches!(key, VK_RIGHT | VK_UP);
            f(&mut self.model, (share + if more { *step } else { -*step }).clamp(0.0, 1.0));
            return self.changed(before)
        }
        let s = &self.spots[i];
        let all: Vec<usize> = (0..self.spots.len()).filter(|&j| self.useful(j) && (self.spots[j].layer, self.spots[j].group) == (s.layer, s.group)).collect();
        let at = all.iter().position(|&j| j == i).unwrap_or(0);
        let to = all[(at + if forward { 1 } else { all.len() - 1 }) % all.len()];
        // In a choice the arrow keys choose, as everywhere in Windows.
        let choose = s.role == Role::Choice && to != i;
        self.set_focus(Some(to))?;
        if choose { self.activate(to)?; }
        Ok(())
    }

    // ---- Messages of the window ----

    pub fn message(&mut self, m: u32, w: WPARAM, l: LPARAM) -> Result<()> {
        let at = |l: LPARAM| ((l.0 & 0xffff) as i16 as f32 / self.ui.scale, (l.0 >> 16 & 0xffff) as i16 as f32 / self.ui.scale);
        match m {
            M_SONG => self.show_all(),
            M_WALLPAPER => { if let Some(p) = self.wallpaper.as_ref().and_then(|r| r.try_recv().ok()) { self.picture.set_wallpaper(&self.ui, &p)?; } Ok(()) }
            M_RELEASE => match self.release.as_ref().and_then(|r| r.try_iter().last()) { Some(t) => self.set_release(Release::Told(t)), None => Ok(()) },
            M_FOLDER => {
                let Some(f) = self.folder.take().and_then(|r| r.try_recv().ok()) else { return Ok(()) };
                let before = self.model.clone();
                // The dialog blocks our window, so the page is still the same.
                let s = &mut self.model.settings;
                *(if self.page == Page::Phone { &mut s.phone.folder } else { &mut s.downloads.folder }) = Some(f);
                self.changed(before)
            }
            edit::M_KEY if self.is_field(l) => self.field_key(VIRTUAL_KEY(w.0 as u16)),
            edit::M_LEFT if self.is_field(l) => self.finish_field(),
            WM_COMMAND if (w.0 >> 16) as u32 == EN_CHANGE && self.is_field(l) => self.typed(),
            WM_MOUSEMOVE => { let (x, y) = at(l); self.mouse(Pointer::Move(x, y)) }
            WM_LBUTTONDOWN => { let (x, y) = at(l); self.mouse(Pointer::Down(x, y)) }
            WM_LBUTTONUP => { let (x, y) = at(l); self.mouse(Pointer::Up(x, y)) }
            windows::Win32::UI::Controls::WM_MOUSELEAVE => self.mouse(Pointer::Leave),
            WM_MOUSEWHEEL => {
                if matches!(&self.open, Some(o) if o.what != Typing::Search) { self.finish_field()?; }
                let steps = (w.0 >> 16) as u16 as i16 as f32 / 120.0;
                // This message counts from the corner of the screen.
                let mut p = POINT { x: (l.0 & 0xffff) as i16 as i32, y: (l.0 >> 16 & 0xffff) as i16 as i32 };
                unsafe { let _ = ScreenToClient(self.hwnd, &mut p); }
                let (x, y) = self.dip(p);
                if matches!(self.page, Page::Welcome | Page::Cards | Page::Claude | Page::Timer | Page::Downloads | Page::Phone) && self.picture.on_card(x, y).2 { let wish = self.picture.stack.wheel(steps)?; return self.did(wish) }
                self.scroll_to(self.scroll - steps * 96.0, true)
            }
            WM_KEYDOWN | WM_SYSKEYDOWN if let Some(i) = self.catching => self.caught(i, VIRTUAL_KEY(w.0 as u16)),
            WM_KEYDOWN => self.key(VIRTUAL_KEY(w.0 as u16)),
            WM_KILLFOCUS if self.catching.is_some() => self.catch(None, ""),
            WM_TIMER => self.tick(w.0),
            WM_DISPLAYCHANGE => { self.here.monitors = screens::all(); self.build() }
            WM_SETTINGCHANGE => {
                self.ui.paint.motion.read();
                let theme = Theme::read();
                if theme == self.ui.theme { return Ok(()) }
                self.ui.theme = theme;
                self.build()
            }
            _ => Ok(()),
        }
    }

    fn is_field(&self, l: LPARAM) -> bool { self.open.as_ref().is_some_and(|o| o.edit.hwnd.0 as isize == l.0) }

    #[cfg(feature = "probe")]
    pub fn field(&self) -> Option<&Edit> { self.open.as_ref().map(|o| &o.edit) }

    pub fn light(&self) -> bool { self.ui.theme.light }

    /// Brings a spot into the middle of the page.
    #[cfg(feature = "probe")]
    pub fn scroll_near(&mut self, name: &str) -> Result<()> {
        let y = (0..self.spots.len()).find(|&i| self.spots[i].name == name).map_or(0.0, |i| self.on_sheet(i).y);
        self.scroll_to(y - 120.0, true)
    }

    fn tick(&mut self, id: usize) -> Result<()> {
        if id >= FIRST_TIMER {
            let (n, id) = ((id - FIRST_TIMER) / TIMERS, (id - FIRST_TIMER) % TIMERS);
            if n == 0 { let wish = self.picture.stack.timer(id)?; return self.did(wish) }
            if let Some(c) = self.sheet.as_mut().and_then(|s| s.cards.get_mut(n - 1)) { c.timer(id)?; }
            return Ok(())
        }
        unsafe { let _ = KillTimer(Some(self.hwnd), id); }
        match id {
            T_SAVE => self.save(),
            T_LIVE if self.newer => self.tell(),
            T_LIVE => self.told = false,
            T_RELEASE if self.page == Page::General => self.renew_page()?,
            T_PLAY => if let Some(p) = &mut self.play { p.begun = true; self.show_all()?; },
            // Twice is enough. Whoever does not touch the card then wants to read first.
            T_NUDGE if self.page == Page::Welcome && self.step.get() == Step::Fresh && self.nudges < 2 => { self.nudges += 1; self.picture.stack.nudge()?; self.timer(T_NUDGE, 6000); }
            _ => {}
        }
        Ok(())
    }

    pub fn resize(&mut self, size: (f32, f32), scale: f32) -> Result<()> {
        if size == self.size && scale == self.ui.scale { return Ok(()) }
        let place = Place::of(self.page, size);
        let anew = scale != self.ui.scale || place.w != self.place.w;
        (self.size, self.ui.scale) = (size, scale);
        if anew { return self.build() }
        self.place = place;
        self.arrange(false)
    }
}

impl Drop for App { fn drop(&mut self) { self.save(); if self.store.is_some() { log::closed(&self.opened, &self.model.settings); } } }

fn glyph(p: Page) -> &'static str { match p { Page::Cards => "\u{E81E}", Page::Music => "\u{EC4F}", Page::Claude => "\u{E99A}", Page::Timer => "\u{E916}", Page::Downloads => "\u{E896}", Page::Phone => kit::courier::PHONE, Page::General => "\u{E713}", _ => "\u{E80F}" } }

type Switch = (fn(&Model) -> bool, fn(&mut Model, bool));

/// The card a page is about, and its switch.
fn card(p: Page) -> (Which, Switch) {
    match p {
        Page::Claude => (Which::Claude, (|m| m.settings.claude.on, Model::show_claude)),
        Page::Timer => (Which::Timer, (|m| m.settings.timer.on, |m, on| m.settings.timer.on = on)),
        Page::Downloads => (Which::Downloads, (|m| m.settings.downloads.on, |m, on| m.settings.downloads.on = on)),
        Page::Phone => (Which::Phone, (|m| m.settings.phone.on, |m, on| m.settings.phone.on = on)),
        _ => (Which::Music, (|m| m.settings.music.on, |m, on| m.settings.music.on = on)),
    }
}

/// What Claude Code should tell us.
fn link(m: &Model) -> Option<Want> { m.connected.then_some(if m.settings.claude.live { Want::Live } else { Want::States }) }

fn beside(name: &str) -> Option<std::path::PathBuf> { std::env::current_exe().ok().map(|p| p.with_file_name(name)).filter(|p| p.exists()) }

fn open_file(name: &str) { if let Some(p) = beside(name) { open(&HSTRING::from(p.as_path())); } }

/// In the program Windows uses for it.
fn open(what: &HSTRING) { unsafe { ShellExecuteW(None, w!("open"), what, None, None, SW_SHOWNORMAL); } }

/// All features at a glance: how they look right now, a switch for each, and one click to its page.
fn overview(mut pen: Pen, m: &Model) -> Result<Sheet> {
    let ui = pen.ui;
    pen.heading("Taskbar cards", "Switch on what you want to see. They share one place: pull them up or down, or turn the mouse wheel")?;
    for (page, about) in [(Page::Music, "The song that is playing"), (Page::Claude, "What Claude Code does, and your plan usage"), (Page::Timer, "A countdown or a stopwatch"), (Page::Downloads, "What is downloading, how fast, and what is finished"), (Page::Phone, "Files to your phone and back")] {
        let (which, (get, set)) = card(page);
        let r = Rect::new(0.0, pen.y, pen.w, 88.0);
        add(&pen.to, &[&ui.plate(r, 8.0, ui.theme.group)?.visual])?;
        let face = Flat::new(ui, &pen.to, r, 8.0)?;
        let g = pen.next_group();
        pen.spot(Spot::new(format!("{}: {about}. Opens its settings", rows::title(page)), Role::Button, Layer::Sheet, g, r, Act::Go(Go::To(page)), face));
        let tile = Rect::new(16.0, r.y + 16.0, 232.0, 56.0);
        pen.small(tile, (which, false), m, Settings::clone)?;
        let text = Rect::new(tile.x + tile.w + 20.0, r.y + 24.0, r.w - tile.w - 36.0 - 72.0, 20.0);
        add(&pen.to, &[&ui.text(rows::title(page), STRONG, ui.theme.text, text)?])?;
        add(&pen.to, &[&ui.text(about, SMALL, ui.theme.quiet, Rect { y: text.y + 20.0, h: 32.0, ..text })?])?;
        // Above the whole tile, so it can be hit on its own.
        pen.switch(&format!("{} card", rows::title(page)), Rect::new(r.w - 56.0, r.y + 34.0, 40.0, 20.0), get, set)?;
        pen.y += r.h + 8.0;
    }
    let end = pen.y + 8.0;
    Ok(pen.finish(Page::Overview, vec![], end))
}
