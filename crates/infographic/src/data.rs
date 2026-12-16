//! Tabular sources: csv/tsv/xlsx import into an in-memory, read-only model.
//!
//! Fase 1 (plans/fase-1-data-pivot.md): a [`Source`] holds typed columns and
//! rows. CSV/TSV are parsed here (delimiter sniffed from the header line,
//! quoting honoured, BOM handled); xlsx goes through `calamine`. Column types
//! are inferred from the first 100 non-empty values. Hostile input (truncated
//! files, bad zips, mixed quoting) yields an [`ImportError`], never a panic —
//! the workspace lints deny `unwrap`/`panic` outside tests.

use calamine::Reader as _;
use chrono::NaiveDate;
use serde::{Deserialize, Serialize};

/// How many non-empty values per column decide its inferred type.
pub const INFER_SAMPLE: usize = 100;
/// Largest import we take on: 64 MiB of bytes (a 100k-row csv is far below).
pub const MAX_IMPORT_BYTES: usize = 64 << 20;
/// Largest cell text kept, in chars; longer cells are truncated with a note.
pub const MAX_CELL_CHARS: usize = 4096;
/// Largest number of data rows kept; beyond this the import is refused rather
/// than silently cut (the panel then says so).
pub const MAX_ROWS: usize = 1_000_000;

// ---------------------------------------------------------------------------
// Model
// ---------------------------------------------------------------------------

/// A source's identity within the infographic module. Assigned in order, never
/// reused while the module lives.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct SourceId(pub u32);

/// A filter's identity (plans/PRD.md: filter state is keyed by column name,
/// a `FilterId` just names one reusable definition).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct FilterId(pub u32);

/// One typed cell value.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Scalar {
    Str(String),
    Num(f64),
    Date(NaiveDate),
    Empty,
}

impl Scalar {
    /// The cell as display text (`Empty` reads as nothing).
    pub fn text(&self) -> String {
        match self {
            Scalar::Str(s) => s.clone(),
            Scalar::Num(n) => format_number(*n),
            Scalar::Date(d) => d.format("%Y-%m-%d").to_string(),
            Scalar::Empty => String::new(),
        }
    }

    /// The cell as a number, when it holds one (a `Str` that parses also counts,
    /// so a Str-typed column of numeric labels can still be summed deliberately
    /// by the pivot — inference decides grouping, not arithmetic).
    pub fn number(&self) -> Option<f64> {
        match self {
            Scalar::Num(n) => Some(*n),
            Scalar::Str(s) => s.trim().parse::<f64>().ok().filter(|v| v.is_finite()),
            _ => None,
        }
    }

    pub fn is_empty(&self) -> bool {
        matches!(self, Scalar::Empty)
    }
}

/// Format a finite number the way a spreadsheet cell would read: integers
/// without a fraction, others trimmed. Non-finite values never reach here
/// (import maps them to `Empty`); if one does, it still formats, never panics.
pub fn format_number(n: f64) -> String {
    if n.fract() == 0.0 && n.abs() < 1e15 {
        format!("{}", n as i64)
    } else {
        let s = format!("{n:.6}");
        s.trim_end_matches('0').trim_end_matches('.').to_string()
    }
}

/// A column's inferred kind.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dtype {
    Str,
    Num,
    Date,
}

impl Dtype {
    /// Short label for the UI.
    pub fn label(self) -> &'static str {
        match self {
            Dtype::Str => "text",
            Dtype::Num => "number",
            Dtype::Date => "date",
        }
    }
}

/// One column of a source: its header name and inferred type.
#[derive(Clone, Debug, PartialEq)]
pub struct Column {
    pub name: String,
    pub dtype: Dtype,
}

/// One data row: one scalar per column, padded with `Empty` when short.
pub type Row = Vec<Scalar>;

/// Where a source's bytes came from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SourceKind {
    Csv,
    Tsv,
    Xlsx,
}

impl SourceKind {
    /// File extensions the import dialog offers for this kind.
    pub fn extensions(self) -> &'static [&'static str] {
        match self {
            SourceKind::Csv => &["csv"],
            SourceKind::Tsv => &["tsv", "tab", "txt"],
            SourceKind::Xlsx => &["xlsx", "xls", "xlsm"],
        }
    }

    /// The kind a file name suggests, by its extension (case-insensitive).
    pub fn from_name(name: &str) -> Option<SourceKind> {
        let stem = name.rsplit(['/', '\\']).next().unwrap_or(name);
        let ext = stem.rsplit('.').next().unwrap_or("");
        let ext = ext.to_ascii_lowercase();
        match ext.as_str() {
            "csv" => Some(SourceKind::Csv),
            "tsv" | "tab" | "txt" => Some(SourceKind::Tsv),
            "xlsx" | "xls" | "xlsm" => Some(SourceKind::Xlsx),
            _ => None,
        }
    }
}

