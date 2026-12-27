//! The picture of the user's own desktop with the real cards in it. It stays the same one on every page and
//! glides to its new place, so one never loses sight of what is being changed.
use crate::model::Model;
use crate::small;
use crate::spot::Page;
use crate::ui::*;
use kit::settings::{Edges, When};
use kit::shell::HEIGHT;
use kit::song::Song;
use kit::spring::{FX, GLIDE};
use kit::stack::{Stack, TIMERS};
use kit::timers::Timers;
use windows::UI::Composition::*;
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::System::Com::*;
use windows::Win32::UI::WindowsAndMessaging::{SPI_GETDESKWALLPAPER, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, SystemParametersInfoW};
use windows::core::*;

pub const TALL: f32 = 140.0;
const BAR: f32 = 48.0;
const EDGE: f32 = 8.0;
/// First timer number of the cards in here. The small cards on the page follow.
pub const FIRST_TIMER: usize = 100;

/// What the preview plays: the music card alone, then what happens when Claude gets into this state.
pub struct Play { pub state: &'static str, pub when: When, pub edge: Edges, pub begun: bool }

pub struct Picture {
    pub visual: ContainerVisual,
    wall: ContainerVisual,
    card: ContainerVisual,
    pub stack: Stack,
    at: (f32, f32),
    w: f32,
}

impl Picture {
    pub fn new(ui: &Ui, window: HWND, m: &Model, w: f32) -> Result<Self> {
        let c = &ui.paint.c;
        let visual = ui.group((0.0, 0.0))?;
        visual.SetSize(v2(w, TALL))?;
        let shape = c.CreateRoundedRectangleGeometry()?;
        shape.SetSize(v2(w, TALL))?;
        shape.SetCornerRadius(v2(8.0, 8.0))?;
        visual.SetClip(&c.CreateGeometricClipWithGeometry(&shape)?)?;
        // Until the wallpaper has been read.
        let base = ui.plate(Rect::new(0.0, 0.0, w, TALL), 0.0, if ui.theme.light_bar { kit::look::grey(255, 0xC4) } else { kit::look::grey(255, 0x3A) })?;
        let wall = ui.group((0.0, 0.0))?;
        wall.SetSize(v2(w, TALL - BAR))?;
        wall.SetClip(&c.CreateInsetClip()?)?;
        let bar = ui.plate(Rect::new(0.0, TALL - BAR, w, BAR), 0.0, ui.theme.bar)?;
        let card = ui.group((EDGE, TALL - BAR + (BAR - HEIGHT) / 2.0))?;
        let stack = Stack::new(ui.paint.clone(), Timers { window, first: FIRST_TIMER }, &m.settings, ui.theme.light_bar, ui.scale)?;
        add(&card, &[&stack.visual])?;
        add(&visual, &[&base.visual])?;
        add(&visual, &[&wall])?;
        add(&visual, &[&bar.visual])?;
        // Stand-ins for the Start button and the open programs, right of the widest card.
        let icon = kit::look::grey(0x2E, if ui.theme.light_bar { 0 } else { 255 });
        for i in 0..6 {
            let x = 516.0 + i as f32 * 44.0;
            if x + 24.0 < w - 12.0 { add(&visual, &[&ui.plate(Rect::new(x, TALL - 36.0, 24.0, 24.0), 6.0, icon)?.visual])?; }
        }
        add(&visual, &[&card])?;
        Ok(Self { visual, wall, card, stack, at: (0.0, 0.0), w })
    }

    pub fn show(&mut self, ui: &Ui, m: &Model, song: Song, page: Page, play: Option<&Play>) -> Result<()> {
        let (claude, welcome) = (page == Page::Claude, page == Page::Welcome);
        let mut s = m.settings.clone();
        s.claude.idle = true;
        if let Some(p) = play { (s.claude.when, s.claude.edge) = (p.when, p.edge); }
        self.stack.set_style(&s, ui.theme.light_bar)?;
        self.stack.set_place(s.form.width.min(self.w - 2.0 * EDGE), ui.scale, false)?;
        self.stack.set_cards(true, claude || welcome)?;
        // Whichever comes first is in front at the start.
        if welcome { self.stack.set_song(Some(song.clone()))?; }
        if claude || welcome {
            // On the welcome page the music is in front, and the edge shows that there is something behind it.
            let mut view = small::claude(play.map_or(if welcome { "finished" } else { "working" }, |p| p.state), &s);
            match play {
                Some(p) if !p.begun => (view.front, view.edge) = (false, None),
                // The page is about the Claude card, so it is in front.
                None if claude => view.front = true,
                _ => {}
            }
            self.stack.set_view(view)?;
        }
        self.stack.set_song(Some(song))?;
        // An option can be tried before the card is switched on.
        ui.fade(&self.card, welcome || play.is_some() || if claude { s.claude.on } else { s.music.on })
    }

