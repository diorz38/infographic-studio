//! Fase-2 object tests: table/chart renderers, styles, addon catalog, live
//! filter linking, persistence and the document adapter.
//!
//! Fixtures are inline CSV plus temporary addon folders; assertions check
//! relations (rendered bounds inside frames, colours/line presence, rows
//! shrinking after a filter, catalog entries appearing after a rescan) rather
//! than exact pixel values.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use vectorcraft_doc::Document;
use vectorcraft_infographic::addon::StyleCatalog;
use vectorcraft_infographic::chart::{ChartData, ChartKind, ChartSeries, chart_from_pivot, render_chart};
use vectorcraft_infographic::data::{Source, SourceId, SourceKind, import_csv, import_xlsx};
use vectorcraft_infographic::object::{LiveRenderer, ObjectLibrary, ObjectRender, RenderOptions, render_object};
use vectorcraft_infographic::pivot::{Agg, FilterOp, FilterState, FilterValue, PivotQuery, PivotTable, ValueField, resolve};
use vectorcraft_infographic::prim::{AdapterError, ApproxMeasure, Frame, Measure, Prim, RectPrim, append_prims, bounds, prim_bbox};
use vectorcraft_infographic::style::{Border, BorderStyle, ChartStyle, SCHEMA_VERSION, TableStyle};

static NEXT_TEMP: AtomicU64 = AtomicU64::new(0);

fn temp_root(tag: &str) -> PathBuf {
    let n = NEXT_TEMP.fetch_add(1, Ordering::Relaxed);
    std::env::temp_dir().join(format!("vc-infographic-{tag}-{}-{n}", std::process::id()))
}

const SALES_A: &str = "Region,Product,Units,Revenue\n\
East,Apples,3,30.5\n\
West,Pears,2,10\n\
East,Pears,4,20\n\
East,Apples,1,9.5\n";

fn csv(id: u32, name: &str, text: &str) -> Source {
    let result = import_csv(SourceId(id), name.to_string(), SourceKind::Csv, text.as_bytes());
    assert!(result.is_ok(), "fixture must import: {:?}", result.as_ref().err());
    match result {
        Ok(s) => s,
        Err(_) => {
            Source { id: SourceId(id), name: name.into(), sheet: String::new(), kind: SourceKind::Csv, columns: vec![], rows: vec![], notes: vec![] }
        }
    }
}

fn xlsx_region_sales() -> Vec<u8> {
    let content_types = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\
<Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\">\
<Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/>\
<Default Extension=\"xml\" ContentType=\"application/xml\"/>\
<Override PartName=\"/xl/workbook.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml\"/>\
<Override PartName=\"/xl/worksheets/sheet1.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml\"/>\
</Types>";
    let rels = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\
<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">\
<Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument\" Target=\"xl/workbook.xml\"/>\
</Relationships>";
    let workbook = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\
<workbook xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\" xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\">\
<sheets><sheet name=\"Sales\" sheetId=\"1\" r:id=\"rId1\"/></sheets></workbook>";
    let workbook_rels = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\
<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">\
<Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet\" Target=\"worksheets/sheet1.xml\"/>\
</Relationships>";
    let sheet = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\
<worksheet xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\"><sheetData>\
<row r=\"1\"><c r=\"A1\" t=\"inlineStr\"><is><t>Region</t></is></c><c r=\"B1\" t=\"inlineStr\"><is><t>Product</t></is></c><c r=\"C1\" t=\"inlineStr\"><is><t>Units</t></is></c><c r=\"D1\" t=\"inlineStr\"><is><t>Revenue</t></is></c></row>\
<row r=\"2\"><c r=\"A2\" t=\"inlineStr\"><is><t>East</t></is></c><c r=\"B2\" t=\"inlineStr\"><is><t>Apples</t></is></c><c r=\"C2\"><v>7</v></c><c r=\"D2\"><v>70</v></c></row>\
<row r=\"3\"><c r=\"A3\" t=\"inlineStr\"><is><t>West</t></is></c><c r=\"B3\" t=\"inlineStr\"><is><t>Pears</t></is></c><c r=\"C3\"><v>5</v></c><c r=\"D3\"><v>50</v></c></row>\
<row r=\"4\"><c r=\"A4\" t=\"inlineStr\"><is><t>East</t></is></c><c r=\"B4\" t=\"inlineStr\"><is><t>Pears</t></is></c><c r=\"C4\"><v>1</v></c><c r=\"D4\"><v>5</v></c></row>\
</sheetData></worksheet>";
    let files = [
        ("[Content_Types].xml", content_types),
        ("_rels/.rels", rels),
        ("xl/workbook.xml", workbook),
        ("xl/_rels/workbook.xml.rels", workbook_rels),
        ("xl/worksheets/sheet1.xml", sheet),
    ];
    let mut bytes = Vec::new();
    {
        let mut zip = zip::ZipWriter::new(std::io::Cursor::new(&mut bytes));
        let opts = zip::write::SimpleFileOptions::default();
        for (name, body) in files {
            if zip.start_file(name, opts).is_err() {
                continue;
            }
            let _ = zip.write_all(body.as_bytes());
        }
        let _ = zip.finish();
    }
    bytes
}

