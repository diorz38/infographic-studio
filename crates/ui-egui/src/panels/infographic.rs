//! Infographic panel (Window › Infographic / `window.panel {panel: "infographic"}`):
//! the Pivot page of the infographic generator (plans/PRD.md v0.6, Fase 1).
//!
//! Import csv/tsv/xlsx files (several at once); each becomes a read-only
//! [`Source`](vectorcraft_infographic::data::Source) with typed columns. The
//! active source's columns are assigned to Rows / Columns / Values by clicking
//! them (string columns offer Rows/Columns, number columns also Values).
//! Filters are keyed by column name: a filter on `Region` reaches every loaded
//! source that has a `Region` column, and the panel says which ones. The
//! preview resolves the query live with
//! [`vectorcraft_infographic::pivot::resolve`]; table/chart objects come in
//! later phases, so nothing here writes to the document yet.

use craft::theme::variant::Tone;
use craft::ui::buttons::Button;
use craft::ui::choice::Checkbox;
use craft::ui::contract::{Bind, Entry, Props as _, Show as _, ShowContainer as _};
use craft::ui::display::{Divider, Shade, Text};
use craft::ui::form::Field;
use craft::ui::layout_components::{Row, Stack};
use craft::ui::notices::{Notice, NoticeLayout};
use craft::ui::pickers::Select;
use craft::ui::text::TextField;
use egui::{Align2, Color32, FontId, Stroke as EguiStroke, Ui};
use serde_json::Value;
use vectorcraft_infographic::addon::{StyleCatalog, StyleOrigin};
use vectorcraft_infographic::chart::ChartKind;
use vectorcraft_infographic::data::{Dtype, FilterId, Source, SourceId, SourceKind, import_source, import_xlsx, xlsx_sheet_names};
use vectorcraft_infographic::object::{ChartObject, LiveRenderer, ObjectDesign, ObjectId, ObjectLibrary, RenderOptions, TableObject, render_object};
use vectorcraft_infographic::pivot::{Agg, FilterOp, FilterState, PivotQuery, ValueField, linked_sources, resolve};
use vectorcraft_infographic::prim::{ApproxMeasure, Frame, HAlign, Prim, Rgba, VAlign};
use vectorcraft_infographic::style::{AxisStyle, ChartStyle, ChartTextStyle, GridStyle, LegendPosition, LegendStyle, TableStyle};

use crate::VectorcraftApp;
use crate::file_asks::Owner;

pub const ID: &str = "infographic";

/// The Infographic panel's run-only state: imported sources, the pivot being
/// built, its filters and transient editor drafts.
#[derive(Clone, Debug)]
pub(crate) struct InfographicPanel {
    /// Loaded sources, in import order.
    sources: Vec<Source>,
    /// Next source id (never reused while the module lives).
    next_source: u32,
    /// The source the pivot reads.
    active: Option<SourceId>,
    /// Row/column/value field names of the active source.
    rows: Vec<String>,
    cols: Vec<String>,
    values: Vec<ValueField>,
    /// Column-keyed filters (PRD F3): a filter reaches every source holding
    /// a column of that name.
    filters: FilterState,
    /// The (few) filters the current query listens to.
    query_filters: Vec<FilterId>,
    /// Import/pivot problems to show until the next successful change.
    error: Option<String>,
    /// The filter editor's drafts: column, operator, text value and the
    /// "second value" text for Between.
    draft_col: String,
    draft_value: String,
    draft_value2: String,
    draft_op: Option<FilterOp>,
    /// Saved table/chart object designs; persisted to the host's library JSON.
    library: ObjectLibrary,
    /// Built-in styles plus add-ons scanned from the host's addon roots.
    catalog: StyleCatalog,
    initialized: bool,
    /// The design dialog's open draft, while it is open.
    design: Option<DesignDraft>,
    /// The library row whose design/preview is expanded.
    selected: Option<ObjectId>,
    renderer: LiveRenderer,
    library_error: Option<String>,
}

/// A table/chart object being designed in the dialog. `new` means saving
/// allocates a fresh library id instead of replacing an existing row.
#[derive(Clone, Debug)]
struct DesignDraft {
    object: ObjectDesign,
    new: bool,
    t_header_fill: String,
    t_body_fill: String,
    t_alternate_fill: String,
    t_width: String,
    t_row_height: String,
    t_show_footer: bool,
    c_palette: String,
    c_axis_show: bool,
    c_grid_show: bool,
    c_legend_show: bool,
    c_legend_position: LegendPosition,
    c_label_color: String,
    c_background: String,
}

const OPS: [FilterOp; 8] = [FilterOp::Eq, FilterOp::Ne, FilterOp::Gt, FilterOp::Lt, FilterOp::Ge, FilterOp::Le, FilterOp::In, FilterOp::Between];

const AGGS: [Agg; 5] = [Agg::Sum, Agg::Count, Agg::Avg, Agg::Min, Agg::Max];

impl Default for InfographicPanel {
    fn default() -> Self {
        Self {
            sources: Vec::new(),
            next_source: 0,
            active: None,
            rows: Vec::new(),
            cols: Vec::new(),
            values: Vec::new(),
            filters: FilterState::default(),
            query_filters: Vec::new(),
            error: None,
            draft_col: String::new(),
            draft_value: String::new(),
            draft_value2: String::new(),
            draft_op: None,
            library: ObjectLibrary::default(),
            catalog: StyleCatalog::default(),
            initialized: false,
            design: None,
            selected: None,
            renderer: LiveRenderer::new(),
            library_error: None,
        }
    }
}

impl InfographicPanel {
    fn active_source(&self) -> Option<&Source> {
        self.sources.iter().find(|s| Some(s.id) == self.active)
    }

    /// Drop field assignments naming columns the active source no longer has.
    fn prune_fields(&mut self) {
        let Some(src) = self.active_source() else { return };
        let cols: Vec<String> = src.columns.iter().map(|c| c.name.clone()).collect();
        self.rows.retain(|n| cols.contains(n));
        self.cols.retain(|n| cols.contains(n));
        self.values.retain(|v| cols.contains(&v.col));
    }

    fn query(&self) -> Option<PivotQuery> {
        let mut q = PivotQuery::new(self.active?);
        q.rows = self.rows.clone();
        q.cols = self.cols.clone();
        q.values = self.values.clone();
        q.filters = self.query_filters.clone();
        Some(q)
    }

    /// Filters the current query listens to: one per enabled column, refreshed
    /// whenever the filter list changes (the panel's "linked" set).
    fn sync_query_filters(&mut self) {
        let mut ids: Vec<FilterId> = Vec::new();
        for f in self.filters.filters.iter().filter(|f| f.enabled) {
            if !ids.contains(&f.id) {
                ids.push(f.id);
            }
        }
        self.query_filters = ids;
    }
}

/// Ask the file service for csv/tsv/xlsx files (several at once) and import
/// each picked file as its own source.
fn ask_import(app: &mut VectorcraftApp) {
    let request =
        craft::host::PickRequest::open_many("infographic-data").filter("Spreadsheets", &["csv", "tsv", "tab", "txt", "xlsx", "xls", "xlsm"]);
    crate::file_asks::ask(app, request, Owner::Free, import_files);
}

