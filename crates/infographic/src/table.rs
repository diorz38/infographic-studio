//! Banded table renderer: band x column-class x slot -> [`Prim`] (Fase 2).
//!
//! [`table_from_pivot`] turns a resolved [`PivotTable`] into display strings
//! (never a data snapshot); [`render_table`] draws it using a
//! [`TableStyle`]. Slot resolution order for a cell is: column class
//! (leading/data) as the base, then the band (header/body/footer) on top,
//! with the body's alternate fill applied for zebra rows from
//! `body.zebra_from_col` onward.

use crate::data::format_number;
use crate::pivot::{PivotQuery, PivotTable};
use crate::prim::{ApproxMeasure, BBox, Frame, HAlign, Measure, Prim, RectPrim, Rgba, TextPrim, VAlign, fit_text};
use crate::style::{BandStyle, Border, BorderStyle, Borders, ColumnClass, TableStyle, TextAlign, TextStyle};

/// One display row of a table object.
#[derive(Clone, Debug, PartialEq)]
pub struct TableRow {
    pub label: String,
    pub cells: Vec<String>,
}

/// Display-ready table content, derived from a pivot result.
#[derive(Clone, Debug, PartialEq)]
pub struct TableData {
    pub leading_header: String,
    pub headers: Vec<String>,
    pub rows: Vec<TableRow>,
    pub footer: Option<Vec<String>>,
    pub notes: Vec<String>,
}

fn value_label(v: &crate::pivot::ValueField) -> String {
    format!("{} ({})", v.col, v.agg.label())
}

fn fmt_cell(v: Option<f64>) -> String {
    v.map_or_else(|| "\u{2013}".to_string(), format_number)
}

/// Build display data from a resolved pivot. The query supplies value labels;
/// only the pivot's resolved table supplies numbers, so a later filter change
/// re-runs the pivot and re-derives this.
pub fn table_from_pivot(query: &PivotQuery, table: &PivotTable) -> TableData {
    let mut notes = Vec::new();
    let row_label = |keys: &[Vec<String>]| -> Vec<String> {
        keys.iter()
            .map(|k| {
                let s = k.iter().filter(|s| !s.is_empty()).cloned().collect::<Vec<_>>().join(" / ");
                if s.is_empty() { "\u{2013}".to_string() } else { s }
            })
            .collect()
    };
    let row_labels = row_label(&table.row_keys);
    let col_labels = row_label(&table.col_keys);
    let n_values = query.values.len();
    let n_cols = table.col_keys.len();

    let (headers, cells_of): (Vec<String>, Vec<Vec<String>>) = if n_cols == 0 {
        let headers = query.values.iter().map(value_label).collect();
        let mut cells = Vec::new();
        for (ri, _) in row_labels.iter().enumerate() {
            let mut row = Vec::with_capacity(n_values);
            for vi in 0..n_values {
                let v = table.cells.get(vi).and_then(|g| g.get(ri)).and_then(|r| r.first()).copied().flatten();
                row.push(fmt_cell(v));
            }
            cells.push(row);
        }
        (headers, cells)
    } else {
        let multi_value = n_values > 1;
        let mut headers = Vec::new();
        for ck in &col_labels {
            for vf in &query.values {
                headers.push(if multi_value { format!("{ck} \u{2014} {}", value_label(vf)) } else { ck.clone() });
            }
        }
        let mut cells = Vec::new();
        for ri in 0..row_labels.len() {
            let mut row = Vec::new();
            for ci in 0..n_cols {
                for vi in 0..n_values {
                    let v = table.cells.get(vi).and_then(|g| g.get(ri)).and_then(|r| r.get(ci)).copied().flatten();
                    row.push(fmt_cell(v));
                }
            }
            cells.push(row);
        }
        (headers, cells)
    };

    let rows: Vec<TableRow> = row_labels.into_iter().zip(cells_of).map(|(label, cells)| TableRow { label, cells }).collect();

    let footer = if n_values == 0 {
        None
    } else if n_cols == 0 {
        Some(query.values.iter().enumerate().map(|(vi, _)| fmt_cell(table.totals.get(vi).copied().flatten())).collect())
    } else {
        let mut out = Vec::new();
        for ci in 0..n_cols {
            for vi in 0..n_values {
                let mut sum = 0.0f64;
                let mut any = false;
                for ri in 0..table.row_keys.len() {
                    if let Some(v) = table.cells.get(vi).and_then(|g| g.get(ri)).and_then(|r| r.get(ci)).copied().flatten() {
                        sum += v;
                        any = true;
                    }
                }
                out.push(fmt_cell(any.then_some(sum)));
            }
        }
        Some(out)
    };
    if table.row_keys.is_empty() {
        notes.push("the pivot has no rows".into());
    }
    let leading_header = if query.rows.is_empty() { "Row".to_string() } else { query.rows.join(" / ") };
    TableData { leading_header, headers, rows, footer, notes }
}

fn parse_color(c: &str, fallback: Rgba) -> Rgba {
    Rgba::from_hex(c).unwrap_or(fallback)
}

