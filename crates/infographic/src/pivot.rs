//! Pivot engine: group-by + aggregate over a [`Source`], honouring the
//! column-keyed filter state (plans/fase-1-data-pivot.md).
//!
//! A [`PivotQuery`] names a source, row/column fields, aggregated values and
//! the filters it listens to. [`resolve`] applies the global [`FilterState`]
//! (keyed by column name, so a filter on `Region` reaches every source that
//! has a `Region` column), groups the surviving rows, aggregates, and returns
//! a [`PivotTable`] whose grand totals always cover the filtered rows.

use std::collections::{BTreeMap, HashMap};

use serde::{Deserialize, Serialize};

use crate::data::{FilterId, Scalar, Source, SourceId};

// ---------------------------------------------------------------------------
// Query model
// ---------------------------------------------------------------------------

/// An aggregation over a value column.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Agg {
    Sum,
    Count,
    Avg,
    Min,
    Max,
}

impl Agg {
    /// Short label for the UI (e.g. in the pivot builder's value list).
    pub fn label(self) -> &'static str {
        match self {
            Agg::Sum => "sum",
            Agg::Count => "count",
            Agg::Avg => "avg",
            Agg::Min => "min",
            Agg::Max => "max",
        }
    }

    /// Parse a builder label back (`"sum"` …), case-insensitive.
    pub fn from_label(s: &str) -> Option<Agg> {
        match s.trim().to_ascii_lowercase().as_str() {
            "sum" => Some(Agg::Sum),
            "count" => Some(Agg::Count),
            "avg" | "average" => Some(Agg::Avg),
            "min" => Some(Agg::Min),
            "max" => Some(Agg::Max),
            _ => None,
        }
    }
}

/// One aggregated field: a column plus how to combine its numbers.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ValueField {
    pub col: String,
    pub agg: Agg,
}

/// A pivot definition over one source. Column references are names (not
/// indices) so a query survives column reordering in a re-import; unknown
/// names simply contribute nothing and are reported in
/// [`PivotOutcome::warnings`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PivotQuery {
    pub source: SourceId,
    pub rows: Vec<String>,
    pub cols: Vec<String>,
    pub values: Vec<ValueField>,
    /// Filters this query listens to. Only these are applied; a global filter
    /// on a column the query does not list does not touch its result.
    pub filters: Vec<FilterId>,
}

impl PivotQuery {
    /// A blank query over `source` (no fields).
    pub fn new(source: SourceId) -> PivotQuery {
        PivotQuery { source, rows: Vec::new(), cols: Vec::new(), values: Vec::new(), filters: Vec::new() }
    }
}

// ---------------------------------------------------------------------------
// Filters (state keyed by column name, lintas source)
// ---------------------------------------------------------------------------

/// A comparison operator for one filter.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum FilterOp {
    Eq,
    Ne,
    Gt,
    Lt,
    Ge,
    Le,
    In,
    Between,
}

impl FilterOp {
    /// Short label for the UI dropdown.
    pub fn label(self) -> &'static str {
        match self {
            FilterOp::Eq => "=",
            FilterOp::Ne => "≠",
            FilterOp::Gt => ">",
            FilterOp::Lt => "<",
            FilterOp::Ge => "≥",
            FilterOp::Le => "≤",
            FilterOp::In => "in",
            FilterOp::Between => "between",
        }
    }

    /// Parse a builder label back.
    pub fn from_label(s: &str) -> Option<FilterOp> {
        match s.trim() {
            "=" | "eq" => Some(FilterOp::Eq),
            "!=" | "ne" | "≠" => Some(FilterOp::Ne),
            ">" | "gt" => Some(FilterOp::Gt),
            "<" | "lt" => Some(FilterOp::Lt),
            ">=" | "ge" | "≥" => Some(FilterOp::Ge),
            "<=" | "le" | "≤" => Some(FilterOp::Le),
            "in" => Some(FilterOp::In),
            "between" => Some(FilterOp::Between),
            _ => None,
        }
    }
}