fn import_files(app: &mut VectorcraftApp, picked: craft::host::Picked) -> Result<Value, String> {
    use craft::host::Picked;
    let mut files: Vec<(String, Vec<u8>)> = Vec::new();
    match picked {
        Picked::Paths(paths) => {
            for path in &paths {
                let name = path.file_name().map_or_else(|| path.to_string_lossy().into_owned(), |n| n.to_string_lossy().into_owned());
                let text = path.to_string_lossy().into_owned();
                let bytes = match (&app.services.read_head, &app.services.read) {
                    (Some(read_head), _) => read_head(&text, vectorcraft_infographic::data::MAX_IMPORT_BYTES + 1),
                    (None, Some(read)) => read(&text),
                    (None, None) => Err("files can't be read here".to_string()),
                };
                match bytes {
                    Ok(b) => files.push((name, b)),
                    Err(e) => app.ui.infographic_panel.error = Some(format!("could not read {name}: {e}")),
                }
            }
        }
        Picked::Contents(contents) => files = contents,
        _ => return Ok(Value::Null),
    }
    let panel = &mut app.ui.infographic_panel;
    for (name, bytes) in &files {
        if bytes.len() > vectorcraft_infographic::data::MAX_IMPORT_BYTES {
            panel.error = Some(format!("{name} is larger than the 64 MiB limit"));
            continue;
        }
        if SourceKind::from_name(name) == Some(SourceKind::Xlsx) {
            // Every sheet becomes its own source, so the source list is the
            // sheet picker: `report.xlsx (Q3)` next to `report.xlsx (Q4)`.
            let sheets = match xlsx_sheet_names(bytes) {
                Ok(sheets) if !sheets.is_empty() => sheets,
                Ok(_) => {
                    panel.error = Some(format!("{name}: the workbook has no sheets"));
                    continue;
                }
                Err(e) => {
                    panel.error = Some(format!("{name}: {e}"));
                    continue;
                }
            };
            for sheet in sheets {
                let id = next_id(panel);
                match import_xlsx(id, name.clone(), bytes, Some(&sheet)) {
                    Ok(src) => {
                        panel.sources.push(src);
                        panel.active = Some(id);
                        panel.error = None;
                    }
                    Err(e) => panel.error = Some(format!("{name} ({sheet}): {e}")),
                }
            }
        } else {
            let id = next_id(panel);
            match import_source(id, name, bytes, None) {
                Ok(src) => {
                    panel.sources.push(src);
                    panel.active = Some(id);
                    panel.error = None;
                }
                Err(e) => panel.error = Some(format!("{name}: {e}")),
            }
        }
    }
    panel.prune_fields();
    panel.sync_query_filters();
    Ok(Value::Null)
}

fn next_id(panel: &mut InfographicPanel) -> SourceId {
    let id = SourceId(panel.next_source);
    panel.next_source = panel.next_source.saturating_add(1);
    id
}

pub fn show(app: &mut VectorcraftApp, ui: &mut Ui) {
    ensure_loaded(app);
    let can_pick = crate::file_asks::can(app, craft::host::PickKind::OpenMany)
        && (app.files_host().files().browser_saves() || app.services.read_head.is_some() || app.services.read.is_some());
    let mut import = false;
    Row::new().show(ui, |ui, _| {
        if Button::new(tl!("Import Data…")).enabled(can_pick).show(ui).clicked() {
            import = true;
        }
        let count = app.ui.infographic_panel.sources.len();
        Text::new(format!("{count} {}", if count == 1 { tl!("source") } else { tl!("sources") })).shade(Shade::Muted).show(ui);
    });
    if import {
        ask_import(app);
    }
    if let Some(error) = app.ui.infographic_panel.error.clone() {
        Notice::new(Tone::Bad, error).title(tl!("Import or pivot problem").to_owned()).show(ui);
    }

    // (sources, query, filters) are drawn from a short-lived split so the
    // builders never hold the app while asking.
    let has_sources = !app.ui.infographic_panel.sources.is_empty();
    if !has_sources {
        Notice::new(
            Tone::Neutral,
            tl!("Import a csv, tsv or xlsx file to build a pivot. Several files can be loaded at once; filters on a column name then reach every source that has it."),
        )
        .layout(NoticeLayout::Centred)
        .show(ui);
        library_section(app, ui);
        design_window(app, ui);
        footer(app, ui);
        return;
    }

    sources_section(app, ui);
    Divider::horizontal().show(ui);
    fields_section(app, ui);
    Divider::horizontal().show(ui);
    filters_section(app, ui);
    Divider::horizontal().show(ui);
    preview_section(app, ui);
    Divider::horizontal().show(ui);
    library_section(app, ui);
    design_window(app, ui);
    footer(app, ui);
}

fn footer(_app: &mut VectorcraftApp, ui: &mut Ui) {
    Text::new(format!("vectorcraft-infographic · PRD v{} · phase {}", vectorcraft_infographic::PRD_VERSION, vectorcraft_infographic::PHASE))
        .shade(Shade::Muted)
        .show(ui);
}

/// The loaded sources, the active one switchable and removable.
fn sources_section(app: &mut VectorcraftApp, ui: &mut Ui) {
    Text::new(tl!("Sources")).role(craft::ui::style::TypeRole::Heading).show(ui);
    let panel = &app.ui.infographic_panel;
    let entries: Vec<Entry<SourceId>> = panel.sources.iter().map(|s| Entry::new(s.id, source_label(s))).collect();
    let active = panel.active.unwrap_or_default();
    let mut picked = None;
    let mut remove: Option<SourceId> = None;
    show_list(ui, app, &entries, active, &mut picked, &mut remove);
    if let Some(id) = picked {
        let p = &mut app.ui.infographic_panel;
        p.active = Some(id);
        p.prune_fields();
    }
    if let Some(id) = remove {
        let p = &mut app.ui.infographic_panel;
        p.sources.retain(|s| s.id != id);
        if p.active == Some(id) {
            p.active = p.sources.first().map(|s| s.id);
            p.prune_fields();
        }
    }
    // Active source: rename field, stats line, then the 50-row preview grid.
    let Some(src) = app.ui.infographic_panel.active_source() else {
        return;
    };
    let active_id = src.id;
    let mut name = src.name.clone();
    let notes = src.notes.join("; ");
    let stats = format!(
        "{} {} · {} {} · {} {}{}",
        src.rows.len(),
        tl!("rows"),
        src.columns.len(),
        tl!("columns"),
        tl!("sheet"),
        if src.sheet.is_empty() { "—" } else { &src.sheet },
        if notes.is_empty() { String::new() } else { format!(" · {notes}") }
    );
    let header = src.columns.iter().map(|c| c.name.as_str()).collect::<Vec<_>>().join(" | ");
    let preview: Vec<String> = src.rows.iter().take(PREVIEW_ROWS).map(|row| row.iter().map(|s| s.text()).collect::<Vec<_>>().join(" | ")).collect();
    let total_rows = src.rows.len();
    Field::new(tl!("Source name")).show(ui, |ui, _| {
        let _ = TextField::new(tl!("Source name"), Bind::bound(&mut name)).show(ui).events.committed();
    });
    if let Some(src) = app.ui.infographic_panel.sources.iter_mut().find(|s| s.id == active_id)
        && !name.trim().is_empty()
    {
        src.name = name.trim().to_string();
    }
    Text::new(stats).shade(Shade::Muted).show(ui);
    Text::new(header).shade(Shade::Muted).show(ui);
    for line in preview {
        Text::new(line).show(ui);
    }
    if total_rows > PREVIEW_ROWS {
        Text::new(format!("{} {} {}", PREVIEW_ROWS, tl!("of"), total_rows)).shade(Shade::Muted).show(ui);
    }
}

/// Rows of the active source shown in the preview grid.
const PREVIEW_ROWS: usize = 50;

