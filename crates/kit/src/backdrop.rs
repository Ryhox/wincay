//! Turns a cover into a calm background that text stays readable on. Plain arithmetic, no Windows calls.
//! Worked out once per song, so it costs nothing while it is shown.
use crate::settings::Background;
use crate::song::Picture;

/// Limits for brightness (WCAG relative luminance). With the text colours in look.rs they keep all text above 4.5:1,
/// also with the hover plate on top.
const DARK: (f32, f32) = (0.012, 0.053);
const LIGHT: (f32, f32) = (0.56, 0.88);
/// Few, large cells: more would show the shapes of the cover as spots that look like a glow.
const COLS: usize = 5;
const ROWS: usize = 2;

type Rgb = [f32; 3];

pub fn linear(v: u8) -> f32 { let v = v as f32 / 255.0; if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) } }
fn encoded(v: f32) -> f32 { if v <= 0.0031308 { v * 12.92 } else { 1.055 * v.powf(1.0 / 2.4) - 0.055 } }
pub fn luminance(c: Rgb) -> f32 { 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2] }

/// Moves a colour into the allowed range. Hue and "brighter than" survive, only the distances shrink.
fn calm(c: Rgb, light: bool) -> Rgb {
    let y = luminance(c);
    if light {
        let to = LIGHT.0 + (LIGHT.1 - LIGHT.0) * y;
        if to < y { c.map(|v| v * to / y) } else { let t = (to - y) / (1.0 - y); c.map(|v| v + (1.0 - v) * t) }
    } else {
        let to = (DARK.1 - DARK.0) * 1.15 * y / (y + 0.15);
        c.map(|v| DARK.0 + v * to / y.max(1e-5))
    }
}

fn pixels(p: &Picture) -> impl Iterator<Item = (usize, usize, [u8; 3])> {
    let side = p.side as usize;
    p.pixels.as_chunks::<4>().0.iter().enumerate().map(move |(i, c)| (i % side, i / side, [c[2], c[1], c[0]]))
}

/// The strongest colour: the hue that most of the colourful pixels share. Averaging everything gives mud.
fn strongest(p: &Picture) -> Rgb {
    let (mut hues, mut all) = ([([0.0; 3], 0.0f32); 12], ([0.0; 3], 0.0f32));
    let add = |to: &mut (Rgb, f32), c: Rgb, w: f32| { for i in 0..3 { to.0[i] += c[i] * w; } to.1 += w; };
    for (_, _, c) in pixels(p) {
        let [r, g, b] = c.map(|v| v as f32 / 255.0);
        let (max, min) = (r.max(g).max(b), r.min(g).min(b));
        let chroma = max - min;
        add(&mut all, c.map(linear), 1.0);
        if chroma > 0.05 {
            let hue = if max == r { (g - b) / chroma + 6.0 } else if max == g { (b - r) / chroma + 2.0 } else { (r - g) / chroma + 4.0 };
            add(&mut hues[(hue * 2.0) as usize % 12], c.map(linear), chroma * chroma);
        }
    }
    let best = hues.into_iter().max_by(|a, b| a.1.total_cmp(&b.1)).unwrap_or(all);
    let (c, w) = if best.1 > all.1 * 0.01 { best } else { all };
    let c = c.map(|v| v / w.max(1e-5));
    // A single surface needs one steady brightness, whatever the cover was.
    let y = luminance(c).max(1e-3);
    c.map(|v| (v * 0.35 / y).min(1.0))
}

