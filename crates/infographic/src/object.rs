//! Object model + library (Fase 2).
//!
//! An object stores a [`PivotQuery`] and a design id, never a data snapshot.
//! Rendering resolves the query against the live sources and filter state, so
//! changing a filter updates every linked table and chart. The library saves
//! as JSON and validates on load (id uniqueness, id allocation, and style ids
//! that no longer resolve become warnings, not failures).

use std::collections::HashMap;
use std::collections::hash_map::DefaultHasher;
use std::fmt;
use std::hash::{Hash, Hasher};
use std::io;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::addon::StyleCatalog;
use crate::chart::{ChartKind, chart_from_pivot, render_chart};
use crate::data::Source;
use crate::pivot::{FilterState, PivotQuery, resolve};
use crate::prim::{Frame, Measure, Prim};
use crate::style::{
    AxisStyle, BandStyle, BodyStyle, ChartStyle, ChartTextStyle, ColumnClass, GridStyle, LegendStyle, MarkerStyle, TableGeometry, TableStyle,
};
use crate::table::{render_table, table_from_pivot};

/// Stable id for an object in the library.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct ObjectId(pub u64);

impl fmt::Display for ObjectId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

/// Per-object table slot overrides (`None` = inherit the style).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TableOverrides {
    pub header: Option<BandStyle>,
    pub body: Option<BodyStyle>,
    pub footer: Option<BandStyle>,
    pub leading: Option<ColumnClass>,
    pub columns: Option<ColumnClass>,
    pub geometry: Option<TableGeometry>,
    pub show_footer: Option<bool>,
}

impl TableOverrides {
    pub fn apply(&self, style: &mut TableStyle) {
        if let Some(v) = &self.header {
            style.header = v.clone();
        }
        if let Some(v) = &self.body {
            style.body = v.clone();
        }
        if let Some(v) = &self.footer {
            style.footer = v.clone();
        }
        if let Some(v) = &self.leading {
            style.leading = v.clone();
        }
        if let Some(v) = &self.columns {
            style.columns = v.clone();
        }
        if let Some(v) = &self.geometry {
            style.geometry = v.clone();
        }
        if let Some(v) = self.show_footer {
            style.show_footer = v;
        }
    }

    pub fn is_empty(&self) -> bool {
        self.header.is_none()
            && self.body.is_none()
            && self.footer.is_none()
            && self.leading.is_none()
            && self.columns.is_none()
            && self.geometry.is_none()
            && self.show_footer.is_none()
    }
}

/// Per-object chart slot overrides (`None` = inherit the style).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ChartOverrides {
    pub palette: Option<Vec<String>>,
    pub axis: Option<AxisStyle>,
    pub grid: Option<GridStyle>,
    pub label: Option<ChartTextStyle>,
    pub legend: Option<LegendStyle>,
    pub marker: Option<MarkerStyle>,
    pub background: Option<String>,
}

impl ChartOverrides {
    pub fn apply(&self, style: &mut ChartStyle) {
        if let Some(v) = &self.palette {
            style.palette = v.clone();
        }
        if let Some(v) = &self.axis {
            style.axis = v.clone();
        }
        if let Some(v) = &self.grid {
            style.grid = v.clone();
        }
        if let Some(v) = &self.label {
            style.label = v.clone();
        }
        if let Some(v) = &self.legend {
            style.legend = v.clone();
        }
        if let Some(v) = &self.marker {
            style.marker = v.clone();
        }
        if let Some(v) = &self.background {
            style.background = Some(v.clone());
        }
    }

    pub fn is_empty(&self) -> bool {
        self.palette.is_none()
            && self.axis.is_none()
            && self.grid.is_none()
            && self.label.is_none()
            && self.legend.is_none()
            && self.marker.is_none()
            && self.background.is_none()
    }
}

/// A table object: query + design + overrides.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TableObject {
    pub id: ObjectId,
    pub name: String,
    pub query: PivotQuery,
    pub style: String,
    #[serde(default)]
    pub overrides: TableOverrides,
}

/// A chart object: query + projected kind + design + overrides.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ChartObject {
    pub id: ObjectId,
    pub name: String,
    pub query: PivotQuery,
    pub kind: ChartKind,
    pub style: String,
    #[serde(default)]
    pub overrides: ChartOverrides,
}

/// One saved infographic object.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "kebab-case")]
pub enum ObjectDesign {
    Table(Box<TableObject>),
    Chart(Box<ChartObject>),
}

impl ObjectDesign {
    pub fn id(&self) -> ObjectId {
        match self {
            ObjectDesign::Table(t) => t.id,
            ObjectDesign::Chart(c) => c.id,
        }
    }

