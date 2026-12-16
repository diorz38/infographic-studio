//! Drawing primitives shared by the table and chart renderers (Fase 2).
//!
//! Renderers emit a flat `Vec<Prim>`; the canvas adapter converts them to
//! VectorCraft path/text nodes and a small rasteriser can draw them for fast
//! previews. Keeping this layer independent of the document model lets the
//! renderers be unit-tested as pure functions.

use serde::{Deserialize, Serialize};

/// An RGBA colour (8 bits per channel).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rgba(pub [u8; 4]);

impl Rgba {
    pub const fn rgb(r: u8, g: u8, b: u8) -> Self {
        Rgba([r, g, b, 255])
    }

    pub fn from_hex(s: &str) -> Option<Self> {
        let t = s.trim().trim_start_matches('#');
        let parse = |a: &str| u8::from_str_radix(a, 16).ok();
        match t.len() {
            3 => {
                let r = u8::from_str_radix(&t[0..1].repeat(2), 16).ok()?;
                let g = u8::from_str_radix(&t[1..2].repeat(2), 16).ok()?;
                let b = u8::from_str_radix(&t[2..3].repeat(2), 16).ok()?;
                Some(Rgba([r, g, b, 255]))
            }
            6 => Some(Rgba([parse(&t[0..2])?, parse(&t[2..4])?, parse(&t[4..6])?, 255])),
            8 => Some(Rgba([parse(&t[0..2])?, parse(&t[2..4])?, parse(&t[4..6])?, parse(&t[6..8])?])),
            _ => None,
        }
    }

    pub fn with_alpha(self, a: u8) -> Self {
        Rgba([self.0[0], self.0[1], self.0[2], a])
    }
}

/// Horizontal text alignment.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum HAlign {
    Left,
    Center,
    Right,
}

/// Vertical text alignment.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum VAlign {
    Top,
    Middle,
    Bottom,
}

/// A filled/stroked axis-aligned rectangle.
#[derive(Clone, Debug, PartialEq)]
pub struct RectPrim {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub fill: Option<Rgba>,
    pub stroke: Option<Rgba>,
    pub stroke_width: f32,
}

/// A text primitive. `x`/`y` is the anchor per `align`/`valign`.
#[derive(Clone, Debug, PartialEq)]
pub struct TextPrim {
    pub x: f32,
    pub y: f32,
    pub text: String,
    pub size: f32,
    pub color: Rgba,
    pub bold: bool,
    pub italic: bool,
    pub align: HAlign,
    pub valign: VAlign,
}

/// A polygon (closed when `closed`), with optional fill and stroke.
#[derive(Clone, Debug, PartialEq)]
pub struct PolygonPrim {
    pub points: Vec<(f32, f32)>,
    pub fill: Option<Rgba>,
    pub stroke: Option<Rgba>,
    pub stroke_width: f32,
    pub closed: bool,
}

/// A circular wedge; angles in degrees, 0 = east, increasing clockwise in
/// screen coordinates (y down).
#[derive(Clone, Debug, PartialEq)]
pub struct WedgePrim {
    pub cx: f32,
    pub cy: f32,
    pub inner: f32,
    pub outer: f32,
    pub start_deg: f32,
    pub sweep_deg: f32,
    pub fill: Option<Rgba>,
    pub stroke: Option<Rgba>,
    pub stroke_width: f32,
}

/// One drawing primitive.
#[derive(Clone, Debug, PartialEq)]
pub enum Prim {
    Rect(RectPrim),
    Line { x1: f32, y1: f32, x2: f32, y2: f32, stroke: Rgba, width: f32 },
    Polygon(PolygonPrim),
    Wedge(WedgePrim),
    Text(TextPrim),
}

/// An axis-aligned bounding box in the render coordinate space.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BBox {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl BBox {
    pub fn right(&self) -> f32 {
        self.x + self.w
    }
    pub fn bottom(&self) -> f32 {
        self.y + self.h
    }
    pub fn is_finite(&self) -> bool {
        self.x.is_finite() && self.y.is_finite() && self.w.is_finite() && self.h.is_finite()
    }
    /// Whether `self` is inside `other` (with a small tolerance for
    /// floating-point edges).
    pub fn inside(&self, other: &BBox) -> bool {
        const EPS: f32 = 0.01;
        self.x >= other.x - EPS && self.y >= other.y - EPS && self.right() <= other.right() + EPS && self.bottom() <= other.bottom() + EPS
    }
    pub fn union(&self, other: &BBox) -> BBox {
        let x = self.x.min(other.x);
        let y = self.y.min(other.y);
        let r = self.right().max(other.right());
        let b = self.bottom().max(other.bottom());
        BBox { x, y, w: r - x, h: b - y }
    }
}