fn source_label(s: &Source) -> String {
    match s.kind {
        vectorcraft_infographic::data::SourceKind::Xlsx if !s.sheet.is_empty() => format!("{} ({})", s.name, s.sheet),
        _ => s.name.clone(),
    }
}

/// One line per source: select it, or remove it with the × button.
fn show_list(
    ui: &mut Ui,
    _app: &mut VectorcraftApp,
    entries: &[Entry<SourceId>],
    active: SourceId,
    picked: &mut Option<SourceId>,
    remove: &mut Option<SourceId>,
) {
    Stack::new().show(ui, |ui, _| {
        for e in entries {
            let id = e.value().copied().unwrap_or_default();
            let on = id == active;
            Row::new().show(ui, |ui, _| {
                if Button::new(e.label().clone()).enabled(!on).show(ui).clicked() {
                    *picked = Some(id);
                }
                if on {
                    Text::new(tl!("active")).shade(Shade::Muted).show(ui);
                }
                if Button::new(tl!("Remove")).show(ui).clicked() {
                    *remove = Some(id);
                }
            });
        }
    });
}

/// The Pivot builder: the active source's columns, each assignable to Rows,
/// Columns or Values (numbers) by click, and the current assignment removable.
/// With no document needed: this page only prepares a query (Fase 1).
fn fields_section(app: &mut VectorcraftApp, ui: &mut Ui) {
    Text::new(tl!("Pivot")).role(craft::ui::style::TypeRole::Heading).show(ui);
    let (columns, has_values) = {
        let p = &app.ui.infographic_panel;
        match p.active_source() {
            Some(src) => (src.columns.clone(), true),
            None => (Vec::new(), false),
        }
    };
    let _ = has_values;
    if columns.is_empty() {
        Text::new(tl!("No source is active.")).shade(Shade::Muted).show(ui);
        return;
    }
    // Click a column to cycle it, like Excel's field list: unused → Rows →
    // Columns → Values (numbers only) → unused.
    let mut cycle: Option<String> = None;
    Stack::new().show(ui, |ui, _| {
        for col in &columns {
            let p = &app.ui.infographic_panel;
            let role = if p.values.iter().any(|v| v.col == col.name) {
                tl!("Values")
            } else if p.rows.contains(&col.name) {
                tl!("Rows")
            } else if p.cols.contains(&col.name) {
                tl!("Columns")
            } else {
                ""
            };
            let label = format!("{} — {}: {} ", col.name, col.dtype.label(), if role.is_empty() { "—" } else { role });
            Row::new().show(ui, |ui, _| {
                if Button::new(label.clone()).show(ui).clicked() {
                    cycle = Some(col.name.clone());
                }
                if !role.is_empty() && Button::new(tl!("clear")).show(ui).clicked() {
                    // Recorded below via the same cycle path's clear branch.
                    cycle = Some(format!("\u{0}{}", col.name));
                }
            });
        }
    });
    if let Some(name) = cycle {
        let p = &mut app.ui.infographic_panel;
        if let Some(stripped) = name.strip_prefix('\u{0}') {
            clear_field(p, stripped);
        } else {
            cycle_field(p, &name);
        }
        p.error = None;
    }

    // The Values list: each with its aggregation dropdown and a remove button.
    let panel = &app.ui.infographic_panel;
    if !panel.values.is_empty() {
        Text::new(tl!("Values")).shade(Shade::Muted).show(ui);
        let mut new_agg: Option<(usize, Agg)> = None;
        let mut drop: Option<usize> = None;
        Stack::new().show(ui, |ui, _| {
            for (i, v) in panel.values.iter().enumerate() {
                Row::new().show(ui, |ui, _| {
                    let aggs: Vec<Entry<Agg>> = AGGS.iter().map(|a| Entry::new(*a, a.label())).collect();
                    let picked = Select::new(format!("{} {}", v.agg.label(), v.col), Bind::given(v.agg), &aggs).show(ui).events.committed().copied();
                    if let Some(a) = picked {
                        new_agg = Some((i, a));
                    }
                    if Button::new(tl!("Remove")).show(ui).clicked() {
                        drop = Some(i);
                    }
                });
            }
        });
        let p = &mut app.ui.infographic_panel;
        if let Some((i, a)) = new_agg
            && let Some(v) = p.values.get_mut(i)
        {
            v.agg = a;
        }
        if let Some(i) = drop
            && i < p.values.len()
        {
            p.values.remove(i);
        }
    }
}

/// Advance one column through unused → Rows → Columns → Values (numbers only)
/// → Rows…; Values are appended with Sum (the default aggregation).
fn cycle_field(p: &mut InfographicPanel, name: &str) {
    let numeric = matches!(active_dtype(p, name), Dtype::Num);
    if p.values.iter().any(|v| v.col == name) {
        p.values.retain(|v| v.col != name);
        p.rows.push(name.to_string());
    } else if p.rows.contains(&name.to_string()) {
        p.rows.retain(|n| n != name);
        p.cols.push(name.to_string());
    } else if p.cols.contains(&name.to_string()) {
        p.cols.retain(|n| n != name);
        if numeric {
            p.values.push(ValueField { col: name.to_string(), agg: Agg::Sum });
        } else {
            p.rows.push(name.to_string());
        }
    } else {
        p.rows.push(name.to_string());
    }
}

fn clear_field(p: &mut InfographicPanel, name: &str) {
    p.rows.retain(|n| n != name);
    p.cols.retain(|n| n != name);
    p.values.retain(|v| v.col != name);
}

