# Sapaku

Aplikasi desktop untuk chat dan kirim file di jaringan lokal (LAN), tanpa server dan tanpa internet. Dibuat dengan Rust dan Tauri 2, untuk Windows dan macOS.

- Komputer lain yang membuka Sapaku di Wi-Fi/LAN yang sama muncul otomatis (UDP multicast `239.255.77.77:47700` + broadcast).
- Chat pribadi dan **Ruang Umum** (diterima semua orang yang online).
- Kirim file dengan tombol atau seret-dan-lepas, ada terima/tolak, progress, dan cek SHA-256.
- Semua lalu lintas terenkripsi dengan Noise XX (X25519 + ChaCha20-Poly1305), port TCP `47701`.
- Riwayat chat tersimpan lokal (SQLite). Mode terang/gelap.
- **Sapaku Web** untuk iPhone (dan HP lain tanpa aplikasi): menu **Sambungkan HP** menampilkan kode QR. HP membuka Sapaku di Safari lewat komputer ini (HTTP + WebSocket di port `47710`), bisa dipasang ke Layar Utama, dan secara bawaan jadi **satu akun** dengan komputer (chat tersinkron, orang lain melihat satu kontak). Matikan sakelar "satu akun" untuk HP tamu. Aplikasi Android memindai QR yang sama dari menu Sambungkan HP; perangkat lain bisa ditautkan dengan kode 6 angka.
- **Telepon dan video call**, satu lawan satu atau **grup (sampai 16 orang)**, langsung antar perangkat lewat WebRTC (tanpa server). Setiap orang tersambung ke setiap orang lain (mesh), jadi kualitas video turun otomatis saat peserta bertambah. Ada **bagikan layar** (Mac dan Windows; HP dan Android hanya bisa melihat). Orang yang belum mengangkat masih bisa **Gabung panggilan** dari header grup. Sinyal memakai `Wire::Signal` yang sudah ada, jadi tidak ada wire message baru.
- Update sekali klik dari `https://sapaku.temuhati.site/update/latest.json`.

## Struktur

| Folder | Isi |
| --- | --- |
| `crates/core` | Inti jaringan (`chat_core`): discovery, protokol, enkripsi, transfer file, riwayat. Tanpa UI, ada tes. |
| `app/src-tauri` | Aplikasi Tauri: menghubungkan inti ke tampilan lewat command dan event. |
| `app/ui` | Tampilan (HTML/CSS/JS biasa, tanpa build step). |
| `crates/web` | Sapaku Web (`sapaku_web`): server web untuk HP, satu node chat per HP, tampilan HP di `assets/`. Ada tes. |
| `.github/workflows` | CI (tes) dan Release (installer + unggah update). |

## Menjalankan saat pengembangan

