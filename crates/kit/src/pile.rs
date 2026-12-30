//! How several files look together in little room: as a small pile.
use journal::Result;
use crate::downloads::File;
use crate::draw::Painter;
use crate::look::Look;
use crate::parcel::art;
use crate::shell::{MARK, rounded, v2, v3};
use windows::UI::Composition::*;

/// How large each of them is in the pile, and how the two below look out, in degrees and in shares of it.
const LEANS: [(f32, f32, f32); 3] = [(0.0, 0.0, 0.05), (9.0, 0.09, -0.04), (-9.0, -0.09, -0.03)];
const PART: f32 = 0.78;

/// One of them, with round corners if it is a picture.
fn piece(paint: &Painter, f: &File, photos: bool, look: &Look, side: f32, scale: f32) -> Result<ContainerVisual> {
    let v = paint.c.CreateContainerVisual()?;
    v.SetSize(v2(side, side))?;
    if photos && f.photo.is_some() { rounded(&paint.c, &v, (side, side), look.inner_radius * side / MARK)?; }
    v.Children()?.InsertAtTop(&art(paint, f, photos, look, side, scale)?)?;
    Ok(v)
}

/// The newest one, and up to two more that look out from below it.
pub fn fan(paint: &Painter, files: &[File], photos: bool, look: &Look, side: f32, scale: f32) -> Result<ContainerVisual> {
    let all = paint.c.CreateContainerVisual()?;
    all.SetSize(v2(side, side))?;
    match files {
        [one] => all.Children()?.InsertAtTop(&piece(paint, one, photos, look, side, scale)?)?,
        many => for (f, (turn, x, y)) in many.iter().zip(LEANS) {
            let small = side * PART;
            let v = piece(paint, f, photos, look, small, scale)?;
            // Without this the edges of whatever is turned are steps.
            v.SetBorderMode(CompositionBorderMode::Soft)?;
            v.SetCenterPoint(v3(small / 2.0, small / 2.0))?;
            v.SetRotationAngleInDegrees(turn)?;
            v.SetOffset(v3((side - small) / 2.0 + x * side, (side - small) / 2.0 + y * side))?;
            all.Children()?.InsertAtBottom(&v)?;
        },
    }
    Ok(all)
}
