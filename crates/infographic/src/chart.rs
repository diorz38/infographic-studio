//! Chart object model and renderer (Fase 2).
//!
//! The chart data model is built from a resolved [`PivotTable`], never from a
//! workbook. Every supported kind renders to a `Vec<Prim>` inside the given
//! frame, so the canvas adapter, preview rasteriser and tests all share one
//! drawing path. Caps are raised from spreadsheet limits and documented below.

use serde::{Deserialize, Serialize};

use crate::data::{SourceId, format_number};
use crate::pivot::{PivotQuery, PivotTable, ValueField};
use crate::prim::{BBox, Frame, HAlign, Measure, PolygonPrim, Prim, RectPrim, Rgba, TextPrim, VAlign, WedgePrim, fit_text};
use crate::style::{ChartStyle, LegendPosition};

/// Renderer caps, documented for infographic use (spreadsheet defaults are
/// much smaller; a chart object may draw a denser report than a cell chart).
pub const MAX_CATS: usize = 5_000;
pub const MAX_SERIES: usize = 64;
pub const MAX_LABELS: usize = 200;
pub const MAX_WEDGES: usize = 720;
pub const MAX_LINE_PTS: usize = 10_000;
pub const MAX_MARKERS: usize = 5_000;

/// Chart kinds supported by the chart object.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ChartKind {
    Bar,
    Column,
    Line,
    Area,
    Pie,
    Doughnut,
    Histogram,
    Pareto,
    Waterfall,
    Funnel,
    Treemap,
    Radar,
    BoxWhisker,
    Stock,
    Trendline,
    Sparkline,
    TableChart,
}

impl ChartKind {
    pub const ALL: [ChartKind; 17] = [
        ChartKind::Bar,
        ChartKind::Column,
        ChartKind::Line,
        ChartKind::Area,
        ChartKind::Pie,
        ChartKind::Doughnut,
        ChartKind::Histogram,
        ChartKind::Pareto,
        ChartKind::Waterfall,
        ChartKind::Funnel,
        ChartKind::Treemap,
        ChartKind::Radar,
        ChartKind::BoxWhisker,
        ChartKind::Stock,
        ChartKind::Trendline,
        ChartKind::Sparkline,
        ChartKind::TableChart,
    ];

    pub fn id(self) -> &'static str {
        match self {
            ChartKind::Bar => "bar",
            ChartKind::Column => "column",
            ChartKind::Line => "line",
            ChartKind::Area => "area",
            ChartKind::Pie => "pie",
            ChartKind::Doughnut => "doughnut",
            ChartKind::Histogram => "histogram",
            ChartKind::Pareto => "pareto",
            ChartKind::Waterfall => "waterfall",
            ChartKind::Funnel => "funnel",
            ChartKind::Treemap => "treemap",
            ChartKind::Radar => "radar",
            ChartKind::BoxWhisker => "box-whisker",
            ChartKind::Stock => "stock",
            ChartKind::Trendline => "trendline",
            ChartKind::Sparkline => "sparkline",
            ChartKind::TableChart => "table-chart",
        }
    }

    pub fn from_id(s: &str) -> Option<ChartKind> {
        ChartKind::ALL.into_iter().find(|k| k.id() == s)
    }
}

/// One chart series: display name plus one optional value per category.
#[derive(Clone, Debug, PartialEq)]
pub struct ChartSeries {
    pub name: String,
    pub values: Vec<Option<f64>>,
}

/// Display-ready chart content derived from a pivot result.
#[derive(Clone, Debug, PartialEq)]
pub struct ChartData {
    pub categories: Vec<String>,
    pub series: Vec<ChartSeries>,
    pub notes: Vec<String>,
}

fn val_label(v: &ValueField) -> String {
    format!("{} ({})", v.col, v.agg.label())
}

/// Build chart data from a resolved pivot. Row keys become categories; column
/// keys x values become series; with no column keys each value field is one
/// series. Caps truncate with a note.
pub fn chart_from_pivot(query: &PivotQuery, table: &PivotTable) -> ChartData {
    let mut notes = Vec::new();
    let mut categories: Vec<String> = table
        .row_keys
        .iter()
        .map(|k| {
            let s = k.iter().filter(|s| !s.is_empty()).cloned().collect::<Vec<_>>().join(" / ");
            if s.is_empty() { "\u{2013}".to_string() } else { s }
        })
        .collect();
    if categories.len() > MAX_CATS {
        notes.push(format!("category cap {MAX_CATS} applied ({} dropped)", categories.len() - MAX_CATS));
        categories.truncate(MAX_CATS);
    }
    let n_cat = categories.len();
    let n_cols = table.col_keys.len();
    let mut series = Vec::new();
    if n_cols == 0 {
        for (vi, vf) in query.values.iter().enumerate() {
            if series.len() >= MAX_SERIES {
                notes.push(format!("series cap {MAX_SERIES} applied"));
                break;
            }
            let mut values = Vec::with_capacity(n_cat);
            for ri in 0..n_cat {
                let v = table.cells.get(vi).and_then(|g| g.get(ri)).and_then(|r| r.first()).copied().flatten();
                values.push(v.filter(|x| x.is_finite()));
            }
            series.push(ChartSeries { name: val_label(vf), values });
        }
    } else {
        let multi = query.values.len() > 1;
        let col_names: Vec<String> = table
            .col_keys
            .iter()
            .map(|k| {
                let s = k.iter().filter(|s| !s.is_empty()).cloned().collect::<Vec<_>>().join(" / ");
                if s.is_empty() { "\u{2013}".to_string() } else { s }
            })
            .collect();
        'outer: for (ci, ck) in col_names.iter().enumerate() {
            for (vi, vf) in query.values.iter().enumerate() {
                if series.len() >= MAX_SERIES {
                    notes.push(format!("series cap {MAX_SERIES} applied"));
                    break 'outer;
                }
                let mut values = Vec::with_capacity(n_cat);
                for ri in 0..n_cat {
                    let v = table.cells.get(vi).and_then(|g| g.get(ri)).and_then(|r| r.get(ci)).copied().flatten();
                    values.push(v.filter(|x| x.is_finite()));
                }
                let name = if multi { format!("{ck} \u{2014} {}", val_label(vf)) } else { ck.clone() };
                series.push(ChartSeries { name, values });
            }
        }
    }
    ChartData { categories, series, notes }
}

// ---------------------------------------------------------------------------
// Drawing helpers
// ---------------------------------------------------------------------------

fn parse_color(s: &str, fallback: Rgba) -> Rgba {
    Rgba::from_hex(s).unwrap_or(fallback)
}

fn rect(x: f32, y: f32, w: f32, h: f32, fill: Option<Rgba>, stroke: Option<Rgba>, sw: f32) -> Prim {
    Prim::Rect(RectPrim { x, y, w: w.max(0.0), h: h.max(0.0), fill, stroke, stroke_width: sw })
}

fn line(x1: f32, y1: f32, x2: f32, y2: f32, stroke: Rgba, width: f32) -> Prim {
    Prim::Line { x1, y1, x2, y2, stroke, width }
}

