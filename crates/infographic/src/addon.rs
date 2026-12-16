//! Addon catalog: scan `<addon_root>/<name>/addon.toml` plus its
//! `table-styles/*.json`, `chart-styles/*.json` and `svg/*.svg` (Fase 2).
//!
//! Invalid addons/styles are skipped with a warning; they never stop the app
//! or panic. Unknown JSON fields are ignored (serde default), and a style with
//! a newer `schema_version` is skipped. Hostile inputs (deep JSON, wrong field
//! types, oversized files, broken SVG) are bounded and reported.

use std::fs;
use std::path::{Path, PathBuf};

use serde::Deserialize;

use crate::style::{ChartStyle, SCHEMA_VERSION, TableStyle};

/// Largest manifest we read.
pub const MAX_MANIFEST_BYTES: u64 = 64 << 10;
/// Largest style JSON we read; bigger files are skipped with a warning.
pub const MAX_STYLE_JSON_BYTES: u64 = 1 << 20;
/// Largest addon SVG we read.
pub const MAX_SVG_BYTES: u64 = 4 << 20;
/// Largest number of files scanned inside one addon directory.
pub const MAX_ADDON_FILES: usize = 2_000;
/// Manifest schema version understood.
pub const MANIFEST_VERSION: u32 = 1;

/// Where a style came from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StyleOrigin {
    Builtin,
    Addon { addon: String },
}

/// A table style in the catalog.
#[derive(Clone, Debug, PartialEq)]
pub struct NamedTableStyle {
    pub id: String,
    pub name: String,
    pub origin: StyleOrigin,
    pub style: TableStyle,
}

/// A chart style in the catalog.
#[derive(Clone, Debug, PartialEq)]
pub struct NamedChartStyle {
    pub id: String,
    pub name: String,
    pub origin: StyleOrigin,
    pub style: ChartStyle,
}

/// Metadata of one scanned addon.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AddonInfo {
    pub name: String,
    pub version: String,
    pub author: String,
    pub description: String,
    pub path: PathBuf,
    pub table_styles: usize,
    pub chart_styles: usize,
    pub svgs: usize,
}

/// The style picker's catalog: built-ins first, then addons, plus warnings.
#[derive(Clone, Debug, Default)]
pub struct StyleCatalog {
    pub table_styles: Vec<NamedTableStyle>,
    pub chart_styles: Vec<NamedChartStyle>,
    pub addons: Vec<AddonInfo>,
    pub warnings: Vec<String>,
}

#[derive(Debug, Deserialize)]
#[serde(default)]
struct Manifest {
    name: Option<String>,
    version: Option<String>,
    author: Option<String>,
    description: Option<String>,
    #[serde(default = "manifest_version")]
    manifest_version: u32,
    #[serde(default = "schema_version")]
    schema_version: u32,
}

fn manifest_version() -> u32 {
    MANIFEST_VERSION
}
fn schema_version() -> u32 {
    SCHEMA_VERSION
}

impl Default for Manifest {
    fn default() -> Self {
        Manifest { name: None, version: None, author: None, description: None, manifest_version: MANIFEST_VERSION, schema_version: SCHEMA_VERSION }
    }
}

impl StyleCatalog {
    /// Built-in presets only (no filesystem access).
    pub fn builtin() -> StyleCatalog {
        let mut c = StyleCatalog::default();
        for (id, style) in TableStyle::presets() {
            c.table_styles.push(NamedTableStyle { id: id.to_string(), name: style.name.clone(), origin: StyleOrigin::Builtin, style });
        }
        for (id, style) in ChartStyle::presets() {
            c.chart_styles.push(NamedChartStyle { id: id.to_string(), name: style.name.clone(), origin: StyleOrigin::Builtin, style });
        }
        c
    }

    /// Scan the given addon roots (app first, then user) and return the
    /// catalog. Missing roots are fine; unreadable/invalid entries become
    /// warnings.
    pub fn scan(roots: &[PathBuf]) -> StyleCatalog {
        let mut c = StyleCatalog::builtin();
        let mut seen_addons: Vec<String> = Vec::new();
        for root in roots {
            scan_root(root, &mut c, &mut seen_addons);
        }
        c
    }