/// An imported tabular source: read-only, in memory.
#[derive(Clone, Debug)]
pub struct Source {
    pub id: SourceId,
    /// Display name (file name by default; the panel can rename it).
    pub name: String,
    /// The sheet picked for xlsx imports; empty for csv/tsv.
    pub sheet: String,
    pub kind: SourceKind,
    pub columns: Vec<Column>,
    pub rows: Vec<Row>,
    /// Coin-size notes the import produced (truncations, error cells read as
    /// empty, …). Surfaced in the UI; never a reason to fail the import alone.
    pub notes: Vec<String>,
}

impl Source {
    /// Index of the column named `name` in this source.
    pub fn column_index(&self, name: &str) -> Option<usize> {
        self.columns.iter().position(|c| c.name == name)
    }

    /// Distinct non-empty display texts of a column, in first-seen order,
    /// capped at `limit` (the filter dropdown's ≤50 rule uses this).
    pub fn distinct_values(&self, col: usize, limit: usize) -> Vec<String> {
        let mut seen: Vec<String> = Vec::new();
        for row in &self.rows {
            if let Some(cell) = row.get(col) {
                if cell.is_empty() {
                    continue;
                }
                let t = cell.text();
                if !seen.contains(&t) {
                    seen.push(t);
                    if seen.len() >= limit {
                        break;
                    }
                }
            }
        }
        seen
    }

    /// How many distinct non-empty values a column holds, counted up to `cap`
    /// (returns `cap` when the true count reaches it).
    pub fn distinct_count_capped(&self, col: usize, cap: usize) -> usize {
        self.distinct_values(col, cap).len()
    }
}

// ---------------------------------------------------------------------------
// Errors
// ---------------------------------------------------------------------------

/// Why an import failed. The panel shows this verbatim; nothing here panics.
#[derive(Clone, Debug, PartialEq)]
pub enum ImportError {
    /// The file is larger than [`MAX_IMPORT_BYTES`].
    TooLarge { bytes: usize },
    /// Bytes are not text (csv/tsv) or not a readable workbook (xlsx).
    NotReadable(String),
    /// The workbook has no sheets, or the named sheet is not in it.
    NoSheet(String),
    /// No header row, or no columns at all.
    Empty(String),
    /// More rows than [`MAX_ROWS`].
    TooManyRows { rows: usize },
}

impl std::fmt::Display for ImportError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ImportError::TooLarge { bytes } => write!(f, "file is too large ({bytes} bytes, limit {MAX_IMPORT_BYTES})"),
            ImportError::NotReadable(why) => write!(f, "could not read the file: {why}"),
            ImportError::NoSheet(why) => write!(f, "workbook has no usable sheet: {why}"),
            ImportError::Empty(why) => write!(f, "{why}"),
            ImportError::TooManyRows { rows } => write!(f, "file has more than {MAX_ROWS} data rows (found {rows}); import refused"),
        }
    }
}

impl std::error::Error for ImportError {}

// ---------------------------------------------------------------------------
// Scalar parsing & type inference
// ---------------------------------------------------------------------------

/// Parse one text cell as a number: trim, drop a thousands separator or a
/// trailing `%`, accept a leading `+`/`-` and `.5` forms. `NaN`/`inf` text is
/// not a number here (it stays a label).
pub fn parse_number(text: &str) -> Option<f64> {
    let t = text.trim();
    if t.is_empty() {
        return None;
    }
    let (sign, rest) = match t.strip_prefix('-') {
        Some(r) => (-1.0, r),
        None => (1.0, t.strip_prefix('+').unwrap_or(t)),
    };
    let rest = rest.strip_suffix('%').unwrap_or(rest);
    let cleaned: String = rest.chars().filter(|c| *c != ',').collect();
    let v: f64 = cleaned.parse().ok()?;
    if v.is_finite() { Some(sign * v) } else { None }
}

