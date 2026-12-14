# Fase 3 — Canvas infographic + export

Prasyarat: Fase 2 acceptance lulus (gate 5 desain). Estimasi: 3–4 minggu.

## Tujuan

Page Infographic: canvas bebas (warisan vectorcraft), import object
tabel/chart, insert SVG decorative + teks, theme konsisten, export
SVG/PDF/PNG. Object live: filter berubah → object di canvas update.

## Desain

- Page = tab kedua panel infographic → switch mode kerja: Pivot ↔
  Infographic. Canvas = viewport vectorcraft existing (tidak diubah);
  object di-insert sebagai group native.
- Import object dari library → insert group di posisi drop; group = object
  dinamis: render ulang saat (query, filter state) berubah; transform
  user (posisi, scale, rotasi) persist; styling = dari design object,
  override per-instance disimpan terpisah.
- Insert langsung: teks (judul/subjudul/KPI/caption preset style), SVG
  file (decorative, statis — tidak ter-link filter).
- Addon `svg/*.svg` → browser katalog (search by tag manifest) + insert.
- Theme: palet + font dari `theme::Tokens` vectorcraft; object chart/tabel
  default ikut theme; design addon boleh override.
- Export:
  - SVG: existing `crates/svg` writer — walk scene → svg. Verifikasi buka
    di Inkscape + browser.
  - PDF: existing `crates/pdf` — teks selectable, font embedded.
  - PNG: rasterize scene (chart crate raster + render vectorcraft) — cek
    konsistensi visual vs app.
  - Nilai filter saat export dipakai (bake nilai sekarang).
- Object dinamis di export = bake: hasil resolve + design saat export →
  group statis di file output (file export tidak re-evaluasi — non-goal
  filter interaktif).

## Tasks

1. Mode page + navigasi + state panel (query/filter state hidup lintas page).
2. Insert object dari library → group dinamis + transform persist.
3. Insert teks preset + SVG file + browser addon SVG.
4. Live update di canvas: filter state berubah → re-render group dinamis
   (re-use resolve cache F2).
5. Export SVG → verifikasi Inkscape; export PDF → teks selectable; PNG →
   pixel compare vs screenshot app (toleransi wajar, assert relasi: dimensi
   sama, sample warna area match).
6. Hostile: SVG addon/file jahat (entity expansion, path jutaan node) →
   guard + limit; export dokumen besar → tidak hang.
7. Layer check + clippy + nextest + merge upstream.

## Acceptance

- [ ] Workflow penuh UC1 (PRD): 3 csv → pivot → object tabel + chart →
      canvas → tambah SVG decorative + judul → export PDF. Tanpa crash.
- [ ] Placement bebas: drag/resize/z-order/undo object di canvas jalan
      (native vectorcraft, tidak ada regresi).
- [ ] Ubah filter `Region` di page Pivot → object di canvas update < 1s;
      transform posisi object tidak bergeser.
- [ ] Export SVG: dibuka Inkscape — group utuh, warna benar, teks jadi
      teks (bukan path, kecuali font non-embeddable — tercatat).
- [ ] Export PDF: teks selectable (copy-paste berfungsi).
- [ ] Export PNG: dimensi + warna area konsisten vs render app.
- [ ] SVG addon pack muncul di browser, insert tanpa rebuild.
- [ ] Semua check hijau + merge upstream bersih.

## Risiko

- Insert group dinamis vs undo stack vectorcraft (re-render = operasi
  dokumen?) → desain: re-render update group in-place lewat command
  engine; kalau bentrok dengan undo, catat dan pakai update-silent +
  snapshot undo manual. Jangan hack engine upstream.
- Export PDF font metric → uji font tema + font system; fallback embed
  subset.
- Performa re-render canvas banyak object → resolve cache + debounce.