fn poly(points: Vec<(f32, f32)>, fill: Option<Rgba>, stroke: Option<Rgba>, sw: f32, closed: bool) -> Prim {
    Prim::Polygon(PolygonPrim { points, fill, stroke, stroke_width: sw, closed })
}

fn inside_or_placeholder(prims: Vec<Prim>, style: &ChartStyle, frame: Frame, measure: &dyn Measure) -> Vec<Prim> {
    if ensure_inside(&prims, frame, measure) {
        prims
    } else {
        let mut p = Vec::new();
        placeholder(&mut p, style, frame);
        p
    }
}

fn text_at(x: f32, y: f32, s: impl Into<String>, size: f32, color: Rgba, bold: bool, align: (HAlign, VAlign)) -> Prim {
    let (align, valign) = align;
    Prim::Text(TextPrim { x, y, text: s.into(), size: size.clamp(4.0, 200.0), color, bold, italic: false, align, valign })
}

fn axis_color(style: &ChartStyle) -> Rgba {
    parse_color(&style.axis.color, Rgba::rgb(107, 114, 128))
}

fn grid_color(style: &ChartStyle) -> Rgba {
    parse_color(&style.grid.color, Rgba::rgb(229, 231, 235))
}

fn label_color(style: &ChartStyle) -> Rgba {
    parse_color(&style.label.color, Rgba::rgb(55, 65, 81))
}

fn series_color(style: &ChartStyle, i: usize) -> Rgba {
    style.color(i)
}

fn finite_values(data: &ChartData) -> Vec<f64> {
    data.series.iter().flat_map(|s| s.values.iter().filter_map(|v| *v)).collect()
}

fn range_of(values: &[f64], include_zero: bool) -> (f64, f64) {
    let mut lo = values.iter().copied().filter(|v| v.is_finite()).fold(f64::INFINITY, f64::min);
    let mut hi = values.iter().copied().filter(|v| v.is_finite()).fold(f64::NEG_INFINITY, f64::max);
    if !lo.is_finite() || !hi.is_finite() {
        return (0.0, 1.0);
    }
    if include_zero {
        lo = lo.min(0.0);
        hi = hi.max(0.0);
    }
    if (hi - lo).abs() < 1e-12 {
        let pad = if hi.abs() > 1.0 { hi.abs() * 0.1 } else { 1.0 };
        lo -= pad;
        hi += pad;
    } else {
        let pad = (hi - lo) * 0.05;
        lo -= pad;
        hi += pad;
        if include_zero {
            // Keep zero inside the padded range for bar baselines.
            lo = lo.min(0.0);
            hi = hi.max(0.0);
        }
    }
    (lo, hi)
}

fn map_y(v: f64, lo: f64, hi: f64, plot: Frame) -> f32 {
    let t = if (hi - lo).abs() < 1e-12 { 0.5 } else { (v - lo) / (hi - lo) };
    let t = t.clamp(0.0, 1.0) as f32;
    plot.y + plot.h * (1.0 - t)
}

fn map_x(v: f64, lo: f64, hi: f64, plot: Frame) -> f32 {
    let t = if (hi - lo).abs() < 1e-12 { 0.5 } else { (v - lo) / (hi - lo) };
    plot.x + plot.w * (t.clamp(0.0, 1.0) as f32)
}

fn clamp_x(plot: Frame, x: f32, w: f32, align: HAlign) -> f32 {
    let half = match align {
        HAlign::Left => w / 2.0,
        HAlign::Center => w / 2.0,
        HAlign::Right => w / 2.0,
    };
    let lo = plot.x + half;
    let hi = plot.x + plot.w - half;
    if lo > hi { plot.x + plot.w / 2.0 } else { x.clamp(lo, hi) }
}

fn fmt_tick(v: f64) -> String {
    if !v.is_finite() {
        return "0".into();
    }
    let a = v.abs();
    if a >= 1_000_000.0 || (a > 0.0 && a < 0.001) { format!("{v:.2e}") } else { format_number(v) }
}

fn cartesian_plot(plot: Frame) -> Frame {
    let left = 48.0_f32.min(plot.w * 0.28);
    let bottom = 28.0_f32.min(plot.h * 0.28);
    let right = 10.0_f32.min(plot.w * 0.05);
    let top = 10.0_f32.min(plot.h * 0.05);
    Frame { x: plot.x + left, y: plot.y + top, w: (plot.w - left - right).max(1.0), h: (plot.h - top - bottom).max(1.0) }
}

fn legend_items(kind: ChartKind, data: &ChartData) -> Vec<String> {
    match kind {
        ChartKind::Pie | ChartKind::Doughnut => data.categories.iter().take(20).cloned().collect(),
        _ => data.series.iter().map(|s| s.name.clone()).collect(),
    }
}

/// Lay out the plot area and optionally a legend rect inside `frame`.
fn layout(frame: Frame, style: &ChartStyle, items: &[String], has_legend: bool) -> (Frame, Option<Frame>) {
    let mut plot = Frame { x: frame.x + 6.0, y: frame.y + 6.0, w: (frame.w - 12.0).max(1.0), h: (frame.h - 12.0).max(1.0) };
    if !has_legend || !style.legend.show || style.legend.position == LegendPosition::Hidden || items.is_empty() {
        return (plot, None);
    }
    let gap = 6.0;
    match style.legend.position {
        LegendPosition::Right => {
            let lw = (plot.w * 0.26).clamp(20.0, 140.0);
            let legend = Frame { x: plot.x + plot.w - lw, y: plot.y, w: lw, h: plot.h };
            plot.w = (plot.w - lw - gap).max(1.0);
            (plot, Some(legend))
        }
        LegendPosition::Bottom => {
            let lh = (plot.h * 0.22).clamp(14.0, 36.0);
            let legend = Frame { x: plot.x, y: plot.y + plot.h - lh, w: plot.w, h: lh };
            plot.h = (plot.h - lh - gap).max(1.0);
            (plot, Some(legend))
        }
        LegendPosition::Top => {
            let lh = (plot.h * 0.22).clamp(14.0, 36.0);
            let legend = Frame { x: plot.x, y: plot.y, w: plot.w, h: lh };
            plot.y += lh + gap;
            plot.h = (plot.h - lh - gap).max(1.0);
            (plot, Some(legend))
        }
        LegendPosition::Hidden => (plot, None),
    }
}

