//! Colours, fonts and shapes of a card, worked out from the settings. Plain arithmetic, no Windows calls.
use crate::backdrop::{linear, luminance};
use crate::settings::{Album, Background, Form, Ground, Kind, Rgb, Settings};
use crate::turn::Which;
use windows::UI::Color;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Face { Display, Text, Small, Icon }

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Font {
    pub face: Face,
    pub size: f32,
    /// Height of one line.
    pub line: f32,
    pub strong: bool,
}

impl Font {
    pub const fn new(face: Face, size: f32, line: f32, strong: bool) -> Self { Self { face, size, line, strong } }
    pub const SMALL: Self = Self::new(Face::Small, 12.0, 16.0, false);
    pub const ICON: Self = Self::new(Face::Icon, 16.0, 16.0, false);
    /// From the top of the line to where the letters stand.
    pub fn base(self) -> f32 { (self.line - self.size) / 2.0 + self.size * 0.88 }
}

pub const fn grey(a: u8, v: u8) -> Color { Color { A: a, R: v, G: v, B: v } }
pub const fn solid(Rgb([r, g, b]): Rgb) -> Color { Color { A: 255, R: r, G: g, B: b } }

/// Side of the album cover on the card.
pub const ALBUM: f32 = 32.0;

/// Opacity of the plate under the mouse on a colour the user picked.
const HOVER: u8 = 20;
/// Strongest opacity of a colour behind text.
const WASH: u8 = 120;

/// A colour seen through another one.
fn over(under: [u8; 3], top: Color) -> [u8; 3] {
    let a = top.A as f32 / 255.0;
    [0, 1, 2].map(|i| (under[i] as f32 * (1.0 - a) + [top.R, top.G, top.B][i] as f32 * a).round() as u8)
}

fn contrast(a: f32, b: f32) -> f32 { (a.max(b) + 0.05) / (a.min(b) + 0.05) }

/// Makes a colour darker or lighter in small steps until it is good. The hue stays.
fn shift(Rgb(c): Rgb, darker: bool, good: impl Fn(f32) -> bool) -> Color {
    let end = if darker { 0.0 } else { 255.0 };
    let at = |t: f32| c.map(|v| (v as f32 + (end - v as f32) * t).round() as u8);
    solid(Rgb((0..=50).map(|i| at(i as f32 / 50.0)).find(|c| good(luminance(c.map(linear)))).unwrap_or(at(1.0))))
}

/// What a card lies on.
fn ground(w: Which, s: &Settings) -> (Ground, Rgb) {
    match w {
        Which::Music => (Ground::Grey, s.music.color),
        Which::Claude => (s.claude.ground, s.claude.back),
        Which::Timer => (s.timer.ground, s.timer.back),
        Which::Downloads => (s.downloads.ground, s.downloads.back),
        Which::Phone => (s.phone.ground, s.phone.back),
    }
}

/// Everything that differs between two cards, as data.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Look {
    pub light: bool,
    pub background: Background,
    /// What `Background::Own` stands for.
    pub color: Rgb,
    pub radius: f32,
    /// For what lies inside the card, 4 away from its edge.
    pub inner_radius: f32,
    /// Corners of the album cover.
    pub album: f32,
    pub title: Font,
    pub text: Color,
    pub quiet: Color,
    pub hover: Color,
    /// Stands in for a missing cover.
    pub tile: Color,
}

impl Look {
    pub fn music(s: &Settings, light: bool) -> Self {
        let plain = Self::plain(&s.form, light);
        let album = match s.music.album { Album::Card => plain.inner_radius, Album::Own => s.music.cover };
        let base = Self { background: s.music.background, color: s.music.color, album, ..plain };
        match s.music.background {
            Background::None => base,
            // On a coloured background the second line needs a little more contrast.
            Background::Cover | Background::CoverColor if s.form.kind == Kind::Own => Self { quiet: if light { grey(255, 0x40) } else { grey(255, 0xC4) }, ..base },
            Background::Cover | Background::CoverColor => base,
            Background::Own => base.on(s.music.color.0),
        }
    }

    pub fn claude(s: &Settings, light: bool) -> Self { Self::lying_on(&s.form, s.claude.ground, s.claude.back, light) }
    pub fn timer(s: &Settings, light: bool) -> Self { Self::lying_on(&s.form, s.timer.ground, s.timer.back, light) }

    pub fn downloads(s: &Settings, light: bool) -> Self { Self::lying_on(&s.form, s.downloads.ground, s.downloads.back, light) }
    pub fn phone(s: &Settings, light: bool) -> Self { Self::lying_on(&s.form, s.phone.ground, s.phone.back, light) }