/// The related-filter editor and list. A filter on column `C` applies to every
/// loaded source with a `C` column (its linked sources are named under it).
fn filters_section(app: &mut VectorcraftApp, ui: &mut Ui) {
    Text::new(tl!("Filters (linked by column name)")).role(craft::ui::style::TypeRole::Heading).show(ui);

    // Drafts are taken out of the state while drawn, so no borrow is held.
    let cols = vectorcraft_infographic::pivot::all_column_names(&app.ui.infographic_panel.sources);
    let op_list: Vec<Entry<FilterOp>> = OPS.iter().map(|op| Entry::new(*op, op.label())).collect();
    let cur_op = app.ui.infographic_panel.draft_op.unwrap_or(FilterOp::Eq);
    let mut value = std::mem::take(&mut app.ui.infographic_panel.draft_value);
    let mut value2 = std::mem::take(&mut app.ui.infographic_panel.draft_value2);
    let cur_col = {
        let d = &app.ui.infographic_panel.draft_col;
        if cols.contains(d) { d.clone() } else { cols.first().cloned().unwrap_or_default() }
    };
    let distinct = app.ui.infographic_panel.active_source().and_then(|s| {
        let i = s.column_index(&cur_col)?;
        Some(s.distinct_values(i, 51))
    });
    let dropdown =
        !cur_col.is_empty() && matches!(cur_op, FilterOp::Eq | FilterOp::Ne) && distinct.as_ref().is_some_and(|d| !d.is_empty() && d.len() <= 50);
    let mut col_pick: Option<String> = None;
    let mut op_pick: Option<FilterOp> = None;
    let mut add = false;
    Stack::new().show(ui, |ui, _| {
        if !cols.is_empty() {
            let entries: Vec<Entry<String>> = cols.iter().map(|c| Entry::new(c.clone(), c.clone())).collect();
            col_pick = Select::new(tl!("Column"), Bind::given(cur_col.clone()), &entries).show(ui).events.committed().cloned();
        }
        let picked = Select::new(tl!("Operator"), Bind::given(cur_op), &op_list).show(ui).events.committed().copied();
        op_pick = picked;
        if dropdown {
            let values = distinct.as_deref().unwrap_or(&[]);
            let entries: Vec<Entry<String>> = values.iter().map(|v| Entry::new(v.clone(), v.clone())).collect();
            if let Some(v) = Select::new(tl!("Value:"), Bind::given(value.clone()), &entries).show(ui).events.committed().cloned() {
                value = v;
            }
        } else {
            Field::new(tl!("Value:")).show(ui, |ui, _| {
                let _ = TextField::new(tl!("Value:"), Bind::bound(&mut value)).show(ui).events.committed();
            });
        }
        if cur_op == FilterOp::Between {
            Field::new(tl!("And:")).show(ui, |ui, _| {
                let _ = TextField::new(tl!("And:"), Bind::bound(&mut value2)).show(ui).events.committed();
            });
        }
        let can_add = !cur_col.is_empty() && !value.trim().is_empty() && (cur_op != FilterOp::Between || !value2.trim().is_empty());
        if Button::new(tl!("Add Filter")).enabled(can_add).show(ui).clicked() {
            add = true;
        }
    });
    let p = &mut app.ui.infographic_panel;
    if let Some(c) = col_pick {
        p.draft_col = c;
    }
    if let Some(o) = op_pick {
        p.draft_op = Some(o);
    }
    p.draft_value = value;
    p.draft_value2 = value2;
    if add {
        add_filter(p, &cur_col, cur_op, &p.draft_value.clone(), &p.draft_value2.clone());
        p.draft_value.clear();
        p.draft_value2.clear();
    }

    // The filter list: enable/disable, remove, and the linked sources named.
    let panel = &app.ui.infographic_panel;
    if panel.filters.filters.is_empty() {
        Text::new(tl!("No filters yet.")).shade(Shade::Muted).show(ui);
        return;
    }
    let mut toggle: Option<(FilterId, bool)> = None;
    let mut remove: Option<FilterId> = None;
    Stack::new().show(ui, |ui, _| {
        for f in &panel.filters.filters {
            Row::new().show(ui, |ui, _| {
                let on = Checkbox::new(Bind::given(f.enabled)).label(filter_summary(f)).show(ui).events.committed().copied();
                if let Some(on) = on {
                    toggle = Some((f.id, on));
                }
                if Button::new(tl!("Remove")).show(ui).clicked() {
                    remove = Some(f.id);
                }
            });
            let linked = linked_sources(&panel.sources, &f.col);
            if !linked.is_empty() {
                Text::new(format!("{}: {}", tl!("linked"), linked.join(", "))).shade(Shade::Muted).show(ui);
            } else {
                Text::new(tl!("no loaded source has this column")).shade(Shade::Muted).show(ui);
            }
            let linked_objects: Vec<String> = panel
                .library
                .linked_objects_for_column(&f.col, &panel.filters)
                .iter()
                .filter_map(|id| panel.library.get(*id))
                .map(|o| o.name().to_string())
                .collect();
            if !linked_objects.is_empty() {
                Text::new(format!("{}: {}", tl!("objects"), linked_objects.join(", "))).shade(Shade::Muted).show(ui);
            }
        }
    });
    let p = &mut app.ui.infographic_panel;
    if let Some((id, on)) = toggle
        && let Some(f) = p.filters.get_mut(id)
    {
        f.enabled = on;
    }
    if let Some(id) = remove {
        p.filters.remove(id);
    }
    p.sync_query_filters();
    sync_object_filters(p);
}

fn filter_summary(f: &vectorcraft_infographic::pivot::Filter) -> String {
    use vectorcraft_infographic::pivot::FilterValue;
    let val = match &f.value {
        FilterValue::One(v) => v.text(),
        FilterValue::Set(s) => s.iter().map(|v| v.text()).collect::<Vec<_>>().join(", "),
        FilterValue::Range(a, b) => format!("{} … {}", a.text(), b.text()),
    };
    format!("{} {} {}", f.col, f.op.label(), val)
}

fn add_filter(p: &mut InfographicPanel, col: &str, op: FilterOp, v1: &str, v2: &str) {
    use vectorcraft_infographic::pivot::FilterValue;
    let scalar = |text: &str| parse_filter_scalar(text, active_dtype(p, col));
    let value = match op {
        FilterOp::Between => FilterValue::Range(scalar(v1), scalar(v2)),
        FilterOp::In => FilterValue::Set(v1.split(',').map(|t| scalar(t.trim())).collect()),
        _ => FilterValue::One(scalar(v1)),
    };
    p.filters.add(col.to_string(), op, value);
    p.sync_query_filters();
    sync_object_filters(p);
}

/// Keep every saved object (and an open design draft) listening to enabled
/// filters whose column is part of its query, and drop filters that no longer
/// exist. This is what makes changing one filter re-render every linked object.
fn sync_object_filters(panel: &mut InfographicPanel) {
    fn apply(query: &mut PivotQuery, filters: &FilterState) {
        let valid: Vec<FilterId> = filters.filters.iter().map(|f| f.id).collect();
        query.filters.retain(|id| valid.contains(id));
        let fields: Vec<&str> = query.rows.iter().chain(query.cols.iter()).chain(query.values.iter().map(|v| &v.col)).map(String::as_str).collect();
        for f in filters.filters.iter().filter(|f| f.enabled) {
            if fields.contains(&f.col.as_str()) && !query.filters.contains(&f.id) {
                query.filters.push(f.id);
            }
        }
    }
    for obj in panel.library.iter_mut() {
        apply(obj.query_mut(), &panel.filters);
    }
    if let Some(draft) = panel.design.as_mut() {
        apply(draft.object.query_mut(), &panel.filters);
    }
}

fn active_dtype(p: &InfographicPanel, col: &str) -> Dtype {
    match p.active_source().and_then(|s| s.column_index(col)) {
        Some(i) => p.active_source().map_or(Dtype::Str, |s| s.columns[i].dtype),
        None => Dtype::Str,
    }
}

/// Parse a typed filter value in the column's inferred type (numbers and
/// dates compare properly; text stays text).
fn parse_filter_scalar(text: &str, dtype: Dtype) -> vectorcraft_infographic::data::Scalar {
    use vectorcraft_infographic::data::{Scalar, parse_date, parse_number};
    let t = text.trim();
    match dtype {
        Dtype::Num => parse_number(t).map_or_else(|| Scalar::Str(t.to_string()), Scalar::Num),
        Dtype::Date => parse_date(t).map_or_else(|| Scalar::Str(t.to_string()), Scalar::Date),
        Dtype::Str => Scalar::Str(t.to_string()),
    }
}