fn query_for(source: u32, filter_ids: Vec<vectorcraft_infographic::data::FilterId>) -> PivotQuery {
    PivotQuery {
        source: SourceId(source),
        rows: vec!["Region".into()],
        cols: vec!["Product".into()],
        values: vec![ValueField { col: "Revenue".into(), agg: Agg::Sum }],
        filters: filter_ids,
    }
}

fn sample_table() -> PivotTable {
    PivotTable {
        row_keys: vec![vec!["East".into()], vec!["West".into()]],
        col_keys: vec![vec!["Apples".into()], vec!["Pears".into()]],
        cells: vec![vec![vec![Some(30.5), Some(20.0)], vec![Some(0.0), Some(10.0)]]],
        totals: vec![Some(60.5)],
        matched_rows: 4,
        source_rows: 4,
    }
}

fn has_rect(prims: &[Prim], colour: &str) -> bool {
    let Some(rgba) = vectorcraft_infographic::prim::Rgba::from_hex(colour) else { return false };
    prims.iter().any(|p| matches!(p, Prim::Rect(r) if r.fill == Some(rgba)))
}

fn has_line_colour(prims: &[Prim], colour: &str) -> bool {
    let Some(rgba) = vectorcraft_infographic::prim::Rgba::from_hex(colour) else { return false };
    prims.iter().any(|p| matches!(p, Prim::Line { stroke, .. } if *stroke == rgba))
}

fn assert_inside(prims: &[Prim], frame: &Frame, measure: &dyn Measure) {
    assert!(!prims.is_empty(), "render must not be empty");
    let frame_box = frame.bbox();
    for (i, p) in prims.iter().enumerate() {
        let b = prim_bbox(p, measure);
        assert!(b.is_some(), "primitive {i} has no finite bounds");
        let Some(b) = b else { continue };
        assert!(b.is_finite(), "primitive {i} bounds must be finite");
        assert!(b.inside(&frame_box), "primitive {i} at {:?} escapes frame {:?}", b, frame_box);
    }
}

// ---------------------------------------------------------------------------
// Table presets and design features
// ---------------------------------------------------------------------------

#[test]
fn all_five_table_presets_render_inside_their_bounds() {
    let table = sample_table();
    let query = query_for(0, vec![]);
    let data = vectorcraft_infographic::table::table_from_pivot(&query, &table);
    let measure = ApproxMeasure;
    let presets = TableStyle::presets();
    assert_eq!(presets.len(), 5);
    for (id, style) in presets {
        let prims = vectorcraft_infographic::table::render_table(&data, &style, 20.0, 30.0, &measure);
        assert!(!prims.is_empty(), "preset {id} produced nothing");
        let bounds = vectorcraft_infographic::table::table_bounds(&data, &style, 20.0, 30.0);
        let checked = vectorcraft_infographic::table::validate_prims(&prims, &bounds, &measure);
        assert!(checked.is_ok(), "preset {id} escaped bounds: {:?}", checked.err());
        assert!(has_rect(&prims, "#1f4e79") || id != "report", "report header fill missing");
    }
}