    pub fn of(w: Which, s: &Settings, light: bool) -> Self { match w { Which::Music => Self::music(s, light), Which::Claude => Self::claude(s, light), Which::Timer => Self::timer(s, light), Which::Downloads => Self::downloads(s, light), Which::Phone => Self::phone(s, light) } }

    fn lying_on(form: &Form, ground: Ground, own: Rgb, light: bool) -> Self {
        let base = Self::plain(form, light);
        let color = match ground { Ground::None => return base, Ground::Grey if light => Rgb([0xFA, 0xF9, 0xF5]), Ground::Grey => Rgb([0x30, 0x30, 0x2E]), Ground::Own => own };
        Self { background: Background::Own, color, ..base }.on(color.0)
    }

    /// The round piece beside the card that stands for `w`. It has the colour of that card, and always one.
    pub fn sign(w: Which, s: &Settings, light: bool) -> Self {
        let (ground, own) = ground(w, s);
        Self::lying_on(&s.form, if ground == Ground::None { Ground::Grey } else { ground }, own, light)
    }

    /// The window above this card.
    pub fn above(w: Which, s: &Settings, light: bool) -> Self { let (ground, own) = ground(w, s); Self::panel(&s.form, ground, own, light) }

    /// The window above a card. It lies over other windows, so it always has a colour.
    pub fn panel(form: &Form, ground: Ground, own: Rgb, light: bool) -> Self {
        let l = Self::lying_on(form, if ground == Ground::None { Ground::Grey } else { ground }, own, light);
        Self { radius: if form.kind == Kind::Windows { 8.0 } else { l.radius.min(16.0) }, ..l }
    }

    /// The small player above the music card, with the same background as the card.
    pub fn deck(s: &Settings, light: bool) -> Self {
        let (m, card) = (&s.music, Self::music(s, light));
        let panel = Self::panel(&s.form, if m.background == Background::Own { Ground::Own } else { Ground::Grey }, m.color, light);
        // The cover fits the corners of this window, not those of the card.
        let album = panel.inner_radius.min(8.0);
        if matches!(m.background, Background::Cover | Background::CoverColor) { Self { background: m.background, text: card.text, quiet: card.quiet, album, ..panel } } else { Self { album, ..panel } }
    }

    /// Straight on the taskbar.
    pub fn plain(form: &Form, light: bool) -> Self {
        let ink = |dark: Color, bright: Color| if light { dark } else { bright };
        let both = Self {
            light, background: Background::None, color: Rgb([0; 3]), radius: form.roundness, inner_radius: (form.roundness - 4.0).max(0.0), album: 0.0, title: Font::new(Face::Text, 14.0, 18.0, true),
            text: ink(grey(255, 0x1A), grey(255, 0xF0)), quiet: ink(grey(255, 0x50), grey(255, 0xB0)), hover: ink(grey(16, 0), grey(20, 255)), tile: ink(grey(255, 0xCF), grey(255, 0x3D)),
        };
        match form.kind {
            Kind::Own => both,
            // Windows 11's own values (WinUI theme resources).
            Kind::Windows => Self {
                radius: 4.0, inner_radius: 4.0, title: Font::new(Face::Small, 12.0, 18.0, false),
                text: ink(grey(0xE4, 0), grey(255, 255)), quiet: ink(grey(0x9E, 0), grey(0xC5, 255)), hover: ink(grey(0x09, 0), grey(0x0F, 255)), ..both
            },
        }
    }

    /// Ink and paper of a field to type in. Both are opaque, because Windows draws it.
    pub fn field(&self) -> (Color, Color) {
        let paper = over(self.ground(), Color { A: 24, ..self.text });
        (solid(Rgb(over(paper, self.text))), solid(Rgb(paper)))
    }

    /// What lies under everything. Without a background that is the taskbar, whose colour we can only assume.
    fn ground(&self) -> [u8; 3] { match self.background { Background::Own => self.color.0, _ if self.light => [0xEE; 3], _ => [0x20; 3] } }

    /// For words on a plate in the colour of the text.
    pub fn under_ink(&self) -> Color { let [r, g, b] = self.ground(); Color { A: 255, R: r, G: g, B: b } }

    /// Any colour, moved just far enough to be seen as a line on this card (3:1), or to be read as text (4.5:1).
    pub fn line(&self, c: Rgb) -> Color { self.seen(c, 3.0) }
    pub fn ink(&self, c: Rgb) -> Color { self.seen(c, 4.6) }

