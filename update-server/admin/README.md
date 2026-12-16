# Admin "Aplikasi lain" (Discover)

Layanan kecil (Rust + SQLite) untuk mengatur daftar aplikasi di menu **Aplikasi lain** Sapaku
lewat halaman web, tanpa rilis versi baru.

- `GET /discover.json` dan `GET /discover/logo/<file>`: dibaca aplikasi (format sama dengan file statis lama).
- `GET /admin`: halaman admin (login sandi, tambah/ubah/urut/sembunyikan/hapus aplikasi, unggah logo, judul menu).
- Data: `DATA_DIR/discover.db` (SQLite) dan `DATA_DIR/logos/`.

## Environment variable
| Nama | Keterangan |
|---|---|
| `ADMIN_PASSWORD` | Wajib, minimal 10 karakter. Satu sandi admin. |
| `DATA_DIR` | Default `/data` di Docker. Pasang volume persisten di sini. |
| `PORT` | Default `8080`. |
| `COOKIE_SECURE` | Default `1` (cookie hanya lewat HTTPS). Isi `0` hanya untuk uji lokal tanpa HTTPS. |

## Pasang di Coolify (aplikasi baru, terpisah dari server update)
1. New Resource > Public Repository: `https://github.com/Arunevi/sapaku`, branch `main`, Build Pack **Dockerfile**,
   Base Directory `/update-server/admin`, Port `8080`.
2. Environment: `ADMIN_PASSWORD` (sandi panjang dan acak).
3. Storage: volume persisten dipasang ke `/data` (tanpa ini data hilang saat redeploy).
4. Jangan beri domain publik. Isi **Custom Network Aliases** = `sapaku-admin` (Advanced) supaya nginx server update (jaringan Docker `coolify` yang sama) bisa meneruskan `/admin`, `/discover.json`, `/discover/logo/*` ke `http://sapaku-admin:8080`. Admin dibuka di `https://sapaku.temuhati.site/admin`.
5. Setelah jalan, ganti isi Dockerfile server update (`update-server/Dockerfile.coolify`) lalu redeploy:
   nginx di sana meneruskan `/discover.json` dan `/discover/logo/*` ke layanan ini.
   Kalau layanan admin mati, `discover.json` statis dari `update-server/site/` dipakai sebagai cadangan.

Kalau memakai alias lain, ubah `http://sapaku-admin:8080` di `Dockerfile.coolify` dan `nginx.conf`.

## Keamanan
- Sandi dibandingkan konstan-waktu; 8 sandi salah dalam 10 menit mengunci login selama sisa jendela waktu itu.
  (Kunci berlaku untuk semua orang, jadi penyerang bisa menunda login sah beberapa menit, tapi tidak bisa menebak sandi.)
- Cookie sesi `HttpOnly`, `SameSite=Strict`, `Secure`, berlaku 12 jam; setiap aksi ubah butuh token CSRF.
- Hanya tautan `https://`; logo hanya PNG/JPG/WebP (dicek isi file, maks 400 KB), SVG sengaja tidak diizinkan.
- Halaman admin tanpa JavaScript dan dengan Content-Security-Policy ketat.

## Uji
`cargo test --manifest-path update-server/admin/Cargo.toml`
