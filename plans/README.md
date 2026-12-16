# Plans — Infographic Generator (module VectorCraft)

Index rencana per fase. Sumber kebenaran produk: `../PRD.md` (v0.6).

| Fase | File | Scope | Estimasi | Status |
|---|---|---|---|---|
| 0 | [fase-0-scaffold.md](fase-0-scaffold.md) | git upstream + crate module + menu + verifikasi SVG | 1–2 minggu | selesai 2026-12-16 (branch `infographic`; gate pass, lihat [fase-0-svg-gate.md](fase-0-svg-gate.md)) |
| 1 | [fase-1-data-pivot.md](fase-1-data-pivot.md) | import csv/xlsx + pivot engine + GUI + filter | 2 minggu | selesai 2026-12-16 (engine + GUI; lihat [docs/progress/infographic-fase1-data-pivot.md](../docs/progress/infographic-fase1-data-pivot.md)) |
| 2 | [fase-2-object-design.md](fase-2-object-design.md) | object tabel/chart + addon system + linked filter live | 3–4 minggu | selesai 2026-12-16 (engine + GUI; lihat [docs/progress/infographic-fase2-object-design.md](../docs/progress/infographic-fase2-object-design.md); verifikasi manual GUI pending) |
| 3 | [fase-3-canvas-export.md](fase-3-canvas-export.md) | page Infographic + SVG/teks + export + theme | 3–4 minggu | belum mulai |
| 4 | [fase-4-polish.md](fase-4-polish.md) | save/load + perf + hostile input + stabil | 2 minggu | belum mulai |

Total: ~11–14 minggu solo dev.

## Aturan umum semua fase

- Semua kode baru di `vectorcraft-main/crates/infographic/` + panel UI baru;
  diff di file upstream maksimal: `menus.rs` (entry) + 1 wiring di app.
- Tiap fase: `cargo fmt`, `cargo clippy -p vectorcraft-infographic
  --all-targets`, `cargo nextest run -p vectorcraft-infographic`, repo-wide
  `cargo xtask layers` (crate baru harus lolos layer check).
- Upstream merge test tiap akhir fase: `git fetch upstream && git merge
  upstream/main` → harus bersih / konflik hanya di titik wiring.
- Estimasi = solo dev penuh waktu, termasuk verifikasi manual.

## Gate keputusan

- **Gate F0**: SVG import vectorcraft harus melewati 3 sample ilustrasi.
  Gagal → base dibuka ulang (opsi: perluas parser svg / ganti pendekatan).
- **Gate F2**: skema style JSON harus cover 5 desain tabel nyata dari user.
  Gagal → tambah slot schema sebelum lanjut F3.