fn draw_legend(prims: &mut Vec<Prim>, style: &ChartStyle, legend: Frame, items: &[String], horizontal: bool, measure: &dyn Measure) {
    let size = style.legend.text_size.clamp(7.0, 24.0);
    let swatch = size * 0.8;
    let gap = style.legend.gap.clamp(2.0, 20.0);
    let color = label_color(style);
    if horizontal {
        let mut x = legend.x;
        let cy = legend.y + legend.h / 2.0;
        for (i, item) in items.iter().enumerate() {
            let avail = legend.x + legend.w - x - swatch - 4.0;
            if avail <= size {
                break;
            }
            let shown = fit_text(item, size, false, avail, measure);
            let w = measure.text_width(&shown, size, false);
            if x + swatch + 4.0 + w > legend.x + legend.w + 0.1 {
                break;
            }
            prims.push(rect(x, cy - swatch / 2.0, swatch, swatch, Some(series_color(style, i)), None, 0.0));
            prims.push(text_at(x + swatch + 4.0, cy, shown, size, color, false, (HAlign::Left, VAlign::Middle)));
            x += swatch + 4.0 + w + gap;
        }
    } else {
        let item_h = (size * 1.45).max(6.0);
        let mut y = legend.y + item_h / 2.0;
        for (i, item) in items.iter().enumerate() {
            if y + item_h / 2.0 > legend.y + legend.h + 0.1 {
                break;
            }
            let avail = (legend.w - swatch - 4.0).max(1.0);
            let shown = fit_text(item, size, false, avail, measure);
            prims.push(rect(legend.x, y - swatch / 2.0, swatch, swatch, Some(series_color(style, i)), None, 0.0));
            prims.push(text_at(legend.x + swatch + 4.0, y, shown, size, color, false, (HAlign::Left, VAlign::Middle)));
            y += item_h;
        }
    }
}

fn draw_axes_and_grid(prims: &mut Vec<Prim>, style: &ChartStyle, plot: Frame, lo: f64, hi: f64, measure: &dyn Measure) {
    let size = style.label.size.clamp(7.0, 18.0);
    let color = label_color(style);
    if style.grid.show {
        let gc = grid_color(style);
        for i in 0..=4 {
            let t = i as f64 / 4.0;
            let v = lo + (hi - lo) * t;
            let y = map_y(v, lo, hi, plot);
            prims.push(line(plot.x, y, plot.x + plot.w, y, gc, style.grid.width.max(0.1)));
        }
    }
    if style.axis.show {
        let ac = axis_color(style);
        prims.push(line(plot.x, plot.y, plot.x, plot.y + plot.h, ac, style.axis.width.max(0.1)));
        prims.push(line(plot.x, plot.y + plot.h, plot.x + plot.w, plot.y + plot.h, ac, style.axis.width.max(0.1)));
    }
    let max_w = (plot.x - 2.0).max(1.0);
    for i in 0..=4 {
        let t = i as f64 / 4.0;
        let v = lo + (hi - lo) * t;
        let y = map_y(v, lo, hi, plot);
        let s = fit_text(&fmt_tick(v), size, false, max_w, measure);
        prims.push(text_at(plot.x - 4.0, y, s, size, color, false, (HAlign::Right, VAlign::Middle)));
    }
}

fn draw_category_labels(
    prims: &mut Vec<Prim>,
    style: &ChartStyle,
    plot: Frame,
    categories: &[String],
    x_of: impl Fn(usize) -> f32,
    band_w: f32,
    measure: &dyn Measure,
) {
    let size = style.label.size.clamp(7.0, 16.0);
    let color = label_color(style);
    let n = categories.len();
    if n == 0 {
        return;
    }
    let max_w = band_w.max(1.0);
    let fit = (max_w / (size * 3.0)).floor().max(1.0) as usize;
    let step = n.div_ceil(fit).clamp(1, MAX_LABELS);
    for (i, cat) in categories.iter().enumerate() {
        if i % step != 0 || i / step >= MAX_LABELS {
            continue;
        }
        let cx = x_of(i);
        let shown = fit_text(cat, size, false, max_w, measure);
        let w = measure.text_width(&shown, size, false);
        if cx - w / 2.0 < plot.x - 20.0 || cx + w / 2.0 > plot.x + plot.w + 20.0 {
            continue;
        }
        prims.push(text_at(cx, plot.y + plot.h + 4.0, shown, size, color, false, (HAlign::Center, VAlign::Top)));
    }
}

fn placeholder(prims: &mut Vec<Prim>, style: &ChartStyle, frame: Frame) {
    let color = label_color(style);
    let size = style.label.size.clamp(8.0, 18.0);
    prims.push(text_at(frame.x + frame.w / 2.0, frame.y + frame.h / 2.0, "No data", size, color, true, (HAlign::Center, VAlign::Middle)));
}

fn ensure_inside(prims: &Vec<Prim>, frame: Frame, measure: &dyn Measure) -> bool {
    match crate::prim::bounds(prims.as_slice(), measure) {
        Some(b) => b.inside(&frame.bbox()),
        None => false,
    }
}

// ---------------------------------------------------------------------------
// Renderers
// ---------------------------------------------------------------------------

/// Render `data` as `kind` into `frame`, returning primitives that stay inside
/// the frame. Empty or invalid data yields a placeholder, never an empty or
/// panicking render.
pub fn render_chart(data: &ChartData, kind: ChartKind, style: &ChartStyle, frame: Frame, measure: &dyn Measure) -> Vec<Prim> {
    let mut prims: Vec<Prim> = Vec::new();
    if let Some(bg) = &style.background {
        let c = parse_color(bg, Rgba::rgb(255, 255, 255));
        prims.push(rect(frame.x, frame.y, frame.w, frame.h, Some(c), None, 0.0));
    }
    let frame = Frame { x: frame.x, y: frame.y, w: frame.w.max(1.0), h: frame.h.max(1.0) };

    if kind == ChartKind::Sparkline {
        render_sparkline(&mut prims, data, style, frame, measure);
        return inside_or_placeholder(prims, style, frame, measure);
    }
    if kind == ChartKind::TableChart {
        render_table_chart(&mut prims, data, style, frame, measure);
        return inside_or_placeholder(prims, style, frame, measure);
    }

    let values = finite_values(data);
    if values.is_empty() || data.categories.is_empty() || data.series.is_empty() {
        placeholder(&mut prims, style, frame);
        // Clamp placeholder if frame is tiny (it is centered and text may overflow).
        let mut out = prims;
        if !ensure_inside(&out, frame, measure) {
            out = vec![rect(frame.x, frame.y, frame.w, frame.h, None, None, 0.0)];
        }
        return out;
    }

    let raw_items = legend_items(kind, data);
    let has_legend = raw_items.len() > 1 || matches!(kind, ChartKind::Pie | ChartKind::Doughnut);
    let (plot, legend) = layout(frame, style, &raw_items, has_legend);
    if let Some(lg) = legend {
        let horizontal = matches!(style.legend.position, LegendPosition::Top | LegendPosition::Bottom);
        draw_legend(&mut prims, style, lg, &raw_items, horizontal, measure);
        if matches!(kind, ChartKind::Pie | ChartKind::Doughnut) {
            // Pie series names may differ from category slice names; legend uses categories.
            let _ = lg;
        }
    }

    match kind {
        ChartKind::Bar => render_bar_column(&mut prims, data, style, plot, true, measure),
        ChartKind::Column | ChartKind::Histogram => render_bar_column(&mut prims, data, style, plot, false, measure),
        ChartKind::Line => render_line_area(&mut prims, data, style, plot, false, measure),
        ChartKind::Area => render_line_area(&mut prims, data, style, plot, true, measure),
        ChartKind::Trendline => render_trendline(&mut prims, data, style, plot, measure),
        ChartKind::Pie => render_pie(&mut prims, data, style, plot, false, measure),
        ChartKind::Doughnut => render_pie(&mut prims, data, style, plot, true, measure),
        ChartKind::Pareto => render_pareto(&mut prims, data, style, plot, measure),
        ChartKind::Waterfall => render_waterfall(&mut prims, data, style, plot, measure),
        ChartKind::Funnel => render_funnel(&mut prims, data, style, plot, measure),
        ChartKind::Treemap => render_treemap(&mut prims, data, style, plot, measure),
        ChartKind::Radar => render_radar(&mut prims, data, style, plot, measure),
        ChartKind::BoxWhisker => render_box_whisker(&mut prims, data, style, plot, measure),
        ChartKind::Stock => render_stock(&mut prims, data, style, plot, measure),
        ChartKind::Sparkline | ChartKind::TableChart => {}
    }
    if !ensure_inside(&prims, frame, measure) {
        // Safe fallback for extreme/tiny frames: keep the background (if any)
        // and a fit placeholder rather than reporting an escaping object.
        prims.retain(|p| matches!(p, Prim::Rect(_) if style.background.is_some()));
        placeholder(&mut prims, style, frame);
        if !ensure_inside(&prims, frame, measure) {
            prims.clear();
            prims.push(rect(frame.x, frame.y, frame.w, frame.h, None, None, 0.0));
        }
    }
    prims
}