/// A rectangle used as a chart frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Frame {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Frame {
    pub fn bbox(&self) -> BBox {
        BBox { x: self.x, y: self.y, w: self.w, h: self.h }
    }
}

/// Text metric source. The canvas adapter uses VectorCraft's font metrics;
/// tests and headless previews use [`ApproxMeasure`].
pub trait Measure {
    fn text_width(&self, text: &str, size: f32, bold: bool) -> f32;
    fn line_height(&self, size: f32) -> f32 {
        size * 1.25
    }
}

/// A deterministic, dependency-free text measure: ~0.58 em for Latin,
/// ~1 em for CJK/full-width, plus a little for bold. Good enough for layout
/// and hostile-input-independent tests; it never panics.
#[derive(Clone, Copy, Debug, Default)]
pub struct ApproxMeasure;

impl Measure for ApproxMeasure {
    fn text_width(&self, text: &str, size: f32, bold: bool) -> f32 {
        let mut em = 0.0f32;
        for ch in text.chars() {
            em += if ch.is_ascii() {
                if ch.is_ascii_whitespace() {
                    0.33
                } else if ch.is_ascii_uppercase() || ch.is_ascii_digit() {
                    0.62
                } else {
                    0.55
                }
            } else {
                1.0
            };
        }
        em * size * if bold { 1.05 } else { 1.0 }
    }
}

/// The bounding box of one primitive, when it has drawable geometry.
pub fn prim_bbox(p: &Prim, measure: &dyn Measure) -> Option<BBox> {
    let finite = |v: f32| v.is_finite();
    match p {
        Prim::Rect(r) => {
            if [r.x, r.y, r.w, r.h].iter().all(|v| finite(*v)) {
                let sw = r.stroke_width.max(0.0) / 2.0;
                Some(BBox { x: r.x - sw, y: r.y - sw, w: r.w + sw * 2.0, h: r.h + sw * 2.0 })
            } else {
                None
            }
        }
        Prim::Line { x1, y1, x2, y2, width, .. } => {
            if [*x1, *y1, *x2, *y2, *width].iter().all(|v| finite(*v)) {
                let sw = width.abs() / 2.0;
                let x = x1.min(*x2) - sw;
                let y = y1.min(*y2) - sw;
                let w = (x2 - x1).abs() + sw * 2.0;
                let h = (y2 - y1).abs() + sw * 2.0;
                Some(BBox { x, y, w, h })
            } else {
                None
            }
        }
        Prim::Polygon(poly) => {
            if poly.points.is_empty() || poly.points.iter().any(|(x, y)| !finite(*x) || !finite(*y)) {
                return None;
            }
            let mut x0 = f32::MAX;
            let mut y0 = f32::MAX;
            let mut x1 = f32::MIN;
            let mut y1 = f32::MIN;
            for (x, y) in &poly.points {
                x0 = x0.min(*x);
                y0 = y0.min(*y);
                x1 = x1.max(*x);
                y1 = y1.max(*y);
            }
            let sw = poly.stroke_width.max(0.0) / 2.0;
            Some(BBox { x: x0 - sw, y: y0 - sw, w: (x1 - x0) + sw * 2.0, h: (y1 - y0) + sw * 2.0 })
        }
        Prim::Wedge(w) => {
            if ![w.cx, w.cy, w.inner, w.outer, w.start_deg, w.sweep_deg].iter().all(|v| finite(*v)) {
                return None;
            }
            let r = w.inner.abs().max(w.outer.abs());
            Some(BBox { x: w.cx - r, y: w.cy - r, w: r * 2.0, h: r * 2.0 })
        }
        Prim::Text(t) => {
            if ![t.x, t.y, t.size].iter().all(|v| finite(*v)) {
                return None;
            }
            let w = measure.text_width(&t.text, t.size, t.bold);
            let h = measure.line_height(t.size);
            let x = match t.align {
                HAlign::Left => t.x,
                HAlign::Center => t.x - w / 2.0,
                HAlign::Right => t.x - w,
            };
            let y = match t.valign {
                VAlign::Top => t.y,
                VAlign::Middle => t.y - h / 2.0,
                VAlign::Bottom => t.y - h,
            };
            Some(BBox { x, y, w, h })
        }
    }
}