/// A filter's comparison value(s): one scalar, a set, or an inclusive range.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum FilterValue {
    One(Scalar),
    Set(Vec<Scalar>),
    Range(Scalar, Scalar),
}

impl FilterValue {
    /// The classic single-value editor value for a column's distinct text.
    pub fn text_one(text: &str) -> FilterValue {
        FilterValue::One(Scalar::Str(text.to_string()))
    }
}

/// One named filter definition: column + operator + value(s). The column name
/// is the link key — every source with that column is affected (plans/PRD.md
/// F3), and the panel flags them.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Filter {
    pub id: FilterId,
    pub col: String,
    pub op: FilterOp,
    pub value: FilterValue,
    /// Whether the filter is currently applied. Off filters stay defined (the
    /// query may re-enable them) but contribute nothing to [`resolve`].
    pub enabled: bool,
}

/// The live filter state: definitions by id plus the next free id. Keyed by
/// column name in spirit: [`FilterState::active_for_column`] is what the
/// engine consults per source column.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct FilterState {
    pub filters: Vec<Filter>,
    next_id: u32,
}

impl FilterState {
    /// Add a filter, returning its id.
    pub fn add(&mut self, col: String, op: FilterOp, value: FilterValue) -> FilterId {
        let id = FilterId(self.next_id);
        self.next_id = self.next_id.saturating_add(1);
        self.filters.push(Filter { id, col, op, value, enabled: true });
        id
    }

    /// The filter with `id`, if defined.
    pub fn get(&self, id: FilterId) -> Option<&Filter> {
        self.filters.iter().find(|f| f.id == id)
    }

    /// The mutable filter with `id`, if defined.
    pub fn get_mut(&mut self, id: FilterId) -> Option<&mut Filter> {
        self.filters.iter_mut().find(|f| f.id == id)
    }

    /// Remove a filter definition.
    pub fn remove(&mut self, id: FilterId) -> bool {
        let before = self.filters.len();
        self.filters.retain(|f| f.id != id);
        self.filters.len() != before
    }

    /// Enabled filters on one column name — the cross-source link set for
    /// that column.
    pub fn active_for_column(&self, col: &str) -> Vec<&Filter> {
        self.filters.iter().filter(|f| f.enabled && f.col == col).collect()
    }

    /// Whether any enabled filter targets `col`.
    pub fn is_linked(&self, col: &str) -> bool {
        self.filters.iter().any(|f| f.enabled && f.col == col)
    }
}

/// Compare two scalars for filter purposes: numbers numerically, dates
/// chronologically, text lexicographically (case-sensitive by design: filter
/// values come from the data itself). Mixed kinds compare by kind rank
/// (Empty < Num < Date < Str) so ordering stays total and panic-free.
fn cmp_scalar(a: &Scalar, b: &Scalar) -> std::cmp::Ordering {
    use std::cmp::Ordering;
    match (a, b) {
        (Scalar::Empty, Scalar::Empty) => Ordering::Equal,
        (Scalar::Empty, _) => Ordering::Less,
        (_, Scalar::Empty) => Ordering::Greater,
        (Scalar::Num(x), Scalar::Num(y)) => x.partial_cmp(y).unwrap_or(Ordering::Equal),
        (Scalar::Date(x), Scalar::Date(y)) => x.cmp(y),
        (Scalar::Str(x), Scalar::Str(y)) => x.cmp(y),
        (Scalar::Num(_), _) => Ordering::Less,
        (_, Scalar::Num(_)) => Ordering::Greater,
        (Scalar::Date(_), Scalar::Str(_)) => Ordering::Less,
        (Scalar::Str(_), Scalar::Date(_)) => Ordering::Greater,
    }
}