    /// A colour for an area that lies behind the text: as strong as the text allows, with and without the mouse on the card.
    pub fn wash(&self, c: Rgb) -> Color {
        let at = |a: u8| Color { A: a, ..solid(c) };
        let readable = |a: &u8| {
            let area = over(self.ground(), at(*a));
            [area, over(area, self.hover)].iter().all(|u| [self.text, self.quiet].iter().all(|ink| contrast(luminance(over(*u, *ink).map(linear)), luminance(u.map(linear))) >= 4.5))
        };
        at((0..=WASH).rev().step_by(4).find(readable).unwrap_or(0))
    }

    fn seen(&self, c: Rgb, enough: f32) -> Color {
        let g = luminance(self.ground().map(linear));
        shift(c, g > 0.179, |y| contrast(g, y) >= enough)
    }

    /// Text that stays readable on any colour: black or white, softened only as far as the colour allows.
    fn on(self, c: [u8; 3]) -> Self {
        let y = luminance(c.map(linear));
        // Both give the same contrast at 0.179.
        let dark = y > 0.179;
        // The plate under the mouse moves away from the text where the text needs it.
        let plate = if dark { if y > 0.4 { 0 } else { 255 } } else if y < 0.1 { 255 } else { 0 };
        let under = [y, luminance(over(c, grey(HOVER, plate)).map(linear))];
        let soft = |v: u8| if dark { v } else { 255 - v };
        let readable = |v: u8| { let t = luminance([linear(v); 3]); under.iter().all(|y| contrast(t, *y) >= 4.6) };
        // From soft to hard, the first that is readable with and without the plate.
        let pick = |from: u8| (0..=from).rev().step_by(4).map(soft).find(|&v| readable(v)).unwrap_or(soft(0));
        Self { text: grey(255, pick(0x1A)), quiet: grey(255, pick(0x44)), hover: grey(HOVER, plate), tile: grey(40, soft(0)), ..self }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::Claude;

    fn every_colour() -> impl Iterator<Item = [u8; 3]> {
        let steps = || (0..=255u8).step_by(15);
        steps().flat_map(move |r| steps().flat_map(move |g| steps().map(move |b| [r, g, b])))
    }
    fn lum(c: Color) -> f32 { luminance([c.R, c.G, c.B].map(linear)) }

    /// Text on every colour, also with the mouse on the card, reaches 4.5:1.
    #[test]
    fn readable_on_every_colour() {
        for c in every_colour() {
            let mut s = Settings::default();
            (s.music.background, s.music.color) = (Background::Own, Rgb(c));
            let l = Look::music(&s, false);
            for back in [c, over(c, l.hover)] {
                for ink in [l.text, l.quiet] {
                    let k = contrast(lum(ink), luminance(back.map(linear)));
                    assert!(k >= 4.5, "{k:.2} for {:02X} on {back:?}", ink.R);
                }
            }
        }
    }

    /// The timer card that runs empty: its text can be read on the full part and on the empty one.
    #[test]
    fn readable_on_every_filling() {
        for c in every_colour() {
            for (light, kind) in [(false, Kind::Own), (true, Kind::Own), (false, Kind::Windows), (true, Kind::Windows)] {
                let mut s = Settings::default();
                s.form.kind = kind;
                let l = Look::timer(&s, light);
                let area = over(l.ground(), l.wash(Rgb(c)));
                for ink in [l.text, l.quiet] { assert!(contrast(luminance(over(area, ink).map(linear)), luminance(area.map(linear))) >= 4.5, "{c:?} {light} {kind:?}"); }
            }
        }
    }

    /// The plan usage of the Claude card, in every colour, on every kind of ground, light and dark.
    #[test]
    fn meters_can_be_seen_and_read() {
        for c in every_colour() {
            for (light, ground, back) in [(false, Ground::Grey, [0; 3]), (true, Ground::Grey, [0; 3]), (false, Ground::None, [0; 3]), (true, Ground::None, [0; 3]), (false, Ground::Own, [0x6B, 0x4E, 0x2E]), (true, Ground::Own, [0xE4, 0xD8, 0xC0])] {
                let l = Look::claude(&Settings { claude: Claude { ground, back: Rgb(back), ..Default::default() }, ..Default::default() }, light);
                let ground_light = luminance(l.ground().map(linear));
                assert!(contrast(lum(l.line(Rgb(c))), ground_light) >= 3.0, "{c:?} {ground:?}");
                assert!(contrast(lum(l.ink(Rgb(c))), ground_light) >= 4.5, "{c:?} {ground:?}");
            }
        }
    }
}