/// The live preview table: row labels × column labels per value, plus the
/// grand total and the matched/total row counts.
fn preview_section(app: &mut VectorcraftApp, ui: &mut Ui) {
    Text::new(tl!("Preview")).role(craft::ui::style::TypeRole::Heading).show(ui);
    let panel = &app.ui.infographic_panel;
    let Some(query) = panel.query() else {
        Text::new(tl!("No active source.")).shade(Shade::Muted).show(ui);
        return;
    };
    if query.values.is_empty() {
        Text::new(tl!("Add a Value field (click a number column twice past Columns, or cycle it to Values) to see numbers."))
            .shade(Shade::Muted)
            .show(ui);
        return;
    }
    let outcome = resolve(&query, &panel.sources, &panel.filters);
    let table = &outcome.table;
    if !outcome.warnings.is_empty() {
        for w in &outcome.warnings {
            Text::new(w.clone()).shade(Shade::Muted).show(ui);
        }
    }
    Text::new(format!("{} {} {}", table.matched_rows, tl!("of"), table.source_rows)).shade(Shade::Muted).show(ui);
    Stack::new().show(ui, |ui, _| {
        for (vi, vf) in query.values.iter().enumerate() {
            Text::new(format!("{}({})", vf.agg.label(), vf.col)).role(craft::ui::style::TypeRole::Heading).show(ui);
            let header =
                table.col_keys.iter().map(|k| if k.is_empty() { "(total)".to_string() } else { k.join(" / ") }).collect::<Vec<_>>().join("  ·  ");
            Text::new(format!("{}  {}", tl!("rows \\ columns:"), header)).shade(Shade::Muted).show(ui);
            for (ri, rk) in table.row_keys.iter().enumerate() {
                let cells: String = table.cells[vi]
                    .get(ri)
                    .map(|row| {
                        row.iter()
                            .map(|c| c.map_or_else(|| "—".to_string(), vectorcraft_infographic::data::format_number))
                            .collect::<Vec<_>>()
                            .join("  ·  ")
                    })
                    .unwrap_or_default();
                Text::new(format!("{}: {}", if rk.is_empty() { "(all)".to_string() } else { rk.join(" / ") }, cells)).show(ui);
            }
            let total = table.totals.get(vi).copied().flatten().map_or_else(|| "—".to_string(), vectorcraft_infographic::data::format_number);
            Text::new(format!("{}: {}", tl!("Total"), total)).show(ui);
        }
    });
    let mut make_table = false;
    let mut make_chart = false;
    let can_create = panel.design.is_none();
    Row::new().show(ui, |ui, _| {
        if Button::new(tl!("Save as table object")).enabled(can_create).show(ui).clicked() {
            make_table = true;
        }
        if Button::new(tl!("Save as chart object")).enabled(can_create).show(ui).clicked() {
            make_chart = true;
        }
    });
    if make_table {
        open_new_design(app, true);
    }
    if make_chart {
        open_new_design(app, false);
    }
}

fn ensure_loaded(app: &mut VectorcraftApp) {
    if app.ui.infographic_panel.initialized {
        return;
    }
    let catalog = StyleCatalog::scan(&app.services.infographic_addon_roots);
    let panel = &mut app.ui.infographic_panel;
    panel.catalog = catalog;
    panel.initialized = true;
    load_library(app);
}

fn load_library(app: &mut VectorcraftApp) {
    let Some(path) = app.services.infographic_library_path.clone() else {
        return;
    };
    let path_text = path.to_string_lossy().into_owned();
    let exists = app.services.exists.as_ref().is_none_or(|exists| exists(&path_text));
    if !exists {
        return;
    }
    let bytes = match app.services.read.as_ref() {
        Some(read) => read(&path_text),
        None => return,
    };
    match bytes {
        Ok(bytes) => match serde_json::from_slice::<ObjectLibrary>(&bytes) {
            Ok(mut library) => match library.validate() {
                Ok(()) => app.ui.infographic_panel.library = library,
                Err(e) => app.ui.infographic_panel.library_error = Some(e.to_string()),
            },
            Err(e) => app.ui.infographic_panel.library_error = Some(format!("the infographic library is not valid JSON: {e}")),
        },
        Err(e) => app.ui.infographic_panel.library_error = Some(format!("could not read the infographic library: {e}")),
    }
}

fn save_library(app: &mut VectorcraftApp) {
    let Some(path) = app.services.infographic_library_path.clone() else {
        return;
    };
    let path_text = path.to_string_lossy().into_owned();
    let bytes = match serde_json::to_vec_pretty(&app.ui.infographic_panel.library) {
        Ok(bytes) => bytes,
        Err(e) => {
            app.ui.infographic_panel.library_error = Some(format!("could not encode the infographic library: {e}"));
            return;
        }
    };
    let result = match app.services.write.as_mut() {
        Some(write) => write(&path_text, &bytes),
        None => Err("the library cannot be saved here".to_string()),
    };
    match result {
        Ok(()) => app.ui.infographic_panel.library_error = None,
        Err(e) => app.ui.infographic_panel.library_error = Some(format!("could not save the infographic library: {e}")),
    }
}

fn rescan_catalog(app: &mut VectorcraftApp) {
    let catalog = StyleCatalog::scan(&app.services.infographic_addon_roots);
    let panel = &mut app.ui.infographic_panel;
    panel.catalog = catalog;
    panel.renderer.clear();
}

fn style_entries(catalog: &StyleCatalog, chart: bool) -> Vec<Entry<String>> {
    let mut out = Vec::new();
    let add = |id: &String, name: &String, origin: &StyleOrigin, out: &mut Vec<Entry<String>>| {
        let label = match origin {
            StyleOrigin::Builtin => name.clone(),
            StyleOrigin::Addon { addon } => format!("{name} — {addon}"),
        };
        out.push(Entry::new(id.clone(), label));
    };
    if chart {
        for s in &catalog.chart_styles {
            add(&s.id, &s.name, &s.origin, &mut out);
        }
    } else {
        for s in &catalog.table_styles {
            add(&s.id, &s.name, &s.origin, &mut out);
        }
    }
    out
}

fn open_new_design(app: &mut VectorcraftApp, table: bool) {
    let draft = {
        let panel = &app.ui.infographic_panel;
        new_draft(panel, table)
    };
    match draft {
        Some(draft) => app.ui.infographic_panel.design = Some(draft),
        None => app.ui.infographic_panel.error = Some(tl!("Add a value field before creating an object.").to_string()),
    }
}

fn open_existing_design(app: &mut VectorcraftApp, obj: ObjectDesign) {
    let draft = {
        let panel = &app.ui.infographic_panel;
        make_draft(obj, false, &panel.catalog)
    };
    app.ui.infographic_panel.design = Some(draft);
}

fn new_draft(panel: &InfographicPanel, table: bool) -> Option<DesignDraft> {
    let mut query = panel.query()?;
    if query.values.is_empty() {
        return None;
    }
    query.filters = panel.query_filters.clone();
    let number = panel.library.len() + 1;
    let name = format!("{} {number}", if table { tl!("Table") } else { tl!("Chart") });
    let object = if table {
        let style = panel.catalog.table_styles.first().map_or_else(|| "minimal".to_string(), |s| s.id.clone());
        ObjectDesign::Table(Box::new(TableObject {
            id: ObjectId(0),
            name,
            query,
            style,
            overrides: vectorcraft_infographic::object::TableOverrides::default(),
        }))
    } else {
        let style = panel.catalog.chart_styles.first().map_or_else(|| "default".to_string(), |s| s.id.clone());
        ObjectDesign::Chart(Box::new(ChartObject {
            id: ObjectId(0),
            name,
            query,
            kind: ChartKind::Column,
            style,
            overrides: vectorcraft_infographic::object::ChartOverrides::default(),
        }))
    };
    Some(make_draft(object, true, &panel.catalog))
}

fn make_draft(object: ObjectDesign, new: bool, catalog: &StyleCatalog) -> DesignDraft {
    let mut draft = DesignDraft {
        object,
        new,
        t_header_fill: String::new(),
        t_body_fill: String::new(),
        t_alternate_fill: String::new(),
        t_width: "640".into(),
        t_row_height: "26".into(),
        t_show_footer: true,
        c_palette: String::new(),
        c_axis_show: true,
        c_grid_show: true,
        c_legend_show: true,
        c_legend_position: LegendPosition::Right,
        c_label_color: "#374151".into(),
        c_background: String::new(),
    };
    seed_draft(&mut draft, catalog);
    draft
}