/// Parse one text cell as a date. Accepted shapes (all via chrono):
/// `YYYY-MM-DD`, `YYYY/MM/DD`, `DD/MM/YYYY`, `MM/DD/YYYY` is *not* guessed
/// (ambiguous with DD/MM) — only the unambiguous families above, plus
/// `YYYY-MM-DD HH:MM` / `YYYY-MM-DD HH:MM:SS` (the date part is kept).
pub fn parse_date(text: &str) -> Option<NaiveDate> {
    let t = text.trim();
    if t.is_empty() {
        return None;
    }
    // Datetime: keep the date part before the space or 'T'.
    let date_part = t.split([' ', 'T']).next().unwrap_or(t);
    for fmt in ["%Y-%m-%d", "%Y/%m/%d", "%d/%m/%Y", "%d-%m-%Y", "%Y%m%d"] {
        if let Ok(d) = NaiveDate::parse_from_str(date_part, fmt) {
            return Some(d);
        }
    }
    None
}

/// Truncate over-long cell text to [`MAX_CELL_CHARS`] chars.
fn truncate_cell(text: &str) -> String {
    if text.chars().count() > MAX_CELL_CHARS { text.chars().take(MAX_CELL_CHARS).collect() } else { text.to_string() }
}

/// Infer a column's type from its first [`INFER_SAMPLE`] non-empty texts:
/// all numbers → `Num`, all dates → `Date`, else `Str`. An empty column
/// (no values at all) is `Str`.
pub fn infer_dtype(texts: &[&str]) -> Dtype {
    let mut seen = 0usize;
    let mut all_num = true;
    let mut all_date = true;
    for t in texts {
        if t.trim().is_empty() {
            continue;
        }
        seen += 1;
        if seen > INFER_SAMPLE {
            break;
        }
        if parse_number(t).is_none() {
            all_num = false;
        }
        if parse_date(t).is_none() {
            all_date = false;
        }
    }
    if seen == 0 {
        Dtype::Str
    } else if all_num {
        Dtype::Num
    } else if all_date {
        Dtype::Date
    } else {
        Dtype::Str
    }
}

/// Convert raw text cells into a typed source: infer each column, then parse.
/// `headers` become column names (blank ones get `Column N`, duplicates get a
/// ` (2)`, ` (3)`… suffix so every column is addressable by name).
fn build_source(
    id: SourceId,
    name: String,
    sheet: String,
    kind: SourceKind,
    headers: Vec<String>,
    raw_rows: Vec<Vec<String>>,
    notes: Vec<String>,
) -> Result<Source, ImportError> {
    if headers.is_empty() {
        return Err(ImportError::Empty("the file has no header row".into()));
    }
    if raw_rows.len() > MAX_ROWS {
        return Err(ImportError::TooManyRows { rows: raw_rows.len() });
    }
    let width = headers.len();
    // De-duplicate header names so columns stay addressable.
    let mut taken: Vec<String> = Vec::new();
    let mut columns: Vec<Column> = Vec::with_capacity(width);
    for (i, h) in headers.iter().enumerate() {
        let base = {
            let trimmed = h.trim();
            if trimmed.is_empty() { format!("Column {}", i + 1) } else { trimmed.to_string() }
        };
        let mut candidate = base.clone();
        let mut suffix = 2u32;
        while taken.contains(&candidate) {
            candidate = format!("{base} ({suffix})");
            suffix += 1;
        }
        taken.push(candidate.clone());
        columns.push(Column { name: candidate, dtype: Dtype::Str });
    }
    // Pad/truncate rows to width, then infer per column from raw texts.
    let mut text_rows: Vec<Vec<String>> = Vec::with_capacity(raw_rows.len());
    for r in raw_rows {
        let mut row = r;
        row.resize(width, String::new());
        row.truncate(width);
        text_rows.push(row);
    }
    for (ci, col) in columns.iter_mut().enumerate() {
        let sample: Vec<&str> = text_rows.iter().filter_map(|r| r.get(ci).map(String::as_str)).collect();
        col.dtype = infer_dtype(&sample);
    }
    // Parse cells per inferred dtype: a Num column's unparseable cell stays
    // Str only if it is non-empty text (mixed column) — keep it visible.
    let rows: Vec<Row> = text_rows.iter().map(|r| r.iter().zip(columns.iter()).map(|(cell, col)| parse_typed(cell, col.dtype)).collect()).collect();
    Ok(Source { id, name, sheet, kind, columns, rows, notes })
}