Butuh Rust (stable) dan Node.js 22. Di Linux juga butuh paket WebKitGTK ([daftar paket Tauri](https://v2.tauri.app/start/prerequisites/)).

```bash
cd app
npm install
npm run dev
```

Menjalankan dua salinan di satu komputer (untuk uji coba):

```bash
SAPAKU_DATA_DIR=/tmp/sapaku-a cargo run -p lanchat-app
SAPAKU_DATA_DIR=/tmp/sapaku-b cargo run -p lanchat-app
```

Tes: `cargo test -p chat_core -p sapaku_web`

Coba tampilan HP tanpa aplikasi desktop (dengan dua teman pura-pura yang membalas):

```bash
cargo run -p sapaku_web --example demo
# lalu buka alamat yang tercetak, misalnya di Chrome mode perangkat iPhone
```

### Cara kerja Sapaku Web

Browser tidak bisa memakai UDP atau TCP mentah, jadi HP tidak bisa ikut jaringan Sapaku sendiri. Aplikasi desktop menjalankan satu node `chat_core` untuk setiap HP (identitas, riwayat, dan file disimpan di `<data>/web/guests/<id>/`). Halaman di HP mengendalikan node itu lewat WebSocket, mengunggah file yang mau dikirim lewat `POST /api/upload/<peer>`, dan mengunduh file yang diterima lewat `GET /api/file/<id>`. Kode QR berisi kode sekali pakai; setelah masuk, HP memegang cookie rahasia. Server hanya menerima alamat jaringan lokal. HP yang menutup halaman terlihat "Pergi" setelah 1 menit dan offline setelah 10 menit.

## Android

Unduh APK terbaru di HP: **https://sapaku.temuhati.site/android** (atau dari rilis GitHub), lalu
pasang (izinkan "Instal aplikasi tidak dikenal"). Setiap rilis (versi naik di `main`) membangun APK lewat
`android.yml`, menaruhnya di rilis GitHub, dan mengunggahnya ke server sebagai `/update/Sapaku.apk`.
Untuk uji, setiap PR yang menyentuh aplikasi juga menghasilkan artifact `Sapaku-Android` di tab Actions.

- Proyek Android ada di `app/src-tauri/gen/android` (dibuat `tauri android init`, lalu disesuaikan):
  izin jaringan, *multicast lock* agar penemuan otomatis jalan di Wi-Fi, dan `SapakuPlugin.kt`
  untuk membuka/membagikan file yang diterima.
- File yang diterima disimpan di `Download/Sapaku`.
- Tampilan HP: daftar percakapan penuh layar dengan tab di bawah, chat terbuka di atasnya,
  tombol Kembali Android menutup chat.
- APK tidak ikut update otomatis; pasang APK versi baru di atas yang lama.
- Tanda tangan APK: isi secret `ANDROID_KEYSTORE_BASE64`, `ANDROID_KEYSTORE_PASSWORD`,
  `ANDROID_KEY_ALIAS`. Tanpa secret, APK memakai kunci sementara dan versi lama harus dihapus
  dulu sebelum memasang versi baru.
- Build lokal: `cd app && npx tauri android build --apk --target aarch64` (butuh Android SDK + NDK,
  `ANDROID_HOME` dan `NDK_HOME`).

## Firewall

Izinkan Sapaku saat Windows/macOS bertanya pertama kali. Yang dipakai: UDP 47700 (penemuan), TCP 47701 (chat dan file), dan TCP 47710 (Sapaku Web untuk HP). Jika port 47701 terpakai, Sapaku otomatis memakai port lain.

## Merilis versi baru (update otomatis)

Persiapan sekali saja:

1. Buat kunci tanda tangan update di komputer Anda: `cd app && npx tauri signer generate -w ~/.tauri/sapaku.key`. Simpan file kunci pribadi dan kata sandinya baik-baik: tanpa kunci ini update tidak bisa dibuat lagi.
2. Salin isi kunci publik (`~/.tauri/sapaku.key.pub`) ke `app/src-tauri/tauri.conf.json` di `plugins.updater.pubkey`, menggantikan `GANTI_DENGAN_PUBLIC_KEY_UPDATER`.
3. Siapkan server update di Coolify (server `dewabiz-2`):
   - New Resource > Application > dari repo GitHub ini, Build Pack **Dockerfile**, Base Directory `/update-server`, port `80`.
   - Domain: `https://sapaku.temuhati.site`.
   - Persistent Storage: tipe *Directory/Bind Mount*, source di host `/data/sapaku-update`, destination `/usr/share/nginx/html/update`.
   - Deploy. Cek `https://sapaku.temuhati.site/healthz` menjawab `ok`.
4. Di GitHub repo > Settings > Secrets and variables > Actions, tambahkan:
   - `TAURI_SIGNING_PRIVATE_KEY`: isi file `~/.tauri/sapaku.key`
   - `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`: kata sandinya
   - `DEPLOY_HOST`: `31.56.43.3`
   - `DEPLOY_USER` dan `DEPLOY_SSH_KEY`: user SSH di server itu dan kunci pribadi SSH-nya (sebaiknya user khusus yang hanya boleh menulis ke `/data/sapaku-update`)
   - `DEPLOY_PATH`: `/data/sapaku-update`

Setiap rilis:

1. Naikkan `version` di `app/src-tauri/tauri.conf.json` (misalnya `0.2.0`).
2. Commit dan push ke main. Tag `v0.2.0` dan rilisnya dibuat otomatis (Anda tidak perlu membuat tag).
3. GitHub Actions membuat installer Windows (`.exe`) dan macOS (`.dmg`, universal), lalu mengunggahnya ke server Coolify (`sapaku.temuhati.site/update/v0.2.0/`) dan memperbarui `latest.json`. Aplikasi yang sedang dipakai akan menampilkan tombol **Update sekarang**.

Catatan: tanpa sertifikat code signing, Windows (SmartScreen) dan macOS (Gatekeeper) menampilkan peringatan saat instalasi pertama. Di macOS, klik kanan aplikasi > Open. Update berikutnya tetap berjalan.

## Lisensi font

Plus Jakarta Sans, SIL Open Font License 1.1 (`app/ui/fonts/OFL.txt`).

## Pasang tanpa peringatan keamanan (gratis)

Installer belum ditandatangani sertifikat berbayar (Apple Developer / code signing Windows), jadi file yang diunduh lewat browser memunculkan peringatan. Pasang lewat perintah ini supaya tidak muncul:

- **macOS** (Terminal): `curl -fsSL https://sapaku.temuhati.site/update/install.sh | sh`
- **Windows** (PowerShell): `irm https://sapaku.temuhati.site/update/install.ps1 | iex`

Keduanya selalu memasang versi terbaru dari server update. Setelah terpasang, update berikutnya lewat tombol di aplikasi.
