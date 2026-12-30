//! The shape of a drop that comes loose from the right end of a card. The drop itself is a circle as high as the card.
//! Between the two sits a hollow: an arc that touches the rounded corner of the card and the circle, so nothing has a
//! kink. It gets deeper until the waist tears. Plain arithmetic, no Windows calls.
//! x counts from the edge of the card, y from its top.
use crate::shell::HEIGHT;

pub const R: f32 = HEIGHT / 2.0;
/// Where the middle of the drop comes to rest, and where the waist tears.
pub const HOME: f32 = 26.0;
pub const TEAR: f32 = 25.0;
/// So far everything reaches under the card, so that no gap can be seen between the two.
const UNDER: f32 = 1.0;
/// Points on one arc.
const POINTS: usize = 14;

type Point = (f32, f32);

/// The middle of the hollow above the drop, and where it touches the card.
fn hollow(x: f32, r: f32, corner: f32) -> (Point, Point) {
    let h = (R + r).powi(2) - (x - r).powi(2);
    let y = if h > 0.0 { R - h.sqrt() } else { R };
    // The straight part of the edge.
    if y >= corner { return ((r, y), (0.0, y)) }
    let (dx, dy, p, q) = (x + corner, R - corner, corner + r, R + r);
    let d = dx.hypot(dy);
    let l = (d * d + p * p - q * q) / (2.0 * d);
    let k = (p * p - l * l).max(0.0).sqrt();
    let f = (-corner + (l * dx + k * dy) / d, corner + (l * dy - k * dx) / d);
    (f, (-corner + (f.0 + corner) * corner / p, corner + (f.1 - corner) * corner / p))
}

/// The radius of the hollow when the drop is at x.
fn bend(x: f32, corner: f32) -> f32 {
    // Still coming out from under the card: first a small bend, then an almost straight line.
    if x < 0.0 { return (4.0 * R / -x).min(4000.0) }
    let waist = R * (1.0 - (x / TEAR).min(1.0).powi(3));
    let (mut low, mut high) = (0.05f32, 4000.0f32);
    for _ in 0..40 {
        let r = (low * high).sqrt();
        if R - (hollow(x, r, corner).0.1 + r) < waist { low = r } else { high = r }
    }
    high
}

/// Points on an arc around m, the short way from a to b.
fn arc(m: Point, r: f32, a: Point, b: Point) -> impl Iterator<Item = Point> {
    use std::f32::consts::{PI, TAU};
    let at = |p: Point| (p.1 - m.1).atan2(p.0 - m.0);
    let (from, turn) = (at(a), (at(b) - at(a) + PI).rem_euclid(TAU) - PI);
    (0..=POINTS).map(move |i| { let t = from + turn * i as f32 / POINTS as f32; (m.0 + r * t.cos(), m.1 + r * t.sin()) })
}

/// The outline of what lies between the card and the drop when its middle is at x.
pub fn neck(x: f32, corner: f32) -> Vec<Point> {
    let corner = corner.min(R);
    let r = bend(x, corner);
    let (f, a) = hollow(x, r, corner);
    let b = (x + (f.0 - x) * R / (R + r), R + (f.1 - R) * R / (R + r));
    let mut top = vec![(-UNDER, R)];
    if a.1 >= corner { top.push((-UNDER, a.1)); } else {
        let m = (-corner, corner);
        top.extend(arc(m, (corner - UNDER).max(0.0), (0.0, corner), a));
    }
    top.extend(arc(f, r, a, b));
    // A little into the drop, along its edge.
    let end = (b.0.max(0.0) + UNDER).min(x + R - 0.5);
    for i in 1..=4 { let at = b.0 + (end - b.0) * i as f32 / 4.0; top.push((at, R - (R * R - (at - x).powi(2)).max(0.0).sqrt())); }
    let below: Vec<_> = top.iter().skip(1).rev().map(|&(x, y)| (x, HEIGHT - y)).collect();
    top.extend(below);
    top
}

/// Where the waist is thinnest just before it tears, and where the drop begins there.
pub fn torn(corner: f32) -> (f32, f32) {
    let r = bend(TEAR, corner);
    let (f, _) = hollow(TEAR, r, corner);
    (f.0, TEAR + (f.0 - TEAR) * R / (R + r))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn places() -> impl Iterator<Item = f32> { (-38..=50).map(|i| i as f32 / 2.0) }
    const CORNERS: [f32; 4] = [0.0, 4.0, 10.0, 20.0];

    /// Half the thickness at the thinnest place right of the card.
    fn waist(x: f32, corner: f32) -> f32 { neck(x, corner).iter().filter(|p| p.0 > 0.0 && p.1 <= R).map(|p| R - p.1).fold(R, f32::min) }

    #[test]
    fn the_waist_gets_thinner_until_it_tears() {
        for c in CORNERS {
            let all: Vec<_> = (2..=50).map(|i| waist(i as f32 / 2.0, c)).collect();
            assert!(all.windows(2).all(|w| w[1] <= w[0] + 0.3), "{c}: {all:?}");
            assert!(all[0] > 19.0 && *all.last().unwrap() < 0.3, "{c}: {all:?}");
        }
    }

    #[test]
    fn it_stays_between_the_card_and_the_drop() {
        for (x, c) in places().flat_map(|x| CORNERS.map(|c| (x, c))) {
            for (px, py) in neck(x, c) {
                assert!(px.is_finite() && py.is_finite(), "{x} {c}");
                assert!((-0.1..=HEIGHT + 0.1).contains(&py) && px >= -c - 1.1 && px <= x + R + 0.1, "{x} {c}: {px} {py}");
            }
        }
    }

    /// What can be seen of the neck and the drop together, in square pixels.
    fn seen(x: f32, corner: f32) -> f32 {
        let outline = neck(x, corner);
        let edges = || outline.iter().zip(outline.iter().cycle().skip(1));
        let mut n = 0;
        for (px, py) in (-40..100).flat_map(|i| (0..80).map(move |j| (i as f32 / 2.0 + 0.25, j as f32 / 2.0 + 0.25))) {
            let inside = edges().filter(|(a, b)| (a.1 > py) != (b.1 > py) && px < (b.0 - a.0) * (py - a.1) / (b.1 - a.1) + a.0).count() % 2 == 1;
            let drop = px >= 0.0 && (px - x).hypot(py - R) < R;
            let (dx, dy) = ((px + corner).max(0.0), (R - (py - R).abs()).min(corner) - corner);
            let card = px < 0.0 && dx.hypot(dy) < corner.max(0.01);
            if (inside || drop) && !card { n += 1; }
        }
        n as f32 / 4.0
    }

    /// No jump from one picture to the next, only the last bit of the neck goes quickly.
    #[test]
    fn it_grows_steadily() {
        for c in CORNERS {
            let all: Vec<_> = places().map(|x| seen(x, c)).collect();
            assert!(all.windows(2).all(|w| (w[1] - w[0]).abs() < 32.0), "{c}: {all:?}");
        }
    }

    #[test]
    fn it_tears_between_the_card_and_the_drop() {
        for c in CORNERS { let (thin, drop) = torn(c); assert!(thin > 1.0 && thin < drop + 6.0 && drop < TEAR, "{c}: {thin} {drop}"); }
    }
}