    /// Rescan from scratch (same as [`StyleCatalog::scan`]).
    pub fn rescan(roots: &[PathBuf]) -> StyleCatalog {
        StyleCatalog::scan(roots)
    }

    pub fn table_style(&self, id: &str) -> Option<&TableStyle> {
        self.table_styles.iter().find(|s| s.id == id).map(|s| &s.style)
    }

    pub fn chart_style(&self, id: &str) -> Option<&ChartStyle> {
        self.chart_styles.iter().find(|s| s.id == id).map(|s| &s.style)
    }

    /// Only addon table styles (used by the picker's addon section/tests).
    pub fn addon_table_styles(&self) -> impl Iterator<Item = &NamedTableStyle> {
        self.table_styles.iter().filter(|s| matches!(s.origin, StyleOrigin::Addon { .. }))
    }

    pub fn addon_chart_styles(&self) -> impl Iterator<Item = &NamedChartStyle> {
        self.chart_styles.iter().filter(|s| matches!(s.origin, StyleOrigin::Addon { .. }))
    }
}

fn scan_root(root: &Path, cat: &mut StyleCatalog, seen: &mut Vec<String>) {
    if !root.exists() {
        return;
    }
    if !root.is_dir() {
        cat.warnings.push(format!("addon root {} is not a directory; skipped", root.display()));
        return;
    }
    let entries = match fs::read_dir(root) {
        Ok(e) => e,
        Err(e) => {
            cat.warnings.push(format!("cannot read addon root {}: {e}", root.display()));
            return;
        }
    };
    let mut dirs: Vec<PathBuf> = entries.filter_map(Result::ok).map(|e| e.path()).filter(|p| p.is_dir()).collect();
    dirs.sort();
    for dir in dirs {
        let folder = dir.file_name().and_then(|s| s.to_str()).unwrap_or("addon").to_string();
        if seen.contains(&folder) {
            cat.warnings.push(format!("duplicate addon name {folder:?}; later copy skipped"));
            continue;
        }
        scan_addon(&dir, &folder, cat, seen);
    }
}

