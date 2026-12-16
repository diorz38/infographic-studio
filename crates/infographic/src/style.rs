//! Versioned JSON style schemas for table and chart objects (Fase 2).
//!
//! Unknown fields are ignored so a newer addon style still loads in an older
//! app. A style's `schema_version` above [`SCHEMA_VERSION`] is refused by
//! [`TableStyle::validate`] / [`ChartStyle::validate`] (the addon catalog
//! skips it with a warning). Colours are `#rgb`, `#rrggbb` or `#rrggbbaa`.

use serde::{Deserialize, Serialize};

use crate::prim::Rgba;

/// Current style schema version.
pub const SCHEMA_VERSION: u32 = 1;

fn one() -> u32 {
    1
}

/// Text alignment inside a table cell.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum TextAlign {
    Left,
    Center,
    Right,
}

/// Text styling overrides; `None` inherits from the style/preset.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TextStyle {
    pub bold: bool,
    pub italic: bool,
    pub color: Option<String>,
    pub size: Option<f32>,
    pub align: Option<TextAlign>,
}

impl TextStyle {
    /// Merge overrides from `other` on top of `self`.
    pub fn merged_with(&self, other: &TextStyle) -> TextStyle {
        TextStyle {
            bold: self.bold || other.bold,
            italic: self.italic || other.italic,
            color: other.color.clone().or_else(|| self.color.clone()),
            size: other.size.or(self.size),
            align: other.align.or(self.align),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum BorderStyle {
    #[default]
    Single,
    Double,
}

/// One border side.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Border {
    pub width: f32,
    pub color: String,
    pub style: BorderStyle,
}

impl Default for Border {
    fn default() -> Self {
        Border { width: 1.0, color: "#d0d7de".into(), style: BorderStyle::Single }
    }
}

/// Border sides per band/cell. Missing sides draw nothing.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Borders {
    pub top: Option<Border>,
    pub right: Option<Border>,
    pub bottom: Option<Border>,
    pub left: Option<Border>,
}

/// A full-width band (header or footer): fill, text and borders per side.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct BandStyle {
    pub fill: Option<String>,
    pub text: TextStyle,
    pub borders: Borders,
}

/// Body rows: fill, zebra fill, the first column where zebra starts, text and
/// per-side borders. `zebra_from_col` indexes table columns including the
/// leading column (so 1 skips the leading column).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct BodyStyle {
    pub fill: Option<String>,
    pub alternate_fill: Option<String>,
    pub zebra_from_col: usize,
    pub text: TextStyle,
    pub borders: Borders,
}

/// A column class (leading row-label column, or data columns).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ColumnClass {
    pub fill: Option<String>,
    pub text: TextStyle,
}

/// Table geometry in points/pixels of document space.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TableGeometry {
    pub width: f32,
    pub row_height: f32,
    pub header_height: f32,
    pub footer_height: f32,
    pub padding: f32,
    /// Fraction of `width` given to the leading column (clamped to 0.05..0.8).
    pub leading_fraction: f32,
}

impl Default for TableGeometry {
    fn default() -> Self {
        TableGeometry { width: 640.0, row_height: 26.0, header_height: 30.0, footer_height: 28.0, padding: 6.0, leading_fraction: 0.28 }
    }
}

/// A complete table design (schema version 1).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TableStyle {
    #[serde(default = "one")]
    pub schema_version: u32,
    pub name: String,
    pub header: BandStyle,
    pub body: BodyStyle,
    pub footer: BandStyle,
    pub leading: ColumnClass,
    pub columns: ColumnClass,
    pub geometry: TableGeometry,
    pub show_footer: bool,
}

impl Default for TableStyle {
    fn default() -> Self {
        TableStyle {
            schema_version: SCHEMA_VERSION,
            name: "default".into(),
            header: BandStyle {
                fill: None,
                text: TextStyle { bold: true, color: Some("#111827".into()), ..Default::default() },
                borders: Borders { bottom: Some(Border { width: 1.5, color: "#111827".into(), style: BorderStyle::Single }), ..Default::default() },
            },
            body: BodyStyle {
                borders: Borders { bottom: Some(Border { width: 0.75, color: "#e5e7eb".into(), style: BorderStyle::Single }), ..Default::default() },
                ..BodyStyle::default()
            },
            footer: BandStyle {
                text: TextStyle { bold: true, color: Some("#111827".into()), ..Default::default() },
                borders: Borders { top: Some(Border { width: 1.0, color: "#9ca3af".into(), style: BorderStyle::Single }), ..Default::default() },
                ..BandStyle::default()
            },
            leading: ColumnClass { fill: None, text: TextStyle { bold: false, ..Default::default() } },
            columns: ColumnClass::default(),
            geometry: TableGeometry::default(),
            show_footer: true,
        }
    }
}

