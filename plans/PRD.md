# PRD — Infographic Generator

Status: draft v0.6 · Working title (nama final TBD) · Bahasa: Indonesia

## 1. Ringkasan

Aplikasi desktop Rust (egui) untuk membuat infographic dari data tabular.
Struktur app: **page Pivot** (import data, olah, filter, simpan object tabel/
chart) + **page Infographic** (canvas bebas: import object, SVG decorative,
teks, layout, export).

Basis: **modul ditanam di VectorCraft** (bukan fork terpisah) — infographic
generator jadi salah satu main menu VectorCraft, crates baru + diff minimal,
sehingga update upstream repo vectorcraft tetap bisa di-merge. Chart: modul
chart GridCraft. Data & pivot: engine sendiri.

## 2. Masalah & tujuan

Masalah: infographic dari data spreadsheet biasanya = copy-paste chart ke tool
design, restyle manual, bolak-balik saat data update.

Tujuan: satu app — data masuk, pivot jadi object siap-pakai, layout + styling,
export vektor. Data/filter berubah → object di canvas ikut update (live link,
bukan snapshot).

## 3. Workflow pengguna

1. User upload csv/xlsx (multi file, bisa tambah file baru kapan saja).
2. Di page Pivot: lakukan pivot (dedicated, dilengkapi filter) → data siap
   publish.
3. Pilih design tabel (custom design) → simpan sebagai **object tabel**.
4. Di page Infographic: import object tabel sebagai salah satu object.
5. Dari page Pivot: pilih/import csv/xlsx (baru atau yang sudah ada) untuk
   buat chart — punya filter juga.
6. Pilih design chart (custom chart) → simpan sebagai **object chart**.
7. Di page Infographic: import object chart.
8. Di page Infographic juga: insert object SVG (decorative) dan teks.

**Filter berelasi**: 1 filter (column yang sama) bisa menggerakkan tabel dan
chart sekaligus — ubah satu, semua object ter-link update. Berlaku lintas
source: tabel dan chart boleh beda csv/xlsx; column bernama sama → filter
tetap ter-link.

## 4. Fitur inti (MVP)

| # | Fitur | Detail |
|---|---|---|
| F1 | Import data | xlsx via `calamine`, csv/tsv via `csv`; multi-file; source list; auto-detect tipe kolom; preview |
| F2 | Page Pivot | panel drag-drop field → rows/cols/values/filter; agregat sum/count/avg/min/max; hasil preview tabel |
| F3 | Filter berelasi lintas source | state filter key = nama column (tidak terikat source); semua object yang pakai column bernama sama sinkron, walau source beda; indikator link + daftar source yang punya column itu di UI |
| F4 | Design tabel | styling (font, warna, border, zebra, header) via theme tokens; simpan sebagai object tabel (design + query) |
| F5 | Design chart | bar/column/line/area/pie/donut/histogram/waterfall/funnel/treemap/radar/box-whisker/trendline/sparkline; styling custom; simpan sebagai object chart (design + query + kind) |
| F6 | Page Infographic (canvas) | placement object bebas, selection, drag, resize, z-order, undo/redo (warisan vectorcraft); import object tabel/chart; insert SVG decorative + teks (judul, subjudul, KPI angka, caption) |
| F7 | Object SVG | import SVG → object vector native (path); editable: recolor, reshape, transform; tidak ter-link filter |
| F8 | Live update | object di canvas render dari pivot query + state filter saat ini; filter berubah → object re-render, styling tetap |
| F9 | Theme | palet + font konsisten lintas object |
| F10 | Export | SVG, PDF, PNG (raster scene) — nilai filter saat export yang dipakai |
| F11 | Save/load | dokumen = sources + pivot queries + designs + layout canvas |
| F12 | Addon system (no rebuild) | table style, chart style, SVG pack = addon eksternal; folder dipindai runtime; user taruh file baru → muncul di style picker / SVG catalog tanpa rebuild. Detail di section 6 |

## 5. Non-goals (MVP)

- Tidak ada editing spreadsheet / formula — data read-only, pivot cukup.
- Filter widget interaktif di file export (filter hanya di app).
- Tidak ada kolaborasi real-time, animasi, chart 3D, map, marketplace.
- Addon scriptable (kode custom) — MVP hanya addon deklaratif; WASM plugin
  post-MVP.