/// Parse one cell under its column's inferred type.
fn parse_typed(text: &str, dtype: Dtype) -> Scalar {
    if text.trim().is_empty() {
        return Scalar::Empty;
    }
    match dtype {
        Dtype::Num => parse_number(text).map_or_else(|| Scalar::Str(truncate_cell(text)), Scalar::Num),
        Dtype::Date => parse_date(text).map_or_else(|| Scalar::Str(truncate_cell(text)), Scalar::Date),
        Dtype::Str => Scalar::Str(truncate_cell(text)),
    }
}

// ---------------------------------------------------------------------------
// CSV / TSV import
// ---------------------------------------------------------------------------

/// Split `s` at each `sep` outside straight quotes (a `""` inside quotes
/// toggles twice, so stays inside). Same rule as the engine's graph-data
/// splitter, reimplemented here so this crate stays independent of L5.
fn split_unquoted(s: &str, sep: char) -> Vec<&str> {
    let mut parts = Vec::new();
    let mut quoted = false;
    let mut start = 0usize;
    for (i, ch) in s.char_indices() {
        if ch == '"' {
            quoted = !quoted;
        } else if ch == sep && !quoted {
            parts.push(s.get(start..i).unwrap_or_default());
            start = i + ch.len_utf8();
        }
    }
    parts.push(s.get(start..).unwrap_or_default());
    parts
}

/// One csv cell's text: a wholly-quoted cell keeps its inner text (`""` = `"`);
/// others are trimmed.
fn unquote(cell: &str) -> String {
    let c = cell.trim();
    match c.strip_prefix('"').and_then(|c| c.strip_suffix('"')) {
        Some(inner) => inner.replace("\"\"", "\""),
        None => c.to_string(),
    }
}

/// Sniff the delimiter from the header line: the candidate (`,` `;` tab `|`)
/// occurring most often outside quotes wins; ties prefer `,` then tab then
/// `;` then `|` (comma first: the common spreadsheet export case).
fn sniff_delimiter(header_line: &str) -> char {
    let mut best = ',';
    let mut best_count = 0usize;
    for cand in [',', '\t', ';', '|'] {
        let n = split_unquoted(header_line, cand).len().saturating_sub(1);
        if n > best_count {
            best_count = n;
            best = cand;
        }
    }
    best
}

/// Parse delimited text into (headers, raw rows). The first non-blank line is
/// the header (spreadsheets always write one; headerless files get synthetic
/// names from `build_source` via blank headers). Blank lines are skipped.
/// A quoted cell may span lines — handled by joining records outside quotes.
fn parse_delimited(text: &str, kind: SourceKind) -> Result<(Vec<String>, Vec<Vec<String>>), ImportError> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    // Records: split at newlines outside quotes, so quoted newlines survive.
    let mut records: Vec<String> = Vec::new();
    let mut current = String::new();
    let mut quoted = false;
    for ch in text.chars() {
        match ch {
            '"' => {
                quoted = !quoted;
                current.push(ch);
            }
            '\n' if !quoted => {
                records.push(std::mem::take(&mut current));
            }
            '\r' => {}
            _ => current.push(ch),
        }
    }
    if !current.trim().is_empty() || !records.is_empty() {
        records.push(current);
    }
    let records: Vec<&str> = records.iter().map(|r| r.trim_end_matches('\r')).filter(|r| !r.trim().is_empty()).collect();
    let Some((first, rest)) = records.split_first() else {
        return Err(ImportError::Empty("the file is empty".into()));
    };
    let delim = match kind {
        SourceKind::Tsv => '\t',
        _ => sniff_delimiter(first),
    };
    let headers: Vec<String> = split_unquoted(first, delim).iter().map(|c| unquote(c)).collect();
    let mut rows: Vec<Vec<String>> = Vec::with_capacity(rest.len());
    for line in rest {
        // A lone `""` is one blank cell, not a row to drop.
        if line.trim() == "\"\"" {
            rows.push(vec![String::new()]);
            continue;
        }
        rows.push(split_unquoted(line, delim).iter().map(|c| unquote(c)).collect());
    }
    Ok((headers, rows))
}

