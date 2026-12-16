package site.temuhati.sapaku

import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import android.media.AudioAttributes
import android.media.RingtoneManager
import android.net.Uri
import android.os.Build
import androidx.core.app.NotificationCompat
import androidx.core.app.NotificationManagerCompat

// Notifikasi Sapaku di Android. Rust memanggil show() untuk tiap pesan, file, atau panggilan
// masuk; saat aplikasi sedang di layar, notifikasi dilewati (bunyi diputar oleh halaman).
object Notif {
  const val CH_MSG = "sapaku_pesan"
  const val CH_MSG_SILENT = "sapaku_pesan_senyap"
  const val CH_CALL = "sapaku_panggilan"
  const val CH_BG = "sapaku_latar"
  const val BG_ID = 7001
  const val EXTRA_CHAT = "sapaku_chat"
  private const val ACCENT = 0xFF4F46E5.toInt()
  private val lines = HashMap<String, MutableList<String>>()

  fun prefs(c: Context) = c.getSharedPreferences("sapaku", Context.MODE_PRIVATE)

  fun soundUri(c: Context): Uri = Uri.parse("android.resource://${c.packageName}/${R.raw.sapaku_pesan}")

  fun ensureChannels(c: Context) {
    if (Build.VERSION.SDK_INT < 26) return
    val nm = c.getSystemService(NotificationManager::class.java) ?: return
    val note = AudioAttributes.Builder()
      .setUsage(AudioAttributes.USAGE_NOTIFICATION_COMMUNICATION_INSTANT)
      .setContentType(AudioAttributes.CONTENT_TYPE_SONIFICATION)
      .build()
    val ring = AudioAttributes.Builder()
      .setUsage(AudioAttributes.USAGE_NOTIFICATION_RINGTONE)
      .setContentType(AudioAttributes.CONTENT_TYPE_SONIFICATION)
      .build()
    val msg = NotificationChannel(CH_MSG, "Pesan", NotificationManager.IMPORTANCE_HIGH).apply {
      description = "Pesan dan file baru, dengan bunyi Sapaku"
      setSound(soundUri(c), note)
      enableVibration(true)
    }
    val silent = NotificationChannel(CH_MSG_SILENT, "Pesan tanpa bunyi", NotificationManager.IMPORTANCE_DEFAULT).apply {
      description = "Dipakai saat bunyi pesan dimatikan di Pengaturan Sapaku"
      setSound(null, null)
      enableVibration(false)
    }
    val call = NotificationChannel(CH_CALL, "Panggilan masuk", NotificationManager.IMPORTANCE_HIGH).apply {
      description = "Telpon dan video call dari kontak"
      setSound(RingtoneManager.getDefaultUri(RingtoneManager.TYPE_RINGTONE), ring)
      enableVibration(true)
    }
    val bg = NotificationChannel(CH_BG, "Sapaku aktif di latar belakang", NotificationManager.IMPORTANCE_MIN).apply {
      description = "Tampil selama Sapaku dibiarkan berjalan di latar belakang"
      setSound(null, null)
      setShowBadge(false)
    }
    nm.createNotificationChannels(listOf(msg, silent, call, bg))
  }

  fun openIntent(c: Context, key: String?): PendingIntent {
    val i = Intent(c, MainActivity::class.java).apply {
      flags = Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_SINGLE_TOP
      // tiap chat punya action sendiri supaya PendingIntent tidak saling menimpa
      action = "site.temuhati.sapaku.OPEN." + (key ?: "")
      if (key != null) putExtra(EXTRA_CHAT, key)
    }
    return PendingIntent.getActivity(c, (key ?: "").hashCode(), i, PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE)
  }

  private fun idFor(key: String) = 1000 + (key.hashCode() and 0xffff)

  fun show(c: Context, key: String, title: String, body: String, call: Boolean) {
    if (MainActivity.foreground) return
    val nmc = NotificationManagerCompat.from(c)
    if (!nmc.areNotificationsEnabled()) return
    ensureChannels(c)
    val sound = prefs(c).getBoolean("sound", true)
    val ch = if (call) CH_CALL else if (sound) CH_MSG else CH_MSG_SILENT
    val tag = if (call) "call:$key" else key
    val b = NotificationCompat.Builder(c, ch)
      .setSmallIcon(R.drawable.ic_stat_sapaku)
      .setColor(ACCENT)
      .setContentTitle(title)
      .setContentText(body)
      .setAutoCancel(true)
      .setContentIntent(openIntent(c, key))
      .setCategory(if (call) NotificationCompat.CATEGORY_CALL else NotificationCompat.CATEGORY_MESSAGE)
      .setPriority(NotificationCompat.PRIORITY_HIGH)
      .setWhen(System.currentTimeMillis())
      .setShowWhen(true)
    if (call) {
      b.setTimeoutAfter(60_000)
    } else {
      // beberapa pesan dari chat yang sama digabung dalam satu notifikasi
      val l = synchronized(lines) {
        val l = lines.getOrPut(key) { mutableListOf() }
        l.add(body)
        while (l.size > 6) l.removeAt(0)
        l.toList()
      }
      if (l.size > 1) {
        val st = NotificationCompat.InboxStyle().setSummaryText("${l.size} pesan baru")
        l.forEach { st.addLine(it) }
        b.setStyle(st).setNumber(l.size)
      } else {
        b.setStyle(NotificationCompat.BigTextStyle().bigText(body))
      }
    }
    if (Build.VERSION.SDK_INT < 26) {
      if (call) b.setSound(RingtoneManager.getDefaultUri(RingtoneManager.TYPE_RINGTONE))
      else if (sound) b.setSound(soundUri(c))
    }
    try {
      nmc.notify(idFor(tag), b.build())
    } catch (_: SecurityException) {
      // izin notifikasi dicabut
    }
  }

  fun clear(c: Context, key: String) {
    synchronized(lines) { lines.remove(key) }
    val nmc = NotificationManagerCompat.from(c)
    nmc.cancel(idFor(key))
    nmc.cancel(idFor("call:$key"))
  }

  fun clearCall(c: Context, key: String) {
    NotificationManagerCompat.from(c).cancel(idFor("call:$key"))
  }
}