fn is_dark(c: Rgba) -> bool {
    let lum = 0.299 * c.0[0] as f32 + 0.587 * c.0[1] as f32 + 0.114 * c.0[2] as f32;
    lum < 110.0
}

fn default_text(c: Rgba) -> Rgba {
    if is_dark(c) { Rgba::rgb(255, 255, 255) } else { Rgba::rgb(17, 24, 39) }
}

fn merged_text(base: &TextStyle, band: &TextStyle, class: &ColumnClass) -> TextStyle {
    base.merged_with(&class.text).merged_with(band)
}

fn looks_numeric(s: &str) -> bool {
    let t = s.trim();
    !t.is_empty() && t.parse::<f64>().is_ok()
}

fn border_extent(b: &Border, min_dim: f32) -> f32 {
    let width = b.width.max(0.1);
    match b.style {
        BorderStyle::Single => width / 2.0,
        BorderStyle::Double => {
            let off = (width + 0.8).min(min_dim / 4.0).max(0.6);
            off / 2.0 + 0.4
        }
    }
}

fn draw_borders(prims: &mut Vec<Prim>, x: f32, y: f32, w: f32, h: f32, borders: &Borders) {
    let mut line = |x1: f32, y1: f32, x2: f32, y2: f32, b: &Border| {
        let color = parse_color(&b.color, Rgba::rgb(160, 166, 176));
        let width = b.width.max(0.1);
        match b.style {
            BorderStyle::Single => prims.push(Prim::Line { x1, y1, x2, y2, stroke: color, width }),
            BorderStyle::Double => {
                let off = (width + 0.8).min(h.min(w) / 4.0).max(0.6);
                let horizontal = (y1 - y2).abs() < 0.001;
                if horizontal {
                    prims.push(Prim::Line { x1, y1: y1 - off / 2.0, x2, y2: y2 - off / 2.0, stroke: color, width: 0.8 });
                    prims.push(Prim::Line { x1, y1: y1 + off / 2.0, x2, y2: y2 + off / 2.0, stroke: color, width: 0.8 });
                } else {
                    prims.push(Prim::Line { x1: x1 - off / 2.0, y1, x2: x2 - off / 2.0, y2, stroke: color, width: 0.8 });
                    prims.push(Prim::Line { x1: x1 + off / 2.0, y1, x2: x2 + off / 2.0, y2, stroke: color, width: 0.8 });
                }
            }
        }
    };
    let min_dim = w.min(h);
    if let Some(b) = &borders.top {
        let s = border_extent(b, min_dim);
        line(x + s, y + s, x + w - s, y + s, b);
    }
    if let Some(b) = &borders.bottom {
        let s = border_extent(b, min_dim);
        line(x + s, y + h - s, x + w - s, y + h - s, b);
    }
    if let Some(b) = &borders.left {
        let s = border_extent(b, min_dim);
        line(x + s, y + s, x + s, y + h - s, b);
    }
    if let Some(b) = &borders.right {
        let s = border_extent(b, min_dim);
        line(x + w - s, y + s, x + w - s, y + h - s, b);
    }
}