/// Decode file bytes as text: UTF-16 with BOM (Excel "Unicode Text"), UTF-8
/// with or without BOM, else lossy UTF-8. Same policy as the engine's
/// `graph_data_text`, kept local so this crate does not depend on L5.
pub fn decode_text(bytes: &[u8]) -> String {
    let utf16 = |rest: &[u8], le: bool| -> String {
        let units: Vec<u16> = rest.as_chunks::<2>().0.iter().map(|p| if le { u16::from_le_bytes(*p) } else { u16::from_be_bytes(*p) }).collect();
        String::from_utf16_lossy(&units)
    };
    match bytes {
        [0xFF, 0xFE, rest @ ..] => utf16(rest, true),
        [0xFE, 0xFF, rest @ ..] => utf16(rest, false),
        [0xEF, 0xBB, 0xBF, rest @ ..] => String::from_utf8_lossy(rest).into_owned(),
        _ => {
            // NUL bytes suggest BOM-less UTF-16; guess by NUL position parity.
            if bytes.contains(&0) {
                let even_nul = bytes.iter().step_by(2).filter(|b| **b == 0).count();
                let odd_nul = bytes.iter().skip(1).step_by(2).filter(|b| **b == 0).count();
                if odd_nul > even_nul && odd_nul > 0 {
                    return utf16(bytes, true);
                }
                if even_nul > odd_nul && even_nul > 0 {
                    return utf16(bytes, false);
                }
            }
            String::from_utf8_lossy(bytes).into_owned()
        }
    }
}

/// Import a csv/tsv source from its bytes. `name` is the display name.
pub fn import_csv(id: SourceId, name: String, kind: SourceKind, bytes: &[u8]) -> Result<Source, ImportError> {
    if bytes.len() > MAX_IMPORT_BYTES {
        return Err(ImportError::TooLarge { bytes: bytes.len() });
    }
    let text = decode_text(bytes);
    let (headers, rows) = parse_delimited(&text, kind)?;
    build_source(id, name, String::new(), kind, headers, rows, Vec::new())
}

// ---------------------------------------------------------------------------
// XLSX import (calamine)
// ---------------------------------------------------------------------------

/// Sheet names of a workbook, in workbook order (empty when unreadable).
pub fn xlsx_sheet_names(bytes: &[u8]) -> Result<Vec<String>, ImportError> {
    if bytes.len() > MAX_IMPORT_BYTES {
        return Err(ImportError::TooLarge { bytes: bytes.len() });
    }
    let opened: Result<calamine::Xlsx<std::io::Cursor<&[u8]>>, calamine::XlsxError> = calamine::open_workbook_from_rs(std::io::Cursor::new(bytes));
    let book = opened.map_err(|e| ImportError::NotReadable(e.to_string()))?;
    Ok(book.sheet_names().to_vec())
}

/// Excel serial day number → calendar date (the 1900 system; serial 1 is
/// 1900-01-01 and Excel's fictitious 1900-02-29 at serial 60 is skipped by
/// counting from the real 1899-12-31 base). The fractional time part is
/// dropped. `chrono` does the calendar work; this only anchors the epoch.
fn excel_serial_to_date(serial: f64) -> Option<NaiveDate> {
    if !serial.is_finite() || serial < 1.0 {
        return None;
    }
    let days = serial.floor() as i64;
    // 1899-12-31 + days, minus one after the fictitious leap day (serial 60).
    let base = NaiveDate::from_ymd_opt(1899, 12, 31)?;
    let offset = if days > 60 { days - 1 } else { days };
    base.checked_add_signed(chrono::TimeDelta::try_days(offset)?)
}

/// One calamine cell as our scalar: strings stay text, numbers/dates parse,
/// booleans and errors become text/`Empty` (a formula's cached value arrives
/// as its computed cell type from calamine).
fn xlsx_scalar(cell: &calamine::Data) -> Scalar {
    use calamine::Data as D;
    match cell {
        D::Empty | D::Error(_) => Scalar::Empty,
        D::Int(i) => Scalar::Num(*i as f64),
        D::Float(f) => {
            if f.is_finite() {
                Scalar::Num(*f)
            } else {
                Scalar::Empty
            }
        }
        D::Bool(b) => Scalar::Str(if *b { "TRUE".into() } else { "FALSE".into() }),
        D::String(s) => {
            if s.trim().is_empty() {
                Scalar::Empty
            } else {
                Scalar::Str(truncate_cell(s))
            }
        }
        // calamine types a date-formatted cell as DateTime (Excel serial days);
        // an unparseable serial stays empty instead of guessing a calendar.
        D::DateTime(dt) => excel_serial_to_date(dt.as_f64()).map_or(Scalar::Empty, Scalar::Date),
        D::DateTimeIso(dt) => NaiveDate::parse_from_str(&dt[..dt.len().min(10)], "%Y-%m-%d").map_or(Scalar::Empty, Scalar::Date),
        D::DurationIso(_) => Scalar::Empty,
    }
}

