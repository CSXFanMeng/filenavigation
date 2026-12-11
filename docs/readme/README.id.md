# FileNavigation

[Semua bahasa](../../README.md) · [Rilis terbaru](https://github.com/CSXFanMeng/filenavigation/releases/latest)

FileNavigation adalah aplikasi desktop Rust + Tauri untuk menemukan file dan folder di dalam direktori lokal yang dipilih. Pencarian berjalan sepenuhnya di komputer lokal; nama, jalur, dan isi file tidak diunggah.

## Fitur

- Log lokal bergilir INFO/WARN/ERROR dengan kode sumber, jejak tumpukan dan penampil di pengaturan ([DIAGNOSTICS.md](../DIAGNOSTICS.md))
- Pemeriksaan penggunaan berkas dengan rincian program dan pembebasan setelah konfirmasi serta verifikasi identitas
- Pencarian file dan folder lokal
- Seret folder lokal ke jendela untuk langsung mencari dengan aturan pencarian saat ini
- Verifikasi integritas SHA-256/SHA-512 lokal untuk satu file, seluruh folder, dan hasil terfilter dengan sidik jari keseluruhan
- Pembersihan duplikat di folder, folder pencarian saat ini, atau hasil terfilter dengan konfirmasi SHA-256, satu salinan terlindungi per grup, dan pemulihan dari tempat sampah
- Pencocokan nama file literal atau ekspresi reguler dengan kontrol huruf besar/kecil
- Backend Rust/Tauri sepenuhnya asinkron dengan pembatalan dan progres langsung
- Filter hasil, filter jenis, pengurutan, dan rendering bertahap
- Pohon hasil relatif bertingkat dengan folder diciutkan secara default, folder di atas, dan ukuran gabungan
- Jelajahi semua entri yang terlihat tanpa kata kunci atau batas hasil
- Antarmuka responsif modern dengan ikon Lucide dan fokus yang mudah diakses
- Jendela tanpa bingkai buatan aplikasi dengan kontrol terlokalisasi
- Ruang kerja tetap dan daftar hasil yang bergulir secara mandiri
- Antarmuka 20 bahasa dalam file bahasa terpisah
- Jendela pembaruan di bilah judul dengan catatan GitHub lokal yang dapat digulir dan instalasi otomatis bertanda tangan
- Jendela pengaturan dengan tema terang dan gelap yang tersimpan
- Tampilan digest installer untuk verifikasi integritas

## Unduhan

- Windows: `.exe` dan `.msi`
- macOS: `.dmg` dan `.app`
- Linux: `.deb`, `.rpm`, dan `.AppImage`

Unduh dari [GitHub Releases](https://github.com/CSXFanMeng/filenavigation/releases/latest).

## Pengembangan Dan Build

```bash
npm install
npm run tauri:dev
npm run tauri:build
```

Jika PowerShell memblokir `npm.ps1`, gunakan `npm.cmd`. Hasil build berada di `src-tauri/target/release/bundle/`.

## Bahasa Dan Pembaruan

Terjemahan berada di `src/i18n/locales`. [RELEASE_NOTES.md](../../RELEASE_NOTES.md) menggunakan blok `<!-- lang:xx -->`. Pemeriksa pembaruan memilih bahasa aktif, lalu bahasa Inggris, dan terakhir isi Release lengkap.

## Dibangun Dengan OpenAI Codex Dan GPT-5.6

OpenAI Codex dan GPT-5.6 digunakan sebagai rekan kolaborasi rekayasa untuk arsitektur, pencarian asinkron yang dapat dibatalkan, internasionalisasi modular, debugging antarmuka responsif tanpa bingkai, otomatisasi CI dan rilis lintas platform, dokumentasi multibahasa, serta verifikasi build dan pengujian secara berkelanjutan.

AI hanya digunakan selama pengembangan. FileNavigation tidak memanggil layanan OpenAI saat berjalan dan tidak mengirim nama file, jalur, pencarian, atau isi file ke model apa pun.

## Lisensi

Proyek menggunakan [FileNavigation Non-Commercial Source License](../../LICENSE.md). Penggunaan komersial, penjualan kembali, hosting SaaS, layanan berbayar, integrasi komersial tertutup, dan bundling produk komersial dilarang.
