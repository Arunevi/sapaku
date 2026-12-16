package site.temuhati.sapaku

import android.content.Context
import android.content.Intent
import android.net.wifi.WifiManager
import android.os.Bundle
import android.view.View
import androidx.activity.enableEdgeToEdge
import androidx.core.view.ViewCompat
import androidx.core.view.WindowInsetsCompat

class MainActivity : TauriActivity() {
  companion object {
    // Sedang di layar: notifikasi dilewati karena halaman sendiri memutar bunyi.
    @Volatile var foreground = false
    // Chat dari notifikasi yang diketuk, diambil halaman lewat takeOpenChat.
    @Volatile var pendingChat: String? = null
  }

  private fun readChat(i: Intent?) {
    i?.getStringExtra(Notif.EXTRA_CHAT)?.let { if (it.isNotEmpty()) pendingChat = it }
  }

  override fun onNewIntent(intent: Intent) {
    super.onNewIntent(intent)
    readChat(intent)
  }

  override fun onResume() {
    super.onResume()
    foreground = true
  }

  override fun onPause() {
    foreground = false
    super.onPause()
  }

  // Android drops multicast/broadcast packets to save battery unless an app holds this lock.
  // Sapaku finds other computers and phones through those packets, so keep it while open.
  private var multicastLock: WifiManager.MulticastLock? = null

  override fun onCreate(savedInstanceState: Bundle?) {
    enableEdgeToEdge()
    super.onCreate(savedInstanceState)
    readChat(intent)
    // Keep the page clear of the status bar, navigation bar, notch and keyboard.
    // (Android 15+ always draws apps edge to edge and no longer resizes for the keyboard.)
    val root = findViewById<View>(android.R.id.content)
    ViewCompat.setOnApplyWindowInsetsListener(root) { v, insets ->
      val b = insets.getInsets(
        WindowInsetsCompat.Type.systemBars() or WindowInsetsCompat.Type.displayCutout() or WindowInsetsCompat.Type.ime()
      )
      v.setPadding(b.left, b.top, b.right, b.bottom)
      WindowInsetsCompat.CONSUMED
    }
    try {
      val wifi = applicationContext.getSystemService(Context.WIFI_SERVICE) as WifiManager
      multicastLock = wifi.createMulticastLock("sapaku-lan").apply {
        setReferenceCounted(false)
        acquire()
      }
    } catch (_: Exception) {
      // No Wi-Fi hardware: discovery still works over other interfaces or by IP.
    }
  }

  override fun onDestroy() {
    try { multicastLock?.release() } catch (_: Exception) {}
    super.onDestroy()
  }
}
