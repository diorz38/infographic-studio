# Fase 4 — Polish (save/load + perf + hostile input + stabil)

Prasyarat: Fase 3 acceptance lulus. Estimasi: 2 minggu.

## Tujuan

App jadi dipakai harian: dokumen save/load penuh, performa data besar,
robust input jahat, docs + onboarding minimal.

## Tasks

1. **Save/load dokumen** (F11 PRD)
   - Format: turunan format dokumen vectorcraft + data module: sources
     (path + hash), pivot queries, filter state, designs (object library),
     layout canvas. File hilang/path pindah → resolve by hash + prompt
     re-locate, bukan fail.
   - Save: Ctrl+S, save-as; load via open dialog + recent list.
2. **Perf**
   - Target: 100rb baris csv: load < 5s; pivot resolve < 1s; re-render
     object ter-link < 1s (dengan cache); export 20-object canvas < 10s.
   - Profil: sample data generator (1k/10k/100k); catat angka di dokumen
     perf module.
3. **Hostile input sweep**
   - Extend pola vectorcraft (`tests/{import_fuzz,command_sweep}`):
     csv/tsv rusak (terpotong, quote jahat, delimiter aneh, 10k kolom),
     xlsx jahat (zip bom, sheet besar, tipe aneh), JSON addon jahat,
     SVG jahat (entity, path besar, nesting), dokumen save file corrupt.
   - Semua → error path, tidak panic (guard entry point, pola
     `vectorcraft_engine::guard`).
4. **Onboarding + docs**
   - Dokumen module `docs/infographic.md` (workflow, skema addon + contoh,
     batasan). Sample project bawaan (1 dataset + 2 object + layout) load
     dari menu.
5. **Stabil**
   - Dogfood: buat 3 infographic nyata dari data user; catat friction →
     perbaiki top-3.
   - Review diff upstream final; pastikan hanya wiring + crate baru.

## Acceptance

- [ ] Save → tutup app → load: sources, query, filter, designs, layout
      canvas semua pulih; file source dipindah → prompt re-locate jalan.
- [ ] Perf target 100rb baris tercapai (angka tercatat, assert relasi
      "di bawah budget", bukan literal timing).
- [ ] Fuzz sweep: 0 panic/crash/hang (timeout guard) di semua input jahat.
- [ ] Sample project + docs ada; user baru bisa ikuti workflow tanpa
      bantuan.
- [ ] 3 infographic dogfood selesai; top-3 friction ditutup.
- [ ] `cargo xtask ci` hijau; merge upstream bersih terakhir.

## Rilis

- Tag branch `infographic-v1`; catat versi + changelog module (bukan
  upstream). Kalau mau upstream PR: ikuti aturan craft (claim issue,
  i18n English-key, chart-copy pindah craft-libs, lisensi dep di
  standards/licences.md) — kerjaan terpisah, bukan bagian fase ini.
