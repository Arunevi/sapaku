# Mac sendiri sebagai cadangan build Mac

Build Mac di rilis (`.github/workflows/release.yml`) bergantian antara mesin Mac GitHub
dan Mac yang terpasang sebagai runner self-hosted (label bawaan `self-hosted`, `macOS`,
`ARM64`). Tiap giliran punya batas tunggu sampai build mulai jalan:

1. GitHub, 30 detik
2. MacBook, 30 detik
3. GitHub, 60 detik
4. MacBook, 60 detik
5. GitHub, 5 menit
6. MacBook, 5 menit

Kalau build belum diambil mesin dalam batasnya, percobaan itu dibatalkan dan giliran
berikutnya dimulai. Kalau build sudah mulai tapi gagal, giliran berikutnya juga dimulai.
Kalau keenamnya tidak berhasil, rilis Mac dinyatakan gagal. Urutannya diatur di
`scripts/mac_build_chain.sh`, dan tiap percobaan tampil sebagai run "Build Mac" di tab Actions.

Job itu hanya jalan untuk rilis dari repo ini (push ke main, tag, atau Run workflow
manual), tidak pernah untuk pull request.

## Pasang sekali

1. Pasang Xcode Command Line Tools di Terminal: `xcode-select --install`.
   Rust dan Node dipasang sendiri oleh workflow saat build pertama.
2. Di GitHub buka repo ini, Settings > Actions > Runners > New self-hosted runner,
   pilih macOS dan ARM64, lalu jalankan perintah dari halaman itu di Terminal.
   Label tambahan tidak perlu; label bawaannya sudah cukup.
3. Supaya runner tetap hidup walau Terminal ditutup atau Mac dinyalakan ulang,
   jalankan di folder runner (mis. `~/actions-runner`):

   ```sh
   ./svc.sh install
   ./svc.sh start
   ./svc.sh status
   ```

4. Saat ada rilis, Mac harus menyala, tersambung internet, dan tidak tidur.
   Kalau Mac mati, gilirannya dilewati setelah batas tunggunya habis.

## Membangun ulang tanpa menaikkan versi

Buka Actions > Release > Run workflow di branch main. Centang "Hanya bangun ulang Mac"
kalau Windows dan Android sudah beres.