    pub fn name(&self) -> &str {
        match self {
            ObjectDesign::Table(t) => &t.name,
            ObjectDesign::Chart(c) => &c.name,
        }
    }

    pub fn set_name(&mut self, name: impl Into<String>) {
        let name = name.into();
        match self {
            ObjectDesign::Table(t) => t.name = name,
            ObjectDesign::Chart(c) => c.name = name,
        }
    }

    pub fn query(&self) -> &PivotQuery {
        match self {
            ObjectDesign::Table(t) => &t.query,
            ObjectDesign::Chart(c) => &c.query,
        }
    }

    pub fn query_mut(&mut self) -> &mut PivotQuery {
        match self {
            ObjectDesign::Table(t) => &mut t.query,
            ObjectDesign::Chart(c) => &mut c.query,
        }
    }

    pub fn style(&self) -> &str {
        match self {
            ObjectDesign::Table(t) => &t.style,
            ObjectDesign::Chart(c) => &c.style,
        }
    }

    pub fn set_style(&mut self, style: impl Into<String>) {
        let style = style.into();
        match self {
            ObjectDesign::Table(t) => t.style = style,
            ObjectDesign::Chart(c) => c.style = style,
        }
    }

    pub fn as_table(&self) -> Option<&TableObject> {
        match self {
            ObjectDesign::Table(t) => Some(t),
            ObjectDesign::Chart(_) => None,
        }
    }

    pub fn as_table_mut(&mut self) -> Option<&mut TableObject> {
        match self {
            ObjectDesign::Table(t) => Some(t),
            ObjectDesign::Chart(_) => None,
        }
    }

    pub fn as_chart(&self) -> Option<&ChartObject> {
        match self {
            ObjectDesign::Chart(c) => Some(c),
            ObjectDesign::Table(_) => None,
        }
    }

    pub fn as_chart_mut(&mut self) -> Option<&mut ChartObject> {
        match self {
            ObjectDesign::Chart(c) => Some(c),
            ObjectDesign::Table(_) => None,
        }
    }
}

/// Errors loading a saved library; callers show the message and keep running.
#[derive(Debug)]
pub enum LibraryError {
    Io(io::Error),
    Parse(serde_json::Error),
    Invalid(String),
}

impl fmt::Display for LibraryError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            LibraryError::Io(e) => write!(f, "cannot read/write the object library: {e}"),
            LibraryError::Parse(e) => write!(f, "the object library is not valid JSON: {e}"),
            LibraryError::Invalid(msg) => write!(f, "the object library is invalid: {msg}"),
        }
    }
}

impl std::error::Error for LibraryError {}

impl From<io::Error> for LibraryError {
    fn from(e: io::Error) -> Self {
        LibraryError::Io(e)
    }
}

impl From<serde_json::Error> for LibraryError {
    fn from(e: serde_json::Error) -> Self {
        LibraryError::Parse(e)
    }
}

/// A saved object library. Objects keep creation order; ids are unique.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ObjectLibrary {
    #[serde(default)]
    pub objects: Vec<ObjectDesign>,
    #[serde(default = "default_next_id")]
    next_id: u64,
}

fn default_next_id() -> u64 {
    1
}

impl Default for ObjectLibrary {
    fn default() -> Self {
        ObjectLibrary { objects: Vec::new(), next_id: 1 }
    }
}

impl ObjectLibrary {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn len(&self) -> usize {
        self.objects.len()
    }

    pub fn is_empty(&self) -> bool {
        self.objects.is_empty()
    }

    pub fn iter(&self) -> impl Iterator<Item = &ObjectDesign> {
        self.objects.iter()
    }

    pub fn iter_mut(&mut self) -> impl Iterator<Item = &mut ObjectDesign> {
        self.objects.iter_mut()
    }

    pub fn get(&self, id: ObjectId) -> Option<&ObjectDesign> {
        self.objects.iter().find(|o| o.id() == id)
    }

    pub fn get_mut(&mut self, id: ObjectId) -> Option<&mut ObjectDesign> {
        self.objects.iter_mut().find(|o| o.id() == id)
    }

    pub fn contains(&self, id: ObjectId) -> bool {
        self.get(id).is_some()
    }

    fn allocate(&mut self) -> ObjectId {
        let id = ObjectId(self.next_id.max(1));
        self.next_id = id.0.saturating_add(1);
        id
    }

    pub fn add_table(&mut self, query: PivotQuery, name: impl Into<String>, style: impl Into<String>) -> ObjectId {
        let id = self.allocate();
        self.objects.push(ObjectDesign::Table(Box::new(TableObject {
            id,
            name: name.into(),
            query,
            style: style.into(),
            overrides: TableOverrides::default(),
        })));
        id
    }