/// Does `cell` satisfy `filter`? Text cells compare through their text when the
/// filter value is text and the cell is text; a numeric filter value also
/// matches a numeric-looking text cell (see [`Scalar::number`]).
fn satisfies(cell: &Scalar, filter: &Filter) -> bool {
    use std::cmp::Ordering;
    // Normalise: a Str cell that reads as a number compares numerically
    // against a Num filter value (mixed column robustness).
    let cell_num = cell.number();
    let ord_against = |value: &Scalar| -> Ordering {
        match (cell, value) {
            (Scalar::Num(_), Scalar::Num(_)) | (Scalar::Num(_), Scalar::Str(_)) | (Scalar::Str(_), Scalar::Num(_)) => {
                let (cn, vn) = (cell_num, value.number());
                match (cn, vn) {
                    (Some(x), Some(y)) => x.partial_cmp(&y).unwrap_or(Ordering::Equal),
                    _ => cmp_scalar(cell, value),
                }
            }
            _ => cmp_scalar(cell, value),
        }
    };
    let eq = |value: &Scalar| ord_against(value) == Ordering::Equal;
    match (&filter.value, filter.op) {
        (_, FilterOp::Eq) => match &filter.value {
            FilterValue::One(v) => eq(v),
            FilterValue::Set(set) => set.iter().any(&eq),
            FilterValue::Range(a, b) => {
                let t = cell.text();
                let _ = t;
                ord_against(a) != Ordering::Less && ord_against(b) != Ordering::Greater
            }
        },
        (_, FilterOp::Ne) => match &filter.value {
            FilterValue::One(v) => !eq(v),
            FilterValue::Set(set) => !set.iter().any(&eq),
            FilterValue::Range(a, b) => !(ord_against(a) != Ordering::Less && ord_against(b) != Ordering::Greater),
        },
        (_, FilterOp::Gt) => one(filter, |v| ord_against(v) == Ordering::Greater),
        (_, FilterOp::Lt) => one(filter, |v| ord_against(v) == Ordering::Less),
        (_, FilterOp::Ge) => one(filter, |v| ord_against(v) != Ordering::Less),
        (_, FilterOp::Le) => one(filter, |v| ord_against(v) != Ordering::Greater),
        (_, FilterOp::In) => match &filter.value {
            FilterValue::Set(set) => set.iter().any(&eq),
            FilterValue::One(v) => eq(v),
            FilterValue::Range(a, b) => ord_against(a) != Ordering::Less && ord_against(b) != Ordering::Greater,
        },
        (_, FilterOp::Between) => match &filter.value {
            FilterValue::Range(a, b) => ord_against(a) != Ordering::Less && ord_against(b) != Ordering::Greater,
            FilterValue::One(v) => eq(v),
            FilterValue::Set(set) => set.iter().any(&eq),
        },
    }
}

/// Apply a single-valued comparison (`>`, `<`, …) to the filter's value.
fn one(filter: &Filter, pred: impl Fn(&Scalar) -> bool) -> bool {
    match &filter.value {
        FilterValue::One(v) => pred(v),
        FilterValue::Set(set) => set.iter().any(&pred),
        FilterValue::Range(a, _) => pred(a),
    }
}

// ---------------------------------------------------------------------------
// Resolve
// ---------------------------------------------------------------------------

/// One aggregated cell of a pivot table. `None` measures simply do not exist
/// (no matching rows); measures over rows without numbers are `None` too,
/// except `Count`, which counts rows.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Measure {
    pub sum: Option<f64>,
    pub count: usize,
    pub min: Option<f64>,
    pub max: Option<f64>,
}

impl Measure {
    fn new() -> Measure {
        Measure { sum: None, count: 0, min: None, max: None }
    }

    fn add(&mut self, v: Option<f64>) {
        self.count += 1;
        if let Some(n) = v {
            self.sum = Some(self.sum.unwrap_or(0.0) + n);
            self.min = Some(self.min.map_or(n, |m| m.min(n)));
            self.max = Some(self.max.map_or(n, |m| m.max(n)));
        }
    }

    /// This measure under one aggregation.
    pub fn value(self, agg: Agg) -> Option<f64> {
        match agg {
            Agg::Sum => self.sum,
            Agg::Count => Some(self.count as f64),
            Agg::Avg => match (self.sum, self.count) {
                (Some(s), c) if c > 0 => Some(s / c as f64),
                _ => None,
            },
            Agg::Min => self.min,
            Agg::Max => self.max,
        }
    }
}

