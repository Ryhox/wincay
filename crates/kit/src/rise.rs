//! How a card comes forward from behind the front one: it lies there a little smaller and lower, is uncovered while the
//! front card goes up or down, and gets to its place on the way. Only rules for dwm.exe, as text. `p` is how far the
//! front card has been pulled, and `away` how much of its way that is, from 0 to 1.
use crate::shell::HEIGHT;

const HALF: f32 = HEIGHT / 2.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rise {
    /// Its size at first.
    size: f32,
    /// So far it lies too low at first.
    low: f32,
    /// So far it reaches under the front card.
    under: f32,
}

impl Rise {
    /// `wide`: the width of the cards. At first it is narrower by `inset` on each side, and its lower end is `out` below
    /// that of the front card. `under`: so far it can lie under the front card without being seen through it.
    pub fn new(wide: f32, inset: f32, out: f32, under: f32) -> Self {
        let size = (1.0 - 2.0 * inset / wide.max(1.0)).max(0.5);
        Self { size, low: out + HALF * (1.0 - size), under }
    }

    pub fn size(&self) -> String { format!("({:.5} + {:.5} * away)", self.size, 1.0 - self.size) }
    pub fn low(&self) -> String { format!("({:.4} * (1.0 - away))", self.low) }

    /// Which part of it is uncovered: where that begins, and how high it is.
    pub fn hole(&self) -> (String, String) {
        // It is counted in its own size.
        let inside = |y: String| format!("Clamp(({y} - {} - {HALF:.1}) / {} + {HALF:.1}, 0.0, {HEIGHT:.1})", self.low(), self.size());
        let (below, above) = (inside(format!("p.Y + {:.1}", HEIGHT - self.under)), inside(format!("p.Y + {:.1}", self.under)));
        (format!("(p.Y < 0.0 ? {below} : 0.0)"), format!("(p.Y < 0.0 ? {HEIGHT:.1} - {below} : {above})"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn at_first_only_its_lower_end_looks_out() {
        let r = Rise::new(280.0, 7.0, 5.0, 0.0);
        assert!((280.0 * (1.0 - r.size) - 14.0).abs() < 0.001, "narrower on both sides");
        assert!((HALF + HALF * r.size + r.low - HEIGHT - 5.0).abs() < 0.001, "its lower end");
        assert!(Rise::new(0.0, 7.0, 5.0, 0.0).size > 0.0);
    }
}