fn scan_addon(dir: &Path, folder: &str, cat: &mut StyleCatalog, seen: &mut Vec<String>) {
    let manifest_path = dir.join("addon.toml");
    let manifest = match fs::metadata(&manifest_path) {
        Ok(m) if m.len() > MAX_MANIFEST_BYTES => {
            cat.warnings.push(format!("addon {folder}: addon.toml exceeds {MAX_MANIFEST_BYTES} bytes; addon skipped"));
            return;
        }
        Ok(_) => match fs::read_to_string(&manifest_path) {
            Ok(text) => match toml::from_str::<Manifest>(&text) {
                Ok(m) => m,
                Err(e) => {
                    cat.warnings.push(format!("addon {folder}: invalid addon.toml ({e}); addon skipped"));
                    return;
                }
            },
            Err(e) => {
                cat.warnings.push(format!("addon {folder}: cannot read addon.toml ({e}); addon skipped"));
                return;
            }
        },
        Err(_) => {
            cat.warnings.push(format!("addon {folder}: missing addon.toml; addon skipped"));
            return;
        }
    };
    if manifest.manifest_version == 0 || manifest.manifest_version > MANIFEST_VERSION {
        cat.warnings.push(format!("addon {folder}: unsupported manifest_version {}; addon skipped", manifest.manifest_version));
        return;
    }
    if manifest.schema_version == 0 || manifest.schema_version > SCHEMA_VERSION {
        cat.warnings.push(format!("addon {folder}: unsupported schema_version {}; addon skipped", manifest.schema_version));
        return;
    }
    let name = manifest.name.filter(|n| !n.trim().is_empty()).unwrap_or_else(|| folder.to_string());
    if seen.contains(&name) {
        cat.warnings.push(format!("addon {folder}: duplicate addon name {name:?}; skipped"));
        return;
    }
    seen.push(name.clone());

    let mut info = AddonInfo {
        name: name.clone(),
        version: manifest.version.unwrap_or_default(),
        author: manifest.author.unwrap_or_default(),
        description: manifest.description.unwrap_or_default(),
        path: dir.to_path_buf(),
        table_styles: 0,
        chart_styles: 0,
        svgs: 0,
    };

    // table styles
    for (path, stem) in list_files(&dir.join("table-styles"), "json", folder, cat) {
        let Some(text) = read_limited(&path, MAX_STYLE_JSON_BYTES, folder, cat) else { continue };
        match serde_json::from_str::<TableStyle>(&text) {
            Ok(mut style) => {
                if style.name.trim().is_empty() {
                    style.name = stem.clone();
                }
                if let Err(e) = style.validate() {
                    cat.warnings.push(format!("addon {folder}: {} skipped: {e}", path.display()));
                    continue;
                }
                let id = format!("addon/{folder}/{stem}");
                cat.table_styles.push(NamedTableStyle { id, name: style.name.clone(), origin: StyleOrigin::Addon { addon: name.clone() }, style });
                info.table_styles += 1;
            }
            Err(e) => cat.warnings.push(format!("addon {folder}: {} is not a valid table style ({e}); skipped", path.display())),
        }
    }
    // chart styles
    for (path, stem) in list_files(&dir.join("chart-styles"), "json", folder, cat) {
        let Some(text) = read_limited(&path, MAX_STYLE_JSON_BYTES, folder, cat) else { continue };
        match serde_json::from_str::<ChartStyle>(&text) {
            Ok(mut style) => {
                if style.name.trim().is_empty() {
                    style.name = stem.clone();
                }
                if let Err(e) = style.validate() {
                    cat.warnings.push(format!("addon {folder}: {} skipped: {e}", path.display()));
                    continue;
                }
                let id = format!("addon/{folder}/{stem}");
                cat.chart_styles.push(NamedChartStyle { id, name: style.name.clone(), origin: StyleOrigin::Addon { addon: name.clone() }, style });
                info.chart_styles += 1;
            }
            Err(e) => cat.warnings.push(format!("addon {folder}: {} is not a valid chart style ({e}); skipped", path.display())),
        }
    }
    // svg assets (validated structurally; used by Fase 3)
    for (path, _stem) in list_files(&dir.join("svg"), "svg", folder, cat) {
        let Some(text) = read_limited(&path, MAX_SVG_BYTES, folder, cat) else { continue };
        let lower = text.to_ascii_lowercase();
        if !lower.contains("<svg") || !lower.contains("</svg>") {
            cat.warnings.push(format!("addon {folder}: {} is not a well-formed SVG; skipped", path.display()));
            continue;
        }
        info.svgs += 1;
    }
    cat.addons.push(info);
}

fn list_files(dir: &Path, ext: &str, addon: &str, cat: &mut StyleCatalog) -> Vec<(PathBuf, String)> {
    let mut out = Vec::new();
    if !dir.exists() {
        return out;
    }
    let entries = match fs::read_dir(dir) {
        Ok(e) => e,
        Err(e) => {
            cat.warnings.push(format!("addon {addon}: cannot read {}: {e}", dir.display()));
            return out;
        }
    };
    let mut files: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| p.is_file())
        .filter(|p| p.extension().and_then(|s| s.to_str()).is_some_and(|e| e.eq_ignore_ascii_case(ext)))
        .collect();
    files.sort();
    for path in files.into_iter().take(MAX_ADDON_FILES) {
        let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("style").to_string();
        out.push((path, stem));
    }
    out
}

fn read_limited(path: &Path, limit: u64, addon: &str, cat: &mut StyleCatalog) -> Option<String> {
    match fs::metadata(path) {
        Ok(m) if m.len() > limit => {
            cat.warnings.push(format!("addon {addon}: {} exceeds {limit} bytes; skipped", path.display()));
            None
        }
        Ok(_) => match fs::read(path) {
            Ok(bytes) => match String::from_utf8(bytes) {
                Ok(s) => Some(s),
                Err(_) => {
                    cat.warnings.push(format!("addon {addon}: {} is not UTF-8; skipped", path.display()));
                    None
                }
            },
            Err(e) => {
                cat.warnings.push(format!("addon {addon}: cannot read {}: {e}", path.display()));
                None
            }
        },
        Err(e) => {
            cat.warnings.push(format!("addon {addon}: cannot stat {}: {e}", path.display()));
            None
        }
    }
}