/// Built-in table design ids, in picker order.
pub const TABLE_PRESETS: [&str; 5] = ["minimal", "zebra", "report", "bold-header", "total-line"];

impl TableStyle {
    /// One of the five built-in designs. Unknown names return the default.
    pub fn preset(id: &str) -> TableStyle {
        let mut s = TableStyle { name: id.to_string(), ..TableStyle::default() };
        match id {
            "minimal" => {
                s.header = BandStyle {
                    text: TextStyle { bold: true, color: Some("#111827".into()), ..Default::default() },
                    borders: Borders {
                        bottom: Some(Border { width: 1.0, color: "#111827".into(), style: BorderStyle::Single }),
                        ..Default::default()
                    },
                    ..BandStyle::default()
                };
                s.body = BodyStyle {
                    borders: Borders {
                        bottom: Some(Border { width: 0.5, color: "#d1d5db".into(), style: BorderStyle::Single }),
                        ..Default::default()
                    },
                    ..BodyStyle::default()
                };
                s.footer = BandStyle {
                    text: TextStyle { bold: true, ..Default::default() },
                    borders: Borders { top: Some(Border { width: 1.0, color: "#111827".into(), style: BorderStyle::Single }), ..Default::default() },
                    ..BandStyle::default()
                };
                s.geometry.width = 600.0;
            }
            "zebra" => {
                s.header = BandStyle {
                    fill: Some("#f3f4f6".into()),
                    text: TextStyle { bold: true, color: Some("#111827".into()), ..Default::default() },
                    borders: Borders {
                        bottom: Some(Border { width: 1.0, color: "#9ca3af".into(), style: BorderStyle::Single }),
                        ..Default::default()
                    },
                };
                s.body = BodyStyle {
                    fill: Some("#ffffff".into()),
                    alternate_fill: Some("#f1f5f9".into()),
                    zebra_from_col: 0,
                    text: TextStyle::default(),
                    borders: Borders::default(),
                };
                s.leading.text = TextStyle { bold: true, ..Default::default() };
                s.footer.fill = Some("#f8fafc".into());
                s.footer.text = TextStyle { bold: true, ..Default::default() };
                s.footer.borders.top = Some(Border { width: 1.0, color: "#9ca3af".into(), style: BorderStyle::Single });
            }
            "report" => {
                s.header = BandStyle {
                    fill: Some("#1f4e79".into()),
                    text: TextStyle { bold: true, color: Some("#ffffff".into()), align: Some(TextAlign::Center), ..Default::default() },
                    borders: Borders {
                        top: Some(Border { width: 1.0, color: "#1f4e79".into(), style: BorderStyle::Single }),
                        bottom: Some(Border { width: 1.5, color: "#1f4e79".into(), style: BorderStyle::Single }),
                        ..Default::default()
                    },
                };
                s.leading =
                    ColumnClass { fill: Some("#eaf1f8".into()), text: TextStyle { bold: true, color: Some("#1f4e79".into()), ..Default::default() } };
                s.columns = ColumnClass { fill: Some("#ffffff".into()), text: TextStyle::default() };
                s.body = BodyStyle {
                    fill: None,
                    alternate_fill: Some("#f8fbff".into()),
                    zebra_from_col: 1,
                    text: TextStyle::default(),
                    borders: Borders {
                        bottom: Some(Border { width: 0.5, color: "#cbd5e1".into(), style: BorderStyle::Single }),
                        ..Default::default()
                    },
                };
                s.footer = BandStyle {
                    fill: Some("#dbe8f5".into()),
                    text: TextStyle { bold: true, color: Some("#1f4e79".into()), ..Default::default() },
                    borders: Borders {
                        top: Some(Border { width: 1.25, color: "#1f4e79".into(), style: BorderStyle::Single }),
                        bottom: Some(Border { width: 1.0, color: "#1f4e79".into(), style: BorderStyle::Single }),
                        ..Default::default()
                    },
                };
                s.geometry.width = 680.0;
                s.geometry.leading_fraction = 0.26;
                s.show_footer = true;
            }
            "bold-header" => {
                s.header = BandStyle {
                    fill: Some("#111827".into()),
                    text: TextStyle { bold: true, color: Some("#ffffff".into()), ..Default::default() },
                    borders: Borders::default(),
                };
                s.body = BodyStyle {
                    fill: Some("#ffffff".into()),
                    alternate_fill: Some("#f9fafb".into()),
                    zebra_from_col: 0,
                    text: TextStyle::default(),
                    borders: Borders {
                        bottom: Some(Border { width: 0.5, color: "#e5e7eb".into(), style: BorderStyle::Single }),
                        ..Default::default()
                    },
                };
                s.footer = BandStyle {
                    fill: Some("#f3f4f6".into()),
                    text: TextStyle { bold: true, ..Default::default() },
                    borders: Borders { top: Some(Border { width: 1.0, color: "#111827".into(), style: BorderStyle::Single }), ..Default::default() },
                };
            }
            "total-line" => {
                s.header = BandStyle {
                    fill: None,
                    text: TextStyle { bold: true, ..Default::default() },
                    borders: Borders {
                        bottom: Some(Border { width: 1.5, color: "#111827".into(), style: BorderStyle::Single }),
                        ..Default::default()
                    },
                };
                s.body = BodyStyle {
                    text: TextStyle::default(),
                    borders: Borders {
                        bottom: Some(Border { width: 0.5, color: "#e5e7eb".into(), style: BorderStyle::Single }),
                        ..Default::default()
                    },
                    ..BodyStyle::default()
                };
                s.footer = BandStyle {
                    fill: Some("#fafafa".into()),
                    text: TextStyle { bold: true, ..Default::default() },
                    borders: Borders { top: Some(Border { width: 1.0, color: "#111827".into(), style: BorderStyle::Double }), ..Default::default() },
                };
                s.show_footer = true;
            }
            _ => {}
        }
        s
    }