#[test]
fn report_preset_honours_zebra_from_col_leading_class_and_per_side_borders() {
    let table = sample_table();
    let query = query_for(0, vec![]);
    let data = vectorcraft_infographic::table::table_from_pivot(&query, &table);
    let style = TableStyle::preset("report");
    let measure = ApproxMeasure;
    let prims = vectorcraft_infographic::table::render_table(&data, &style, 10.0, 10.0, &measure);

    // Header band fill and its per-side top/bottom borders (report style).
    assert!(has_rect(&prims, "#1f4e79"), "header fill");
    assert!(has_line_colour(&prims, "#1f4e79"), "header borders");
    // Leading column keeps its class fill on a body row; the data columns
    // show the zebra fill starting at zebra_from_col.
    assert!(has_rect(&prims, "#eaf1f8"), "leading class fill");
    assert!(has_rect(&prims, "#f8fbff"), "zebra fill on data columns");
    assert!(has_rect(&prims, "#ffffff"), "data column class fill");
    // Footer band and total fill.
    assert!(has_rect(&prims, "#dbe8f5"), "footer fill");

    // A custom style can turn zebra off for the leading column only and set
    // individual border sides.
    let mut custom = TableStyle::preset("report");
    custom.body.zebra_from_col = 1;
    custom.body.alternate_fill = Some("#ff00aa".into());
    custom.header.borders.top = Some(Border { width: 2.0, color: "#00ff00".into(), style: BorderStyle::Double });
    custom.header.borders.bottom = None;
    custom.body.borders.left = Some(Border { width: 1.0, color: "#0000ff".into(), style: BorderStyle::Single });
    assert!(custom.validate().is_ok());
    let prims = vectorcraft_infographic::table::render_table(&data, &custom, 10.0, 10.0, &measure);
    assert!(has_rect(&prims, "#ff00aa"), "custom zebra fill");
    assert!(has_line_colour(&prims, "#00ff00"), "custom header top border");
    assert!(has_line_colour(&prims, "#0000ff"), "custom body left border");
    assert!(prims.iter().any(|p| matches!(p, Prim::Text(t) if t.text.contains("East"))));
}

#[test]
fn table_style_json_roundtrips_ignores_unknown_fields_and_rejects_future_versions() {
    let style = TableStyle::preset("zebra");
    let text = serde_json::to_string(&style).expect("style serialises");
    let back: TableStyle = serde_json::from_str(&text).expect("style deserialises");
    assert_eq!(style, back);

    let mut value: serde_json::Value = serde_json::from_str(&text).expect("json value");
    value["future_field"] = serde_json::json!({"nested": [1, 2, 3]});
    let future_ignored: TableStyle = serde_json::from_value(value).expect("unknown fields ignored");
    assert_eq!(future_ignored.name, style.name);

    let mut too_new = style.clone();
    too_new.schema_version = SCHEMA_VERSION + 1;
    assert!(too_new.validate().is_err());

    let mut bad_colour = style;
    bad_colour.header.fill = Some("not-a-colour".into());
    assert!(bad_colour.validate().is_err());

    let chart = ChartStyle::preset("default");
    let text = serde_json::to_string(&chart).expect("chart style serialises");
    let back: ChartStyle = serde_json::from_str(&text).expect("chart style deserialises");
    assert_eq!(chart, back);
    assert_eq!(chart.palette.len(), ChartStyle::preset("default").palette.len());
}

// ---------------------------------------------------------------------------
// Charts: every supported kind
// ---------------------------------------------------------------------------

fn chart_fixture() -> ChartData {
    ChartData {
        categories: vec!["Jan".into(), "Feb".into(), "Mar".into(), "Apr".into(), "May".into(), "Jun".into()],
        series: vec![
            ChartSeries { name: "North".into(), values: vec![Some(12.0), Some(18.0), None, Some(25.0), Some(21.0), Some(30.0)] },
            ChartSeries { name: "South".into(), values: vec![Some(8.0), Some(9.0), Some(14.0), Some(11.0), Some(19.0), Some(16.0)] },
        ],
        notes: vec![],
    }
}

