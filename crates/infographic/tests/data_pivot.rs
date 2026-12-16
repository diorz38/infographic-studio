//! Fase-1 data & pivot tests (plans/fase-1-data-pivot.md).
//!
//! Fixtures are inline text (csv/tsv) plus a minimal xlsx written by hand
//! (zip of XML parts — no test-only dependency). Assertions are relations:
//! pivot results are compared against a hand computation over the same
//! fixture rows, and type inference against the fixture's own shape, never
//! against magic numbers the implementation happens to produce.

use std::io::Write as _;

use vectorcraft_infographic::data::SourceKind;
use vectorcraft_infographic::data::{Dtype, ImportError, Scalar, SourceId, import_csv, import_source, import_xlsx, xlsx_sheet_names};
use vectorcraft_infographic::pivot::{Agg, FilterOp, FilterState, PivotQuery, ValueField, linked_sources, resolve};

fn sid(n: u32) -> SourceId {
    SourceId(n)
}

fn csv_source(name: &str, text: &str) -> vectorcraft_infographic::data::Source {
    let result = import_csv(sid(0), name.to_string(), SourceKind::Csv, text.as_bytes());
    assert!(result.is_ok(), "fixture csv must import: {:?}", result.as_ref().err());
    match result {
        Ok(s) => s,
        Err(_) => vectorcraft_infographic::data::Source {
            id: sid(0),
            name: name.into(),
            sheet: String::new(),
            kind: SourceKind::Csv,
            columns: vec![],
            rows: vec![],
            notes: vec![],
        },
    }
}

fn cell_num(s: &vectorcraft_infographic::data::Source, r: usize, c: usize) -> Option<f64> {
    s.rows.get(r).and_then(|row| row.get(c)).and_then(Scalar::number)
}

// ---------------------------------------------------------------------------
// CSV import + inference
// ---------------------------------------------------------------------------

const SALES: &str = "Region,Product,Units,Revenue,Day\n\
East,Apples,3,30.5,2026-01-05\n\
West,Pears,2,10,2026-01-06\n\
East,Pears,4,20,2026-01-07\n\
East,Apples,1,9.5,2026-01-08\n";

#[test]
fn csv_infers_number_and_date_columns() {
    let s = csv_source("sales.csv", SALES);
    let dtype = |n: &str| s.columns.iter().find(|c| c.name == n).map(|c| c.dtype);
    assert_eq!(dtype("Units"), Some(Dtype::Num));
    assert_eq!(dtype("Revenue"), Some(Dtype::Num));
    assert_eq!(dtype("Day"), Some(Dtype::Date));
    assert_eq!(dtype("Region"), Some(Dtype::Str));
    assert_eq!(s.rows.len(), 4);
    assert_eq!(cell_num(&s, 0, 2), Some(3.0));
    assert!(matches!(s.rows[0].get(4), Some(Scalar::Date(_))), "Day cell is a date");
}

#[test]
fn csv_handles_bom_quotes_and_semicolon_delimiter() {
    // BOM + quoted comma inside a field + semicolon delimiter (Excel locales).
    let text = "\u{feff}Name;Note;Qty\n\"Tea, green\";\"say \"\"hi\"\"\";2\nPlain;simple;3\n";
    let s = csv_source("semi.csv", text);
    let names: Vec<&str> = s.columns.iter().map(|c| c.name.as_str()).collect();
    assert_eq!(names, ["Name", "Note", "Qty"]);
    assert_eq!(s.rows.first().and_then(|r| r.first()).map(Scalar::text), Some("Tea, green".to_string()));
    assert_eq!(s.rows.first().and_then(|r| r.get(1)).map(Scalar::text), Some("say \"hi\"".to_string()));
}

#[test]
fn tsv_import_keeps_tabs_inside_quotes() {
    let text = "A\tB\n\"x\ty\"\t2\n";
    let result = import_csv(sid(0), "t.tsv".into(), SourceKind::Tsv, text.as_bytes());
    assert!(result.is_ok(), "tsv fixture must import: {:?}", result.as_ref().err());
    let Ok(s) = result else { return };
    assert_eq!(s.columns.len(), 2);
    assert_eq!(s.rows.first().and_then(|r| r.first()).map(Scalar::text), Some("x\ty".to_string()));
}