    /// All five built-in designs with their ids.
    pub fn presets() -> Vec<(&'static str, TableStyle)> {
        TABLE_PRESETS.iter().map(|id| (*id, TableStyle::preset(id))).collect()
    }

    /// Structural validation; returns a human-readable reason on failure.
    pub fn validate(&self) -> Result<(), String> {
        if self.schema_version == 0 || self.schema_version > SCHEMA_VERSION {
            return Err(format!("unsupported table schema_version {}", self.schema_version));
        }
        if !self.geometry.width.is_finite() || self.geometry.width <= 0.0 {
            return Err("table width must be a positive finite number".into());
        }
        for (label, v) in [
            ("row_height", self.geometry.row_height),
            ("header_height", self.geometry.header_height),
            ("footer_height", self.geometry.footer_height),
            ("padding", self.geometry.padding),
            ("leading_fraction", self.geometry.leading_fraction),
        ] {
            if !v.is_finite() || v <= 0.0 {
                return Err(format!("table geometry {label} must be positive"));
            }
        }
        let check = |c: &Option<String>, what: &str| -> Result<(), String> {
            if let Some(hex) = c
                && Rgba::from_hex(hex).is_none()
            {
                return Err(format!("{what}: invalid colour {hex:?}"));
            }
            Ok(())
        };
        check(&self.header.fill, "header.fill")?;
        check(&self.body.fill, "body.fill")?;
        check(&self.body.alternate_fill, "body.alternate_fill")?;
        check(&self.footer.fill, "footer.fill")?;
        check(&self.leading.fill, "leading.fill")?;
        check(&self.columns.fill, "columns.fill")?;
        for (name, borders) in [("header", &self.header.borders), ("body", &self.body.borders), ("footer", &self.footer.borders)] {
            for (side, b) in [("top", &borders.top), ("right", &borders.right), ("bottom", &borders.bottom), ("left", &borders.left)] {
                if let Some(b) = b {
                    if !b.width.is_finite() || b.width < 0.0 {
                        return Err(format!("{name}.borders.{side}.width must be non-negative"));
                    }
                    if Rgba::from_hex(&b.color).is_none() {
                        return Err(format!("{name}.borders.{side}: invalid colour {:?}", b.color));
                    }
                }
            }
        }
        Ok(())
    }
}

/// Legend position for charts.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum LegendPosition {
    Top,
    Right,
    Bottom,
    Hidden,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ChartTextStyle {
    pub color: String,
    pub size: f32,
    pub bold: bool,
}