/// Seed the dialog's editable fields from the selected style plus the object's
/// existing slot overrides.
fn seed_draft(draft: &mut DesignDraft, catalog: &StyleCatalog) {
    match &draft.object {
        ObjectDesign::Table(t) => {
            let mut style = catalog.table_style(&t.style).cloned().unwrap_or_else(|| TableStyle::preset(&t.style));
            t.overrides.apply(&mut style);
            draft.t_header_fill = style.header.fill.clone().unwrap_or_default();
            draft.t_body_fill = style.body.fill.clone().unwrap_or_default();
            draft.t_alternate_fill = style.body.alternate_fill.clone().unwrap_or_default();
            draft.t_width = format!("{}", style.geometry.width);
            draft.t_row_height = format!("{}", style.geometry.row_height);
            draft.t_show_footer = style.show_footer;
        }
        ObjectDesign::Chart(c) => {
            let mut style = catalog.chart_style(&c.style).cloned().unwrap_or_else(|| ChartStyle::preset(&c.style));
            c.overrides.apply(&mut style);
            draft.c_palette = style.palette.join(", ");
            draft.c_axis_show = style.axis.show;
            draft.c_grid_show = style.grid.show;
            draft.c_legend_show = style.legend.show;
            draft.c_legend_position = style.legend.position;
            draft.c_label_color = style.label.color.clone();
            draft.c_background = style.background.clone().unwrap_or_default();
        }
    }
}

fn nonempty(value: &str) -> Option<String> {
    let t = value.trim();
    if t.is_empty() { None } else { Some(t.to_string()) }
}

/// Rebuild the object's slot overrides from the dialog's fields, using the
/// selected base style for every slot the dialog does not edit.
fn apply_draft_overrides(draft: &mut DesignDraft, catalog: &StyleCatalog) {
    match &mut draft.object {
        ObjectDesign::Table(t) => {
            let base = catalog.table_style(&t.style).cloned().unwrap_or_else(|| TableStyle::preset(&t.style));
            let mut header = base.header.clone();
            header.fill = nonempty(&draft.t_header_fill);
            let mut body = base.body.clone();
            body.fill = nonempty(&draft.t_body_fill);
            body.alternate_fill = nonempty(&draft.t_alternate_fill);
            let mut geometry = base.geometry.clone();
            if let Ok(v) = draft.t_width.trim().parse::<f32>()
                && v.is_finite()
                && v > 0.0
            {
                geometry.width = v;
            }
            if let Ok(v) = draft.t_row_height.trim().parse::<f32>()
                && v.is_finite()
                && v > 0.0
            {
                geometry.row_height = v;
            }
            t.overrides.header = Some(header);
            t.overrides.body = Some(body);
            t.overrides.geometry = Some(geometry);
            t.overrides.show_footer = Some(draft.t_show_footer);
        }
        ObjectDesign::Chart(c) => {
            let base = catalog.chart_style(&c.style).cloned().unwrap_or_else(|| ChartStyle::preset(&c.style));
            let palette: Vec<String> = draft.c_palette.split(',').map(str::trim).filter(|s| !s.is_empty()).map(str::to_string).collect();
            c.overrides.palette = if palette.is_empty() { None } else { Some(palette) };
            c.overrides.axis = Some(AxisStyle { show: draft.c_axis_show, ..base.axis.clone() });
            c.overrides.grid = Some(GridStyle { show: draft.c_grid_show, ..base.grid.clone() });
            c.overrides.legend = Some(LegendStyle { show: draft.c_legend_show, position: draft.c_legend_position, ..base.legend.clone() });
            c.overrides.label = Some(ChartTextStyle { color: draft.c_label_color.trim().to_string(), ..base.label.clone() });
            c.overrides.background = nonempty(&draft.c_background);
        }
    }
}

fn check_color(what: &str, value: &str) -> Result<(), String> {
    let t = value.trim();
    if t.is_empty() || Rgba::from_hex(t).is_some() { Ok(()) } else { Err(format!("{what}: invalid colour {t:?}")) }
}

fn validate_draft(draft: &DesignDraft) -> Result<(), String> {
    match &draft.object {
        ObjectDesign::Table(_) => {
            check_color("header fill", &draft.t_header_fill)?;
            check_color("body fill", &draft.t_body_fill)?;
            check_color("alternate fill", &draft.t_alternate_fill)?;
            for (what, text) in [("table width", &draft.t_width), ("row height", &draft.t_row_height)] {
                let v = text.trim().parse::<f32>().map_err(|_| format!("{what} must be a number"))?;
                if !v.is_finite() || v <= 0.0 {
                    return Err(format!("{what} must be positive"));
                }
            }
            Ok(())
        }
        ObjectDesign::Chart(_) => {
            let colors: Vec<&str> = draft.c_palette.split(',').map(str::trim).filter(|s| !s.is_empty()).collect();
            if colors.is_empty() {
                return Err("chart palette must not be empty".into());
            }
            for c in colors {
                check_color("palette colour", c)?;
            }
            check_color("label colour", &draft.c_label_color)?;
            check_color("background", &draft.c_background)?;
            Ok(())
        }
    }
}

fn add_to_library(library: &mut ObjectLibrary, mut object: ObjectDesign) -> ObjectId {
    let id = match &object {
        ObjectDesign::Table(t) => library.add_table(t.query.clone(), t.name.clone(), t.style.clone()),
        ObjectDesign::Chart(c) => library.add_chart(c.query.clone(), c.kind, c.name.clone(), c.style.clone()),
    };
    match &mut object {
        ObjectDesign::Table(t) => t.id = id,
        ObjectDesign::Chart(c) => c.id = id,
    }
    if let Some(slot) = library.get_mut(id) {
        *slot = object;
    }
    id
}

fn save_draft(app: &mut VectorcraftApp, mut draft: DesignDraft) {
    let name = draft.object.name().trim().to_string();
    draft.object.set_name(if name.is_empty() { "Object".to_string() } else { name });
    if let Err(e) = validate_draft(&draft) {
        app.ui.infographic_panel.error = Some(e);
        app.ui.infographic_panel.design = Some(draft);
        return;
    }
    let catalog = app.ui.infographic_panel.catalog.clone();
    apply_draft_overrides(&mut draft, &catalog);
    let id = {
        let library = &mut app.ui.infographic_panel.library;
        if draft.new || library.get(draft.object.id()).is_none() {
            add_to_library(library, draft.object.clone())
        } else {
            let id = draft.object.id();
            if let Some(slot) = library.get_mut(id) {
                *slot = draft.object.clone();
            }
            id
        }
    };
    let panel = &mut app.ui.infographic_panel;
    panel.selected = Some(id);
    panel.design = None;
    panel.error = None;
    sync_object_filters(panel);
    save_library(app);
}

fn preview_frame(draft: &DesignDraft) -> Frame {
    match &draft.object {
        ObjectDesign::Table(t) => {
            let width = t.overrides.geometry.as_ref().map_or(640.0, |g| g.width);
            Frame { x: 0.0, y: 0.0, w: width.max(200.0), h: 360.0 }
        }
        ObjectDesign::Chart(_) => Frame { x: 0.0, y: 0.0, w: 520.0, h: 320.0 },
    }
}

fn text_field(ui: &mut Ui, label: &'static str, value: &mut String) {
    Field::new(label).show(ui, |ui, _| {
        let _ = TextField::new(label, Bind::bound(value)).show(ui).events.committed();
    });
}