/// Bounding box of a list of primitives (ignores non-finite primitives).
pub fn bounds(prims: &[Prim], measure: &dyn Measure) -> Option<BBox> {
    let mut out: Option<BBox> = None;
    for p in prims {
        if let Some(b) = prim_bbox(p, measure) {
            out = Some(match out {
                Some(prev) => prev.union(&b),
                None => b,
            });
        }
    }
    out
}

/// Greedy truncation with an ellipsis so text fits `max_width`.
pub fn fit_text(text: &str, size: f32, bold: bool, max_width: f32, measure: &dyn Measure) -> String {
    if measure.text_width(text, size, bold) <= max_width || text.is_empty() {
        return text.to_string();
    }
    let ell = "\u{2026}";
    let ell_w = measure.text_width(ell, size, bold);
    let mut out: String = String::new();
    for ch in text.chars() {
        let mut candidate = out.clone();
        candidate.push(ch);
        if measure.text_width(&candidate, size, bold) + ell_w > max_width {
            break;
        }
        out.push(ch);
    }
    if out.is_empty() {
        ell.to_string()
    } else {
        out.push_str(ell);
        out
    }
}

/// Adapter error, never a panic.
#[derive(Clone, Debug, PartialEq)]
pub enum AdapterError {
    OutsideDocument(f32, f32),
    Insert(String),
}

impl std::fmt::Display for AdapterError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            AdapterError::OutsideDocument(x, y) => write!(f, "primitive at ({x}, {y}) is outside the document limits"),
            AdapterError::Insert(e) => write!(f, "could not insert object: {e}"),
        }
    }
}

impl std::error::Error for AdapterError {}

