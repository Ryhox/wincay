//! Draws text, icons and covers into surfaces that dwm.exe then moves and fades.
//! Uses the software device (WARP): loading the graphics driver would cost about 54 MB.
use journal::{Error, Result};
use crate::backdrop;
use crate::glyph;
use crate::look::{Face, Font};
use crate::settings::Background;
use crate::song::Picture;
use crate::spring::Motion;
use std::cell::RefCell;
use windows::Foundation::Size;
use windows::Graphics::DirectX::{DirectXAlphaMode, DirectXPixelFormat};
use windows::UI::Color;
use windows::UI::Composition::*;
use windows::Win32::Foundation::{HMODULE, POINT};
use windows::Win32::Graphics::Direct2D::{Common::*, *};
use windows::Win32::Graphics::Direct3D::*;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Graphics::Dxgi::{Common::*, IDXGIDevice};
use windows::Win32::System::WinRT::Composition::*;
use windows::core::*;
use windows_numerics::{Matrix3x2, Vector2};

/// Longest text we draw. Everything beyond ends with an ellipsis.
const LONGEST: f32 = 1200.0;

/// Text in one font and colour.
#[derive(Clone, Copy)]
pub struct Span<'a> { pub text: &'a str, pub font: Font, pub color: Color }

/// A line of text that can scroll.
pub struct Line<'a> {
    /// With the place where each one begins. All stand on the same line as the first.
    pub spans: &'a [(f32, Span<'a>)],
    /// Empty space before the text.
    pub lead: f32,
    /// The text is repeated after this distance, so it can scroll round.
    pub again: Option<f32>,
}

/// A soft curve through some points, and what lies below it.
pub struct Curve<'a> { pub points: &'a [(f32, f32)], pub line: Option<Color>, pub below: Option<Color> }

pub struct Painter {
    pub c: Compositor,
    pub motion: Motion,
    gfx: CompositionGraphicsDevice,
    d2: ID2D1Factory1,
    dw: IDWriteFactory,
    /// Made when first needed.
    formats: RefCell<Vec<(Font, IDWriteTextFormat)>>,
}

pub fn d3d_device(kind: D3D_DRIVER_TYPE) -> Result<ID3D11Device> {
    let mut d = None;
    unsafe { D3D11CreateDevice(None, kind, HMODULE::default(), D3D11_CREATE_DEVICE_BGRA_SUPPORT, None, D3D11_SDK_VERSION, Some(&mut d), None, None)?; }
    d.ok_or_else(Error::empty)
}

pub fn d2d(c: Color) -> D2D1_COLOR_F {
    let f = |v: u8| v as f32 / 255.0;
    D2D1_COLOR_F { r: f(c.R), g: f(c.G), b: f(c.B), a: f(c.A) }
}

impl Painter {
    pub fn new() -> Result<Self> {
        unsafe {
            let c = Compositor::new()?;
            let factory: ID2D1Factory1 = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
            let device = factory.CreateDevice(&d3d_device(D3D_DRIVER_TYPE_WARP)?.cast::<IDXGIDevice>()?)?;
            let gfx = c.cast::<ICompositorInterop>()?.CreateGraphicsDevice(&device)?;
            let dw: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
            Ok(Self { motion: Motion::new(c.clone()), c, gfx, d2: factory, dw, formats: RefCell::default() })
        }
    }

    fn format(&self, f: Font) -> Result<IDWriteTextFormat> {
        if let Some((_, known)) = self.formats.borrow().iter().find(|(k, _)| *k == f) { return Ok(known.clone()) }
        let family = match f.face { Face::Display => w!("Segoe UI Variable Display"), Face::Text => w!("Segoe UI Variable Text"), Face::Small => w!("Segoe UI Variable Small"), Face::Icon => w!("Segoe Fluent Icons") };
        let weight = if f.strong { DWRITE_FONT_WEIGHT_SEMI_BOLD } else { DWRITE_FONT_WEIGHT_NORMAL };
        let new = unsafe { self.dw.CreateTextFormat(family, None, weight, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STRETCH_NORMAL, f.size, w!(""))? };
        // Icons keep the font's own line, which centres them exactly.
        if f.face != Face::Icon {
            unsafe {
                new.SetLineSpacing(DWRITE_LINE_SPACING_METHOD_UNIFORM, f.line, f.base())?;
                new.SetTrimming(&DWRITE_TRIMMING { granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER, ..Default::default() }, &self.dw.CreateEllipsisTrimmingSign(&new)?)?;
            }
        }
        self.formats.borrow_mut().push((f, new.clone()));
        Ok(new)
    }