/// Premultiplied BGRA for a surface of w x h pixels.
pub fn paint(kind: Background, p: &Picture, light: bool, w: usize, h: usize) -> Vec<u8> {
    let mut grid = [[[0.0f32; 3]; COLS]; ROWS];
    if kind == Background::Cover {
        let side = p.side as usize;
        let mut count = [[0.0f32; COLS]; ROWS];
        for (x, y, c) in pixels(p) {
            let (row, col) = (y * ROWS / side, x * COLS / side);
            for (to, v) in grid[row][col].iter_mut().zip(c) { *to += linear(v); }
            count[row][col] += 1.0;
        }
        for (cell, n) in grid.iter_mut().flatten().zip(count.iter().flatten()) {
            let c = cell.map(|v| v / n.max(1.0));
            let y = luminance(c);
            // Blurring washes colours out; this gives them back.
            *cell = calm(c.map(|v| (y + (v - y) * 1.35).clamp(0.0, 1.0)), light);
        }
    } else {
        grid = [[calm(strongest(p), light); COLS]; ROWS];
    }
    // A quadratic B-spline: perfectly smooth, and never outside the range of the cells.
    let near = |at: usize, of: usize, cells: usize| {
        let u = (at as f32 + 0.5) / of as f32 * cells as f32 - 0.5;
        let (mid, t) = (u.round(), u - u.round());
        [(-1.0, 0.5 * (0.5 - t) * (0.5 - t)), (0.0, 0.75 - t * t), (1.0, 0.5 * (0.5 + t) * (0.5 + t))].map(|(d, w)| ((mid + d).clamp(0.0, cells as f32 - 1.0) as usize, w))
    };
    let columns: Vec<_> = (0..w).map(|x| near(x, w, COLS)).collect();
    let mut out = Vec::with_capacity(w * h * 4);
    for y in 0..h {
        let rows = near(y, h, ROWS);
        for (x, cols) in columns.iter().enumerate() {
            let mut c = [0.0; 3];
            for (r, wr) in rows { for &(k, wk) in cols { for i in 0..3 { c[i] += grid[r][k][i] * wr * wk; } } }
            // Ordered dithering, because dark gradients show steps otherwise.
            const BAYER: [f32; 16] = [0.0, 8.0, 2.0, 10.0, 12.0, 4.0, 14.0, 6.0, 3.0, 11.0, 1.0, 9.0, 15.0, 7.0, 13.0, 5.0];
            let step = (BAYER[y % 4 * 4 + x % 4] + 0.5) / 16.0;
            let [r, g, b] = c.map(|v| (encoded(v) * 255.0 + step) as u8);
            out.extend([b, g, r, 255]);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::look::Look;
    use crate::settings::{Form, Kind, Music, Settings};

    fn cover(f: impl Fn(usize, usize) -> [u8; 3]) -> Picture {
        let pixels = (0..96 * 96).flat_map(|i| { let [r, g, b] = f(i % 96, i / 96); [b, g, r, 255] }).collect();
        Picture { hash: 0, side: 96, pixels }
    }
    fn contrast(a: f32, b: f32) -> f32 { (a.max(b) + 0.05) / (a.min(b) + 0.05) }
    /// Text and plate are plain greys: (level, opacity).
    fn over(c: Rgb, (level, alpha): (u8, f32)) -> Rgb { c.map(|v| { let e = encoded(v); linear(((e + (level as f32 / 255.0 - e) * alpha) * 255.0).round() as u8) }) }

    /// Every text colour of both looks, on the worst covers there are, with the mouse over the card.
    #[test]
    fn text_stays_readable_on_every_cover() {
        let covers = [
            cover(|_, _| [255; 3]), cover(|_, _| [0; 3]), cover(|_, _| [255, 0, 0]), cover(|_, _| [0, 255, 0]), cover(|_, _| [0, 0, 255]),
            cover(|_, _| [255, 255, 0]), cover(|x, y| if (x / 8 + y / 8) % 2 == 0 { [255; 3] } else { [0; 3] }), cover(|x, y| [(x * 2) as u8, (y * 2) as u8, 255 - x as u8]),
        ];
        for light in [false, true] {
            for looks in [Kind::Own, Kind::Windows] {
                for kind in [Background::CoverColor, Background::Cover] {
                    let look = Look::music(&Settings { form: Form { kind: looks, ..Default::default() }, music: Music { background: kind, ..Default::default() }, ..Default::default() }, light);
                    for (n, p) in covers.iter().enumerate() {
                        for px in paint(kind, p, light, 64, 40).as_chunks::<4>().0.iter() {
                            let c = [px[2], px[1], px[0]].map(linear);
                            for plate in [c, over(c, (look.hover.R, look.hover.A as f32 / 255.0))] {
                                for ink in [look.text, look.quiet] {
                                    let text = over(plate, (ink.R, ink.A as f32 / 255.0));
                                    let ratio = contrast(luminance(text), luminance(plate));
                                    assert!(ratio >= 4.5, "cover {n}, {kind:?}, light {light}: {ratio:.2}");
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn one_strong_colour_wins_over_a_grey_rest() {
        let p = cover(|x, y| if x < 40 && y < 40 { [200, 30, 30] } else { [120; 3] });
        let [r, g, b] = strongest(&p);
        assert!(r > 4.0 * g && r > 4.0 * b);
    }

    #[test]
    fn grey_covers_stay_grey() {
        let px = paint(Background::CoverColor, &cover(|x, _| [x as u8; 3]), false, 8, 8);
        assert!(px.as_chunks::<4>().0.iter().all(|c| c[0] == c[1] && c[1] == c[2]));
    }

    #[test]
    fn blurred_cover_keeps_left_and_right_apart() {
        let px = paint(Background::Cover, &cover(|x, _| if x < 48 { [220, 40, 40] } else { [40, 40, 220] }), false, 320, 40);
        let at = |x: usize| (px[(20 * 320 + x) * 4 + 2], px[(20 * 320 + x) * 4]);
        assert!(at(20).0 > 2 * at(20).1 && at(300).1 > 2 * at(300).0);
    }
}