#[test]
fn all_chart_kinds_render_inside_the_frame_and_have_stable_ids() {
    assert_eq!(ChartKind::ALL.len(), 17);
    let data = chart_fixture();
    let measure = ApproxMeasure;
    let frame = Frame { x: 40.0, y: 50.0, w: 520.0, h: 320.0 };
    for kind in ChartKind::ALL {
        assert_eq!(ChartKind::from_id(kind.id()), Some(kind), "kind id roundtrip");
        let json = serde_json::to_string(&kind).expect("kind serialises");
        assert_eq!(json.trim_matches('"'), kind.id());
        let prims = render_chart(&data, kind, &ChartStyle::preset("default"), frame, &measure);
        assert_inside(&prims, &frame, &measure);
    }
    // Empty data and a single value must not panic and must stay in the frame.
    let empty = ChartData { categories: vec![], series: vec![], notes: vec![] };
    for kind in ChartKind::ALL {
        let prims = render_chart(&empty, kind, &ChartStyle::preset("dark"), Frame { x: 5.0, y: 5.0, w: 200.0, h: 120.0 }, &measure);
        assert!(!prims.is_empty(), "empty {kind:?} placeholder");
        assert!(bounds(&prims, &measure).is_some());
    }
}

#[test]
fn pivot_result_feeds_both_a_table_and_a_chart() {
    let source = csv(0, "sales.csv", SALES_A);
    let q = query_for(0, vec![]);
    let outcome = resolve(&q, &[source], &FilterState::default());
    assert_eq!(outcome.table.matched_rows, 4);
    let table = vectorcraft_infographic::table::table_from_pivot(&q, &outcome.table);
    assert!(!table.rows.is_empty());
    let chart = chart_from_pivot(&q, &outcome.table);
    assert_eq!(chart.categories.len(), outcome.table.row_keys.len());
    assert!(!chart.series.is_empty());
    let prims =
        render_chart(&chart, ChartKind::Column, &ChartStyle::preset("minimal"), Frame { x: 30.0, y: 30.0, w: 400.0, h: 240.0 }, &ApproxMeasure);
    assert_inside(&prims, &Frame { x: 30.0, y: 30.0, w: 400.0, h: 240.0 }, &ApproxMeasure);
}

// ---------------------------------------------------------------------------
// Addon catalog: scan, rescan, warnings, hostile inputs
// ---------------------------------------------------------------------------

fn write(path: &Path, text: &str) {
    if let Some(parent) = path.parent() {
        assert!(fs::create_dir_all(parent).is_ok(), "create dir {}", parent.display());
    }
    assert!(fs::write(path, text).is_ok(), "write {}", path.display());
}

