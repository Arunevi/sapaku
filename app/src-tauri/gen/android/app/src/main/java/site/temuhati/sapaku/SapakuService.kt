package site.temuhati.sapaku

import android.app.Service
import android.content.Context
import android.content.Intent
import android.content.pm.ServiceInfo
import android.net.wifi.WifiManager
import android.os.Build
import android.os.IBinder
import androidx.core.app.NotificationCompat
import androidx.core.app.ServiceCompat

// Dipilih pengguna lewat "Jalan terus di latar belakang": menjaga proses Sapaku tetap hidup
// (dan Wi-Fi tetap aktif) supaya pesan dan panggilan dari LAN tetap masuk saat aplikasi
// ditutup. Tidak melakukan apa-apa selain itu; sambungan chat tetap dijalankan inti Rust.
class SapakuService : Service() {
  private var multicastLock: WifiManager.MulticastLock? = null
  private var wifiLock: WifiManager.WifiLock? = null

  override fun onBind(intent: Intent?): IBinder? = null

  override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
    Notif.ensureChannels(this)
    val n = NotificationCompat.Builder(this, Notif.CH_BG)
      .setSmallIcon(R.drawable.ic_stat_sapaku)
      .setContentTitle("Sapaku aktif di latar belakang")
      .setContentText("Pesan dan panggilan tetap masuk. Bisa diubah di Pengaturan Sapaku.")
      .setOngoing(true)
      .setPriority(NotificationCompat.PRIORITY_MIN)
      .setCategory(NotificationCompat.CATEGORY_SERVICE)
      .setContentIntent(Notif.openIntent(this, null))
      .build()
    try {
      val type = if (Build.VERSION.SDK_INT >= 34) ServiceInfo.FOREGROUND_SERVICE_TYPE_SPECIAL_USE else 0
      ServiceCompat.startForeground(this, Notif.BG_ID, n, type)
    } catch (e: Exception) {
      stopSelf()
      return START_NOT_STICKY
    }
    holdLocks()
    // Kalau sistem menghentikan proses, jangan hidupkan layanan sendirian tanpa aplikasinya.
    return START_NOT_STICKY
  }

  @Suppress("DEPRECATION")
  private fun holdLocks() {
    try {
      val wifi = applicationContext.getSystemService(Context.WIFI_SERVICE) as WifiManager
      if (multicastLock == null) {
        multicastLock = wifi.createMulticastLock("sapaku-latar").apply { setReferenceCounted(false); acquire() }
      }
      if (wifiLock == null) {
        wifiLock = wifi.createWifiLock(WifiManager.WIFI_MODE_FULL_HIGH_PERF, "sapaku-latar").apply { setReferenceCounted(false); acquire() }
      }
    } catch (_: Exception) {
    }
  }

  override fun onDestroy() {
    try { multicastLock?.release() } catch (_: Exception) {}
    try { wifiLock?.release() } catch (_: Exception) {}
    multicastLock = null
    wifiLock = null
    super.onDestroy()
  }
}