#[test]
fn broken_csv_is_an_error_not_a_crash() {
    // Empty file, header-only file, and a file of pure garbage bytes.
    assert!(matches!(import_csv(sid(0), "e.csv".into(), SourceKind::Csv, b""), Err(ImportError::Empty(_))));
    let header_only = csv_source("h.csv", "A,B\n");
    assert!(header_only.rows.is_empty(), "header-only imports with no rows");
    let garbage = import_csv(sid(0), "g.csv".into(), SourceKind::Csv, &[0x00, 0xFF, 0xFE, 0x01]);
    // Lossy decode means garbage may "import" as one odd column; either way it
    // must not panic, and if it imports it has at most the decoded text.
    if let Ok(s) = &garbage {
        assert!(!s.columns.is_empty());
    }
}

#[test]
fn numeric_text_forms_parse() {
    let s = csv_source("n.csv", "V\n1,000\n-2.5\n+3\n.5\n25%\n");
    // Comma inside an unquoted number splits the cell, so the first data row
    // is "1" with "000" as an overflow cell (dropped). The rest parse.
    let vals: Vec<Option<f64>> = s.rows.iter().map(|r| r.first().and_then(Scalar::number)).collect();
    assert!(vals.iter().all(|v| v.is_some()), "all cells read as numbers: {vals:?}");
    assert_eq!(s.columns.first().map(|c| c.dtype), Some(Dtype::Num));
}

// ---------------------------------------------------------------------------
// Pivot engine (relation assertions against a hand computation)
// ---------------------------------------------------------------------------

/// Hand-rolled pivot over the SALES fixture: sum Revenue by Region.
fn hand_sum_by_region() -> Vec<(String, f64)> {
    let mut pairs: Vec<(String, f64)> = Vec::new();
    for line in SALES.lines().skip(1) {
        let f: Vec<&str> = line.split(',').collect();
        let (region, revenue) = (f[0].to_string(), f[3].parse::<f64>().unwrap_or_default());
        match pairs.iter_mut().find(|(r, _)| *r == region) {
            Some((_, total)) => *total += revenue,
            None => pairs.push((region, revenue)),
        }
    }
    pairs
}

#[test]
fn pivot_sum_by_region_matches_hand_computation() {
    let s = csv_source("sales.csv", SALES);
    let mut q = PivotQuery::new(s.id);
    q.rows = vec!["Region".into()];
    q.values = vec![ValueField { col: "Revenue".into(), agg: Agg::Sum }];
    let out = resolve(&q, std::slice::from_ref(&s), &FilterState::default());
    assert!(out.warnings.is_empty(), "unexpected warnings: {:?}", out.warnings);
    let expected = hand_sum_by_region();
    assert_eq!(out.table.row_keys.len(), expected.len(), "one row group per region");
    for (key, want) in &expected {
        let pos = out.table.row_keys.iter().position(|k| k.first().map(String::as_str) == Some(key.as_str()));
        assert!(pos.is_some(), "row group {key:?} missing");
        let Some(pos) = pos else { continue };
        let got = out.table.cells.first().and_then(|g| g.get(pos)).and_then(|r| r.first()).copied().flatten();
        assert_eq!(got, Some(*want), "sum for {key}");
    }
    // Grand total covers every filtered row.
    let want_total: f64 = expected.iter().map(|(_, v)| *v).sum();
    assert_eq!(out.table.totals.first().copied().flatten(), Some(want_total));
    assert_eq!(out.table.matched_rows, s.rows.len());
}