/// Render a table into primitives at `(x, y)`, using `style.geometry.width`.
/// The result is guaranteed to stay inside the computed table bounds.
pub fn render_table(data: &TableData, style: &TableStyle, x: f32, y: f32, measure: &dyn Measure) -> Vec<Prim> {
    let g = &style.geometry;
    let w = g.width.max(1.0);
    let n_cols = 1 + data.headers.len();
    let leading_w = if n_cols == 1 { w } else { w * g.leading_fraction.clamp(0.05, 0.8) };
    let data_w = if n_cols > 1 { (w - leading_w) / (n_cols - 1) as f32 } else { 0.0 };
    let col_x = |ci: usize| -> f32 { if ci == 0 { x } else { x + leading_w + data_w * (ci - 1) as f32 } };
    let col_w = |ci: usize| -> f32 { if ci == 0 { leading_w } else { data_w } };
    let show_footer = style.show_footer && data.footer.is_some();
    let total_h = g.header_height + g.row_height * data.rows.len() as f32 + if show_footer { g.footer_height } else { 0.0 };

    let mut fills: Vec<Prim> = Vec::new();
    let mut borders: Vec<Prim> = Vec::new();
    let mut texts: Vec<Prim> = Vec::new();

    let mut draw_cell =
        |ci: usize, cy: f32, ch: f32, band: &BandStyle, base: &TextStyle, class: &ColumnClass, text: &str, numeric: bool, is_header: bool| {
            let cx = col_x(ci);
            let cw = col_w(ci);
            let fill_hex = band.fill.clone().or_else(|| class.fill.clone());
            let mut fill_color = None;
            if let Some(hex) = &fill_hex {
                let c = parse_color(hex, Rgba::rgb(255, 255, 255));
                fill_color = Some(c);
                fills.push(Prim::Rect(RectPrim { x: cx, y: cy, w: cw, h: ch, fill: Some(c), stroke: None, stroke_width: 0.0 }));
            }
            draw_borders(&mut borders, cx, cy, cw, ch, &band.borders);
            let t = merged_text(base, &band.text, class);
            let size = t.size.unwrap_or(12.0).clamp(4.0, 200.0);
            let color = t
                .color
                .as_deref()
                .map(|c| parse_color(c, default_text(fill_color.unwrap_or(Rgba::rgb(255, 255, 255)))))
                .unwrap_or_else(|| default_text(fill_color.unwrap_or(Rgba::rgb(255, 255, 255))));
            let align = match t.align {
                Some(TextAlign::Left) => HAlign::Left,
                Some(TextAlign::Center) => HAlign::Center,
                Some(TextAlign::Right) => HAlign::Right,
                None => {
                    if is_header {
                        HAlign::Center
                    } else if ci == 0 {
                        HAlign::Left
                    } else if numeric {
                        HAlign::Right
                    } else {
                        HAlign::Left
                    }
                }
            };
            let max_w = (cw - g.padding * 2.0).max(1.0);
            let shown = fit_text(text, size, t.bold, max_w, measure);
            let tx = match align {
                HAlign::Left => cx + g.padding,
                HAlign::Center => cx + cw / 2.0,
                HAlign::Right => cx + cw - g.padding,
            };
            texts.push(Prim::Text(TextPrim {
                x: tx,
                y: cy + ch / 2.0,
                text: shown,
                size,
                color,
                bold: t.bold,
                italic: t.italic,
                align,
                valign: VAlign::Middle,
            }));
        };

    // Header band.
    let header_y = y;
    for ci in 0..n_cols {
        let text = if ci == 0 { data.leading_header.as_str() } else { data.headers.get(ci - 1).map_or("", String::as_str) };
        let class = if ci == 0 { &style.leading } else { &style.columns };
        draw_cell(ci, header_y, g.header_height, &style.header, &style.header.text, class, text, false, true);
    }
    // Body rows.
    for (ri, row) in data.rows.iter().enumerate() {
        let ry = y + g.header_height + g.row_height * ri as f32;
        for ci in 0..n_cols {
            let text = if ci == 0 { row.label.as_str() } else { row.cells.get(ci - 1).map_or("", String::as_str) };
            let class = if ci == 0 { &style.leading } else { &style.columns };
            let zebra = ri % 2 == 1 && ci >= style.body.zebra_from_col;
            let body_fill = if zebra { style.body.alternate_fill.clone().or_else(|| style.body.fill.clone()) } else { style.body.fill.clone() };
            let body_band = BandStyle { fill: body_fill, text: style.body.text.clone(), borders: style.body.borders.clone() };
            draw_cell(ci, ry, g.row_height, &body_band, &style.body.text, class, text, looks_numeric(text), false);
        }
    }
    // Footer band.
    if show_footer && let Some(footer) = &data.footer {
        let fy = y + g.header_height + g.row_height * data.rows.len() as f32;
        for ci in 0..n_cols {
            let text = if ci == 0 { "Total" } else { footer.get(ci - 1).map_or("", String::as_str) };
            let class = if ci == 0 { &style.leading } else { &style.columns };
            draw_cell(ci, fy, g.footer_height, &style.footer, &style.footer.text, class, text, looks_numeric(text), false);
        }
    }
    let mut out = fills;
    out.extend(borders);
    out.extend(texts);
    let _ = total_h;
    out
}

/// Bounds helper for tests/callers: the frame a rendered table occupies.
pub fn table_bounds(data: &TableData, style: &TableStyle, x: f32, y: f32) -> Frame {
    let g = &style.geometry;
    let rows = data.rows.len() as f32;
    let h = g.header_height + g.row_height * rows + if style.show_footer && data.footer.is_some() { g.footer_height } else { 0.0 };
    Frame { x, y, w: g.width, h }
}

/// Convenience for the canvas adapter / tests: validate every primitive is
/// finite and inside `frame`.
pub fn validate_prims(prims: &[Prim], frame: &Frame, measure: &dyn Measure) -> Result<BBox, String> {
    let mut union: Option<BBox> = None;
    for p in prims {
        let Some(b) = crate::prim::prim_bbox(p, measure) else {
            return Err("a primitive has non-finite geometry".into());
        };
        if !b.is_finite() {
            return Err("a primitive has non-finite bounds".into());
        }
        if !b.inside(&frame.bbox()) {
            return Err(format!("primitive at ({}, {}) escapes frame", b.x, b.y));
        }
        union = Some(match union {
            Some(u) => u.union(&b),
            None => b,
        });
    }
    union.ok_or_else(|| "no primitives".into())
}

/// Draw a tiny scale/legend for tables? Not needed; keep the default measure
/// available for callers that don't have a font metric.
pub fn render_table_approx(data: &TableData, style: &TableStyle, x: f32, y: f32) -> Vec<Prim> {
    render_table(data, style, x, y, &ApproxMeasure)
}