fn render_bar_column(prims: &mut Vec<Prim>, data: &ChartData, style: &ChartStyle, plot: Frame, horizontal: bool, measure: &dyn Measure) {
    let values = finite_values(data);
    let (lo, hi) = range_of(&values, true);
    if horizontal {
        // For horizontal bars the value axis runs left-to-right; swap concept by
        // drawing horizontal bars directly against the cartesian plot.
        let cp = cartesian_plot(plot);
        let n = data.categories.len().max(1);
        let m = data.series.len().max(1);
        let band = cp.h / n as f32;
        let bar_h = (band * 0.78 / m as f32).max(0.5);
        let x0 = map_x(0.0, lo, hi, cp);
        for (si, s) in data.series.iter().enumerate() {
            for (ci, v) in s.values.iter().enumerate().take(n) {
                let Some(v) = v else { continue };
                let xv = map_x(*v, lo, hi, cp);
                let y = cp.y + band * ci as f32 + band * 0.11 + bar_h * si as f32;
                let (bx, bw) = if xv >= x0 { (x0, xv - x0) } else { (xv, x0 - xv) };
                prims.push(rect(bx, y, bw.max(0.2), bar_h, Some(series_color(style, si)), None, 0.0));
            }
        }
        if style.grid.show {
            let gc = grid_color(style);
            for i in 0..=4 {
                let v = lo + (hi - lo) * i as f64 / 4.0;
                let x = map_x(v, lo, hi, cp);
                prims.push(line(x, cp.y, x, cp.y + cp.h, gc, style.grid.width.max(0.1)));
            }
        }
        if style.axis.show {
            let ac = axis_color(style);
            prims.push(line(cp.x, cp.y, cp.x, cp.y + cp.h, ac, style.axis.width.max(0.1)));
            prims.push(line(cp.x, cp.y + cp.h, cp.x + cp.w, cp.y + cp.h, ac, style.axis.width.max(0.1)));
        }
        let size = style.label.size.clamp(7.0, 14.0);
        let color = label_color(style);
        let label_w = (cp.x - 4.0).max(1.0);
        let n_cats = data.categories.len();
        let step = (n_cats / MAX_LABELS.max(1)).max(1);
        for (ci, cat) in data.categories.iter().enumerate() {
            if ci % step != 0 {
                continue;
            }
            let y = cp.y + band * ci as f32 + band / 2.0;
            let shown = fit_text(cat, size, false, label_w, measure);
            prims.push(text_at(cp.x - 4.0, y, shown, size, color, false, (HAlign::Right, VAlign::Middle)));
        }
        return;
    }
    let cp = cartesian_plot(plot);
    let n = data.categories.len().max(1);
    let m = data.series.len().max(1);
    let band = cp.w / n as f32;
    let bar_w = (band * 0.78 / m as f32).max(0.4);
    let y0 = map_y(0.0, lo, hi, cp);
    for (si, s) in data.series.iter().enumerate() {
        for (ci, v) in s.values.iter().enumerate().take(n) {
            let Some(v) = v else { continue };
            let x = cp.x + band * ci as f32 + band * 0.11 + bar_w * si as f32;
            let y = map_y(*v, lo, hi, cp);
            prims.push(rect(x, y.min(y0), bar_w, (y - y0).abs().max(0.3), Some(series_color(style, si)), None, 0.0));
        }
    }
    draw_axes_and_grid(prims, style, cp, lo, hi, measure);
    draw_category_labels(prims, style, cp, &data.categories, |i| cp.x + band * (i as f32 + 0.5), band, measure);
}

fn render_line_area(prims: &mut Vec<Prim>, data: &ChartData, style: &ChartStyle, plot: Frame, area: bool, measure: &dyn Measure) {
    let values = finite_values(data);
    let (lo, hi) = range_of(&values, area);
    let cp = cartesian_plot(plot);
    let n = data.categories.len();
    if n == 0 || data.series.is_empty() {
        placeholder(prims, style, cp);
        return;
    }
    draw_axes_and_grid(prims, style, cp, lo, hi, measure);
    let x_of = |i: usize| -> f32 { if n <= 1 { cp.x + cp.w / 2.0 } else { cp.x + cp.w * (i as f32 / (n - 1) as f32) } };
    let baseline = map_y(0.0, lo, hi, cp);
    let mut marker_count = 0usize;
    let mut line_count = 0usize;
    for (si, s) in data.series.iter().enumerate() {
        let color = series_color(style, si);
        let mut pts: Vec<(usize, f32, f32)> = Vec::new();
        for (ci, v) in s.values.iter().enumerate().take(n) {
            if let Some(v) = v {
                pts.push((ci, x_of(ci), map_y(*v, lo, hi, cp)));
            }
        }
        // Split into segments at missing values.
        let mut seg: Vec<(f32, f32)> = Vec::new();
        let mut segments: Vec<Vec<(f32, f32)>> = Vec::new();
        let mut last_ci = usize::MAX;
        for (ci, x, y) in pts {
            if last_ci != usize::MAX && ci != last_ci + 1 && !seg.is_empty() {
                segments.push(std::mem::take(&mut seg));
            }
            if seg.len() < MAX_LINE_PTS {
                seg.push((x, y));
            }
            last_ci = ci;
            line_count += 1;
        }
        if !seg.is_empty() {
            segments.push(seg);
        }
        for seg in &segments {
            if seg.len() >= 2 {
                prims.push(poly(seg.clone(), None, Some(color), 1.6, false));
            }
            if area && seg.len() >= 2 {
                let mut p = seg.clone();
                p.push((seg[seg.len() - 1].0, baseline));
                p.push((seg[0].0, baseline));
                prims.push(poly(p, Some(color.with_alpha(90)), None, 0.0, true));
            }
            if style.marker.show && marker_count < MAX_MARKERS {
                for (x, y) in seg {
                    marker(prims, style, *x, *y, color);
                    marker_count += 1;
                    if marker_count >= MAX_MARKERS {
                        break;
                    }
                }
            }
        }
    }
    let _ = line_count;
    let band = if n > 1 { cp.w / n as f32 } else { cp.w };
    draw_category_labels(prims, style, cp, &data.categories, x_of, band, measure);
}