fn checkbox_field(ui: &mut Ui, label: &'static str, value: &mut bool) {
    let committed = Checkbox::new(Bind::given(*value)).label(label).show(ui).events.committed().copied();
    if let Some(v) = committed {
        *value = v;
    }
}

fn library_section(app: &mut VectorcraftApp, ui: &mut Ui) {
    Text::new(tl!("Objects")).role(craft::ui::style::TypeRole::Heading).show(ui);
    let mut rescan = false;
    Row::new().show(ui, |ui, _| {
        let count = app.ui.infographic_panel.library.len();
        Text::new(format!("{count} {}", if count == 1 { tl!("object") } else { tl!("objects") })).shade(Shade::Muted).show(ui);
        if Button::new(tl!("Rescan add-ons")).show(ui).clicked() {
            rescan = true;
        }
    });
    if rescan {
        rescan_catalog(app);
    }
    if let Some(error) = app.ui.infographic_panel.library_error.clone() {
        Notice::new(Tone::Bad, error).title(tl!("Infographic library").to_owned()).show(ui);
    }
    let warnings = app.ui.infographic_panel.catalog.warnings.clone();
    for warning in warnings.iter().take(8) {
        Text::new(warning.clone()).shade(Shade::Muted).show(ui);
    }
    if app.ui.infographic_panel.library.is_empty() {
        Text::new(tl!("No saved objects yet. Build a pivot with a value field and save it as a table or chart object.")).shade(Shade::Muted).show(ui);
        return;
    }

    let objects: Vec<ObjectDesign> = app.ui.infographic_panel.library.iter().cloned().collect();
    let renders = {
        let panel = &mut app.ui.infographic_panel;
        let measure = ApproxMeasure;
        let frame = Frame { x: 0.0, y: 0.0, w: 640.0, h: 360.0 };
        let InfographicPanel { renderer, library, sources, filters, catalog, .. } = panel;
        let opts = RenderOptions { catalog: &*catalog, frame, measure: &measure };
        renderer.render_all(library, sources, filters, &opts)
    };
    let mut selected = app.ui.infographic_panel.selected;
    let mut select_action: Option<ObjectId> = None;
    let mut edit_action: Option<ObjectDesign> = None;
    let mut duplicate_action: Option<ObjectId> = None;
    let mut remove_action: Option<ObjectId> = None;
    Stack::new().show(ui, |ui, _| {
        for (obj, (_, render)) in objects.iter().zip(renders.iter()) {
            let id = obj.id();
            Row::new().show(ui, |ui, _| {
                if Button::new(obj.name().to_string()).show(ui).clicked() {
                    select_action = Some(id);
                }
                let kind = if obj.as_chart().is_some() { tl!("Chart") } else { tl!("Table") };
                Text::new(format!("{kind} · {}", obj.style())).shade(Shade::Muted).show(ui);
                if Button::new(tl!("Design")).show(ui).clicked() {
                    edit_action = Some(obj.clone());
                }
                if Button::new(tl!("Duplicate")).show(ui).clicked() {
                    duplicate_action = Some(id);
                }
                if Button::new(tl!("Delete")).show(ui).clicked() {
                    remove_action = Some(id);
                }
            });
            draw_prims(ui, &render.prims, Frame { x: 0.0, y: 0.0, w: 640.0, h: 360.0 }, 220.0);
            if selected == Some(id) {
                Text::new(format!("{} {} / {} {}", render.matched_rows, tl!("of"), render.source_rows, tl!("rows matched")))
                    .shade(Shade::Muted)
                    .show(ui);
                for w in render.warnings.iter().take(4) {
                    Text::new(w.clone()).shade(Shade::Muted).show(ui);
                }
            }
        }
    });
    if let Some(id) = select_action {
        selected = Some(id);
        app.ui.infographic_panel.selected = selected;
    }
    if let Some(obj) = edit_action {
        open_existing_design(app, obj);
    }
    let mut dirty = false;
    if let Some(id) = duplicate_action
        && let Some(new_id) = app.ui.infographic_panel.library.duplicate(id)
    {
        selected = Some(new_id);
        app.ui.infographic_panel.selected = selected;
        dirty = true;
    }
    if let Some(id) = remove_action {
        app.ui.infographic_panel.library.remove(id);
        if selected == Some(id) {
            selected = None;
            app.ui.infographic_panel.selected = None;
        }
        dirty = true;
    }
    if let Some(id) = selected
        && let Some(obj) = app.ui.infographic_panel.library.get(id).cloned()
    {
        let mut name = obj.name().to_string();
        text_field(ui, tl!("Object name"), &mut name);
        if !name.trim().is_empty() && name != obj.name() {
            if let Some(slot) = app.ui.infographic_panel.library.get_mut(id) {
                slot.set_name(name.trim().to_string());
            }
            dirty = true;
        }
    }
    if dirty {
        save_library(app);
    }
}

fn design_window(app: &mut VectorcraftApp, ui: &mut Ui) {
    let Some(mut draft) = app.ui.infographic_panel.design.take() else {
        return;
    };
    let ctx = ui.ctx().clone();
    let mut open = true;
    let mut save = false;
    let mut cancel = false;
    let panel = &app.ui.infographic_panel;
    egui::Window::new(tl!("Design object")).open(&mut open).collapsible(false).resizable(false).default_width(560.0).show(&ctx, |ui| {
        let mut name = draft.object.name().to_string();
        text_field(ui, tl!("Object name"), &mut name);
        draft.object.set_name(name);

        let is_chart = matches!(draft.object, ObjectDesign::Chart(_));
        let current_style = draft.object.style().to_string();
        let entries = style_entries(&panel.catalog, is_chart);
        if let Some(picked) = Select::new(tl!("Style"), Bind::given(current_style), &entries).show(ui).events.committed().cloned() {
            draft.object.set_style(picked);
            seed_draft(&mut draft, &panel.catalog);
        }
        if let ObjectDesign::Chart(c) = &mut draft.object {
            let entries: Vec<Entry<ChartKind>> = ChartKind::ALL.iter().map(|k| Entry::new(*k, k.id())).collect();
            if let Some(picked) = Select::new(tl!("Chart kind"), Bind::given(c.kind), &entries).show(ui).events.committed().copied() {
                c.kind = picked;
            }
        }
        Text::new(tl!("Per-object overrides")).role(craft::ui::style::TypeRole::Heading).show(ui);
        if is_chart {
            let mut palette = draft.c_palette.clone();
            text_field(ui, tl!("Palette colours (comma separated)"), &mut palette);
            draft.c_palette = palette;
            let mut label_color = draft.c_label_color.clone();
            text_field(ui, tl!("Label colour"), &mut label_color);
            draft.c_label_color = label_color;
            let mut background = draft.c_background.clone();
            text_field(ui, tl!("Background colour (empty for none)"), &mut background);
            draft.c_background = background;
            checkbox_field(ui, tl!("Show axis"), &mut draft.c_axis_show);
            checkbox_field(ui, tl!("Show grid"), &mut draft.c_grid_show);
            checkbox_field(ui, tl!("Show legend"), &mut draft.c_legend_show);
            let legend_entries = [
                Entry::new(LegendPosition::Top, tl!("Top")),
                Entry::new(LegendPosition::Right, tl!("Right")),
                Entry::new(LegendPosition::Bottom, tl!("Bottom")),
                Entry::new(LegendPosition::Hidden, tl!("Hidden")),
            ];
            if let Some(picked) =
                Select::new(tl!("Legend position"), Bind::given(draft.c_legend_position), &legend_entries).show(ui).events.committed().copied()
            {
                draft.c_legend_position = picked;
            }
        } else {
            let mut header_fill = draft.t_header_fill.clone();
            text_field(ui, tl!("Header fill (empty for none)"), &mut header_fill);
            draft.t_header_fill = header_fill;
            let mut body_fill = draft.t_body_fill.clone();
            text_field(ui, tl!("Body fill (empty for none)"), &mut body_fill);
            draft.t_body_fill = body_fill;
            let mut alternate_fill = draft.t_alternate_fill.clone();
            text_field(ui, tl!("Alternate row fill (empty for none)"), &mut alternate_fill);
            draft.t_alternate_fill = alternate_fill;
            let mut width = draft.t_width.clone();
            text_field(ui, tl!("Table width"), &mut width);
            draft.t_width = width;
            let mut row_height = draft.t_row_height.clone();
            text_field(ui, tl!("Row height"), &mut row_height);
            draft.t_row_height = row_height;
            checkbox_field(ui, tl!("Show total row"), &mut draft.t_show_footer);
        }

        apply_draft_overrides(&mut draft, &panel.catalog);
        let frame = preview_frame(&draft);
        let measure = ApproxMeasure;
        let opts = RenderOptions { catalog: &panel.catalog, frame, measure: &measure };
        let render = render_object(&draft.object, &panel.sources, &panel.filters, &opts);
        Text::new(format!("{} {} / {} {}", render.matched_rows, tl!("of"), render.source_rows, tl!("rows matched"))).shade(Shade::Muted).show(ui);
        for warning in render.warnings.iter().take(6) {
            Text::new(warning.clone()).shade(Shade::Muted).show(ui);
        }
        let width = ui.available_width().clamp(160.0, 520.0);
        draw_prims(ui, &render.prims, frame, width);
        Row::new().show(ui, |ui, _| {
            if Button::new(tl!("Save object")).show(ui).clicked() {
                save = true;
            }
            if Button::new(tl!("Cancel")).show(ui).clicked() {
                cancel = true;
            }
            if Button::new(tl!("Reset overrides")).show(ui).clicked() {
                seed_draft(&mut draft, &panel.catalog);
            }
        });
    });
    if save {
        save_draft(app, draft);
    } else if open && !cancel {
        app.ui.infographic_panel.design = Some(draft);
    }
}