## 6. Arsitektur

### Model object

```
Source      { id, path, kind: csv|xlsx, columns, rows }
PivotQuery  { source, rows: [col], cols: [col], values: [(col, agg)], filters: [FilterId] }
Filter      { id, col, op, value }      // key relasi = nama col, lintas source
TableObject { query: PivotQuery, design: TableDesign }
ChartObject { query: PivotQuery, kind, design: ChartDesign }
Doc         { sources, filters, objects, canvas_layout }
```

Object = query + design, bukan snapshot data. Render object = eksekusi query
dengan state filter sekarang.

### Strategi integrasi (merge-friendly)

- vectorcraft-main = git clone `storytold/vectorcraft`; branch `infographic`
  dari `main`. Upstream merge via `git fetch upstream && git merge upstream/main`.
- Semua logic baru di **crate baru** `crates/infographic/`
  (`vectorcraft-infographic`): modul data, pivot, filter, chart, design.
  Workspace members glob `crates/*` → crate baru masuk tanpa edit `Cargo.toml`.
- UI = file panel baru di `crates/ui-egui/src/` + registrasi menu entry
  "Infographic" (`menus.rs` / app wiring). Ini satu-satunya diff di file
  upstream yang ada.
- Insert object ke dokumen via command engine yang sudah ada (insert
  path/group/text) — tidak tambah command di engine upstream. Kalau ternyata
  perlu command baru, taruh di registry crate infographic, bukan engine.
- Page Pivot & page Infographic = mode/tab di dalam panel infographic, bukan
  perubahan struktur app upstream.
- Kalau nanti mau PR ke upstream: aturan craft (AGENTS.md) berlaku — claim
  issue, i18n English-key, chart-copy sebaiknya pindah ke craft-libs + RFC,
  dep baru (calamine/csv) butuh lisensi di standards/licences.md. Untuk repo
  lokal: ATTRIBUTION.md + catat origin cukup.

### Addon system (F12)

Addon = resource pack deklaratif, **tanpa eksekusi kode** — aman by
construction, tidak perlu rebuild.

```
<addon_root>/<nama-addon>/
  addon.toml            # manifest: name, version, type
  table-styles/*.json   # skema band × col-class × slot (detail di bawah)
  chart-styles/*.json   # skema: palet warna, axis, grid, label, legend, marker
  svg/*.svg             # pack ilustrasi + tag untuk search
```

Skema table-style = renderer banded tetap, JSON isi slot:

```json
{
  "columns": {
    "leading": { "fill": "#f5f5f5", "text": { "bold": true } },
    "body":    { "text": { "align": "right" } }
  },
  "bands": {
    "header": { "fill": "#1a2b3c", "text": { "color": "#fff" },
                "border": { "bottom": { "width": 2 } } },
    "body":   { "zebra": true, "fill_odd": "#fafafa" },
    "footer": { "border": { "top": { "width": 2, "style": "double" } },
                "text": { "bold": true } }
  },
  "table": { "padding": 8, "zebra_from_col": 2,
             "outer_border": { "width": 1 } }
}
```

- `columns` = kelas kolom (leading = col pertama / label; body = sisanya);
  `bands` = header / body / footer(total); slot per band/col: fill, text
  (font, size, bold, color, align), border per sisi (top/right/bottom/left,
  width, color, style).
- Kasus "row styling mulai col 2" = `zebra_from_col`; leading col dikecualikan
  dari zebra/border body.
- Batas declarative: slot yang ada di pipeline renderer. Di luar pipeline
  (sparkline per cell, merged cell, diagonal corner) = tambah slot schema
  (kalau umum) atau WASM plugin (kalau butuh logika).

- `addon_root` = dir app (bawaan) + dir user (`Preferences` set), dipindai
  saat startup + tombol rescan; file watcher (hot-reload) post-MVP.
- Parse + validasi (serde); addon invalid → skip + warning, app tetap jalan
  (masuk hostile-input sweep).
- UI: style picker tabel/chart + SVG browser tampilkan addon terpasang.
- Skema style = data → semuanya bisa di-override per object (style addon =
  preset awal, bukan kunci).