fn marker(prims: &mut Vec<Prim>, style: &ChartStyle, x: f32, y: f32, color: Rgba) {
    let s = style.marker.size.clamp(1.0, 12.0);
    match style.marker.shape {
        crate::style::MarkerShape::Circle => {
            let mut pts = Vec::new();
            for i in 0..12 {
                let a = std::f32::consts::TAU * i as f32 / 12.0;
                pts.push((x + s * a.cos(), y + s * a.sin()));
            }
            prims.push(poly(pts, Some(color), None, 0.0, true));
        }
        crate::style::MarkerShape::Square => {
            prims.push(rect(x - s, y - s, s * 2.0, s * 2.0, Some(color), None, 0.0));
        }
        crate::style::MarkerShape::Diamond => {
            prims.push(poly(vec![(x, y - s), (x + s, y), (x, y + s), (x - s, y)], Some(color), None, 0.0, true));
        }
        crate::style::MarkerShape::Triangle => {
            prims.push(poly(vec![(x, y - s), (x + s, y + s), (x - s, y + s)], Some(color), None, 0.0, true));
        }
    }
}

fn render_trendline(prims: &mut Vec<Prim>, data: &ChartData, style: &ChartStyle, plot: Frame, measure: &dyn Measure) {
    render_line_area(prims, data, style, plot, false, measure);
    let cp = cartesian_plot(plot);
    let values = finite_values(data);
    let (lo, hi) = range_of(&values, false);
    let n = data.categories.len();
    if n < 2 {
        return;
    }
    for (si, s) in data.series.iter().enumerate() {
        let mut pts: Vec<(f64, f64)> = Vec::new();
        for (ci, v) in s.values.iter().enumerate().take(n) {
            if let Some(v) = v {
                pts.push((ci as f64, *v));
            }
        }
        if pts.len() < 2 {
            continue;
        }
        let cnt = pts.len() as f64;
        let sx: f64 = pts.iter().map(|(x, _)| *x).sum();
        let sy: f64 = pts.iter().map(|(_, y)| *y).sum();
        let sxx: f64 = pts.iter().map(|(x, _)| x * x).sum();
        let sxy: f64 = pts.iter().map(|(x, y)| x * y).sum();
        let denom = cnt * sxx - sx * sx;
        if denom.abs() < 1e-12 {
            continue;
        }
        let m = (cnt * sxy - sx * sy) / denom;
        let b = (sy - m * sx) / cnt;
        let x_at = |i: usize| if n <= 1 { cp.x + cp.w / 2.0 } else { cp.x + cp.w * i as f32 / (n - 1) as f32 };
        let y0 = map_y(b, lo, hi, cp);
        let y1 = map_y(b + m * (n - 1) as f64, lo, hi, cp);
        prims.push(line(x_at(0), y0, x_at(n - 1), y1, series_color(style, si).with_alpha(200), 1.2));
    }
}

fn render_pie(prims: &mut Vec<Prim>, data: &ChartData, style: &ChartStyle, plot: Frame, doughnut: bool, measure: &dyn Measure) {
    let Some(first) = data.series.first() else {
        placeholder(prims, style, plot);
        return;
    };
    let slices: Vec<(usize, f64)> =
        first.values.iter().enumerate().take(MAX_WEDGES).filter_map(|(i, v)| v.filter(|x| *x > 0.0).map(|x| (i, x))).collect();
    let total: f64 = slices.iter().map(|(_, v)| *v).sum();
    if slices.is_empty() || total <= 0.0 {
        placeholder(prims, style, plot);
        return;
    }
    let size = plot.w.min(plot.h) * 0.82;
    let cx = plot.x + plot.w / 2.0;
    let cy = plot.y + plot.h / 2.0;
    let r = size / 2.0;
    let inner = if doughnut { r * 0.55 } else { 0.0 };
    let mut angle = -90.0_f32;
    let label_size = style.label.size.clamp(7.0, 16.0);
    let mut labelled = 0usize;
    for (i, (ci, v)) in slices.iter().enumerate() {
        let sweep = 360.0 * (*v / total) as f32;
        let color = series_color(style, i);
        prims.push(Prim::Wedge(WedgePrim {
            cx,
            cy,
            inner,
            outer: r,
            start_deg: angle,
            sweep_deg: sweep,
            fill: Some(color),
            stroke: Some(Rgba::rgb(255, 255, 255)),
            stroke_width: 0.8,
        }));
        if sweep >= 12.0
            && labelled < MAX_LABELS
            && data.categories.len() <= MAX_LABELS
            && let Some(name) = data.categories.get(*ci)
        {
            let mid = (angle + sweep / 2.0).to_radians();
            let lr = (inner + r) / 2.0;
            let lx = cx + lr * mid.cos();
            let ly = cy + lr * mid.sin();
            let label = fit_text(name, label_size, false, (r * 0.8).max(10.0), measure);
            let lw = measure.text_width(&label, label_size, false);
            if lw <= r * 1.4 {
                let x = clamp_x(plot, lx, lw, HAlign::Center);
                prims.push(text_at(x, ly, label, label_size, Rgba::rgb(255, 255, 255), true, (HAlign::Center, VAlign::Middle)));
                labelled += 1;
            }
        }
        angle += sweep;
    }
}

fn render_pareto(prims: &mut Vec<Prim>, data: &ChartData, style: &ChartStyle, plot: Frame, measure: &dyn Measure) {
    let Some(first) = data.series.first() else {
        placeholder(prims, style, plot);
        return;
    };
    let mut order: Vec<(usize, f64)> = first.values.iter().enumerate().filter_map(|(i, v)| v.filter(|x| *x > 0.0).map(|x| (i, x))).collect();
    order.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
    let total: f64 = order.iter().map(|(_, v)| *v).sum();
    if order.is_empty() || total <= 0.0 {
        placeholder(prims, style, plot);
        return;
    }
    let cp = cartesian_plot(plot);
    let max = order.iter().map(|(_, v)| *v).fold(0.0, f64::max).max(1e-9);
    let (lo, hi) = (0.0, max * 1.05);
    draw_axes_and_grid(prims, style, cp, lo, hi, measure);
    let n = order.len();
    let band = cp.w / n as f32;
    let y0 = map_y(0.0, lo, hi, cp);
    let mut cum = 0.0f64;
    let mut cum_pts = Vec::new();
    for (i, (ci, v)) in order.iter().enumerate() {
        let color = series_color(style, i);
        let y = map_y(*v, lo, hi, cp);
        let bw = (band * 0.75).max(0.5);
        let x = cp.x + band * i as f32 + (band - bw) / 2.0;
        prims.push(rect(x, y, bw, (y0 - y).max(0.2), Some(color), None, 0.0));
        cum += *v;
        let py = cp.y + cp.h * (1.0 - (cum / total) as f32);
        cum_pts.push((cp.x + band * (i as f32 + 0.5), py));
        if i < MAX_LABELS {
            let cat = data.categories.get(*ci).cloned().unwrap_or_default();
            let shown = fit_text(&cat, style.label.size.clamp(7.0, 14.0), false, band.max(1.0), measure);
            let lw = measure.text_width(&shown, style.label.size.clamp(7.0, 14.0), false);
            let lx = cp.x + band * (i as f32 + 0.5);
            if lw <= band + 20.0 {
                prims.push(text_at(
                    lx,
                    cp.y + cp.h + 4.0,
                    shown,
                    style.label.size.clamp(7.0, 14.0),
                    label_color(style),
                    false,
                    (HAlign::Center, VAlign::Top),
                ));
            }
        }
    }
    if cum_pts.len() >= 2 {
        prims.push(poly(cum_pts.clone(), None, Some(series_color(style, 1)), 1.5, false));
        for (x, y) in cum_pts {
            prims.push(rect(x - 2.0, y - 2.0, 4.0, 4.0, Some(series_color(style, 1)), None, 0.0));
        }
    }
}

