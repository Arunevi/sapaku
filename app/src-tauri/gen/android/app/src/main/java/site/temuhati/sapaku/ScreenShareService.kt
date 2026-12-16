package site.temuhati.sapaku

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.Context
import android.content.Intent
import android.content.pm.ServiceInfo
import android.graphics.Bitmap
import android.graphics.PixelFormat
import android.hardware.display.DisplayManager
import android.hardware.display.VirtualDisplay
import android.media.ImageReader
import android.media.projection.MediaProjection
import android.media.projection.MediaProjectionManager
import android.os.Build
import android.os.Handler
import android.os.HandlerThread
import android.os.IBinder
import android.util.Base64
import androidx.core.app.NotificationCompat
import androidx.core.app.ServiceCompat
import java.io.ByteArrayOutputStream
import kotlin.math.max
import kotlin.math.min
import kotlin.math.roundToInt

// Layanan latar depan (wajib sejak Android 10/14 untuk merekam layar). Berjalan hanya selama
// pengguna berbagi layar di panggilan, dan notifikasinya punya tombol Berhenti.
class ScreenShareService : Service() {
  companion object {
    const val ACTION_STOP = "site.temuhati.sapaku.STOP_SCREEN"
    const val EXTRA_CODE = "code"
    const val EXTRA_DATA = "data"
    private const val CH = "sapaku_layar"
    private const val ID = 7002
    private const val LONG_SIDE = 1280f // sisi terpanjang gambar yang dikirim
    private const val EVERY_MS = 120L // sekitar 8 bingkai per detik
  }

  private var projection: MediaProjection? = null
  private var display: VirtualDisplay? = null
  private var reader: ImageReader? = null
  private var thread: HandlerThread? = null
  private var last = 0L
  private var ended = false

  override fun onBind(intent: Intent?): IBinder? = null

  override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
    if (intent == null || intent.action == ACTION_STOP) {
      stopSelf()
      return START_NOT_STICKY
    }
    val code = intent.getIntExtra(EXTRA_CODE, 0)
    @Suppress("DEPRECATION")
    val data: Intent? = intent.getParcelableExtra(EXTRA_DATA)
    if (data == null) {
      stopSelf()
      return START_NOT_STICKY
    }
    try {
      val type = if (Build.VERSION.SDK_INT >= 29) ServiceInfo.FOREGROUND_SERVICE_TYPE_MEDIA_PROJECTION else 0
      ServiceCompat.startForeground(this, ID, notification(), type)
      val mpm = getSystemService(Context.MEDIA_PROJECTION_SERVICE) as MediaProjectionManager
      val p = mpm.getMediaProjection(code, data) ?: throw IllegalStateException("izin layar tidak berlaku")
      projection = p
      // Android 14+: wajib didaftarkan sebelum membuat layar virtual.
      p.registerCallback(object : MediaProjection.Callback() {
        override fun onStop() { finishSharing() }
      }, Handler(mainLooper))
      capture(p)
    } catch (e: Exception) {
      finishSharing()
      return START_NOT_STICKY
    }
    return START_NOT_STICKY
  }

  private fun capture(p: MediaProjection) {
    val m = resources.displayMetrics
    val scale = min(1f, LONG_SIDE / max(m.widthPixels, m.heightPixels))
    val w = max(2, (m.widthPixels * scale).roundToInt() and 1.inv())
    val h = max(2, (m.heightPixels * scale).roundToInt() and 1.inv())
    val t = HandlerThread("sapaku-layar").also { it.start() }
    thread = t
    val handler = Handler(t.looper)
    val r = ImageReader.newInstance(w, h, PixelFormat.RGBA_8888, 2)
    reader = r
    r.setOnImageAvailableListener({ ir ->
      val img = try { ir.acquireLatestImage() } catch (_: Exception) { null } ?: return@setOnImageAvailableListener
      try {
        val now = System.currentTimeMillis()
        val sink = ScreenShare.sink
        if (sink == null || now - last < EVERY_MS) return@setOnImageAvailableListener
        last = now
        val plane = img.planes[0]
        val rowPad = plane.rowStride - plane.pixelStride * w
        val full = Bitmap.createBitmap(w + rowPad / plane.pixelStride, h, Bitmap.Config.ARGB_8888)
        full.copyPixelsFromBuffer(plane.buffer)
        val bmp = if (full.width != w) Bitmap.createBitmap(full, 0, 0, w, h) else full
        val out = ByteArrayOutputStream(64 * 1024)
        bmp.compress(Bitmap.CompressFormat.JPEG, 55, out)
        if (bmp !== full) bmp.recycle()
        full.recycle()
        sink(Base64.encodeToString(out.toByteArray(), Base64.NO_WRAP))
      } catch (_: Exception) {
      } finally {
        img.close()
      }
    }, handler)
    display = p.createVirtualDisplay("sapaku-layar", w, h, m.densityDpi, DisplayManager.VIRTUAL_DISPLAY_FLAG_AUTO_MIRROR, r.surface, null, handler)
  }

  private fun notification(): Notification {
    val nm = getSystemService(Context.NOTIFICATION_SERVICE) as NotificationManager
    if (Build.VERSION.SDK_INT >= 26 && nm.getNotificationChannel(CH) == null) {
      nm.createNotificationChannel(NotificationChannel(CH, "Berbagi layar", NotificationManager.IMPORTANCE_LOW))
    }
    val stop = PendingIntent.getService(
      this, 0, Intent(this, ScreenShareService::class.java).setAction(ACTION_STOP),
      PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE
    )
    return NotificationCompat.Builder(this, CH)
      .setSmallIcon(R.drawable.ic_stat_sapaku)
      .setContentTitle("Sapaku sedang membagikan layar")
      .setContentText("Layar kamu terlihat oleh peserta panggilan.")
      .setOngoing(true)
      .setCategory(NotificationCompat.CATEGORY_SERVICE)
      .setContentIntent(Notif.openIntent(this, null))
      .addAction(0, "Berhenti", stop)
      .build()
  }

  private fun finishSharing() {
    if (ended) return
    ended = true
    release()
    ScreenShare.onEnd?.invoke()
    stopSelf()
  }

  private fun release() {
    try { reader?.setOnImageAvailableListener(null, null) } catch (_: Exception) {}
    try { display?.release() } catch (_: Exception) {}
    try { reader?.close() } catch (_: Exception) {}
    try { projection?.stop() } catch (_: Exception) {}
    try { thread?.quitSafely() } catch (_: Exception) {}
    display = null; reader = null; projection = null; thread = null
  }

  override fun onDestroy() {
    if (!ended) { ended = true; release(); ScreenShare.onEnd?.invoke() }
    super.onDestroy()
  }
}