#[test]
fn addon_scan_loads_styles_and_reports_bad_files_without_failing() {
    let root = temp_root("addons");
    let _ = fs::remove_dir_all(&root);
    let acme = root.join("acme");
    write(
        &acme.join("addon.toml"),
        "manifest_version = 1\nname = \"Acme Charts\"\nversion = \"1.2.0\"\nauthor = \"Test\"\ndescription = \"fixture\"\n",
    );
    write(
        &acme.join("table-styles/corp.json"),
        "{\"schema_version\":1,\"name\":\"Acme Zebra\",\"body\":{\"zebra_from_col\":2},\"future_field\":{\"x\":1}}",
    );
    write(&acme.join("chart-styles/acme-chart.json"), "{\"schema_version\":1,\"name\":\"Acme Chart\"}");
    write(&acme.join("svg/ok.svg"), "<svg xmlns=\"http://www.w3.org/2000/svg\"></svg>");
    write(&acme.join("svg/bad.svg"), "not really svg");
    write(&acme.join("table-styles/broken.json"), "{not json");
    write(&acme.join("table-styles/future.json"), "{\"schema_version\":99,\"name\":\"Future\"}");
    write(&acme.join("table-styles/wrongtype.json"), "{\"name\":\"Wrong\",\"header\":5}");
    let deep = format!("{{\"name\":\"Deep\",\"header\":{}{}}}", "[".repeat(300), "]".repeat(300));
    write(&acme.join("table-styles/deep.json"), &deep);
    let oversized = format!("{{\"name\":\"Big\",\"note\":\"{}\"}}", "x".repeat((1 << 20) + 10));
    write(&acme.join("table-styles/oversized.json"), &oversized);

    let no_manifest = root.join("no-manifest");
    write(&no_manifest.join("table-styles/x.json"), "{\"name\":\"No manifest\"}");

    let catalog = StyleCatalog::scan(std::slice::from_ref(&root));
    assert_eq!(catalog.table_style("addon/acme/corp").map(|s| s.name.as_str()), Some("Acme Zebra"));
    assert_eq!(catalog.chart_style("addon/acme/acme-chart").map(|s| s.name.as_str()), Some("Acme Chart"));
    assert!(catalog.table_style("addon/acme/broken").is_none());
    assert!(catalog.table_style("addon/acme/future").is_none());
    assert!(catalog.table_style("addon/acme/wrongtype").is_none());
    assert!(catalog.table_style("addon/acme/deep").is_none());
    assert!(catalog.table_style("addon/acme/oversized").is_none());
    assert_eq!(catalog.addon_table_styles().count(), 1);
    assert_eq!(catalog.addon_chart_styles().count(), 1);
    let info = catalog.addons.iter().find(|a| a.name == "Acme Charts");
    assert_eq!(info.map(|a| (a.table_styles, a.chart_styles, a.svgs)), Some((1, 1, 1)));
    assert!(catalog.warnings.iter().any(|w| w.contains("broken.json")), "invalid JSON warning");
    assert!(catalog.warnings.iter().any(|w| w.contains("future.json")), "future schema warning");
    assert!(catalog.warnings.iter().any(|w| w.contains("wrongtype.json")), "wrong type warning");
    assert!(catalog.warnings.iter().any(|w| w.contains("oversized.json")), "size limit warning");
    assert!(catalog.warnings.iter().any(|w| w.contains("bad.svg")), "bad svg warning");
    assert!(catalog.warnings.iter().any(|w| w.contains("no-manifest")), "missing manifest warning");
    // Built-ins stay available alongside addons.
    assert!(catalog.table_style("zebra").is_some());
    assert!(catalog.warnings.len() >= 6);

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn rescan_picks_up_a_newly_installed_addon_style() {
    let root = temp_root("rescan");
    let _ = fs::remove_dir_all(&root);
    let addon = root.join("team");
    write(&addon.join("addon.toml"), "manifest_version = 1\nname = \"Team\"\n");
    let before = StyleCatalog::rescan(std::slice::from_ref(&root));
    assert_eq!(before.addon_table_styles().count(), 0);

    write(&addon.join("table-styles/analytic.json"), "{\"schema_version\":1,\"name\":\"Analytic\",\"geometry\":{\"width\":720}}");
    let after = StyleCatalog::rescan(std::slice::from_ref(&root));
    let style = after.table_style("addon/team/analytic");
    assert!(style.is_some(), "new style appears after rescan");
    assert_eq!(style.map(|s| s.geometry.width), Some(720.0));
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn scan_ignores_a_missing_root_and_a_file_root() {
    let root = temp_root("missing");
    let _ = fs::remove_dir_all(&root);
    let catalog = StyleCatalog::scan(std::slice::from_ref(&root));
    assert_eq!(catalog.addon_table_styles().count(), 0);
    // Built-ins still exist.
    assert!(catalog.table_style("minimal").is_some());

    let file = temp_root("file-root");
    write(&file, "not a directory");
    let catalog = StyleCatalog::scan(std::slice::from_ref(&file));
    assert!(catalog.warnings.iter().any(|w| w.contains("not a directory")));
    let _ = fs::remove_file(&file);
}

// ---------------------------------------------------------------------------
// Object library, persistence and live filter updates
// ---------------------------------------------------------------------------

#[test]
fn object_library_saves_and_loads_identically_and_allocates_new_ids() {
    let source = csv(0, "sales.csv", SALES_A);
    let q = query_for(0, vec![]);
    let mut library = ObjectLibrary::new();
    let table_id = library.add_table(q.clone(), "Sales table", "report");
    let chart_id = library.add_chart(q, ChartKind::Column, "Sales chart", "default");
    assert_ne!(table_id, chart_id);
    if let Some(obj) = library.get_mut(table_id) {
        obj.set_name("Renamed table");
        if let Some(t) = obj.as_table_mut() {
            t.overrides.body = Some(vectorcraft_infographic::style::BodyStyle { alternate_fill: Some("#abcdef".into()), ..Default::default() });
        }
    }
    assert!(library.linked_objects_for_column("Region", &FilterState::default()).is_empty());

    let root = temp_root("library");
    let path = root.join("objects.json");
    let saved = library.save(&path);
    assert!(saved.is_ok(), "save: {:?}", saved.err());
    let loaded = ObjectLibrary::load(&path);
    assert!(loaded.is_ok(), "load failed: {:?}", loaded.as_ref().err());
    let Ok(mut loaded) = loaded else { return };
    assert_eq!(loaded.len(), 2);
    assert_eq!(loaded.get(table_id).map(|o| o.name().to_string()), Some("Renamed table".into()));
    assert_eq!(loaded.get(chart_id).map(|o| o.style().to_string()), Some("default".into()));

    let new_id = loaded.add_table(query_for(0, vec![]), "After restart", "zebra");
    assert!(new_id > chart_id, "new id must not collide with persisted ids");

    // Corrupt and duplicate-id files are rejected with errors, not panics.
    let bad_path = root.join("bad.json");
    write(&bad_path, "{not json");
    assert!(ObjectLibrary::load(&bad_path).is_err());
    let dup_path = root.join("dup.json");
    write(
        &dup_path,
        r#"{"objects":[{"type":"table","id":1,"name":"a","query":{"source":0,"rows":[],"cols":[],"values":[],"filters":[]},"style":"zebra"},{"type":"table","id":1,"name":"b","query":{"source":0,"rows":[],"cols":[],"values":[],"filters":[]},"style":"zebra"}]}"#,
    );
    assert!(ObjectLibrary::load(&dup_path).is_err());
    let _ = fs::remove_dir_all(&root);
    let _ = source;
}

#[test]
fn filter_on_a_column_updates_every_linked_table_and_chart() {
    let xlsx = xlsx_region_sales();
    let imported = import_xlsx(SourceId(1), "sales-b.xlsx".into(), &xlsx, None);
    assert!(imported.is_ok(), "xlsx fixture must import: {:?}", imported.as_ref().err());
    let Ok(source_b) = imported else { return };
    let sources = vec![csv(0, "sales-a.csv", SALES_A), source_b];
    let mut state = FilterState::default();
    let filter_id = state.add("Region".into(), FilterOp::Eq, FilterValue::text_one("East"));
    let q_table = query_for(0, vec![filter_id]);
    let q_chart = query_for(1, vec![filter_id]);
    let mut library = ObjectLibrary::new();
    let table_id = library.add_table(q_table, "Table A", "report");
    let chart_id = library.add_chart(q_chart, ChartKind::Column, "Chart B", "default");
    let linked = library.linked_objects_for_column("Region", &state);
    assert!(linked.contains(&table_id) && linked.contains(&chart_id));

    let catalog = StyleCatalog::builtin();
    let frame = Frame { x: 20.0, y: 20.0, w: 700.0, h: 420.0 };
    let opts = RenderOptions { catalog: &catalog, frame, measure: &ApproxMeasure };
    let mut renderer = LiveRenderer::new();
    let first = renderer.render_all(&library, &sources, &state, &opts);
    let first_table = first.iter().find(|(id, _)| *id == table_id).map(|(_, r)| r.clone());
    let first_chart = first.iter().find(|(id, _)| *id == chart_id).map(|(_, r)| r.clone());
    assert_eq!(first_table.as_ref().map(|r| r.matched_rows), Some(3));
    assert_eq!(first_chart.as_ref().map(|r| r.matched_rows), Some(2));

    if let Some(f) = state.filters.first_mut() {
        f.value = FilterValue::text_one("West");
    }
    let second = renderer.render_all(&library, &sources, &state, &opts);
    let second_table = second.iter().find(|(id, _)| *id == table_id).map(|(_, r)| r.clone());
    let second_chart = second.iter().find(|(id, _)| *id == chart_id).map(|(_, r)| r.clone());
    assert_eq!(second_table.as_ref().map(|r| r.matched_rows), Some(1));
    assert_eq!(second_chart.as_ref().map(|r| r.matched_rows), Some(1));

    let table_changed = prims_differ(
        &first_table.as_ref().map(|r| r.prims.clone()).unwrap_or_default(),
        &second_table.as_ref().map(|r| r.prims.clone()).unwrap_or_default(),
    );
    let chart_changed = prims_differ(
        &first_chart.as_ref().map(|r| r.prims.clone()).unwrap_or_default(),
        &second_chart.as_ref().map(|r| r.prims.clone()).unwrap_or_default(),
    );
    assert!(table_changed, "table must re-render after the filter value changes");
    assert!(chart_changed, "chart must re-render after the filter value changes");
    assert_eq!(renderer.cached_len(), 2);

    // A filter on a column no query listens to does not unlink them.
    assert!(library.linked_objects_for_column("Product", &state).is_empty());
}

fn prims_differ(a: &[Prim], b: &[Prim]) -> bool {
    a.len() != b.len() || a.iter().zip(b).any(|(x, y)| x != y)
}

#[test]
fn unknown_style_ids_fall_back_with_a_warning() {
    let sources = vec![csv(0, "sales.csv", SALES_A)];
    let mut library = ObjectLibrary::new();
    let table_id = library.add_table(query_for(0, vec![]), "Bad style", "does-not-exist");
    let chart_id = library.add_chart(query_for(0, vec![]), ChartKind::Line, "Bad chart style", "nope");
    let catalog = StyleCatalog::builtin();
    let frame = Frame { x: 0.0, y: 0.0, w: 600.0, h: 300.0 };
    let opts = RenderOptions { catalog: &catalog, frame, measure: &ApproxMeasure };
    let state = FilterState::default();
    for id in [table_id, chart_id] {
        let Some(obj) = library.get(id) else { continue };
        let render: ObjectRender = render_object(obj, &sources, &state, &opts);
        assert!(!render.style_resolved);
        assert!(!render.prims.is_empty(), "fallback still renders");
        assert!(render.warnings.iter().any(|w| w.contains("not found")), "missing style is reported");
    }
}

// ---------------------------------------------------------------------------
// Document adapter
// ---------------------------------------------------------------------------

#[test]
fn table_primitives_convert_to_document_nodes_and_out_of_range_fails() {
    let table = sample_table();
    let query = query_for(0, vec![]);
    let data = vectorcraft_infographic::table::table_from_pivot(&query, &table);
    let style = TableStyle::preset("zebra");
    let measure = ApproxMeasure;
    let prims = vectorcraft_infographic::table::render_table(&data, &style, 40.0, 40.0, &measure);
    let mut doc = Document::new(800.0, 600.0);
    let ids = append_prims(&mut doc, None, &prims, &measure);
    assert!(ids.is_ok(), "adapter failed: {:?}", ids.as_ref().err());
    if let Ok(ids) = ids {
        assert_eq!(ids.len(), prims.len(), "each primitive becomes one node");
        for id in ids {
            assert!(doc.node(id).is_some(), "inserted node must exist");
        }
    }
    let far = [Prim::Rect(RectPrim { x: 5.0e6, y: 0.0, w: 10.0, h: 10.0, fill: None, stroke: None, stroke_width: 0.0 })];
    let err = append_prims(&mut doc, None, &far, &measure);
    assert!(matches!(err, Err(AdapterError::OutsideDocument(_, _))), "outside document must be an error");
    // An empty primitive list inserts nothing and is not an error.
    let empty = append_prims(&mut doc, None, &[], &measure);
    assert!(matches!(empty, Ok(ids) if ids.is_empty()));
}
