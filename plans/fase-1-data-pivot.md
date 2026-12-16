# Fase 1 — Data & Pivot (import + engine + GUI + filter)

Prasyarat: Fase 0 pass (gate SVG). Estimasi: 2 minggu.

## Tujuan

User bisa load multi csv/xlsx, buat pivot drag-drop dengan filter, dan lihat
hasil tabel data siap-publish. Belum ada object/design — murni data side.

## Struktur data (crate `vectorcraft-infographic`)

```
mod data:
  Source      { id: SourceId, name, path, kind: Csv|Tsv|Xlsx,
                columns: Vec<Column>, rows: Vec<Row> }  // in-memory, read-only
  Column      { name: String, dtype: Str|Num|Date }
  Row         = Vec<Scalar>
  Scalar      = Str(String) | Num(f64) | Date(chrono NaiveDate) | Empty

mod pivot:
  PivotQuery  { source: SourceId, rows: Vec<Col>, cols: Vec<Col>,
                values: Vec<(Col, Agg)>, filters: Vec<FilterId> }
  Agg         = Sum | Count | Avg | Min | Max
  Filter      { id, col: ColName, op: Eq|Ne|Gt|Lt|Ge|Le|In|Between, value }
  FilterState = BTreeMap<ColName, FilterValue>   // key = nama col, lintas source
  fn resolve(query, sources, filter_state) -> PivotTable
  PivotTable  { row_keys, col_keys, cells, totals }
```

- Import: xlsx → `calamine` (MIT), csv/tsv → `csv` (MIT/Unlicense).
- Tipe kolom: infer dari 100 baris pertama non-kosong (semua parse f64 → Num;
  semua parse date → Date; else Str). Col dengan nama sama antar source =
  kandidat filter lintas source.
- Multi file: daftar source; concat eksplisit (union by column name) sebagai
  fitur terpisah `MergedSource` — MVP: concat optional, default per-source.
- Filter berelasi: state global key = nama col; query hanya mereferensikan
  nama col yang mau difilter (bukan object). Panel menampilkan col mana dari
  source mana yang match.

## GUI (page Pivot = tab pertama panel infographic)

- Source list: tombol add (file dialog rfd), remove, rename; preview grid
  50 baris.
- Pivot builder: dua list — field pool (kolom source aktif) + drop target
  rows/cols/values(+agg)/filter. egui drag-drop sederhana (klik-assign MVP,
  drag-drop penuh menyusul).
- Hasil: preview PivotTable grid + grand totals.
- Panel filter: semua col yang dipakai query + state sekarang; edit value
  (dropdown untuk distinct values ≤ 50).

## Tasks

1. Modul data + import csv/tsv + infer tipe + preview. Hostile: file rusak,
   BOM, delimiter campur, quoting — jangan panic (aturan craft: no unwrap).
2. Import xlsx (calamine): multi sheet (pilih sheet), tipe sel (string,
   number, date, formula → cached value; error cell → Empty).
3. Pivot engine + unit test: nilai = pivot Excel pada 3 fixture (sheet
   contoh + hasil manual Excel tercatat). Relation: assert nilai sama,
   bukan angka hardcode (aturan craft test).
4. Filter state global + apply di resolve; indikator col lintas source.
5. GUI page Pivot penuh.
6. `cargo xtask layers` + clippy + nextest.

## Acceptance

- [ ] Load 3 csv + 1 xlsx (beda skema) bersamaan; app stabil; preview benar.
      (multi-file import + 50-row preview + per-sheet source implemented;
      manual GUI check pending)
- [x] Pivot drag-drop/klik-assign: rows/cols/values multi + 2 agg beda.
- [x] 3 fixture: nilai PivotTable = pivot Excel (assert relasi, bukan
      literal). (inline csv/tsv + hand-built xlsx fixtures in
      `crates/infographic/tests/data_pivot.rs`)
- [x] Filter 1 col → hasil query pakai col itu berubah; col sama di source
      lain ter-flag "linked" di UI.
- [x] File rusak (csv terpotong, xlsx zip jahat) → error message di UI,
      tidak crash, tidak hang.
- [x] 100rb baris csv: load + preview < 5s (profil kasar catat angka).
      (import test: 61 ms in a debug run)
- [x] `cargo xtask layers` lulus; clippy + tests hijau. (`cargo test -p
      vectorcraft-infographic`; `cargo nextest` is not installed in this
      environment.)

## Risiko

- xlsx variance (merged cell, format date lokal) → sanitasi + unit test
  fixture masing-masing; catat yang tidak didukung di UI (aturan craft:
  jangan klaim sukses palsu).
- egui drag-drop mahal → MVP klik-assign dulu (workflow tetap capai).