    /// Glides to another place in the window, or is simply there.
    pub fn go(&mut self, ui: &Ui, to: (f32, f32), soft: bool) -> Result<()> {
        self.at = (ui.snap(to.0), ui.snap(to.1));
        if soft {
            ui.spring(&self.visual, h!("Offset.X"), self.at.0, GLIDE)?;
            ui.spring(&self.visual, h!("Offset.Y"), self.at.1, GLIDE)
        } else {
            for axis in [h!("Offset.X"), h!("Offset.Y")] { self.visual.StopAnimation(axis)?; }
            self.visual.SetOffset(v3(self.at.0, self.at.1))
        }
    }

    /// The card comes up into the empty taskbar.
    pub fn enter(&self, ui: &Ui, delay: i64) -> Result<()> {
        let y = self.card.Offset()?.y;
        self.card.SetOffset(v3(EDGE, y + BAR))?;
        ui.paint.motion.spring_from(&self.card, h!("Offset.Y"), y, 0.45, delay, 0.0)
    }

    /// The card and the taskbar above and below it, counted from the corner of the picture.
    pub fn card(&self) -> Rect { Rect::new(EDGE, TALL - BAR, self.stack.wide(), BAR) }

    /// A point of the window, counted from the corner of the card, and whether it is on the card.
    pub fn on_card(&self, x: f32, y: f32) -> (f32, f32, bool) {
        let card = self.card().moved(self.at.0, self.at.1);
        (x - card.x, y - card.y - (BAR - HEIGHT) / 2.0, card.has(x, y))
    }

    pub fn set_wallpaper(&self, ui: &Ui, p: &Wallpaper) -> Result<()> {
        let v = ui.paint.c.CreateSpriteVisual()?;
        v.SetSize(v2(self.w, TALL))?;
        v.SetBrush(&ui.paint.image(&p.pixels, p.size, (self.w, TALL), ui.scale)?)?;
        v.SetOpacity(0.0)?;
        add(&self.wall, &[&v])?;
        ui.spring(&v, h!("Opacity"), 1.0, FX)
    }
}

/// Timers of the small card number `n` on the page.
pub fn small_timers(window: HWND, n: usize) -> Timers { Timers { window, first: FIRST_TIMER + TIMERS * (n + 1) } }

/// Premultiplied BGRA.
pub struct Wallpaper { pixels: Vec<u8>, size: (u32, u32) }

/// Reads the lower part of the wallpaper in the size of the picture. Takes a moment for large files, so it
/// belongs on another thread.
pub fn wallpaper(w: f32, scale: f32) -> Result<Wallpaper> {
    let size = ((w * scale).ceil() as u32, (TALL * scale).ceil() as u32);
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let mut path = [0u16; 260];
        SystemParametersInfoW(SPI_GETDESKWALLPAPER, path.len() as u32, Some(path.as_mut_ptr().cast()), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0))?;
        let wic: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
        let file = wic.CreateDecoderFromFilename(PCWSTR(path.as_ptr()), None, windows::Win32::Foundation::GENERIC_READ, WICDecodeMetadataCacheOnDemand)?.GetFrame(0)?;
        let (mut fw, mut fh) = (0, 0);
        file.GetSize(&mut fw, &mut fh)?;
        // The largest part with the shape of the picture, from the lower edge.
        let (cw, ch) = if fw as u64 * size.1 as u64 > fh as u64 * size.0 as u64 { ((fh as u64 * size.0 as u64 / size.1 as u64) as u32, fh) } else { (fw, (fw as u64 * size.1 as u64 / size.0 as u64) as u32) };
        let part = wic.CreateBitmapClipper()?;
        part.Initialize(&file, &WICRect { X: ((fw - cw) / 2) as i32, Y: (fh - ch) as i32, Width: cw as i32, Height: ch as i32 })?;
        let small = wic.CreateBitmapScaler()?;
        small.Initialize(&part, size.0, size.1, WICBitmapInterpolationModeFant)?;
        let out = wic.CreateFormatConverter()?;
        out.Initialize(&small, &GUID_WICPixelFormat32bppPBGRA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom)?;
        let mut pixels = vec![0; (size.0 * size.1 * 4) as usize];
        out.CopyPixels(std::ptr::null(), size.0 * 4, &mut pixels)?;
        Ok(Wallpaper { pixels, size })
    }
}
