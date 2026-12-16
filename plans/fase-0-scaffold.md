# Fase 0 — Scaffold (git upstream + module + verifikasi SVG)

Prasyarat: PRD v0.6 disetujui. Estimasi: 1–2 minggu.

## Tujuan

vectorcraft-main jadi clone git yang bisa merge upstream; module infographic
punya tempat (crate + panel + menu) yang tidak mengganggu upstream; SVG
import terverifikasi sebelum investasi lebih lanjut.

## Tasks

1. **Git setup**
   - Cek `vectorcraft-main/` — kemungkinan masih download, bukan repo.
   - `git init`; remote `upstream` = `https://github.com/storytold/vectorcraft`;
     `git fetch upstream`; branch `main` = `upstream/main`; branch kerja
     `infographic` dari `main`.
   - Simpan snapshot download saat ini sebagai baseline bandingan (diff vs
     upstream → harus 0 atau hanya noise versi).
2. **Build baseline**
   - `cargo build --release -p vectorcraft` di `vectorcraft-main/`.
   - Catat: toolchain rustc, waktu build, warning. Font: tanpa
     `CRAFT_FONTS_DIR` dulu (system fonts runtime).
   - Jalankan: `cargo run --release -p vectorcraft -- --control 7979` →
     window terbuka.
3. **Crate module**
   - Buat `vectorcraft-main/crates/infographic/`:
     `Cargo.toml` (name `vectorcraft-infographic`, lints workspace), `src/lib.rs`
     kosong + doc header. Workspace glob `crates/*` → auto member, tidak
     edit `Cargo.toml` root.
   - Cek `cargo xtask layers` lulus dengan crate baru (posisi layer: lihat
     dependency yang dipakai nanti; fase ini tanpa dep → layer terendah
     yang valid).
4. **Panel + menu entry**
   - File baru `crates/ui-egui/src/infographic_panel.rs` (placeholder:
     label "Infographic" + versi PRD).
   - Registrasi entry menu "Infographic" di `menus.rs` (satu-satunya diff
     upstream file).
   - Panel tampil via menu; tidak mengubah state engine apa pun.
5. **Verifikasi SVG (gate)**
   - Siapkan 3 SVG ilustrasi nyata (karya sendiri/CC0, catat provenance
     di `ATTRIBUTION.md`).
   - Import via UI vectorcraft → cek: path utuh, warna, grup, transform,
     teks (kalau ada), ukuran bounding box.
   - Catat fitur SVG yang gagal/di-flatten — daftar itu jadi input keputusan
     gate.
6. **Atribusi**
   - `vectorcraft-main/ATTRIBUTION.md` (file baru): origin vectorcraft
     (periksa `NOTICE`/`ASSETS.md`), rencana origin gridcraft-chart (Fase 2),
     sample SVG F0.

## Acceptance

- [x] Branch `infographic` ada dari `upstream/main` (layout nyata: repo di
      root, bukan `vectorcraft-main/`). Merge upstream bersih: belum
      diuji — jalankan `git fetch upstream && git merge upstream/main`
      sebagai test akhir fase (diff upstream hanya 7 file/+22 baris).
- [x] `cargo build --release -p vectorcraft` sukses dari branch
      `infographic` (baseline 31m58s cold, rustc 1.100.0; rebuild dengan
      panel menyusul di sesi yang sama).
- [x] `cargo xtask layers` lulus dengan crate `vectorcraft-infographic`
      (L4, OK 33 crates).
- [x] Menu "Infographic" terdaftar (Window menu + `ICON_PANELS`); panel
      placeholder terbuka via wiring `window.panel {panel: "infographic"}`.
      Tampilan visual via GUI belum dicek manual.
- [x] 3 SVG sample terimport utuh (headless): path/grup/teks/gradien/
      pattern/clip/symbol bertahan, 0 warning; fitur yang hilang =
      tidak ada. Detail: [fase-0-svg-gate.md](fase-0-svg-gate.md).
- [x] **Gate PASS** — SVG import upstream cukup untuk base; parser tidak
      perlu diperluas, tidak ada fallback raster, base tidak dibuka ulang.

## Risiko

- Build vectorcraft gagal di mesin Windows user (dep system) → segera
  eskalasi, jangan debug buta; cek `docs/development.md`.
- SVG import lemah → gate fail: opsi (a) perluas `crates/svg` di branch kita
  (diff besar, merge berat), (b) fallback raster untuk SVG decorative
  (kehilangan editable), (c) re-evaluasi base. Putuskan dengan data 3 sample.