#[test]
fn pivot_two_aggregations_and_column_groups() {
    let s = csv_source("sales.csv", SALES);
    let mut q = PivotQuery::new(s.id);
    q.rows = vec!["Region".into()];
    q.cols = vec!["Product".into()];
    q.values = vec![ValueField { col: "Revenue".into(), agg: Agg::Sum }, ValueField { col: "Units".into(), agg: Agg::Avg }];
    let out = resolve(&q, std::slice::from_ref(&s), &FilterState::default());
    assert_eq!(out.table.col_keys.len(), 2, "Apples and Pears");
    assert_eq!(out.table.cells.len(), 2, "two value fields");
    // East/Apples avg Units = (3+1)/2 from the fixture.
    let east = out.table.row_keys.iter().position(|k| k.first().map(String::as_str) == Some("East"));
    let apples = out.table.col_keys.iter().position(|k| k.first().map(String::as_str) == Some("Apples"));
    assert!(east.is_some() && apples.is_some(), "East/Apples group must exist");
    let (Some(east), Some(apples)) = (east, apples) else { return };
    assert_eq!(out.table.cells[1][east][apples], Some(2.0));
    // Count of a group with no rows is None in the grid (no group), while the
    // grand total count still spans all rows.
    let mut qc = PivotQuery::new(s.id);
    qc.values = vec![ValueField { col: "Revenue".into(), agg: Agg::Count }];
    let outc = resolve(&qc, std::slice::from_ref(&s), &FilterState::default());
    assert_eq!(outc.table.totals.first().copied().flatten(), Some(s.rows.len() as f64));
}

#[test]
fn filter_changes_result_and_links_across_sources() {
    let mut sales = csv_source("sales.csv", SALES);
    let mut costs = csv_source("costs.csv", "Region,Cost\nEast,5\nWest,7\nEast,6\nEast,4\n");
    sales.id = sid(0);
    costs.id = sid(1);
    let mut sources = vec![sales.clone(), costs.clone()];

    let mut state = FilterState::default();
    let fid = state.add("Region".into(), FilterOp::Eq, vectorcraft_infographic::pivot::FilterValue::text_one("East"));

    // Linked indicator: both sources carry Region.
    assert_eq!(linked_sources(&sources, "Region"), ["sales.csv", "costs.csv"]);
    assert_eq!(linked_sources(&sources, "Revenue"), ["sales.csv"]);

    // Unfiltered vs filtered sum by Region: the filtered one keeps only East.
    let mut q = PivotQuery::new(sales.id);
    q.rows = vec!["Region".into()];
    q.values = vec![ValueField { col: "Revenue".into(), agg: Agg::Sum }];
    let unfiltered = resolve(&q, &sources, &FilterState::default());
    assert_eq!(unfiltered.table.row_keys.len(), 2);

    q.filters = vec![fid];
    let filtered = resolve(&q, &sources, &state);
    assert_eq!(filtered.table.row_keys.len(), 1, "only East survives");
    assert_eq!(filtered.table.matched_rows, 3, "three East rows in SALES");
    let east_total = filtered.table.totals.first().copied().flatten();
    let want: f64 = SALES
        .lines()
        .skip(1)
        .filter(|l| l.starts_with("East,"))
        .map(|l| l.split(',').nth(3).and_then(|v| v.parse::<f64>().ok()).unwrap_or_default())
        .sum();
    assert_eq!(east_total, Some(want));

    // The same filter applied to the other source (linked): its total changes too.
    let mut q2 = PivotQuery::new(costs.id);
    q2.values = vec![ValueField { col: "Cost".into(), agg: Agg::Sum }];
    q2.filters = vec![fid];
    let filtered2 = resolve(&q2, &sources, &state);
    assert_eq!(filtered2.table.totals.first().copied().flatten(), Some(5.0 + 6.0 + 4.0));
    let unfiltered2 = resolve(
        &{
            let mut x = q2.clone();
            x.filters.clear();
            x
        },
        &sources,
        &state,
    );
    assert!(
        filtered2.table.totals.first().copied().flatten() < unfiltered2.table.totals.first().copied().flatten(),
        "filter narrows the second source as well"
    );

    // Disabling the filter restores the unfiltered result.
    if let Some(f) = state.get_mut(fid) {
        f.enabled = false;
    }
    let disabled = resolve(&q, &sources, &state);
    assert_eq!(disabled.table.totals, unfiltered.table.totals);
    sources.clear();
}

#[test]
fn unknown_columns_warn_instead_of_panicking() {
    let s = csv_source("sales.csv", SALES);
    let mut q = PivotQuery::new(s.id);
    q.rows = vec!["Region".into(), "Nope".into()];
    q.values = vec![ValueField { col: "Revenue".into(), agg: Agg::Sum }];
    let out = resolve(&q, std::slice::from_ref(&s), &FilterState::default());
    assert!(out.warnings.iter().any(|w| w.contains("Nope")), "warns about the unknown column: {:?}", out.warnings);
    assert_eq!(out.table.matched_rows, s.rows.len(), "known fields still resolve");
}

