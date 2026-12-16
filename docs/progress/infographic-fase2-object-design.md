Fase 2 of the infographic module (plans/PRD.md v0.6, plans/fase-2-object-design.md):
table and chart objects from a pivot query, versioned styles, the addon
catalog and live linked filters.

- `crates/infographic/src/prim.rs`: renderer-neutral `Prim` (`Rect`, `Line`,
  `Polygon`, `Wedge`, `Text`), `Frame`, `Measure` trait with `ApproxMeasure`,
  bounds/validation helpers and the `append_prims` adapter into a
  `vectorcraft_doc::Document` (Rect/Line/Polygon/Wedge become paths, Text
  becomes a text node; a primitive outside the document returns
  `AdapterError::OutsideDocument` instead of being clipped).
- `crates/infographic/src/style.rs`: versioned `TableStyle` and `ChartStyle`
  JSON schema (`SCHEMA_VERSION`), unknown fields ignored, future versions and
  invalid colours rejected by `validate()`. Five built-in table presets:
  minimal, zebra, report, bold header and total line. Style features include
  `zebra_from_col`, leading-column class, header/footer bands, per-side
  borders and per-cell overrides.
- `crates/infographic/src/table.rs`: banded table renderer (band × column
  class × slot → Prim) from `PivotTable`; all five presets stay inside their
  computed bounds.
- `crates/infographic/src/chart.rs`: chart data from `PivotTable` and
  renderers for all 17 chart kinds (bar, column, line, area, pie, doughnut,
  histogram, pareto, waterfall, funnel, treemap, radar, box-whisker, stock,
  trendline, sparkline, table-chart). Caps are documented at the top of the
  module: `MAX_CATS = 5000`, `MAX_SERIES = 64`, `MAX_LABELS = 200`,
  `MAX_WEDGES = 720`, `MAX_LINE_PTS = 10000`, `MAX_MARKERS = 5000`.
- `crates/infographic/src/addon.rs`: scans the executable's `addons` folder
  and the user's `Addons` folder for `<addon>/addon.toml`,
  `table-styles/*.json` and `chart-styles/*.json`; rescans on demand; skips
  invalid JSON, future schema versions, wrong types, over-deep/oversized
  files, bad SVG and addons without a manifest while collecting warnings.
  Built-in styles remain available.
- `crates/infographic/src/object.rs`: `TableObject { query, style }` and
  `ChartObject { query, kind, style }` (queries, never data snapshots),
  `ObjectLibrary` with add/rename/duplicate/delete and JSON save/load,
  `linked_objects_for_column`, and `LiveRenderer` which re-resolves every
  linked object when the filter state changes and caches by query + filter
  state.
- `crates/ui-egui/src/panels/infographic.rs`: the Pivot page now has
  "Jadikan object tabel" / "Jadikan object chart" with a design dialog
  (kind, built-in + addon style picker, live preview, per-object overrides,
  save/update), an object library with rasterized thumbnails, rename,
  duplicate and delete, an addon rescan button with warnings, and a filter
  page that shows which objects are linked per column. `Services` carries the
  addon roots and library path supplied by the desktop app
  (`apps/vectorcraft/src/prefs_dir.rs`); the library persists as JSON in the
  user's prefs folder.
- Tests (`crates/infographic/tests/fase2.rs`): all 17 chart kinds stay inside
  the frame and have stable ids; empty/single-value data does not panic; all
  five table presets stay inside their bounds; the report preset honours
  `zebra_from_col`, leading class and per-side borders; style JSON
  roundtrips, ignores unknown fields and rejects future versions/bad colours;
  CSV A + xlsx B linked filter updates both a table and a chart and changes
  their prims; addon scan/rescan/warnings including hostile JSON/SVG;
  object library save/load and duplicate-id rejection; unknown style ids fall
  back with a warning; primitives convert to document nodes and out-of-range
  primitives fail.
- Verification: `cargo test -p vectorcraft-infographic` (28 pass: 13 data/pivot
  + 12 Fase 2 + 3 SVG gate), `cargo clippy -p vectorcraft-infographic
  --all-targets`, `cargo clippy -p vectorcraft-ui-egui --all-targets`,
  `cargo check -p vectorcraft-ui-egui --all-targets`, `cargo check -p
  vectorcraft`, `cargo xtask layers` — all pass. `cargo nextest` is not
  installed in this environment, so `cargo test` was used for the changed
  crate. `git merge upstream/main` merged cleanly (no conflicts) and the
  checks above were re-run after the merge. Manual GUI acceptance (clicking
  the picker, timing the live panel update, restarting the app) was not run
  in this session. Not done in Fase 2: Fase 3 canvas page/export, and the
  optional `MergedSource` concat noted in Fase 1.