/// A resolved pivot: ordered row/col keys, one measure grid per value field,
/// and grand totals per value field over the filtered rows.
#[derive(Clone, Debug, PartialEq)]
pub struct PivotTable {
    /// Row group keys, in first-seen order (each entry is one label per row field).
    pub row_keys: Vec<Vec<String>>,
    /// Column group keys, in first-seen order (one label per col field).
    pub col_keys: Vec<Vec<String>>,
    /// `cells[value][row][col]`.
    pub cells: Vec<Vec<Vec<Option<f64>>>>,
    /// Grand total per value field over all filtered rows.
    pub totals: Vec<Option<f64>>,
    /// Rows that entered the aggregation (after filters).
    pub matched_rows: usize,
    /// Rows the source held before filters.
    pub source_rows: usize,
}

/// What [`resolve`] produced: the table plus human-readable warnings (unknown
/// column names, a source that is gone, …) the panel can show.
#[derive(Clone, Debug)]
pub struct PivotOutcome {
    pub table: PivotTable,
    pub warnings: Vec<String>,
}

fn empty_table(source_rows: usize) -> PivotTable {
    PivotTable { row_keys: Vec::new(), col_keys: Vec::new(), cells: Vec::new(), totals: Vec::new(), matched_rows: 0, source_rows }
}

/// Resolve `query` against `sources` under `filter_state`.
///
/// Steps: find the source; keep rows passing every enabled filter the query
/// lists (a filter on a column this source lacks is noted, not fatal); group
/// the survivors by row/col keys in first-seen order; aggregate each value
/// field per group. With no row/col fields everything lands in one group.
pub fn resolve(query: &PivotQuery, sources: &[Source], filter_state: &FilterState) -> PivotOutcome {
    let mut warnings: Vec<String> = Vec::new();
    let Some(source) = sources.iter().find(|s| s.id == query.source) else {
        warnings.push("the query's source is not loaded".into());
        return PivotOutcome { table: empty_table(0), warnings };
    };
    let source_rows = source.rows.len();

    // Resolve column names to indices, warning on the unknown ones.
    let resolve_col = |name: &str, role: &str, warnings: &mut Vec<String>| -> Option<usize> {
        match source.column_index(name) {
            Some(i) => Some(i),
            None => {
                warnings.push(format!("{role} column {name:?} is not in source {:?}", source.name));
                None
            }
        }
    };
    let row_idx: Vec<usize> = query.rows.iter().filter_map(|n| resolve_col(n, "row", &mut warnings)).collect();
    let col_idx: Vec<usize> = query.cols.iter().filter_map(|n| resolve_col(n, "column", &mut warnings)).collect();
    let value_idx: Vec<Option<usize>> = query
        .values
        .iter()
        .map(|v| {
            let i = resolve_col(&v.col, "value", &mut warnings);
            if i.is_none() {
                warnings.push(format!("value {} on {:?} skipped", v.agg.label(), v.col));
            }
            i
        })
        .collect();

    // Active filters this query listens to, resolved against this source.
    let mut active: Vec<(&Filter, usize)> = Vec::new();
    for id in &query.filters {
        let Some(f) = filter_state.get(*id) else { continue };
        if !f.enabled {
            continue;
        }
        match source.column_index(&f.col) {
            Some(ci) => active.push((f, ci)),
            None => warnings.push(format!("filter on {:?} does not apply here (no such column in {:?})", f.col, source.name)),
        }
    }

    // Group survivors.
    let mut row_keys: Vec<Vec<String>> = Vec::new();
    let mut col_keys: Vec<Vec<String>> = Vec::new();
    let mut row_pos: HashMap<Vec<String>, usize> = HashMap::new();
    let mut col_pos: HashMap<Vec<String>, usize> = HashMap::new();
    let key_of =
        |row: &[Scalar], idxs: &[usize]| -> Vec<String> { idxs.iter().map(|i| row.get(*i).map_or_else(String::new, Scalar::text)).collect() };

    let mut measures: Vec<Vec<Vec<Measure>>> = Vec::new(); // [value][row][col]
    let mut totals_m: Vec<Measure> = query.values.iter().map(|_| Measure::new()).collect();
    let mut matched = 0usize;

    let surviving = source.rows.iter().filter(|row| active.iter().all(|(f, ci)| row.get(*ci).is_some_and(|cell| satisfies(cell, f))));

    for row in surviving {
        matched += 1;
        let rk = key_of(row, &row_idx);
        let ck = key_of(row, &col_idx);
        let ri = *row_pos.entry(rk.clone()).or_insert_with(|| {
            row_keys.push(rk);
            row_keys.len() - 1
        });
        let ci = *col_pos.entry(ck.clone()).or_insert_with(|| {
            col_keys.push(ck);
            col_keys.len() - 1
        });
        if measures.is_empty() {
            measures = query.values.iter().map(|_| Vec::new()).collect();
        }
        for (vi, vf) in query.values.iter().enumerate() {
            let cell_val = value_idx.get(vi).copied().flatten().and_then(|ci2| row.get(ci2)).and_then(Scalar::number);
            while measures[vi].len() <= ri {
                measures[vi].push(Vec::new());
            }
            while measures[vi][ri].len() <= ci {
                measures[vi][ri].push(Measure::new());
            }
            measures[vi][ri][ci].add(cell_val);
            if let Some(m) = totals_m.get_mut(vi) {
                m.add(cell_val);
            }
            let _ = vf;
        }
    }

    // Materialise grids sized [row][col], missing groups read as None.
    let n_rows = row_keys.len();
    let n_cols = col_keys.len();
    let mut cells: Vec<Vec<Vec<Option<f64>>>> = Vec::with_capacity(query.values.len());
    for (vi, vf) in query.values.iter().enumerate() {
        let mut grid: Vec<Vec<Option<f64>>> = Vec::with_capacity(n_rows);
        for ri in 0..n_rows {
            let mut line: Vec<Option<f64>> = Vec::with_capacity(n_cols);
            for ci in 0..n_cols {
                let m = measures.get(vi).and_then(|g| g.get(ri)).and_then(|r| r.get(ci)).copied().unwrap_or_else(Measure::new);
                line.push(m.value(vf.agg));
            }
            grid.push(line);
        }
        cells.push(grid);
    }
    let totals: Vec<Option<f64>> = totals_m.iter().zip(query.values.iter()).map(|(m, vf)| m.value(vf.agg)).collect();

    PivotOutcome { table: PivotTable { row_keys, col_keys, cells, totals, matched_rows: matched, source_rows }, warnings }
}

