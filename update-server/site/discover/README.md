> **Sekarang daftar diatur lewat halaman admin** (lihat `update-server/admin/README.md`).
> File `discover.json` statis di folder ini hanya cadangan kalau layanan admin tidak bisa dihubungi.

# Menu "Aplikasi lain" (Discover)

Aplikasi Sapaku (Mac, Windows, Android, HP web) mengambil `../discover.json` dari
https://sapaku.temuhati.site/discover.json **hanya saat menu "Aplikasi lain" dibuka**.
Ubah file itu di branch `main`; workflow Release (job install-scripts) mengunggah
folder `update-server/site` ke server pada setiap push ke main, tanpa rilis versi baru.

Contoh isi:

```json
{
  "version": 1,
  "title": "Aplikasi lain dari kami",
  "apps": [
    {
      "id": "sekolah",
      "name": "Nama Aplikasi Sekolah",
      "description": "Kelola absensi, nilai, dan pengumuman sekolah.",
      "logo": "discover/sekolah.png",
      "url": "https://contoh.site/sekolah"
    }
  ]
}
```

Aturan:
- `name` dan `url` wajib; `url` harus `https://`. Item yang tidak memenuhi dilewati.
- `description` maksimal tampil 2 baris.
- `logo`: taruh file PNG/SVG persegi (mis. 256x256) di folder ini lalu tulis `discover/nama.png`.
  Di aplikasi desktop/Android, logo hanya boleh dari sapaku.temuhati.site (aturan keamanan CSP).
  Kalau logo tidak ada atau gagal dimuat, tampil huruf pertama nama.
- Urutan tampil = urutan di `apps`.
