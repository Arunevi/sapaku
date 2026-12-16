package site.temuhati.sapaku

// Jembatan antara layanan perekam layar dan halaman (web view): layar ditangkap sebagai
// gambar JPEG kecil beberapa kali per detik dan dikirim ke halaman, yang menyusunnya jadi
// video untuk panggilan. (Web view Android tidak punya getDisplayMedia.)
object ScreenShare {
  // Satu bingkai (JPEG, base64) siap dikirim ke halaman.
  @Volatile var sink: ((String) -> Unit)? = null
  // Berbagi layar berhenti (dari notifikasi, sistem, atau tombol Berhenti).
  @Volatile var onEnd: (() -> Unit)? = null
}