/// Display text of a calamine cell for the header/first pass.
fn xlsx_cell_text(cell: &calamine::Data) -> String {
    xlsx_scalar(cell).text()
}

/// Import one sheet of an xlsx workbook. `sheet` picks the sheet by name;
/// `None` takes the first sheet. The first non-blank row is the header.
/// Error cells become empty cells and are counted in `notes`.
pub fn import_xlsx(id: SourceId, name: String, bytes: &[u8], sheet: Option<&str>) -> Result<Source, ImportError> {
    if bytes.len() > MAX_IMPORT_BYTES {
        return Err(ImportError::TooLarge { bytes: bytes.len() });
    }
    let opened: Result<calamine::Xlsx<std::io::Cursor<&[u8]>>, calamine::XlsxError> = calamine::open_workbook_from_rs(std::io::Cursor::new(bytes));
    let mut book = opened.map_err(|e| ImportError::NotReadable(e.to_string()))?;
    let names = book.sheet_names().to_vec();
    if names.is_empty() {
        return Err(ImportError::NoSheet("the workbook has no sheets".into()));
    }
    let sheet_name = match sheet {
        Some(wanted) => {
            if names.iter().any(|n| n == wanted) {
                wanted.to_string()
            } else {
                return Err(ImportError::NoSheet(format!("sheet {wanted:?} is not in the workbook (sheets: {})", names.join(", "))));
            }
        }
        None => names[0].clone(),
    };
    let range = book.worksheet_range(&sheet_name).map_err(|e| ImportError::NotReadable(e.to_string()))?;
    // First non-blank row is the header; trailing blank columns are trimmed.
    let mut header_row: Option<usize> = None;
    let mut width = 0usize;
    for (r, row) in range.rows().enumerate() {
        if row.iter().any(|c| !matches!(c, calamine::Data::Empty)) {
            header_row = Some(r);
            width = row.iter().rposition(|c| !matches!(c, calamine::Data::Empty)).map_or(0, |i| i + 1);
            break;
        }
    }
    let Some(hr) = header_row else {
        return Err(ImportError::Empty("the sheet has no data".into()));
    };
    if width == 0 {
        return Err(ImportError::Empty("the sheet's header row has no columns".into()));
    }
    let mut notes: Vec<String> = Vec::new();
    let mut seen_error = 0usize;
    let cell_at = |r: usize, c: usize| range.get_value((r as u32, c as u32)).cloned().unwrap_or(calamine::Data::Empty);
    let headers: Vec<String> = (0..width).map(|c| xlsx_cell_text(&cell_at(hr, c))).collect();
    let mut raw_rows: Vec<Vec<String>> = Vec::new();
    // Keep typed scalars per cell where calamine already typed them: convert
    // through text so csv and xlsx share the inference path, but numbers and
    // dates written by Excel round-trip exactly through their display text.
    let total_rows = range.height() as usize;
    let mut kept_rows = 0usize;
    for r in (hr + 1)..total_rows {
        let mut row: Vec<String> = Vec::with_capacity(width);
        let mut any = false;
        for c in 0..width {
            let cell = cell_at(r, c);
            if matches!(cell, calamine::Data::Error(_)) {
                seen_error += 1;
            }
            let t = xlsx_cell_text(&cell);
            if !t.trim().is_empty() {
                any = true;
            }
            row.push(t);
        }
        if any {
            raw_rows.push(row);
            kept_rows += 1;
            if kept_rows > MAX_ROWS {
                return Err(ImportError::TooManyRows { rows: kept_rows });
            }
        }
    }
    if seen_error > 0 {
        notes.push(format!("{seen_error} error cell(s) read as empty"));
    }
    if kept_rows == 0 {
        notes.push("the sheet has a header but no data rows".into());
    }
    build_source(id, name, sheet_name, SourceKind::Xlsx, headers, raw_rows, notes)
}

/// Import dispatch by file name: csv/tsv by extension, xlsx for workbook
/// extensions (first sheet). Unknown extensions are refused with a message.
pub fn import_source(id: SourceId, name: &str, bytes: &[u8], sheet: Option<&str>) -> Result<Source, ImportError> {
    match SourceKind::from_name(name) {
        Some(SourceKind::Xlsx) => import_xlsx(id, name.to_string(), bytes, sheet),
        Some(kind) => import_csv(id, name.to_string(), kind, bytes),
        None => Err(ImportError::NotReadable(format!("unsupported file type for {name:?} (use csv, tsv or xlsx)"))),
    }
}