/// Which loaded sources carry a column named `col` (the "linked" indicator:
/// sources a column-keyed filter reaches). Returns source names in load order.
pub fn linked_sources<'a>(sources: &'a [Source], col: &str) -> Vec<&'a str> {
    sources.iter().filter(|s| s.column_index(col).is_some()).map(|s| s.name.as_str()).collect()
}

/// Distinct values of a column across every source that has it, in load
/// order — what a cross-source filter dropdown offers.
pub fn linked_distinct_values(sources: &[Source], col: &str, limit: usize) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for s in sources {
        if let Some(ci) = s.column_index(col) {
            for v in s.distinct_values(ci, limit) {
                if !out.contains(&v) {
                    out.push(v);
                    if out.len() >= limit {
                        return out;
                    }
                }
            }
        }
    }
    out
}

/// Every column name any loaded source has, in first-seen order across
/// sources (the filter panel's column list).
pub fn all_column_names(sources: &[Source]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for s in sources {
        for c in &s.columns {
            if !out.contains(&c.name) {
                out.push(c.name.clone());
            }
        }
    }
    out
}

/// A BTreeMap view of filter state by column name (the plan's
/// `FilterState = BTreeMap<ColName, FilterValue>` shape, for callers that
/// want the enabled value(s) per column).
pub fn state_by_column(state: &FilterState) -> BTreeMap<String, Vec<FilterValue>> {
    let mut map: BTreeMap<String, Vec<FilterValue>> = BTreeMap::new();
    for f in state.filters.iter().filter(|f| f.enabled) {
        map.entry(f.col.clone()).or_default().push(f.value.clone());
    }
    map
}
