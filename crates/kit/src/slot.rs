//! Where on a taskbar the cards sit. Plain arithmetic, no Windows calls. What Windows has there always wins.
use crate::place::{COVER_ONLY, EDGE, GAP};
use crate::settings::Side;

/// From the cards to a button of Windows that is no program: Widgets, or what is beside the clock.
const NEAR: f32 = 8.0;
/// Buttons with less room than this between them belong together.
const TOGETHER: f32 = 40.0;

/// What lies on a taskbar besides the Start button, in physical pixels. None: not there, or not known.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Pieces {
    /// Right edge of what is left of the Start button, for example Widgets.
    pub before: Option<i32>,
    /// Right edge of the last program.
    pub icons: Option<i32>,
    /// Left edge of what is beside the clock.
    pub tray: Option<i32>,
}

/// A taskbar in physical pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bar {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
    /// Left edge of the Start button, if known.
    pub start: Option<i32>,
    pub pieces: Pieces,
    pub scale: f32,
}

/// Finds the pieces in the left and right edges of all buttons. `start`: left edge of the Start button, `first`: of the first program,
/// if known.
pub fn pieces(buttons: &[(i32, i32)], start: i32, first: Option<i32>, scale: f32) -> Pieces {
    let mut all = buttons.to_vec();
    all.sort_unstable();
    // The Start button is only known to a few pixels.
    let (before, rest): (Vec<_>, Vec<_>) = all.into_iter().partition(|b| b.1 <= start + (4.0 * scale) as i32);
    let (mut icons, mut tray) = (None, None);
    for (l, r) in rest {
        if icons.is_none_or(|end| l <= end + (TOGETHER * scale) as i32) || first.is_some_and(|f| l <= f) { icons = icons.max(Some(r)); } else { tray = Some(l); break }
    }
    Pieces { before: before.iter().map(|b| b.1).max(), icons, tray }
}

/// The free part of a taskbar the cards may use, in DIP from its left end.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Slot {
    pub from: f32,
    pub to: f32,
    /// On its left there is nothing but the edge of the screen.
    pub open: bool,
    /// The middle of the card comes as close to this as it can.
    toward: f32,
}

impl Slot {
    pub const NONE: Self = Self::left(0.0);
    /// From the left end on, with this much room.
    pub const fn left(room: f32) -> Self { Self { from: 0.0, to: room, open: true, toward: 0.0 } }

    pub fn room(&self) -> f32 { self.to - self.from }

    /// Where a card of this width begins. `tail` is kept free behind it.
    pub fn x(&self, wide: f32, tail: f32) -> f32 { (self.toward - wide / 2.0).min(self.to - tail - wide).max(self.from) }

