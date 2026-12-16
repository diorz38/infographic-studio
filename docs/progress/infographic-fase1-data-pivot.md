Fase 1 of the infographic module (plans/PRD.md v0.6, plans/fase-1-data-pivot.md):
the data side of the generator.

- `crates/infographic/src/data.rs`: read-only `Source` model (columns with
  inferred `Str`/`Num`/`Date` types, scalar cells), csv/tsv import (BOM,
  quoted delimiters, `;`/`,`/tab), xlsx import via calamine with sheet
  listing, formula cached values and error cells as `Empty` with a note.
  Limits: 64 MiB per file, 1M rows, 4096 chars per cell; bad input returns
  `ImportError`, never panics.
- `crates/infographic/src/pivot.rs`: `PivotQuery` (rows/cols/values with
  `Sum|Count|Avg|Min|Max`), column-keyed `FilterState` and `Filter`
  (`Eq|Ne|Gt|Lt|Ge|Le|In|Between`), `resolve` returns a `PivotTable` with
  row/column keys, cells, totals, matched/source row counts and warnings;
  unknown columns warn instead of panicking. A filter on `C` reaches every
  loaded source that has a `C` column (`linked_sources`).
- `crates/ui-egui/src/panels/infographic.rs`: the Pivot page. Import several
  csv/tsv/xlsx files at once (each xlsx sheet becomes its own source, so the
  source list is the sheet picker); active source rename, stats and a 50-row
  preview grid; click-assign fields to Rows/Columns/Values (number columns
  also Values, default Sum); aggregation dropdown; global filters with a
  distinct-value dropdown when the column has at most 50 values; linked-source
  lines under each filter; live pivot preview with totals. Nothing writes to
  the document yet — objects/design come in Fase 2.
- Tests (`crates/infographic/tests/data_pivot.rs`): csv/tsv inference, BOM,
  semicolons, broken csv, xlsx formula/error cells, multi-sheet listing and
  sheet choice, hostile xlsx, hand-computed pivot relations, two
  aggregations + column groups, linked filter across two sources, unknown
  columns warning, and a 100k-row csv import (61 ms in a debug test run).
- Verification: `cargo test -p vectorcraft-infographic` (16 pass: 3 SVG gate
  + 13 data/pivot), `cargo clippy -p vectorcraft-infographic --all-targets`,
  `cargo clippy -p vectorcraft-ui-egui --all-targets`, `cargo xtask layers`,
  `cargo check -p vectorcraft-ui-egui` — all pass. The full
  `cargo test -p vectorcraft-ui-egui --lib` suite was started but not
  completed in this session (it ran for over 30 minutes); the panel was
  compiled and clippy-checked only. Not done in Fase 1: `MergedSource`
  concat (optional in the plan, omitted for now), chart/table objects,
  document persistence, and manual GUI acceptance.
