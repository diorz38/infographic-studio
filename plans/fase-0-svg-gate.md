# Fase 0 — Hasil gate SVG

Tanggal: 2026-12-16 · Branch: `infographic` · **Keputusan: GATE PASS**

Import headless via `vectorcraft_svg::import_with_report`, harness di
`crates/infographic/tests/svg_gate.rs` (jalan dengan
`cargo test -p vectorcraft-infographic --test svg_gate -- --nocapture`).
Tiga sample orisinal (CC0, dibuat untuk gate ini; provenance di
`ATTRIBUTION.md`):

| Sample | Fitur yang diuji | Hasil import |
|---|---|---|
| `sample-basic.svg` (200×120) | rect/circle/path, group bertingkat (`landscape` → `house`), transform translate/rotate, linear + radial gradient, stroke, `<text>` | 13 node · 9 path · 2 group · 1 text live · 10 solid + 2 gradient · nama group utuh · bounds tepat 200×120 · **0 warning** |
| `sample-advanced.svg` (240×160) | `clipPath`, `mask` (luminance), `pattern`, gradient multi-stop, opacity, transform translate/rotate/scale, `<text>` bold | 18 node · 12 path · 4 group · 1 text · 11 solid + 1 gradient + 1 pattern · clip tercatat (`badgeClip`) · bounds tepat 240×160 · **0 warning** |
| `sample-icon.svg` (180×180) | `symbol` + `<use>`, `evenodd` donut (compound), arc path, gradient diagonal, dasharray, 2× `<text>` | 12 node · 5 path · 1 group · 2 text · 2 symbol instance · 1 compound · 6 solid + 1 gradient · bounds 5,5–175,175 · **0 warning** |

## Fitur hilang / di-flatten

Tidak ada pada ketiga sample: tidak ada warning dari importer, tidak ada
paint yang hilang, tidak ada path yang ter-flatten. Catatan jujur:

- Mask SVG menjadi luminance opacity mask (perilaku importer upstream,
  bukan degradasi diam-diam) — clip group tetap terstruktur.
- `<text>` bertahan sebagai text object live dengan font-family dari SVG;
  glyph persis mengikuti font sistem yang tersedia saat runtime (bukan
  bagian gate ini).
- Render visual via UI belum dicek manual (panel Fase-0 hanya placeholder);
  gate membuktikan struktur vektor yang bisa diedit, bukan pixel-perfect.

## Keputusan

**Gate pass.** `crates/svg` upstream cukup untuk base infographic Fase 1+.
Tidak perlu perluas parser, tidak perlu fallback raster, base tidak dibuka
ulang. Risiko tersisa dicatat di Fase 3 (render/export visual) dan Fase 4
(hostile-input sweep tetap berlaku).

## Verifikasi terkait

- `cargo test -p vectorcraft-infographic --test svg_gate` → 3/3 ok (2026-12-16).
- `cargo xtask layers`: OK (33 crates) sebelum dan sesudah dev-deps gate
  ditambahkan (svg L3/doc L1/color L0, semua turun dari L4).
- Build baseline `cargo build --release -p vectorcraft`: sukses, 31m58s
  cold build (rustc 1.100.0, tanpa `CRAFT_FONTS_DIR`).