    pub fn add_chart(&mut self, query: PivotQuery, kind: ChartKind, name: impl Into<String>, style: impl Into<String>) -> ObjectId {
        let id = self.allocate();
        self.objects.push(ObjectDesign::Chart(Box::new(ChartObject {
            id,
            name: name.into(),
            query,
            kind,
            style: style.into(),
            overrides: ChartOverrides::default(),
        })));
        id
    }

    pub fn remove(&mut self, id: ObjectId) -> Option<ObjectDesign> {
        let idx = self.objects.iter().position(|o| o.id() == id)?;
        Some(self.objects.remove(idx))
    }

    /// Duplicate an object with a new id; the copy's name gets " (copy)".
    pub fn duplicate(&mut self, id: ObjectId) -> Option<ObjectId> {
        let mut copy = self.get(id)?.clone();
        let new_id = self.allocate();
        let name = format!("{} (copy)", copy.name());
        match &mut copy {
            ObjectDesign::Table(t) => {
                t.id = new_id;
                t.name = name;
            }
            ObjectDesign::Chart(c) => {
                c.id = new_id;
                c.name = name;
            }
        }
        self.objects.push(copy);
        Some(new_id)
    }

    /// Objects whose applied filters touch `col`. `filters` is the live filter
    /// state; an object is linked only when its query lists an enabled filter
    /// on that column.
    pub fn linked_objects_for_column(&self, col: &str, filters: &FilterState) -> Vec<ObjectId> {
        let ids: Vec<_> = filters.filters.iter().filter(|f| f.enabled && f.col == col).map(|f| f.id).collect();
        if ids.is_empty() {
            return Vec::new();
        }
        self.objects.iter().filter(|o| o.query().filters.iter().any(|id| ids.contains(id))).map(ObjectDesign::id).collect()
    }

    /// Validate and normalise a loaded library: ids must be unique, and
    /// `next_id` is raised above every existing id.
    pub fn validate(&mut self) -> Result<(), LibraryError> {
        let mut seen = Vec::with_capacity(self.objects.len());
        for obj in &self.objects {
            let id = obj.id();
            if id.0 == 0 {
                return Err(LibraryError::Invalid("object id 0 is not allowed".into()));
            }
            if seen.contains(&id) {
                return Err(LibraryError::Invalid(format!("duplicate object id {id}")));
            }
            seen.push(id);
        }
        let max_id = seen.iter().map(|id| id.0).max().unwrap_or(0);
        self.next_id = self.next_id.max(max_id.saturating_add(1)).max(1);
        Ok(())
    }

    /// Save as pretty JSON. Writes through a temporary sibling so a crash does
    /// not truncate the previous library.
    pub fn save(&self, path: &Path) -> Result<(), LibraryError> {
        if let Some(parent) = path.parent()
            && !parent.as_os_str().is_empty()
        {
            std::fs::create_dir_all(parent)?;
        }
        let bytes = serde_json::to_vec_pretty(self)?;
        let tmp = path.with_extension("json.tmp");
        std::fs::write(&tmp, bytes)?;
        if let Err(e) = std::fs::rename(&tmp, path) {
            // Windows refuses to replace an existing file with rename.
            if path.exists() {
                std::fs::remove_file(path)?;
                std::fs::rename(&tmp, path)?;
            } else {
                let _ = std::fs::remove_file(&tmp);
                return Err(e.into());
            }
        }
        Ok(())
    }

    /// Load and validate a saved library; a missing file is an I/O error the
    /// caller can treat as "start with an empty library".
    pub fn load(path: &Path) -> Result<ObjectLibrary, LibraryError> {
        let text = std::fs::read_to_string(path)?;
        let mut lib: ObjectLibrary = serde_json::from_str(&text)?;
        lib.validate()?;
        Ok(lib)
    }

    /// Load if present, otherwise an empty library; parse/validation errors
    /// are returned so the GUI can show them instead of silently discarding.
    pub fn load_optional(path: &Path) -> Result<Option<ObjectLibrary>, LibraryError> {
        if !path.exists() {
            return Ok(None);
        }
        ObjectLibrary::load(path).map(Some)
    }
}

/// Options shared by all object renders.
pub struct RenderOptions<'a> {
    pub catalog: &'a StyleCatalog,
    pub frame: Frame,
    pub measure: &'a dyn Measure,
}