    fn layout(&self, text: &str, font: Font, w: f32, h: f32, wrap: bool) -> Result<IDWriteTextLayout> {
        let t: Vec<u16> = text.encode_utf16().collect();
        unsafe {
            let l = self.dw.CreateTextLayout(&t, &self.format(font)?, w, h)?;
            l.SetWordWrapping(if wrap { DWRITE_WORD_WRAPPING_WRAP } else { DWRITE_WORD_WRAPPING_NO_WRAP })?;
            if font.face == Face::Icon {
                l.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER)?;
                l.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
            }
            Ok(l)
        }
    }

    /// Width of a text on one line.
    pub fn measure(&self, text: &str, font: Font) -> Result<f32> { self.metrics(text, font, LONGEST, false).map(|m| m.width) }

    /// Height of a text that is wrapped at this width.
    pub fn height(&self, text: &str, font: Font, width: f32) -> Result<f32> { self.metrics(text, font, width, true).map(|m| m.height) }

    fn metrics(&self, text: &str, font: Font, w: f32, wrap: bool) -> Result<DWRITE_TEXT_METRICS> {
        let mut m = DWRITE_TEXT_METRICS::default();
        unsafe { self.layout(text, font, w, LONGEST, wrap)?.GetMetrics(&mut m)?; }
        Ok(m)
    }

    /// Text or an icon in a box. Lines are wrapped if the box is higher than one line.
    pub fn text(&self, text: &str, font: Font, color: Color, (w, h): (f32, f32), scale: f32) -> Result<CompositionSurfaceBrush> {
        let layout = self.layout(text, font, w, h, font.face != Face::Icon && h >= font.line * 2.0)?;
        self.surface((w, h), scale, |dc| unsafe {
            let brush = dc.CreateSolidColorBrush(&d2d(color), None)?;
            dc.DrawTextLayout(Vector2 { x: 0.0, y: 0.0 }, &layout, &brush, D2D1_DRAW_TEXT_OPTIONS_CLIP | D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT);
            Ok(())
        })
    }

    /// Text as a picture of its own.
    pub fn label(&self, text: &str, font: Font, color: Color, (w, h): (f32, f32), scale: f32) -> Result<SpriteVisual> {
        let v = self.c.CreateSpriteVisual()?;
        v.SetSize(Vector2 { x: w, y: h })?;
        v.SetBrush(&self.text(text, font, color, (w, h), scale)?)?;
        Ok(v)
    }

    /// One word in the middle of a box, or an icon.
    pub fn word(&self, text: &str, font: Font, color: Color, (w, h): (f32, f32), scale: f32) -> Result<CompositionSurfaceBrush> {
        if let Some(own) = (font.face == Face::Icon).then(|| glyph::lines(text)).flatten() {
            let (by, left, top) = (font.size / glyph::SIDE, (w - font.size) / 2.0, (h - font.size) / 2.0);
            let there: Vec<Vec<_>> = own.iter().map(|l| l.iter().map(|(x, y)| (left + x * by, top + y * by)).collect()).collect();
            return self.strokes(&there, glyph::THICK * by, color, (w, h), scale)
        }
        if font.face == Face::Icon { return self.text(text, font, color, (w, h), scale) }
        let layout = self.layout(text, font, w, font.line, false)?;
        // On whole pixels, like all other text.
        let snap = |v: f32| (v * scale).round() / scale;
        let at = Vector2 { x: snap((w - self.measure(text, font)?) / 2.0), y: snap((h - font.line) / 2.0) };
        self.surface((w, h), scale, |dc| unsafe {
            dc.DrawTextLayout(at, &layout, &dc.CreateSolidColorBrush(&d2d(color), None)?, D2D1_DRAW_TEXT_OPTIONS_NONE);
            Ok(())
        })
    }

    pub fn dot(&self, side: f32, color: Color, scale: f32) -> Result<CompositionSurfaceBrush> {
        let r = side / 2.0;
        self.surface((side, side), scale, |dc| unsafe { dc.FillEllipse(&D2D1_ELLIPSE { point: Vector2 { x: r, y: r }, radiusX: r, radiusY: r }, &dc.CreateSolidColorBrush(&d2d(color), None)?); Ok(()) })
    }

    /// A filled outline from a box of `side`, stretched to a square of `to`.
    pub fn outline(&self, corners: &[(f32, f32)], side: f32, color: Color, to: f32, scale: f32) -> Result<CompositionSurfaceBrush> {
        let all: Vec<_> = corners.iter().map(|(x, y)| (x * to / side, y * to / side)).collect();
        self.outlines(&[all], color, (to, to), scale)
    }

    /// A line through these points, with round ends and corners.
    pub fn strokes(&self, all: &[Vec<(f32, f32)>], thick: f32, color: Color, (w, h): (f32, f32), scale: f32) -> Result<CompositionSurfaceBrush> {
        self.surface((w, h), scale, |dc| unsafe {
            let shape = self.d2.CreatePathGeometry()?;
            let sink = shape.Open()?;
            for line in all {
                let points: Vec<_> = line.iter().map(|&(x, y)| Vector2 { x, y }).collect();
                let Some(first) = points.first() else { continue };
                sink.BeginFigure(*first, D2D1_FIGURE_BEGIN_HOLLOW);
                sink.AddLines(&points);
                sink.EndFigure(D2D1_FIGURE_END_OPEN);
            }
            sink.Close()?;
            let round = self.d2.CreateStrokeStyle(&D2D1_STROKE_STYLE_PROPERTIES1 { startCap: D2D1_CAP_STYLE_ROUND, endCap: D2D1_CAP_STYLE_ROUND, lineJoin: D2D1_LINE_JOIN_ROUND, miterLimit: 1.0, ..Default::default() }, None)?;
            dc.DrawGeometry(&shape, &dc.CreateSolidColorBrush(&d2d(color), None)?, thick, &round);
            Ok(())
        })
    }
    pub fn outlines(&self, all: &[Vec<(f32, f32)>], color: Color, size: (f32, f32), scale: f32) -> Result<CompositionSurfaceBrush> {
        self.surface(size, scale, |dc| unsafe {
            let ink = dc.CreateSolidColorBrush(&d2d(color), None)?;
            for corners in all {
                let points: Vec<_> = corners.iter().map(|&(x, y)| Vector2 { x, y }).collect();
                let (Some(first), shape) = (points.first(), self.d2.CreatePathGeometry()?) else { continue };
                let sink = shape.Open()?;
                sink.BeginFigure(*first, D2D1_FIGURE_BEGIN_FILLED);
                sink.AddLines(&points);
                sink.EndFigure(D2D1_FIGURE_END_CLOSED);
                sink.Close()?;
                dc.FillGeometry(&shape, &ink, None);
            }
            Ok(())
        })
    }

    pub fn curves(&self, all: &[Curve], (w, h): (f32, f32), scale: f32) -> Result<CompositionSurfaceBrush> {
        let at = |(x, y): (f32, f32)| Vector2 { x, y };
        let shape = |points: &[(f32, f32)], filled: bool| -> Result<ID2D1PathGeometry1> {
            let (Some(first), Some(last)) = (points.first(), points.last()) else { return Err(Error::empty()) };
            unsafe {
                let shape = self.d2.CreatePathGeometry()?;
                let sink = shape.Open()?;
                sink.BeginFigure(at(if filled { (first.0, h) } else { *first }), if filled { D2D1_FIGURE_BEGIN_FILLED } else { D2D1_FIGURE_BEGIN_HOLLOW });
                if filled { sink.AddLine(at(*first)); }
                for p in points.windows(2) {
                    // Level at every point, so it never swings beyond them.
                    let middle = (p[0].0 + p[1].0) / 2.0;
                    sink.AddBezier(&D2D1_BEZIER_SEGMENT { point1: at((middle, p[0].1)), point2: at((middle, p[1].1)), point3: at(p[1]) });
                }
                if filled { sink.AddLine(at((last.0, h))); }
                sink.EndFigure(if filled { D2D1_FIGURE_END_CLOSED } else { D2D1_FIGURE_END_OPEN });
                sink.Close()?;
                Ok(shape)
            }
        };
        self.surface((w, h), scale, |dc| unsafe {
            for c in all {
                if let Some(color) = c.below { dc.FillGeometry(&shape(c.points, true)?, &dc.CreateSolidColorBrush(&d2d(color), None)?, None); }
                if let Some(color) = c.line { dc.DrawGeometry(&shape(c.points, false)?, &dc.CreateSolidColorBrush(&d2d(color), None)?, 1.5, None); }
            }
            Ok(())
        })
    }

    pub fn line(&self, line: &Line, (w, h): (f32, f32), scale: f32) -> Result<CompositionSurfaceBrush> {
        let base = line.spans.first().map_or(0.0, |s| s.1.font.base());
        let brush = self.surface((w, h), scale, |dc| unsafe {
            for (at, s) in line.spans {
                // An icon stands in the middle of its own box and of the line.
                let icon = s.font.face == Face::Icon;
                let layout = self.layout(s.text, s.font, if icon { s.font.size } else { LONGEST }, h, false)?;
                let ink = dc.CreateSolidColorBrush(&d2d(s.color), None)?;
                for x in [Some(0.0), line.again].into_iter().flatten() {
                    dc.DrawTextLayout(Vector2 { x: line.lead + at + x, y: if icon { 0.0 } else { base - s.font.base() } }, &layout, &ink, D2D1_DRAW_TEXT_OPTIONS_CLIP | D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT);
                }
            }
            Ok(())
        })?;
        // Pixel for pixel from the left edge, so moving the brush moves the text.
        brush.SetStretch(CompositionStretch::None)?;
        brush.SetHorizontalAlignmentRatio(0.0)?;
        brush.SetVerticalAlignmentRatio(0.0)?;
        brush.SetScale(Vector2 { x: 1.0 / scale, y: 1.0 / scale })?;
        Ok(brush)
    }

    pub fn backdrop(&self, kind: Background, p: &Picture, light: bool, (w, h): (f32, f32), scale: f32) -> Result<CompositionSurfaceBrush> {
        let (pw, ph) = ((w * scale).ceil() as u32, (h * scale).ceil() as u32);
        let px = backdrop::paint(kind, p, light, pw as usize, ph as usize);
        self.surface((w, h), scale, |dc| self.bitmap(dc, &px, (pw, ph), (w, h)))
    }

    fn bitmap(&self, dc: &ID2D1DeviceContext, px: &[u8], (pw, ph): (u32, u32), (w, h): (f32, f32)) -> Result<()> {
        let format = D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED };
        unsafe {
            let bitmap = dc.CreateBitmap(D2D_SIZE_U { width: pw, height: ph }, Some(px.as_ptr().cast()), pw * 4, &D2D1_BITMAP_PROPERTIES1 { pixelFormat: format, dpiX: 96.0, dpiY: 96.0, ..Default::default() })?;
            dc.DrawBitmap(&bitmap, Some(&D2D_RECT_F { left: 0.0, top: 0.0, right: w, bottom: h }), 1.0, D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC, None, None);
        }
        Ok(())
    }

    pub fn picture(&self, p: &Picture, side: f32, scale: f32) -> Result<CompositionSurfaceBrush> { self.image(&p.pixels, (p.side, p.side), (side, side), scale) }

    /// Premultiplied BGRA, stretched to a size in DIP.
    pub fn image(&self, px: &[u8], pixels: (u32, u32), size: (f32, f32), scale: f32) -> Result<CompositionSurfaceBrush> {
        self.surface(size, scale, |dc| self.bitmap(dc, px, pixels, size))
    }

    /// A surface that is drawn once. The painter works in DIP.
    pub fn surface(&self, (w, h): (f32, f32), scale: f32, paint: impl FnOnce(&ID2D1DeviceContext) -> Result<()>) -> Result<CompositionSurfaceBrush> {
        unsafe {
            let size = Size { Width: (w * scale).ceil(), Height: (h * scale).ceil() };
            let s = self.gfx.CreateDrawingSurface(size, DirectXPixelFormat::B8G8R8A8UIntNormalized, DirectXAlphaMode::Premultiplied)?;
            let interop: ICompositionDrawingSurfaceInterop = s.cast()?;
            let mut at = POINT::default();
            let dc: ID2D1DeviceContext = interop.BeginDraw(None, &mut at)?;
            dc.SetTransform(&Matrix3x2 { m11: scale, m12: 0.0, m21: 0.0, m22: scale, m31: at.x as f32, m32: at.y as f32 });
            dc.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            dc.Clear(Some(&D2D1_COLOR_F::default()));
            let painted = paint(&dc);
            interop.EndDraw()?;
            painted?;
            let brush = self.c.CreateSurfaceBrushWithSurface(&s)?;
            brush.SetStretch(CompositionStretch::Fill)?;
            Ok(brush)
        }
    }
}