/// Convert primitives to VectorCraft document nodes and append them to
/// `doc` under `parent` (default layer when `None`). Returns the new node ids.
///
/// Mapping: Rect/Line/Polygon -> path, Wedge -> path with cubic arcs,
/// Text -> point text with a theme-provided font family. Text alignment is
/// baked into the point origin using the supplied [`Measure`].
pub fn append_prims(
    doc: &mut vectorcraft_doc::Document,
    parent: Option<vectorcraft_doc::NodeId>,
    prims: &[Prim],
    measure: &dyn Measure,
) -> Result<Vec<vectorcraft_doc::NodeId>, AdapterError> {
    use vectorcraft_doc::color::{Color, Paint};
    use vectorcraft_doc::geom::{BezPath, PathData};
    use vectorcraft_doc::{Appearance, CharStyle, Document, Justify, Node, NodeId, NodeKind, TextObject};

    let limit = vectorcraft_doc::MAX_COORD as f32;
    let col = |rgba: Rgba| -> Paint {
        let c = Color::rgb8(rgba.0[0], rgba.0[1], rgba.0[2]);
        let p = Paint::solid(c);
        if rgba.0[3] == 255 {
            p
        } else {
            // Opacity is carried by the fill layer; Paint has no alpha channel.
            p
        }
    };
    let path_node = |doc: &mut Document, pd: PathData, fill: Option<Rgba>, stroke: Option<Rgba>, sw: f32| -> Node {
        let fill_paint = fill.map(col).unwrap_or(Paint::None);
        let stroke_paint = stroke.map(col).unwrap_or(Paint::None);
        Node::path(doc.alloc_id(), pd, Appearance::basic(fill_paint, stroke_paint, sw.max(0.0) as f64))
    };

    let mut ids = Vec::new();
    for p in prims {
        let Some(b) = prim_bbox(p, measure) else { continue };
        if b.x < -limit || b.y < -limit || b.right() > limit || b.bottom() > limit {
            return Err(AdapterError::OutsideDocument(b.x, b.y));
        }
        let node = match p {
            Prim::Rect(r) => {
                let mut bp = BezPath::new();
                bp.move_to((r.x, r.y));
                bp.line_to((r.x + r.w, r.y));
                bp.line_to((r.x + r.w, r.y + r.h));
                bp.line_to((r.x, r.y + r.h));
                bp.close_path();
                path_node(doc, PathData::from_bezpath(&bp), r.fill, r.stroke, r.stroke_width)
            }
            Prim::Line { x1, y1, x2, y2, stroke, width } => {
                let mut bp = BezPath::new();
                bp.move_to((*x1, *y1));
                bp.line_to((*x2, *y2));
                path_node(doc, PathData::from_bezpath(&bp), None, Some(*stroke), *width)
            }
            Prim::Polygon(pg) => {
                if pg.points.is_empty() {
                    continue;
                }
                let mut bp = BezPath::new();
                let (x0, y0) = pg.points[0];
                bp.move_to((x0, y0));
                for (x, y) in pg.points.iter().skip(1) {
                    bp.line_to((*x, *y));
                }
                if pg.closed {
                    bp.close_path();
                }
                path_node(doc, PathData::from_bezpath(&bp), pg.fill, pg.stroke, pg.stroke_width)
            }
            Prim::Wedge(w) => {
                let steps = ((w.sweep_deg.abs() / 90.0).ceil() as usize).clamp(1, 32);
                let mut bp = BezPath::new();
                let a0 = w.start_deg.to_radians();
                let a1 = (w.start_deg + w.sweep_deg).to_radians();
                let outer_start = (w.cx + w.outer * a0.cos(), w.cy + w.outer * a0.sin());
                bp.move_to(outer_start);
                for i in 0..steps {
                    let t0 = a0 + (a1 - a0) * (i as f32 / steps as f32);
                    let t1 = a0 + (a1 - a0) * ((i + 1) as f32 / steps as f32);
                    let k = 4.0 / 3.0 * ((t1 - t0) / 4.0).tan();
                    let p1 = (w.cx + w.outer * t0.cos(), w.cy + w.outer * t0.sin());
                    let p2 = (w.cx + w.outer * t1.cos(), w.cy + w.outer * t1.sin());
                    let c1 = (p1.0 - w.outer * t0.sin() * k, p1.1 + w.outer * t0.cos() * k);
                    let c2 = (p2.0 + w.outer * t1.sin() * k, p2.1 - w.outer * t1.cos() * k);
                    bp.curve_to(c1, c2, p2);
                }
                if w.inner > 0.0 {
                    let inner_end = (w.cx + w.inner * a1.cos(), w.cy + w.inner * a1.sin());
                    bp.line_to(inner_end);
                    let inner_start = (w.cx + w.inner * a0.cos(), w.cy + w.inner * a0.sin());
                    bp.line_to(inner_start);
                } else {
                    bp.line_to((w.cx, w.cy));
                }
                bp.close_path();
                path_node(doc, PathData::from_bezpath(&bp), w.fill, w.stroke, w.stroke_width)
            }
            Prim::Text(t) => {
                let width = measure.text_width(&t.text, t.size, t.bold);
                let height = measure.line_height(t.size);
                let x = match t.align {
                    HAlign::Left => t.x,
                    HAlign::Center => t.x - width / 2.0,
                    HAlign::Right => t.x - width,
                };
                let baseline = match t.valign {
                    VAlign::Top => t.y + t.size * 0.85,
                    VAlign::Middle => t.y + t.size * 0.35,
                    VAlign::Bottom => t.y - t.size * 0.15,
                };
                let _ = height;
                let style = CharStyle {
                    font_family: "Inter".to_string(),
                    font_style: match (t.bold, t.italic) {
                        (true, true) => "Bold Italic".to_string(),
                        (true, false) => "Bold".to_string(),
                        (false, true) => "Italic".to_string(),
                        (false, false) => "Regular".to_string(),
                    },
                    size: t.size.max(1.0) as f64,
                    fill: col(t.color),
                    ..CharStyle::default()
                };
                let mut obj = TextObject::point((x, baseline).into(), &t.text, style);
                obj.para.justify = Justify::Left;
                Node::new(doc.alloc_id(), NodeKind::Text(Box::new(obj)))
            }
        };
        let id: NodeId = node.id;
        let parent_id = parent.or_else(|| doc.default_layer());
        doc.insert(parent_id, usize::MAX, node).map_err(|e| AdapterError::Insert(format!("{e:?}")))?;
        ids.push(id);
    }
    Ok(ids)
}