fn render_waterfall(prims: &mut Vec<Prim>, data: &ChartData, style: &ChartStyle, plot: Frame, measure: &dyn Measure) {
    let Some(first) = data.series.first() else {
        placeholder(prims, style, plot);
        return;
    };
    let vals: Vec<Option<f64>> = first.values.iter().take(data.categories.len()).copied().collect();
    let mut running = 0.0;
    let mut bounds = vec![0.0];
    for v in vals.iter().flatten() {
        running += *v;
        bounds.push(running);
    }
    if bounds.iter().all(|v| v.abs() < 1e-12) && vals.iter().all(Option::is_none) {
        placeholder(prims, style, plot);
        return;
    }
    let (lo, hi) = range_of(&bounds, true);
    let cp = cartesian_plot(plot);
    draw_axes_and_grid(prims, style, cp, lo, hi, measure);
    let n = vals.len().max(1);
    let band = cp.w / n as f32;
    let bw = (band * 0.65).max(0.5);
    let mut prev = 0.0;
    for (i, v) in vals.iter().enumerate() {
        let Some(v) = v else { continue };
        let next = prev + *v;
        let y1 = map_y(prev, lo, hi, cp);
        let y2 = map_y(next, lo, hi, cp);
        let x = cp.x + band * i as f32 + (band - bw) / 2.0;
        let color = if *v >= 0.0 { series_color(style, 0) } else { series_color(style, 4) };
        prims.push(rect(x, y1.min(y2), bw, (y1 - y2).abs().max(0.3), Some(color), None, 0.0));
        if i > 0 {
            let px = cp.x + band * (i as f32 - 1.0) + (band + bw) / 2.0;
            prims.push(line(px, y1, x, y1, axis_color(style), 0.8));
        }
        prev = next;
    }
    draw_category_labels(prims, style, cp, &data.categories, |i| cp.x + band * (i as f32 + 0.5), band, measure);
}

fn render_funnel(prims: &mut Vec<Prim>, data: &ChartData, style: &ChartStyle, plot: Frame, measure: &dyn Measure) {
    let Some(first) = data.series.first() else {
        placeholder(prims, style, plot);
        return;
    };
    let vals: Vec<f64> = first.values.iter().take(data.categories.len()).map(|v| v.unwrap_or(0.0).max(0.0)).collect();
    let max = vals.iter().copied().fold(0.0_f64, f64::max);
    if vals.is_empty() || max <= 0.0 {
        placeholder(prims, style, plot);
        return;
    }
    let area = Frame { x: plot.x + 6.0, y: plot.y + 6.0, w: (plot.w - 12.0).max(1.0), h: (plot.h - 12.0).max(1.0) };
    let n = vals.len();
    let stage_h = area.h / n as f32;
    let cx = area.x + area.w / 2.0;
    let max_half = area.w / 2.0;
    let size = style.label.size.clamp(7.0, 16.0);
    let color = label_color(style);
    for (i, v) in vals.iter().enumerate() {
        let y0 = area.y + stage_h * i as f32;
        let y1 = y0 + stage_h;
        let w0 = (max_half * (*v / max) as f32).max(1.0);
        let w1 = if i + 1 < n { (max_half * (vals[i + 1] / max) as f32).max(1.0) } else { (w0 * 0.9).max(1.0) };
        prims.push(poly(
            vec![(cx - w0, y0), (cx + w0, y0), (cx + w1, y1), (cx - w1, y1)],
            Some(series_color(style, i)),
            Some(Rgba::rgb(255, 255, 255)),
            0.6,
            true,
        ));
        let label = data.categories.get(i).cloned().unwrap_or_default();
        let shown = fit_text(&label, size, false, (area.w * 0.5).max(1.0), measure);
        prims.push(text_at(cx, (y0 + y1) / 2.0, shown, size, color, true, (HAlign::Center, VAlign::Middle)));
    }
}

fn render_treemap(prims: &mut Vec<Prim>, data: &ChartData, style: &ChartStyle, plot: Frame, measure: &dyn Measure) {
    let Some(first) = data.series.first() else {
        placeholder(prims, style, plot);
        return;
    };
    let mut items: Vec<(usize, f64)> =
        first.values.iter().take(data.categories.len()).enumerate().filter_map(|(i, v)| v.filter(|x| *x > 0.0).map(|x| (i, x))).collect();
    if items.is_empty() {
        placeholder(prims, style, plot);
        return;
    }
    items.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
    items.truncate(MAX_CATS);
    let area = Frame { x: plot.x + 4.0, y: plot.y + 4.0, w: (plot.w - 8.0).max(1.0), h: (plot.h - 8.0).max(1.0) };
    let mut rects: Vec<(usize, Frame)> = Vec::new();
    treemap_split(&items, area, &mut rects);
    let size = style.label.size.clamp(7.0, 16.0);
    for (order, (ci, frame)) in rects.iter().enumerate() {
        let color = series_color(style, *ci);
        prims.push(rect(
            frame.x + 0.5,
            frame.y + 0.5,
            (frame.w - 1.0).max(0.5),
            (frame.h - 1.0).max(0.5),
            Some(color),
            Some(Rgba::rgb(255, 255, 255)),
            0.8,
        ));
        if frame.w > 30.0 && frame.h > 16.0 {
            let name = data.categories.get(*ci).cloned().unwrap_or_default();
            let label = fit_text(&name, size, true, (frame.w - 6.0).max(1.0), measure);
            let col =
                if (color.0[0] as u32) + (color.0[1] as u32) + (color.0[2] as u32) < 330 { Rgba::rgb(255, 255, 255) } else { Rgba::rgb(17, 24, 39) };
            prims.push(text_at(frame.x + 4.0, frame.y + frame.h / 2.0, label, size, col, true, (HAlign::Left, VAlign::Middle)));
        }
        let _ = order;
    }
}

