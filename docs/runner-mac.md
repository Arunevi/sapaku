# Mac sendiri sebagai cadangan build Mac

Build Mac di rilis (`.github/workflows/release.yml`) mencoba mesin Mac GitHub dulu.
Mesin itu sering penuh. Kalau GitHub tidak memberi mesin dan membatalkan job-nya,
atau build di sana gagal, job `build-mac-sendiri` mengulang build di Mac yang
terpasang sebagai runner self-hosted dengan label bawaan `self-hosted`, `macOS`, `ARM64`.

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
   Kalau Mac mati, job-nya menunggu dan jalan sendiri begitu Mac menyala lagi
   (GitHub menunggu sampai 24 jam).

## Membangun ulang tanpa menaikkan versi

Buka Actions > Release > Run workflow di branch main. Centang "Hanya bangun ulang Mac"
kalau Windows dan Android sudah beres.