/// Result of rendering one object.
#[derive(Clone, Debug)]
pub struct ObjectRender {
    pub prims: Vec<Prim>,
    pub warnings: Vec<String>,
    pub matched_rows: usize,
    pub source_rows: usize,
    pub style: String,
    /// False when the style id was unknown (fallback applied).
    pub style_resolved: bool,
}

fn resolve_table_style(id: &str, catalog: &StyleCatalog) -> (TableStyle, bool) {
    if let Some(s) = catalog.table_style(id) {
        return (s.clone(), true);
    }
    (TableStyle::preset(id), false)
}

fn resolve_chart_style(id: &str, catalog: &StyleCatalog) -> (ChartStyle, bool) {
    if let Some(s) = catalog.chart_style(id) {
        return (s.clone(), true);
    }
    (ChartStyle::preset(id), false)
}

/// Render one object against the live sources and filter state.
pub fn render_object(obj: &ObjectDesign, sources: &[Source], filters: &FilterState, opts: &RenderOptions<'_>) -> ObjectRender {
    let mut warnings = Vec::new();
    let outcome = resolve(obj.query(), sources, filters);
    warnings.extend(outcome.warnings.iter().cloned());
    let matched_rows = outcome.table.matched_rows;
    let source_rows = outcome.table.source_rows;
    match obj {
        ObjectDesign::Table(t) => {
            let (mut style, style_resolved) = resolve_table_style(&t.style, opts.catalog);
            if !style_resolved {
                warnings.push(format!("table style {:?} not found; using the fallback style", t.style));
            }
            t.overrides.apply(&mut style);
            let data = table_from_pivot(&t.query, &outcome.table);
            warnings.extend(data.notes.iter().cloned());
            let prims = render_table(&data, &style, opts.frame.x, opts.frame.y, opts.measure);
            ObjectRender { prims, warnings, matched_rows, source_rows, style: t.style.clone(), style_resolved }
        }
        ObjectDesign::Chart(c) => {
            let (mut style, style_resolved) = resolve_chart_style(&c.style, opts.catalog);
            if !style_resolved {
                warnings.push(format!("chart style {:?} not found; using the fallback style", c.style));
            }
            c.overrides.apply(&mut style);
            let data = chart_from_pivot(&c.query, &outcome.table);
            warnings.extend(data.notes.iter().cloned());
            let prims = render_chart(&data, c.kind, &style, opts.frame, opts.measure);
            ObjectRender { prims, warnings, matched_rows, source_rows, style: c.style.clone(), style_resolved }
        }
    }
}

/// Small render cache for the live canvas. The key includes the query, the
/// live filter state, the object design (style/kind/overrides) and the frame,
/// so editing a filter or a style invalidates only what changed.
#[derive(Default)]
pub struct LiveRenderer {
    cache: HashMap<u64, ObjectRender>,
}

impl Clone for LiveRenderer {
    fn clone(&self) -> Self {
        Self { cache: self.cache.clone() }
    }
}

impl std::fmt::Debug for LiveRenderer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LiveRenderer").field("cached", &self.cache.len()).finish()
    }
}

impl LiveRenderer {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn clear(&mut self) {
        self.cache.clear();
    }

    pub fn cached_len(&self) -> usize {
        self.cache.len()
    }

    fn key(obj: &ObjectDesign, filters: &FilterState, opts: &RenderOptions<'_>) -> Option<u64> {
        let design = serde_json::to_string(obj).ok()?;
        let filters = serde_json::to_string(filters).ok()?;
        let mut h = DefaultHasher::new();
        design.hash(&mut h);
        filters.hash(&mut h);
        opts.frame.x.to_bits().hash(&mut h);
        opts.frame.y.to_bits().hash(&mut h);
        opts.frame.w.to_bits().hash(&mut h);
        opts.frame.h.to_bits().hash(&mut h);
        Some(h.finish())
    }

    /// Render every object, reusing cached results whose inputs did not
    /// change. Returned in library order.
    pub fn render_all(
        &mut self,
        library: &ObjectLibrary,
        sources: &[Source],
        filters: &FilterState,
        opts: &RenderOptions<'_>,
    ) -> Vec<(ObjectId, ObjectRender)> {
        let mut out = Vec::with_capacity(library.len());
        let mut next_cache: HashMap<u64, ObjectRender> = HashMap::with_capacity(library.len());
        for obj in &library.objects {
            let key = Self::key(obj, filters, opts);
            let render = key.and_then(|k| self.cache.get(&k).cloned()).unwrap_or_else(|| render_object(obj, sources, filters, opts));
            if let Some(k) = key {
                next_cache.insert(k, render.clone());
            }
            out.push((obj.id(), render));
        }
        self.cache = next_cache;
        out
    }
}