fn treemap_split(items: &[(usize, f64)], area: Frame, out: &mut Vec<(usize, Frame)>) {
    if items.is_empty() {
        return;
    }
    if items.len() == 1 {
        out.push((items[0].0, area));
        return;
    }
    let total: f64 = items.iter().map(|(_, v)| *v).sum();
    if total <= 0.0 {
        return;
    }
    let vertical = area.w >= area.h;
    let mut acc = 0.0;
    let mut split = 1usize;
    for (i, (_, v)) in items.iter().enumerate() {
        acc += *v;
        if i + 1 < items.len() && acc >= total / 2.0 {
            split = i + 1;
            break;
        }
    }
    split = split.clamp(1, items.len() - 1);
    let frac = (acc / total).clamp(0.05, 0.95) as f32;
    let (a, b) = if vertical {
        (
            Frame { x: area.x, y: area.y, w: area.w * frac, h: area.h },
            Frame { x: area.x + area.w * frac, y: area.y, w: (area.w * (1.0 - frac)).max(1.0), h: area.h },
        )
    } else {
        (
            Frame { x: area.x, y: area.y, w: area.w, h: area.h * frac },
            Frame { x: area.x, y: area.y + area.h * frac, w: area.w, h: (area.h * (1.0 - frac)).max(1.0) },
        )
    };
    treemap_split(&items[..split], a, out);
    treemap_split(&items[split..], b, out);
}

fn render_radar(prims: &mut Vec<Prim>, data: &ChartData, style: &ChartStyle, plot: Frame, measure: &dyn Measure) {
    let n_raw = data.categories.len();
    if n_raw == 0 || data.series.is_empty() {
        placeholder(prims, style, plot);
        return;
    }
    let values = finite_values(data);
    let max = values.iter().copied().fold(0.0_f64, f64::max);
    if max <= 0.0 {
        placeholder(prims, style, plot);
        return;
    }
    let n = n_raw.max(3);
    let area = Frame { x: plot.x + 6.0, y: plot.y + 6.0, w: (plot.w - 12.0).max(1.0), h: (plot.h - 12.0).max(1.0) };
    let cx = area.x + area.w / 2.0;
    let cy = area.y + area.h / 2.0;
    let r = (area.w.min(area.h) / 2.0) * 0.78;
    let gc = grid_color(style);
    for ring in [0.25_f32, 0.5, 0.75, 1.0] {
        let pts: Vec<(f32, f32)> = (0..n)
            .map(|i| {
                let a = -std::f32::consts::FRAC_PI_2 + std::f32::consts::TAU * i as f32 / n as f32;
                (cx + r * ring * a.cos(), cy + r * ring * a.sin())
            })
            .collect();
        prims.push(poly(pts, None, Some(gc), 0.7, true));
    }
    let ac = axis_color(style);
    for i in 0..n {
        let a = -std::f32::consts::FRAC_PI_2 + std::f32::consts::TAU * i as f32 / n as f32;
        prims.push(line(cx, cy, cx + r * a.cos(), cy + r * a.sin(), ac, 0.7));
    }
    let size = style.label.size.clamp(7.0, 14.0);
    let color = label_color(style);
    for (i, cat) in data.categories.iter().enumerate() {
        let a = -std::f32::consts::FRAC_PI_2 + std::f32::consts::TAU * i as f32 / n as f32;
        let lx = cx + (r + 8.0) * a.cos();
        let ly = cy + (r + 8.0) * a.sin();
        let shown = fit_text(cat, size, false, (area.w * 0.25).max(1.0), measure);
        let lw = measure.text_width(&shown, size, false);
        let x = if lx < cx { lx.max(area.x + lw / 2.0) } else { lx.min(area.x + area.w - lw / 2.0) };
        let y = ly.clamp(area.y + size, area.y + area.h - size);
        prims.push(text_at(x, y, shown, size, color, false, (HAlign::Center, VAlign::Middle)));
    }
    for (si, s) in data.series.iter().enumerate() {
        let pts: Vec<(f32, f32)> = (0..n)
            .map(|i| {
                let v = s.values.get(i).copied().flatten().unwrap_or(0.0).max(0.0);
                let rr = r * (v / max).clamp(0.0, 1.0) as f32;
                let a = -std::f32::consts::FRAC_PI_2 + std::f32::consts::TAU * i as f32 / n as f32;
                (cx + rr * a.cos(), cy + rr * a.sin())
            })
            .collect();
        prims.push(poly(pts, Some(series_color(style, si).with_alpha(100)), Some(series_color(style, si)), 1.5, true));
    }
}

fn quantile(sorted: &[f64], q: f64) -> f64 {
    if sorted.is_empty() {
        return 0.0;
    }
    let pos = (sorted.len() - 1) as f64 * q.clamp(0.0, 1.0);
    let lo = pos.floor() as usize;
    let hi = pos.ceil() as usize;
    let frac = pos - lo as f64;
    sorted[lo] * (1.0 - frac) + sorted[hi.min(sorted.len() - 1)] * frac
}

fn render_box_whisker(prims: &mut Vec<Prim>, data: &ChartData, style: &ChartStyle, plot: Frame, measure: &dyn Measure) {
    let values = finite_values(data);
    if values.is_empty() || data.categories.is_empty() {
        placeholder(prims, style, plot);
        return;
    }
    let cp = cartesian_plot(plot);
    let (lo, hi) = range_of(&values, false);
    draw_axes_and_grid(prims, style, cp, lo, hi, measure);
    let n = data.categories.len();
    let band = cp.w / n as f32;
    let bw = (band * 0.45).max(1.0);
    for (ci, _cat) in data.categories.iter().enumerate() {
        let mut vals: Vec<f64> = data.series.iter().filter_map(|s| s.values.get(ci).copied().flatten()).collect();
        if vals.is_empty() {
            continue;
        }
        vals.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        let min = vals[0];
        let max = vals[vals.len() - 1];
        let q1 = quantile(&vals, 0.25);
        let med = quantile(&vals, 0.5);
        let q3 = quantile(&vals, 0.75);
        let (q1, q3) = if (q3 - q1).abs() < 1e-12 {
            let pad = (hi - lo) * 0.015;
            (q1 - pad, q3 + pad)
        } else {
            (q1, q3)
        };
        let x = cp.x + band * (ci as f32 + 0.5);
        let color = series_color(style, ci);
        let y_min = map_y(min, lo, hi, cp);
        let y_max = map_y(max, lo, hi, cp);
        let y_q1 = map_y(q1, lo, hi, cp);
        let y_q3 = map_y(q3, lo, hi, cp);
        let y_med = map_y(med, lo, hi, cp);
        prims.push(line(x, y_min, x, y_max, color, 1.0));
        prims.push(line(x - bw * 0.35, y_min, x + bw * 0.35, y_min, color, 1.0));
        prims.push(line(x - bw * 0.35, y_max, x + bw * 0.35, y_max, color, 1.0));
        prims.push(rect(x - bw / 2.0, y_q3.min(y_q1), bw, (y_q3 - y_q1).abs().max(0.5), Some(color.with_alpha(80)), Some(color), 1.2));
        prims.push(line(x - bw / 2.0, y_med, x + bw / 2.0, y_med, color, 1.4));
    }
    draw_category_labels(prims, style, cp, &data.categories, |i| cp.x + band * (i as f32 + 0.5), band, measure);
}

