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

- [ ] Semua chart kind render jadi Prim + preview benar; cap didokumentasikan.
- [ ] Object tabel: 5 preset bawaan + 1 addon style custom user (JSON baru
      ditaruh di folder, rescan, tanpa rebuild) tampil di picker.
- [ ] Gate: 5 desain tabel nyata dari user ter-cover skema (mis.
      `zebra_from_col`, border header/footer per sisi, leading col).
- [ ] Linked filter live: tabel (csv A) + chart (xlsx B) share col `Region`;
      ubah filter Region → keduanya re-render < 1s.
- [ ] Addon invalid (JSON rusak) → warning, app jalan, addon skip.
- [ ] Library object persist antar restart app (save ke profile).
- [ ] `cargo xtask layers`, clippy, nextest hijau; `git merge upstream/main`
      bersih.

## Risiko

- Adapter Prim→vectorcraft text (font metric beda) → pakai measure dari
  theme/font vectorcraft; fallback: render text sebagai path (SVG font
  outline) — catat tradeoff.
- Chart live re-render mahal (resolve pivot besar) → cache resolve per
  (query, filter-state-hash); invalidate saat state berubah.
- Skema style miskin untuk kebutuhan user → gate 5 desain; kalau fail,
  tambah slot schema sebelum F3.
