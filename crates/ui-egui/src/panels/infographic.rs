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
use egui::Ui;
use serde_json::Value;
use vectorcraft_infographic::data::{Dtype, FilterId, Source, SourceId, SourceKind, import_source, import_xlsx, xlsx_sheet_names};
use vectorcraft_infographic::pivot::{Agg, FilterOp, FilterState, PivotQuery, ValueField, linked_sources, resolve};

use crate::VectorcraftApp;
use crate::file_asks::Owner;

pub const ID: &str = "infographic";

/// The Infographic panel's run-only state: imported sources, the pivot being
/// built, its filters and transient editor drafts.
#[derive(Clone, Debug, Default)]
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
}

const OPS: [FilterOp; 8] = [FilterOp::Eq, FilterOp::Ne, FilterOp::Gt, FilterOp::Lt, FilterOp::Ge, FilterOp::Le, FilterOp::In, FilterOp::Between];

const AGGS: [Agg; 5] = [Agg::Sum, Agg::Count, Agg::Avg, Agg::Min, Agg::Max];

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
        cur_col != "" && matches!(cur_op, FilterOp::Eq | FilterOp::Ne) && distinct.as_ref().is_some_and(|d| !d.is_empty() && d.len() <= 50);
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
}
