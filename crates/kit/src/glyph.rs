//! Icons that Windows' icon font does not have, in the same thin, round line. They are used like a character of it.

/// The screen of a phone, sent somewhere else.
pub const CAST: &str = "\u{10FF00}";

/// The drawings are on a square of this size.
pub const SIDE: f32 = 20.0;
pub const THICK: f32 = 1.1;

/// The lines of an icon, or nothing if the font has it.
pub fn lines(ink: &str) -> Option<Vec<Vec<(f32, f32)>>> {
    if ink != CAST { return None }
    let corner = (4.5, 17.5);
    // The phone is open where the waves are.
    let mut phone = vec![(4.5, 8.0)];
    phone.extend(arc((6.5, 4.5), 2.0, 180.0, 270.0));
    phone.extend(arc((13.5, 4.5), 2.0, 270.0, 360.0));
    phone.extend(arc((13.5, 15.5), 2.0, 0.0, 90.0));
    phone.push((12.5, 17.5));
    Some(vec![phone, arc(corner, 6.5, 270.0, 360.0), arc(corner, 3.5, 270.0, 360.0), arc((4.9, 17.1), 0.45, 0.0, 360.0)])
}

/// Part of a circle, clockwise from the right.
fn arc((x, y): (f32, f32), r: f32, from: f32, to: f32) -> Vec<(f32, f32)> {
    let steps = 16;
    (0..=steps).map(|i| (from + (to - from) * i as f32 / steps as f32).to_radians()).map(|a| (x + r * a.cos(), y + r * a.sin())).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stays_on_its_square() {
        let edge = THICK / 2.0;
        assert!(lines(CAST).unwrap().iter().flatten().all(|&(x, y)| x >= edge && y >= edge && x <= SIDE - edge && y <= SIDE - edge));
        assert_eq!(lines("\u{E8EA}"), None);
    }
}
