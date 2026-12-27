//! Where a card may sit on a taskbar, and on which monitors. Plain arithmetic, no Windows calls.
use crate::settings::{Arrange, Buttons, Covered, Id, Place, Unplugged};

/// Sizes in DIP (pixels at 100% scale).
pub const EDGE: f32 = 8.0;
pub const GAP: f32 = 24.0;
pub const COVER_ONLY: f32 = 40.0;
pub const TEXT_X: f32 = 46.0;
/// Between the text and what follows it.
pub const PAD: f32 = 8.0;
/// On both sides of centred text and buttons: as far from the album as from the end of the card.
const SIDE: f32 = 10.0;
/// Below this, a title would be too short to read.
const MIN_TEXT: f32 = 60.0;

/// A taskbar in physical pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bar {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
    /// Left edge of the Start button, if known.
    pub start: Option<i32>,
    pub scale: f32,
}

/// Free width in DIP for a card at the left end, at most `most`. Taskbar icons always win.
pub fn room(bar: &Bar, most: f32) -> f32 {
    let (w, h) = (bar.right - bar.left, bar.bottom - bar.top);
    let Some(start) = bar.start else { return 0.0 };
    // Side taskbars and left-aligned icons leave no room at the left end.
    if w <= h || start < bar.left || start > bar.right { return 0.0 }
    let free = (start - bar.left) as f32 / bar.scale - EDGE - GAP;
    if free < COVER_ONLY { 0.0 } else { free.min(most) }
}

/// Between the last button and the right edge of the card.
const END: f32 = 4.0;

/// How the music card uses its width.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Layout {
    /// 0 means: no card.
    pub width: f32,
    /// Visible width of the text. Longer text scrolls inside it.
    pub text: f32,
    pub buttons: bool,
}

/// What fits. Taskbar icons win over the card, and the buttons win over the text, which can scroll.
pub fn layout(room: f32, text: f32, buttons: Buttons, arrange: Arrange) -> Layout {
    let (row, text) = (buttons.row(), text.ceil());
    let small = Layout { width: if room < COVER_ONLY { 0.0 } else { COVER_ONLY }, text: 0.0, buttons: false };
    match arrange {
        Arrange::Beside => {
            let space = room - TEXT_X - PAD - row - END;
            if text > 0.0 && space >= MIN_TEXT.min(text) { let text = text.min(space); Layout { width: TEXT_X + text + PAD + row + END, text, buttons: true } }
            else if room >= COVER_ONLY + row + END { Layout { width: COVER_ONLY + row + END, text: 0.0, buttons: true } }
            else { small }
        }
        Arrange::Below => {
            let space = room - TEXT_X - SIDE;
            if space < row { small } else { let text = text.min(space).max(row); Layout { width: TEXT_X + text + SIDE, text, buttons: true } }
        }
    }
}

/// Where the row of buttons begins, in a card of this width.
pub fn buttons_x(width: f32, buttons: Buttons, arrange: Arrange) -> f32 {
    match arrange {
        Arrange::Beside => width - buttons.row() - END,
        // In the middle of the room beside the album, on a whole pixel.
        Arrange::Below => (TEXT_X + (width - SIDE - TEXT_X - buttons.row()).max(0.0) / 2.0).round(),
    }
}

#[derive(Clone, Copy)]
pub struct Screen { pub id: Id, pub covered: bool, pub main: bool }