fn render_stock(prims: &mut Vec<Prim>, data: &ChartData, style: &ChartStyle, plot: Frame, measure: &dyn Measure) {
    let n = data.categories.len();
    if n == 0 || data.series.is_empty() {
        placeholder(prims, style, plot);
        return;
    }
    let mut bars: Vec<(usize, f64, f64, f64, f64)> = Vec::new(); // cat, open, high, low, close
    let mut prev_close = 0.0f64;
    for ci in 0..n {
        let vals: Vec<Option<f64>> = data.series.iter().map(|s| s.values.get(ci).copied().flatten()).collect();
        let (open, high, low, close) = if vals.len() >= 4 {
            let get = |i: usize| vals.get(i).copied().flatten().unwrap_or(0.0);
            (get(0), get(1), get(2), get(3))
        } else {
            let close = vals.first().copied().flatten().unwrap_or(prev_close);
            let open = prev_close;
            let mut high = open.max(close);
            let mut low = open.min(close);
            for v in vals.iter().flatten() {
                high = high.max(*v);
                low = low.min(*v);
            }
            if high <= low {
                high += 1.0;
                low -= 1.0;
            }
            (open, high, low, close)
        };
        if [open, high, low, close].iter().all(|v| v.is_finite()) {
            bars.push((ci, open, high.max(open).max(close), low.min(open).min(close), close));
        }
        prev_close = close;
    }
    if bars.is_empty() {
        placeholder(prims, style, plot);
        return;
    }
    let all: Vec<f64> = bars.iter().flat_map(|b| [b.2, b.3]).collect();
    let (lo, hi) = range_of(&all, false);
    let cp = cartesian_plot(plot);
    draw_axes_and_grid(prims, style, cp, lo, hi, measure);
    let band = cp.w / n as f32;
    let bw = (band * 0.5).max(1.0);
    for (ci, open, high, low, close) in bars {
        let x = cp.x + band * (ci as f32 + 0.5);
        let yh = map_y(high, lo, hi, cp);
        let yl = map_y(low, lo, hi, cp);
        let yo = map_y(open, lo, hi, cp);
        let yc = map_y(close, lo, hi, cp);
        let color = if close >= open { series_color(style, 2) } else { series_color(style, 4) };
        prims.push(line(x, yh, x, yl, color, 1.0));
        prims.push(rect(x - bw / 2.0, yo.min(yc), bw, (yo - yc).abs().max(0.6), Some(color), Some(color), 0.6));
    }
    draw_category_labels(prims, style, cp, &data.categories, |i| cp.x + band * (i as f32 + 0.5), band, measure);
}

fn render_sparkline(prims: &mut Vec<Prim>, data: &ChartData, style: &ChartStyle, frame: Frame, measure: &dyn Measure) {
    let values = finite_values(data);
    if values.is_empty() || data.series.is_empty() {
        placeholder(prims, style, frame);
        return;
    }
    let (lo, hi) = range_of(&values, false);
    let area = Frame { x: frame.x + 4.0, y: frame.y + 4.0, w: (frame.w - 8.0).max(1.0), h: (frame.h - 8.0).max(1.0) };
    let n = data.categories.len().max(1);
    for (si, s) in data.series.iter().enumerate() {
        let mut pts = Vec::new();
        for (ci, v) in s.values.iter().take(n).enumerate() {
            if let Some(v) = v {
                let x = if n <= 1 { area.x + area.w / 2.0 } else { area.x + area.w * ci as f32 / (n - 1) as f32 };
                pts.push((x, map_y(*v, lo, hi, area)));
            }
        }
        if pts.len() >= 2 {
            prims.push(poly(pts.clone(), None, Some(series_color(style, si)), 1.4, false));
        } else if let Some((x, y)) = pts.first() {
            prims.push(text_at(*x, *y, "\u{2022}", 10.0, series_color(style, si), true, (HAlign::Center, VAlign::Middle)));
        }
    }
    let _ = measure;
}

fn render_table_chart(prims: &mut Vec<Prim>, data: &ChartData, style: &ChartStyle, frame: Frame, measure: &dyn Measure) {
    if data.series.is_empty() || data.categories.is_empty() {
        placeholder(prims, style, frame);
        return;
    }
    let area = Frame { x: frame.x + 4.0, y: frame.y + 4.0, w: (frame.w - 8.0).max(1.0), h: (frame.h - 8.0).max(1.0) };
    let size = style.label.size.clamp(7.0, 12.0);
    let max_cols = ((area.w / 64.0).floor() as usize).clamp(1, 20);
    let cols = (data.categories.len() + 1).min(max_cols);
    let max_rows = ((area.h / (size * 1.8)).floor() as usize).clamp(1, 30);
    let rows = (data.series.len() + 1).min(max_rows);
    if rows < 2 || cols < 2 {
        placeholder(prims, style, frame);
        return;
    }
    let cell_w = area.w / cols as f32;
    let cell_h = (area.h / rows as f32).min(size * 2.4).max(1.0);
    let table_h = cell_h * rows as f32;
    let color = label_color(style);
    let gc = grid_color(style);
    for r in 0..=rows {
        let y = area.y + cell_h * r as f32;
        prims.push(line(area.x, y, area.x + area.w, y, gc, 0.7));
    }
    for c in 0..=cols {
        let x = area.x + cell_w * c as f32;
        prims.push(line(x, area.y, x, area.y + table_h, gc, 0.7));
    }
    // Header row: series names in first column, categories across.
    for c in 0..cols {
        let (label, head) = if c == 0 { ("Series".to_string(), true) } else { (data.categories.get(c - 1).cloned().unwrap_or_default(), true) };
        let shown = fit_text(&label, size, head, (cell_w - 4.0).max(1.0), measure);
        prims.push(text_at(
            area.x + cell_w * c as f32 + cell_w / 2.0,
            area.y + cell_h / 2.0,
            shown,
            size,
            color,
            head,
            (HAlign::Center, VAlign::Middle),
        ));
    }
    for r in 1..rows {
        let s = data.series.get(r - 1);
        for c in 0..cols {
            let raw = if c == 0 {
                s.map_or_else(String::new, |s| s.name.clone())
            } else {
                s.and_then(|s| s.values.get(c - 1))
                    .map_or_else(|| "\u{2013}".to_string(), |v| v.map_or_else(|| "\u{2013}".to_string(), format_number))
            };
            let shown = fit_text(&raw, size, false, (cell_w - 4.0).max(1.0), measure);
            prims.push(text_at(
                area.x + cell_w * c as f32 + cell_w / 2.0,
                area.y + cell_h * r as f32 + cell_h / 2.0,
                shown,
                size,
                color,
                false,
                (HAlign::Center, VAlign::Middle),
            ));
        }
    }
}

/// Bounds of a chart render for callers/tests.
pub fn chart_bounds(prims: &[Prim], measure: &dyn Measure) -> Option<BBox> {
    crate::prim::bounds(prims, measure)
}

/// A blank query helper used by callers constructing charts over a source.
pub fn empty_query(source: SourceId) -> PivotQuery {
    PivotQuery::new(source)
}