fn egui_color(c: Rgba) -> Color32 {
    Color32::from_rgba_unmultiplied(c.0[0], c.0[1], c.0[2], c.0[3])
}

fn draw_prims(ui: &mut Ui, prims: &[Prim], frame: Frame, max_width: f32) {
    let width = max_width.max(80.0);
    let scale = (width / frame.w.max(1.0)).max(0.01);
    let height = (frame.h * scale).max(40.0);
    let (rect, _) = ui.allocate_exact_size(egui::vec2(width, height), egui::Sense::hover());
    ui.painter_at(rect).rect_filled(rect, 0.0, Color32::from_rgb(255, 255, 255));
    let painter = ui.painter_at(rect);
    let at = |x: f32, y: f32| egui::pos2(rect.left() + (x - frame.x) * scale, rect.top() + (y - frame.y) * scale);
    for prim in prims {
        match prim {
            Prim::Rect(r) => {
                let r = egui::Rect::from_min_size(at(r.x, r.y), egui::vec2(r.w * scale, r.h * scale));
                if let Some(fill) = r_fill(prim) {
                    painter.rect_filled(r, 0.0, egui_color(fill));
                }
                if let Some(stroke) = r_stroke(prim) {
                    let (color, width) = stroke;
                    painter.rect_stroke(r, 0.0, EguiStroke::new(width * scale, egui_color(color)), egui::StrokeKind::Inside);
                }
            }
            Prim::Line { x1, y1, x2, y2, stroke, width } => {
                painter.line_segment([at(*x1, *y1), at(*x2, *y2)], EguiStroke::new((*width * scale).max(0.5), egui_color(*stroke)));
            }
            Prim::Polygon(poly) => {
                let points: Vec<egui::Pos2> = poly.points.iter().map(|(x, y)| at(*x, *y)).collect();
                if points.len() < 2 {
                    continue;
                }
                if let Some(fill) = poly.fill {
                    painter.add(egui::Shape::convex_polygon(points.clone(), egui_color(fill), EguiStroke::NONE));
                }
                if let Some(stroke) = poly.stroke {
                    let stroke = EguiStroke::new((poly.stroke_width * scale).max(0.5), egui_color(stroke));
                    if poly.closed {
                        painter.add(egui::Shape::closed_line(points, stroke));
                    } else {
                        painter.add(egui::Shape::line(points, stroke));
                    }
                }
            }
            Prim::Wedge(w) => {
                let steps = ((w.sweep_deg.abs() / 15.0).ceil() as usize).max(1);
                for i in 0..steps {
                    let a0 = (w.start_deg + w.sweep_deg * i as f32 / steps as f32).to_radians();
                    let a1 = (w.start_deg + w.sweep_deg * (i + 1) as f32 / steps as f32).to_radians();
                    let mut points = vec![
                        at(w.cx + w.inner * a0.cos(), w.cy + w.inner * a0.sin()),
                        at(w.cx + w.outer * a0.cos(), w.cy + w.outer * a0.sin()),
                        at(w.cx + w.outer * a1.cos(), w.cy + w.outer * a1.sin()),
                        at(w.cx + w.inner * a1.cos(), w.cy + w.inner * a1.sin()),
                    ];
                    if w.inner <= 0.0 {
                        points = vec![
                            at(w.cx, w.cy),
                            at(w.cx + w.outer * a0.cos(), w.cy + w.outer * a0.sin()),
                            at(w.cx + w.outer * a1.cos(), w.cy + w.outer * a1.sin()),
                        ];
                    }
                    if let Some(fill) = w.fill {
                        painter.add(egui::Shape::convex_polygon(points, egui_color(fill), EguiStroke::NONE));
                    }
                }
            }
            Prim::Text(t) => {
                let align = match (t.align, t.valign) {
                    (HAlign::Left, VAlign::Top) => Align2::LEFT_TOP,
                    (HAlign::Center, VAlign::Top) => Align2::CENTER_TOP,
                    (HAlign::Right, VAlign::Top) => Align2::RIGHT_TOP,
                    (HAlign::Left, VAlign::Middle) => Align2::LEFT_CENTER,
                    (HAlign::Center, VAlign::Middle) => Align2::CENTER_CENTER,
                    (HAlign::Right, VAlign::Middle) => Align2::RIGHT_CENTER,
                    (HAlign::Left, VAlign::Bottom) => Align2::LEFT_BOTTOM,
                    (HAlign::Center, VAlign::Bottom) => Align2::CENTER_BOTTOM,
                    (HAlign::Right, VAlign::Bottom) => Align2::RIGHT_BOTTOM,
                };
                painter.text(at(t.x, t.y), align, &t.text, FontId::proportional((t.size * scale).max(1.0)), egui_color(t.color));
            }
        }
    }
}

fn r_fill(prim: &Prim) -> Option<Rgba> {
    match prim {
        Prim::Rect(r) => r.fill,
        _ => None,
    }
}

fn r_stroke(prim: &Prim) -> Option<(Rgba, f32)> {
    match prim {
        Prim::Rect(r) => r.stroke.map(|c| (c, r.stroke_width)),
        _ => None,
    }
}
