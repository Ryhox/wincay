//! A QR code in round shapes. Always dark on white, because many cameras do not read it the other way round.
use journal::Result;
use crate::draw::Painter;
use crate::shell::v2;
use qrcodegen::{QrCode, QrCodeEcc};
use windows::UI::Composition::SpriteVisual;

/// So many empty squares have to be around it, and those are part of the picture.
const QUIET: i32 = 3;

/// How round the free ends of the small squares are, and the three large marks in the corners from outside to inside, in squares.
const ROUND: f32 = 0.5;
const MARK: f32 = 7.0;
const RINGS: [(f32, f32); 3] = [(3.5, 1.2), (2.5, 0.6), (1.5, 0.5)];

/// How much of a pixel is dark, at this place in the code, counted in squares. `soft`: how large a pixel is.
fn dark(code: &QrCode, (x, y): (f32, f32), soft: f32) -> f32 {
    let all = code.size() as f32;
    let share = |outside: f32| (0.5 - outside / soft).clamp(0.0, 1.0);
    // The three marks are drawn as a whole.
    let middle = |v: f32| if v < MARK { MARK / 2.0 } else { all - MARK / 2.0 };
    if (x < MARK || x >= all - MARK) && (y < MARK || y >= all - MARK) && !(x >= MARK && y >= MARK) {
        let ring = |(half, round): (f32, f32)| {
            let (p, q) = ((x - middle(x)).abs() - half + round, (y - middle(y)).abs() - half + round);
            share(p.max(q).min(0.0) + p.max(0.0).hypot(q.max(0.0)) - round)
        };
        let [outer, hole, core] = RINGS.map(ring);
        return outer - hole + core
    }
    let (i, j) = (x.floor() as i32, y.floor() as i32);
    if !code.get_module(i, j) { return 0.0 }
    // From the middle of its square. A corner is only round where nothing touches it.
    let (dx, dy) = (x - i as f32 - 0.5, y - j as f32 - 0.5);
    let (a, b) = (if dx < 0.0 { -1 } else { 1 }, if dy < 0.0 { -1 } else { 1 });
    if code.get_module(i + a, j) || code.get_module(i, j + b) { return 1.0 }
    let near = 0.5 - ROUND;
    share((dx.abs() - near).max(0.0).hypot((dy.abs() - near).max(0.0)) - ROUND)
}

/// The pixels of a square picture with this many on each side. All squares of the code are equally large.
fn pixels(text: &str, side: usize) -> Option<Vec<u8>> {
    let code = QrCode::encode_text(text, QrCodeEcc::Medium).ok()?;
    let all = code.size() + 2 * QUIET;
    let one = side as i32 / all;
    if one == 0 { return None }
    let first = (side as i32 - one * code.size()) / 2;
    let mut out = vec![255; side * side * 4];
    let at = |v: usize| (v as i32 - first) as f32 + 0.5;
    let end = (one * code.size()) as f32;
    for (i, p) in out.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let (x, y) = (at(i % side), at(i / side));
        if x < 0.0 || y < 0.0 || x > end || y > end { continue }
        let d = dark(&code, (x / one as f32, y / one as f32), 1.0 / one as f32);
        p[..3].fill((255.0 - d * (255 - 0x16) as f32).round() as u8);
    }
    Some(out)
}

pub fn draw(paint: &Painter, text: &str, side: f32, scale: f32) -> Result<SpriteVisual> {
    let n = (side * scale).round() as usize;
    let v = paint.c.CreateSpriteVisual()?;
    v.SetSize(v2(side, side))?;
    let px = pixels(text, n).ok_or(journal::Error::new("The address does not fit into a code"))?;
    v.SetBrush(&paint.image(&px, (n as u32, n as u32), (side, side), scale)?)?;
    Ok(v)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The longest address there is.
    const LONG: &str = "https://wincay.ryhox.dev/transfer#ABCDEFGHIJKLMNOPQRSTUV@192.168.100.200:47330.ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopq";

    #[test]
    fn is_large_enough_for_a_camera() {
        let side = crate::mailbox::SIDE as usize;
        let px = pixels(LONG, side).unwrap();
        let dark = |x: usize, y: usize| px[(y * side + x) * 4] < 128;
        let code = QrCode::encode_text(LONG, QrCodeEcc::Medium).unwrap();
        let (n, one) = (code.size() as usize, side / (code.size() + 2 * QUIET) as usize);
        assert!(one >= 5, "one square has {one} pixels");
        // Cameras look at the middle of every square.
        let first = (side - one * n) / 2;
        for (x, y) in (0..n * n).map(|i| (i % n, i / n)) { assert_eq!(dark(first + x * one + one / 2, first + y * one + one / 2), code.get_module(x as i32, y as i32), "{x}, {y}"); }
        assert_eq!(pixels(LONG, 20), None);
    }
}