    /// The place for the wish `side`. None: there is no room for even the smallest card.
    pub fn on(b: &Bar, side: Side) -> Option<Self> {
        let start = b.start.filter(|s| (b.left..=b.right).contains(s) && b.right - b.left > b.bottom - b.top)?;
        let dip = |x: i32| (x - b.left) as f32 / b.scale;
        let toward = match side { Side::Left => 0.0, Side::Middle => dip(b.right) / 2.0, Side::Right => f32::MAX, Side::Auto => 0.0 };
        let left = Self { from: b.pieces.before.map_or(EDGE, |x| dip(x) + NEAR), to: dip(start) - GAP, open: b.pieces.before.is_none(), toward };
        // Icons on the left leave the middle free, which looks better than right behind them.
        let toward = if side == Side::Auto { dip(b.right) / 2.0 } else { toward };
        let right = b.pieces.icons.zip(b.pieces.tray).map(|(icons, tray)| Self { from: dip(icons) + GAP, to: dip(tray) - NEAR, open: false, toward });
        let all = if side == Side::Right { [right, Some(left)] } else { [Some(left), right] };
        all.into_iter().flatten().find(|s| s.room() >= COVER_ONLY)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::place::{Spot, layout, with_sign};
    use crate::settings::{Arrange, Buttons, Music, Sign};

    const SIDES: [Side; 4] = [Side::Auto, Side::Left, Side::Middle, Side::Right];

    /// A taskbar with this many programs of 44 and a tray of 220, at 100%.
    fn bar(w: i32, programs: i32, centred: bool, scale: f32) -> Bar {
        let px = |x: f32| (x * scale) as i32;
        let used = 45.0 + programs as f32 * 44.0;
        let start = if centred { ((w - px(used)) / 2).max(0) } else { px(11.0) };
        Bar { left: 0, top: 0, right: w, bottom: px(48.0), start: Some(start), pieces: Pieces { before: None, icons: Some(start + px(used)), tray: Some(w - px(220.0)) }, scale }
    }

    fn at(b: &Bar, side: Side, wide: f32) -> f32 { Slot::on(b, side).unwrap().x(wide, 46.0) }

    #[test]
    fn automatic_is_left_of_centred_icons_and_in_the_middle_beside_icons_on_the_left() {
        assert_eq!(at(&bar(1920, 7, true, 1.0), Side::Auto, 300.0), EDGE);
        assert_eq!(at(&bar(1920, 7, false, 1.0), Side::Auto, 300.0), 810.0, "the middle of the card is the middle of the taskbar");
        let full = bar(1920, 20, false, 1.0);
        assert_eq!(at(&full, Side::Auto, 300.0), 11.0 + 45.0 + 880.0 + GAP, "the icons have reached the middle");
        assert_eq!(Slot::on(&bar(1920, 36, false, 1.0), Side::Auto), None);
    }

    #[test]
    fn every_wish_is_met_as_well_as_it_can_be() {
        let b = bar(1920, 7, true, 1.0);
        let start = b.start.unwrap() as f32;
        assert_eq!(at(&b, Side::Left, 300.0), EDGE);
        assert_eq!(at(&b, Side::Middle, 300.0), start - GAP - 46.0 - 300.0, "the icons are in the middle, so right beside them");
        assert_eq!(at(&b, Side::Right, 300.0), 1700.0 - NEAR - 46.0 - 300.0);
        let b = bar(1920, 7, false, 1.0);
        assert_eq!(at(&b, Side::Left, 300.0), 11.0 + 45.0 + 308.0 + GAP);
        assert_eq!(at(&b, Side::Right, 300.0), 1700.0 - NEAR - 46.0 - 300.0);
        // Too many programs for the place beside the clock.
        assert_eq!(at(&bar(1920, 31, true, 1.0), Side::Right, 60.0), 1920.0 / 2.0 - (45.0 + 31.0 * 44.0) / 2.0 - 0.5 - GAP - 46.0 - 60.0);
    }

    /// MF-073: the player must never cover taskbar icons.
    #[test]
    fn never_touches_what_windows_has_there() {
        for (scale, w, programs, centred) in [1.0, 1.25, 1.5, 2.0].into_iter().flat_map(|s| [1080, 1920, 3840].into_iter().flat_map(move |w| (0..70).flat_map(move |n| [true, false].map(|c| (s, w, n, c))))) {
            for widgets in [None, Some((160.0 * scale) as i32)].into_iter().take(if centred { 2 } else { 1 }) {
                let mut b = bar(w, programs, centred, scale);
                b.pieces.before = widgets;
                let taken = [(widgets.map_or(-1, |_| 0), widgets.unwrap_or(-1)), (b.start.unwrap(), b.pieces.icons.unwrap()), (b.pieces.tray.unwrap(), w)];
                for (side, how) in SIDES.into_iter().flat_map(|s| [Arrange::Beside, Arrange::Below].map(|h| (s, h))) {
                    let Some(slot) = Slot::on(&b, side) else { continue };
                    let (room, spot) = with_sign(slot.room(), Sign::Beside, &Music { arrange: how, ..Music::default() });
                    let (wide, tail) = (layout(room.min(320.0), 500.0, Buttons::Small, how).width, if spot == Spot::Beside { 46.0 } else { 0.0 });
                    let x = slot.x(wide, tail);
                    let (l, r) = ((x * scale) as i32, ((x + wide + tail) * scale) as i32);
                    assert!(l >= 0 && r <= w && taken.iter().all(|t| r <= t.0 || l >= t.1), "{b:?} {side:?}: {l}..{r}");
                }
            }
        }
    }

    #[test]
    fn unknown_or_vertical_means_no_card() {
        let b = bar(1920, 7, true, 1.0);
        for side in SIDES {
            assert_eq!(Slot::on(&Bar { start: None, ..b }, side), None);
            assert_eq!(Slot::on(&Bar { right: 48, bottom: 1080, start: Some(0), ..b }, side), None);
            assert_eq!(Slot::on(&Bar { start: Some(0), pieces: Pieces::default(), ..b }, side), None, "nobody knows where the icons end");
        }
    }

    #[test]
    fn a_wider_card_never_uncovers_where_a_narrower_one_was() {
        for (side, centred) in SIDES.into_iter().flat_map(|s| [(s, true), (s, false)]) {
            let slot = Slot::on(&bar(1920, 12, centred, 1.0), side).unwrap();
            for w in 100..400 {
                let (a, b) = (slot.x(w as f32, 46.0), slot.x(w as f32 + 1.0, 46.0));
                assert!(b <= a && b + w as f32 + 1.0 >= a + w as f32, "{side:?} {w}");
            }
        }
    }

    /// Read from two real taskbars on 2026-12-30, and with Widgets added.
    #[test]
    fn the_pieces_are_found_among_the_buttons() {
        let main = [(762, 807), (807, 851), (851, 895), (1115, 1159), (895, 1115), (1699, 1731), (1731, 1775), (1779, 1803), (1839, 1904), (1908, 1920)];
        assert_eq!(pieces(&main, 761, Some(806), 1.0), Pieces { before: None, icons: Some(1159), tray: Some(1699) });
        let second = [(-738, -693), (-693, -341), (-73, -8)];
        assert_eq!(pieces(&second, -739, None, 1.0), Pieces { before: None, icons: Some(-341), tray: Some(-73) });
        let widgets: Vec<_> = main.into_iter().chain([(8, 164)]).collect();
        assert_eq!(pieces(&widgets, 761, None, 1.0).before, Some(164));
        // Something wide between Start and the programs that is no button, like a search field.
        assert_eq!(pieces(&[(12, 57), (260, 304), (304, 348), (1699, 1920)], 11, Some(260), 1.0), Pieces { before: None, icons: Some(348), tray: Some(1699) });
        assert_eq!(pieces(&[], 761, None, 1.0), Pieces::default());
    }
}