- Batas MVP: addon deklaratif saja. Chart kind baru / logika layout baru
  (butuh kode) = extension WASM plugin — post-MVP, pola `plugins/sdk`
  FigCraft`.

### Sumber komponen

| Fungsi | Sumber |
|---|---|
| Canvas, tools, undo | vectorcraft upstream — tidak diubah, dipakai via engine existing |
| Object SVG | `crates/svg` (import) + `crates/format` (dokumen) |
| Chart | copy `gridcraft-chart` → `crates/infographic/src/chart/`, buang `resolve.rs`, adapter Prim → path/text vectorcraft; ChartData dibangun dari PivotQuery |
| Tabel | primitive render vectorcraft + `theme::Tokens` |
| Import data | `calamine` (MIT) + `csv` (MIT/Unlicense), model kolom sendiri |
| Pivot | engine sendiri: group-by hash + agregat, command di `crates/engine/src/cmd/` |
| Export | `crates/svg`, `crates/pdf`, rasterizer scene untuk PNG |

Lisensi & atribusi: VectorCraft periksa `NOTICE`/`ASSETS.md` (MIT/Apache),
GridCraft Apache-2.0. `ATTRIBUTION.md` wajib di root, catat origin +
perubahan (file ini juga satu-satunya file baru di luar `crates/infographic/`
+ panel UI).

## 7. Milestone

| M | Scope | Acceptance |
|---|---|---|
| M0 scaffold | vectorcraft-main jadi git clone upstream (branch `infographic`); crate `crates/infographic/` kosong + menu entry "Infographic" + panel placeholder; build; verifikasi SVG import | `git merge upstream/main` bersih (conflict hanya di wiring menu); build release jalan; 3 SVG ilustrasi sample render benar; `ATTRIBUTION.md` ada |
| M1 data | F1 + F2 | multi csv/xlsx load; pivot drag-drop; nilai = pivot Excel pada sample sama |
| M2 object | F3 + F4 + F5 + F8 + addon style | design tabel/chart disimpan jadi object; addon style JSON baru ditaruh di folder → muncul di picker tanpa rebuild; ubah filter (col sama) → tabel & chart ter-link re-render |
| M3 canvas | F6 + F7 + F10 + addon SVG | import object ke canvas; SVG + teks insert; SVG pack addon load tanpa rebuild; export SVG utuh di Inkscape; PDF teks selectable |
| M4 polish | F11, perf, hostile input | save/load; csv/xlsx/svg rusak tidak crash; 100rb baris < 5s |

M0 sebelum semuanya: kalau SVG import vectorcraft tidak cukup untuk
ilustrasi (mask, gradient, filter), keputusan base dibuka ulang.

## 8. Risiko

- Filter berelasi = kompleksitas state global → keep simple: key = nama col,
  tidak ada operator gabungan antar-column di MVP. Risiko: col sama beda
  semantik antar source → panel filter tampilkan daftar source per column;
  user bisa nonaktifkan column di query tertentu.
- Live update vs edit manual object di canvas → chart/tabel = object dinamis
  (tidak di-reshape manual), styling override persist; reshape manual hanya
  untuk SVG/teks.
- SVG import tidak cover fitur ilustrasi → verifikasi M0 duluan; fallback:
  perluas parser svg.
- Variance xlsx (merged cell, tipe aneh) → sanitasi import.
- File addon hostile (JSON rusak, SVG jahat, font aneh) → validasi ketat,
  skip + warning, masuk hostile-input sweep; addon tidak boleh crash app.
- Addon style schema evolve → skema berversi (`addon.toml` versi), unknown
  field di-ignore, bukan fail.
- Upstream vectorcraft berubah di area wiring (menus.rs, app) → konflik
  kecil di 1–2 file; mitigasi: diff wiring minimal, sisanya crate baru.
- Kalau upstream tambah menu/panel dengan id bentrok → rename entry saat
  merge.

## 9. Metrik sukses

- UC1 (workflow 1–4 + chart + export): data mentah → export < 30 menit.
- Visual export = visual app.
- Ubah 1 filter ter-linked → kedua object update < 1s.
- 0 crash pada input rusak (fuzz csv/xlsx/svg).