impl Default for ChartTextStyle {
    fn default() -> Self {
        ChartTextStyle { color: "#374151".into(), size: 11.0, bold: false }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AxisStyle {
    pub color: String,
    pub width: f32,
    pub show: bool,
}

impl Default for AxisStyle {
    fn default() -> Self {
        AxisStyle { color: "#6b7280".into(), width: 1.0, show: true }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct GridStyle {
    pub color: String,
    pub width: f32,
    pub show: bool,
}

impl Default for GridStyle {
    fn default() -> Self {
        GridStyle { color: "#e5e7eb".into(), width: 0.75, show: true }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct LegendStyle {
    pub show: bool,
    pub position: LegendPosition,
    pub text_size: f32,
    pub gap: f32,
}

impl Default for LegendStyle {
    fn default() -> Self {
        LegendStyle { show: true, position: LegendPosition::Right, text_size: 11.0, gap: 8.0 }
    }
}

/// Marker shape for line/scatter-like charts.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum MarkerShape {
    Circle,
    Square,
    Diamond,
    Triangle,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct MarkerStyle {
    pub show: bool,
    pub size: f32,
    pub shape: MarkerShape,
}

impl Default for MarkerStyle {
    fn default() -> Self {
        MarkerStyle { show: true, size: 3.0, shape: MarkerShape::Circle }
    }
}

/// A complete chart design (schema version 1).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ChartStyle {
    #[serde(default = "one")]
    pub schema_version: u32,
    pub name: String,
    pub palette: Vec<String>,
    pub axis: AxisStyle,
    pub grid: GridStyle,
    pub label: ChartTextStyle,
    pub legend: LegendStyle,
    pub marker: MarkerStyle,
    pub background: Option<String>,
}

impl Default for ChartStyle {
    fn default() -> Self {
        ChartStyle {
            schema_version: SCHEMA_VERSION,
            name: "default".into(),
            palette: vec![
                "#2563eb".into(),
                "#f97316".into(),
                "#10b981".into(),
                "#a855f7".into(),
                "#ef4444".into(),
                "#14b8a6".into(),
                "#eab308".into(),
                "#64748b".into(),
            ],
            axis: AxisStyle::default(),
            grid: GridStyle::default(),
            label: ChartTextStyle::default(),
            legend: LegendStyle::default(),
            marker: MarkerStyle::default(),
            background: None,
        }
    }
}

pub const CHART_PRESETS: [&str; 3] = ["default", "minimal", "dark"];

impl ChartStyle {
    pub fn preset(id: &str) -> ChartStyle {
        let mut s = ChartStyle { name: id.to_string(), ..ChartStyle::default() };
        match id {
            "minimal" => {
                s.grid.show = false;
                s.axis.color = "#9ca3af".into();
                s.legend.show = false;
                s.background = None;
            }
            "dark" => {
                s.background = Some("#111827".into());
                s.axis.color = "#9ca3af".into();
                s.grid.color = "#374151".into();
                s.label.color = "#e5e7eb".into();
                s.palette = vec![
                    "#60a5fa".into(),
                    "#fb923c".into(),
                    "#34d399".into(),
                    "#c084fc".into(),
                    "#f87171".into(),
                    "#2dd4bf".into(),
                    "#facc15".into(),
                    "#94a3b8".into(),
                ];
            }
            _ => {}
        }
        s
    }

    pub fn presets() -> Vec<(&'static str, ChartStyle)> {
        CHART_PRESETS.iter().map(|id| (*id, ChartStyle::preset(id))).collect()
    }

    /// A palette colour by index (cycles).
    pub fn color(&self, index: usize) -> Rgba {
        let fallback = "#2563eb";
        self.palette
            .get(index % self.palette.len().max(1))
            .map_or_else(|| Rgba::from_hex(fallback).unwrap_or(Rgba::rgb(37, 99, 235)), |c| Rgba::from_hex(c).unwrap_or(Rgba::rgb(37, 99, 235)))
    }

    pub fn validate(&self) -> Result<(), String> {
        if self.schema_version == 0 || self.schema_version > SCHEMA_VERSION {
            return Err(format!("unsupported chart schema_version {}", self.schema_version));
        }
        if self.palette.is_empty() {
            return Err("chart palette must not be empty".into());
        }
        for (i, c) in self.palette.iter().enumerate() {
            if Rgba::from_hex(c).is_none() {
                return Err(format!("chart palette[{i}]: invalid colour {c:?}"));
            }
        }
        for (name, c) in [("axis.color", &self.axis.color), ("grid.color", &self.grid.color), ("label.color", &self.label.color)] {
            if Rgba::from_hex(c).is_none() {
                return Err(format!("chart {name}: invalid colour {c:?}"));
            }
        }
        if let Some(bg) = &self.background
            && Rgba::from_hex(bg).is_none()
        {
            return Err(format!("chart background: invalid colour {bg:?}"));
        }
        for (name, v) in [("axis.width", self.axis.width), ("grid.width", self.grid.width), ("label.size", self.label.size)] {
            if !v.is_finite() || v < 0.0 {
                return Err(format!("chart {name} must be a non-negative finite number"));
            }
        }
        Ok(())
    }
}
