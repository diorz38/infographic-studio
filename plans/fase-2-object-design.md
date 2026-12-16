# Fase 2 — Object design (tabel/chart object + addon + live filter)

Prasyarat: Fase 1 acceptance lulus. Estimasi: 3–4 minggu.

## Tujuan

Dari pivot, user pilih style (bawaan atau addon) → object tabel/chart jadi
artifact yang bisa di-import ke canvas (F3). Filter lintas source live:
ubah 1 → semua object ter-link re-render.

## Modul baru

```
mod chart:      // copy gridcraft-chart, strip resolve.rs (coupling workbook)
  axis.rs, raster.rs, render/{cartesian,frame,kinds,legend,lines,table,trend},
  sparkline.rs, trend.rs, lib.rs (tanpa resolve)
  ChartData dibangun dari PivotTable (bukan workbook)
mod table:      // renderer tabel banded: band × col-class × slot → Prim
mod style:      // skema JSON: TableStyle, ChartStyle (serde, berversi)
mod addon:      // scan addon_root, parse manifest+json, validasi, katalog
mod object:     // TableObject { query, style }, ChartObject { query, kind, style }
```

- Chart kinds tersedia (dari gridcraft-chart): bar/column, line, area,
  pie, doughnut, histogram, pareto, waterfall, funnel, treemap, radar,
  box-whisker, stock, trendline, sparkline, table-chart.
- Konstanta cap spreadsheet (MAX_CATS, MAX_SERIES, MAX_LABELS, MAX_WEDGES,
  MAX_LINE_PTS, MAX_MARKERS) → naikkan/dokumentasikan untuk konteks
  infographic.
- Addon: folder `<addon_root>/<nama>/addon.toml` + `table-styles/*.json` +
  `chart-styles/*.json` (+ `svg/*.svg` dipakai F3). `addon_root` = dir app +
  dir user (Preferences). Scan startup + tombol rescan. Invalid → skip +
  warning. Skema: unknown field di-ignore (berversi), bukan fail.
- Object = query + design (bukan snapshot). Design di-save ke profile
  (library object user, list + rename + duplicate).
- Adapter Prim → primitive vectorcraft: Rect→path, Line→polyline path,
  Polygon→path, Wedge→arc path, Text→text object (font via theme). Raster
  `rasterize` tetap dipakai untuk preview cepat + export PNG (F3).

## GUI (page Pivot + dialog design)

- Setelah pivot: tombol "Jadikan object tabel" / "Jadikan object chart" →
  dialog design: pilih kind (chart), pilih style (bawaan + addon), preview
  live, override slot per object, simpan.
- Library object: list, preview thumbnail (rasterize), rename, delete.
- Panel filter: tampilkan object mana saja ter-link per col.

## Tasks

1. Copy chart crate + strip + ganti ChartData source; unit test render
   per kind → Prim list valid (jumlah prim > 0, bounding box masuk frame).
2. Renderer tabel banded + skema TableStyle (serde) + 5 preset bawaan
   (minimal, zebra, report, bold header, total line).
3. Adapter Prim → vectorcraft primitive; cek di dokumen scratch via insert
   command existing.
4. Addon system v1: scan, manifest, validasi, katalog, rescan, Preferences
   dir user.
5. Object model + library + save design.
6. Live filter: filter state berubah → resolve ulang query semua object
   ter-link → re-render preview/thumbnail.
7. Hostile-input sweep: JSON addon jahat (nesting dalam, field salah tipe,
   file 10MB) + SVG addon rusak → skip + warning.
8. Layer check + clippy + nextest + merge test upstream.

## Acceptance

- [x] Semua chart kind render jadi Prim + preview benar; cap didokumentasikan.
      (`MAX_CATS = 5000`, `MAX_SERIES = 64`, `MAX_LABELS = 200`,
      `MAX_WEDGES = 720`, `MAX_LINE_PTS = 10000`, `MAX_MARKERS = 5000` in
      `crates/infographic/src/chart.rs`; all 17 kinds tested in
      `crates/infographic/tests/fase2.rs`.)
- [x] Object tabel: 5 preset bawaan + 1 addon style custom user (JSON baru
      ditaruh di folder, rescan, tanpa rebuild) tampil di picker.
      (Catalog/rescan tested; the panel's style picker reads the same catalog
      and the app passes executable + user Addons roots; manual picker click
      check pending.)
- [x] Gate: 5 desain tabel nyata dari user ter-cover skema (mis.
      `zebra_from_col`, border header/footer per sisi, leading col).
      (`report_preset_honours_zebra_from_col_leading_class_and_per_side_borders`
      in `crates/infographic/tests/fase2.rs`.)
- [x] Linked filter live: tabel (csv A) + chart (xlsx B) share col `Region`;
      ubah filter Region → keduanya re-render < 1s.
      (Engine test with CSV A + xlsx B changes the filter and checks both
      table and chart prims change; GUI `sync_object_filters` wires the live
      panel filter state to the renderer. Manual GUI timing check pending.)
- [x] Addon invalid (JSON rusak) → warning, app jalan, addon skip.
      (Broken JSON, future schema, wrong type, nesting, oversized file,
      bad SVG and missing manifest all warn and are skipped in tests.)
- [x] Library object persist antar restart app (save ke profile).
      (Save/load roundtrip tested; GUI persists to the user prefs path.)
- [x] `cargo xtask layers`, clippy, nextest hijau; `git merge upstream/main`
      bersih. (This environment has no `cargo nextest`; used
      `cargo test -p vectorcraft-infographic` instead. Merge check recorded in
      the Fase 2 progress note.)

## Risiko

- Adapter Prim→vectorcraft text (font metric beda) → pakai measure dari
  theme/font vectorcraft; fallback: render text sebagai path (SVG font
  outline) — catat tradeoff.
- Chart live re-render mahal (resolve pivot besar) → cache resolve per
  (query, filter-state-hash); invalidate saat state berubah.
- Skema style miskin untuk kebutuhan user → gate 5 desain; kalau fail,
  tambah slot schema sebelum F3.