/// The monitors a feature shows on right now.
pub fn monitors(place: &Place, connected: &[Screen]) -> Vec<Id> {
    let chosen = &place.monitors;
    let mut wanted: Vec<_> = connected.iter().filter(|s| if chosen.is_empty() { s.main } else { chosen.iter().any(|c| c.id == s.id) }).collect();
    if wanted.is_empty() && place.unplugged == Unplugged::Main { wanted.extend(connected.iter().find(|s| s.main)); }
    let free: Vec<_> = wanted.iter().filter(|s| !s.covered).map(|s| s.id).collect();
    if !free.is_empty() || wanted.is_empty() { return free }
    let open = |id: Option<Id>| connected.iter().find(|s| !s.covered && id.is_none_or(|id| id == s.id)).map(|s| s.id);
    match place.covered {
        Covered::Hide => None,
        Covered::Free => open(None),
        Covered::To(id) => open(Some(id)).or_else(|| open(None)),
    }.into_iter().collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::Monitor;

    const MOST: f32 = 320.0;
    const BOTH: [Arrange; 2] = [Arrange::Beside, Arrange::Below];
    const NOWHERE: [u64; 0] = [];

    fn on(chosen: &[u64], covered: &[u64], when: Covered, unplugged: Unplugged) -> Vec<u64> {
        let place = Place { monitors: chosen.iter().map(|&n| Monitor { id: Id(n), name: String::new() }).collect(), covered: when, unplugged };
        let screens: Vec<_> = (1..=3).map(|n| Screen { id: Id(n), covered: covered.contains(&n), main: n == 2 }).collect();
        monitors(&place, &screens).into_iter().map(|i| i.0).collect()
    }

    #[test]
    fn any_combination_of_monitors() {
        assert_eq!(on(&[], &[], Covered::Hide, Unplugged::Hide), [2], "nothing chosen means the main one");
        assert_eq!(on(&[1, 2, 3], &[], Covered::Hide, Unplugged::Hide), [1, 2, 3]);
        assert_eq!(on(&[1, 3], &[], Covered::Hide, Unplugged::Hide), [1, 3]);
    }

    #[test]
    fn full_screen_moves_or_hides() {
        let on = |chosen: &[u64], covered: &[u64], when| on(chosen, covered, when, Unplugged::Hide);
        assert_eq!(on(&[1], &[1], Covered::Hide), NOWHERE);
        assert_eq!(on(&[1], &[1], Covered::Free), [2]);
        assert_eq!(on(&[], &[2], Covered::Free), [1], "also without a choice");
        assert_eq!(on(&[1], &[1], Covered::To(Id(3))), [3]);
        assert_eq!(on(&[1], &[1, 3], Covered::To(Id(3))), [2], "the wished monitor is covered too");
        assert_eq!(on(&[1], &[1, 2, 3], Covered::Free), NOWHERE);
        assert_eq!(on(&[1, 2], &[1], Covered::Free), [2], "it is still visible on 2, so nothing moves");
    }

    #[test]
    fn unplugged_monitor_hides_the_feature_or_uses_the_main_one() {
        assert_eq!(on(&[4], &[], Covered::Free, Unplugged::Hide), NOWHERE);
        assert_eq!(on(&[4], &[], Covered::Free, Unplugged::Main), [2]);
        assert_eq!(on(&[4], &[2], Covered::Free, Unplugged::Main), [1], "the main one is covered");
        assert_eq!(on(&[1, 4], &[], Covered::Free, Unplugged::Main), [1], "one of the chosen ones is still there");
    }

    fn bar(left: i32, w: i32, start: i32, scale: f32) -> Bar {
        Bar { left, top: 0, right: left + w, bottom: (48.0 * scale) as i32, start: Some(start), scale }
    }

    #[test]
    fn my_two_monitors_have_full_room() {
        assert_eq!(room(&bar(0, 1920, 805, 1.0), MOST), MOST);
        assert_eq!(room(&bar(-1080, 1080, -695, 1.0), MOST), MOST);
    }

    /// MF-073: the player must never cover taskbar icons.
    #[test]
    fn never_reaches_the_start_button() {
        for scale in [1.0, 1.25, 1.5, 1.75, 2.0] {
            for w in [1080, 1920, 3840] {
                for icons in 0..60 {
                    let used = ((45 + icons * 44) as f32 * scale) as i32;
                    let start = ((w - used) / 2).max(0);
                    let b = bar(0, w, start, scale);
                    for (text, how) in [0.0, 30.0, 500.0].into_iter().flat_map(|t| BOTH.map(|a| (t, a))) {
                        let card = layout(room(&b, MOST), text, Buttons::Large, how).width;
                        if card > 0.0 { assert!((EDGE + card) * scale <= start as f32, "{b:?} {card}"); }
                    }
                }
            }
        }
    }

    #[test]
    fn unknown_left_aligned_or_vertical_means_no_card() {
        assert_eq!(room(&Bar { start: None, ..bar(0, 1920, 0, 1.0) }, MOST), 0.0);
        assert_eq!(room(&bar(0, 1920, 0, 1.0), MOST), 0.0);
        assert_eq!(room(&Bar { left: 0, top: 0, right: 48, bottom: 1080, start: Some(0), scale: 1.0 }, MOST), 0.0);
    }

    #[test]
    fn short_space_costs_text_first_then_buttons() {
        let l = |room, text| { let l = layout(room, text, Buttons::Small, Arrange::Beside); (l.width, l.text, l.buttons) };
        assert_eq!(l(320.0, 80.0), (222.0, 80.0, true));
        assert_eq!(l(320.0, 900.0), (320.0, 178.0, true));
        assert_eq!(l(202.0, 900.0), (202.0, 60.0, true));
        assert_eq!(l(200.0, 900.0), (128.0, 0.0, true));
        assert_eq!(l(120.0, 900.0), (40.0, 0.0, false));
        assert_eq!(l(30.0, 900.0), (0.0, 0.0, false));
        assert_eq!(l(320.0, 20.0), (162.0, 20.0, true), "a very short title is fine");
    }

    #[test]
    fn with_the_buttons_below_the_text_gets_the_whole_width() {
        let l = |room, text| { let l = layout(room, text, Buttons::Small, Arrange::Below); (l.width, l.text, l.buttons) };
        assert_eq!(l(320.0, 200.0), (256.0, 200.0, true));
        assert_eq!(l(320.0, 900.0), (320.0, 264.0, true));
        assert_eq!(l(320.0, 20.0), (140.0, 84.0, true), "never narrower than the buttons");
        assert_eq!(l(139.0, 20.0), (40.0, 0.0, false));
        assert_eq!(l(30.0, 20.0), (0.0, 0.0, false));
    }
}