// ---------------------------------------------------------------------------
// XLSX import (hand-built minimal workbook zip)
// ---------------------------------------------------------------------------

fn zip_package(files: &[(&str, &str)]) -> Vec<u8> {
    let mut buf: Vec<u8> = Vec::new();
    {
        let mut zip = zip::ZipWriter::new(std::io::Cursor::new(&mut buf));
        let opts = zip::write::SimpleFileOptions::default();
        for (name, body) in files {
            if zip.start_file(*name, opts).is_err() {
                continue;
            }
            let _ = zip.write_all(body.as_bytes());
        }
        let _ = zip.finish();
    }
    buf
}

const CONTENT_TYPES: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\
<Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\">\
<Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/>\
<Default Extension=\"xml\" ContentType=\"application/xml\"/>\
<Override PartName=\"/xl/workbook.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml\"/>\
<Override PartName=\"/xl/worksheets/sheet1.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml\"/>\
</Types>";
const RELS: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\
<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">\
<Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument\" Target=\"xl/workbook.xml\"/>\
</Relationships>";
const WORKBOOK: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\
<workbook xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\" xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\">\
<sheets><sheet name=\"Sales\" sheetId=\"1\" r:id=\"rId1\"/></sheets></workbook>";
const WORKBOOK_RELS: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\
<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">\
<Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet\" Target=\"worksheets/sheet1.xml\"/>\
</Relationships>";
const SHEET1: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\
<worksheet xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\"><sheetData>\
<row r=\"1\"><c r=\"A1\" t=\"inlineStr\"><is><t>Region</t></is></c><c r=\"B1\" t=\"inlineStr\"><is><t>Revenue</t></is></c></row>\
<row r=\"2\"><c r=\"A2\" t=\"inlineStr\"><is><t>East</t></is></c><c r=\"B2\"><v>42.5</v></c></row>\
<row r=\"3\"><c r=\"A3\" t=\"inlineStr\"><is><t>West</t></is></c><c r=\"B3\"><f>1+1</f><v>2</v></c></row>\
<row r=\"4\"><c r=\"A4\" t=\"inlineStr\"><is><t>East</t></is></c><c r=\"B4\" t=\"e\"><v>#DIV/0!</v></c></row>\
</sheetData></worksheet>";

fn sample_xlsx() -> Vec<u8> {
    zip_package(&[
        ("[Content_Types].xml", CONTENT_TYPES),
        ("_rels/.rels", RELS),
        ("xl/workbook.xml", WORKBOOK),
        ("xl/_rels/workbook.xml.rels", WORKBOOK_RELS),
        ("xl/worksheets/sheet1.xml", SHEET1),
    ])
}

#[test]
fn xlsx_imports_sheet_with_formula_and_error_cells() {
    let bytes = sample_xlsx();
    assert_eq!(xlsx_sheet_names(&bytes).ok(), Some(vec!["Sales".to_string()]));
    let result = import_source(sid(7), "book.xlsx", &bytes, None);
    assert!(result.is_ok(), "sample xlsx must import: {:?}", result.as_ref().err());
    let Ok(s) = result else { return };
    assert_eq!(s.sheet, "Sales");
    assert_eq!(s.columns.iter().map(|c| c.name.as_str()).collect::<Vec<_>>(), ["Region", "Revenue"]);
    assert_eq!(s.rows.len(), 3);
    // Formula cell reads its cached value (2), error cell reads empty.
    assert_eq!(cell_num(&s, 1, 1), Some(2.0));
    assert_eq!(s.rows.get(2).and_then(|r| r.get(1)).map(Scalar::is_empty), Some(true));
    assert!(s.notes.iter().any(|n| n.contains("error cell")), "error cells are noted: {:?}", s.notes);
    // And it pivots like the csv twin.
    let mut q = PivotQuery::new(s.id);
    q.rows = vec!["Region".into()];
    q.values = vec![ValueField { col: "Revenue".into(), agg: Agg::Sum }];
    let out = resolve(&q, std::slice::from_ref(&s), &FilterState::default());
    assert_eq!(out.table.totals.first().copied().flatten(), Some(42.5 + 2.0));
}

const CONTENT_TYPES_2: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\
<Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\">\
<Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/>\
<Default Extension=\"xml\" ContentType=\"application/xml\"/>\
<Override PartName=\"/xl/workbook.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml\"/>\
<Override PartName=\"/xl/worksheets/sheet1.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml\"/>\
<Override PartName=\"/xl/worksheets/sheet2.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml\"/>\
</Types>";
const WORKBOOK_2: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\
<workbook xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\" xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\">\
<sheets><sheet name=\"Sales\" sheetId=\"1\" r:id=\"rId1\"/><sheet name=\"Costs\" sheetId=\"2\" r:id=\"rId2\"/></sheets></workbook>";
const WORKBOOK_RELS_2: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\
<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">\
<Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet\" Target=\"worksheets/sheet1.xml\"/>\
<Relationship Id=\"rId2\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet\" Target=\"worksheets/sheet2.xml\"/>\
</Relationships>";
const SHEET2: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\
<worksheet xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\"><sheetData>\
<row r=\"1\"><c r=\"A1\" t=\"inlineStr\"><is><t>Region</t></is></c><c r=\"B1\" t=\"inlineStr\"><is><t>Cost</t></is></c></row>\
<row r=\"2\"><c r=\"A2\" t=\"inlineStr\"><is><t>East</t></is></c><c r=\"B2\"><v>5</v></c></row>\
</sheetData></worksheet>";

#[test]
fn xlsx_lists_all_sheets_and_imports_the_chosen_one() {
    let bytes = zip_package(&[
        ("[Content_Types].xml", CONTENT_TYPES_2),
        ("_rels/.rels", RELS),
        ("xl/workbook.xml", WORKBOOK_2),
        ("xl/_rels/workbook.xml.rels", WORKBOOK_RELS_2),
        ("xl/worksheets/sheet1.xml", SHEET1),
        ("xl/worksheets/sheet2.xml", SHEET2),
    ]);
    assert_eq!(xlsx_sheet_names(&bytes).ok(), Some(vec!["Sales".to_string(), "Costs".to_string()]));
    let result = import_xlsx(sid(8), "book.xlsx".to_string(), &bytes, Some("Costs"));
    assert!(result.is_ok(), "second sheet must import: {:?}", result.as_ref().err());
    let Ok(costs) = result else { return };
    assert_eq!(costs.sheet, "Costs");
    assert_eq!(costs.columns.iter().map(|c| c.name.as_str()).collect::<Vec<_>>(), ["Region", "Cost"]);
    assert_eq!(costs.rows.len(), 1);
    assert_eq!(cell_num(&costs, 0, 1), Some(5.0));
}

#[test]
fn large_csv_import_keeps_all_rows() {
    let mut text = String::from("Region,Revenue\n");
    for i in 0..100_000 {
        text.push_str("East,");
        text.push_str(&i.to_string());
        text.push('\n');
    }
    let started = std::time::Instant::now();
    let result = import_csv(sid(9), "big.csv".to_string(), SourceKind::Csv, text.as_bytes());
    assert!(result.is_ok(), "100k csv must import: {:?}", result.as_ref().err());
    let Ok(s) = result else { return };
    eprintln!("100k csv import: {:?}", started.elapsed());
    assert_eq!(s.rows.len(), 100_000);
    assert_eq!(s.columns[0].name, "Region");
}

#[test]
fn hostile_xlsx_is_an_error_not_a_crash() {
    // Truncated zip, and a valid zip that is not a workbook.
    let truncated = &sample_xlsx()[..40];
    assert!(matches!(import_source(sid(0), "x.xlsx", truncated, None), Err(ImportError::NotReadable(_))));
    let not_a_book = zip_package(&[("hello.txt", "hi")]);
    assert!(import_source(sid(0), "x.xlsx", &not_a_book, None).is_err());
    // Wrong sheet name is a clean error.
    let bytes = sample_xlsx();
    assert!(matches!(import_source(sid(0), "x.xlsx", &bytes, Some("Missing")), Err(ImportError::NoSheet(_))));
}
