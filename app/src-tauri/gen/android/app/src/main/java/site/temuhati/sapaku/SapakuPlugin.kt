package site.temuhati.sapaku

import android.app.Activity
import android.content.ActivityNotFoundException
import android.content.Intent
import android.graphics.Color
import android.net.Uri
import android.os.Build
import android.webkit.MimeTypeMap
import androidx.core.content.FileProvider
import androidx.core.view.WindowInsetsControllerCompat
import app.tauri.annotation.Command
import app.tauri.annotation.InvokeArg
import app.tauri.annotation.TauriPlugin
import app.tauri.plugin.Invoke
import app.tauri.plugin.JSObject
import app.tauri.plugin.Plugin
import java.io.File
import java.net.HttpURLConnection
import java.net.URL
import org.json.JSONObject

// latest.json (tanpa cache) berisi versi rilis terbaru; APK tiap versi ada di
// /update/v<versi>/Sapaku-<versi>-android.apk.
private const val UPDATE_BASE = "https://sapaku.temuhati.site/update"
private fun apkUrl(v: String) = "$UPDATE_BASE/v$v/Sapaku-$v-android.apk"

@InvokeArg
class UpdateArgs {
  lateinit var version: String
}

@InvokeArg
class OpenFileArgs {
  lateinit var path: String
  var share: Boolean = false
}

@InvokeArg
class ThemeArgs {
  var dark: Boolean = false
}

@TauriPlugin
class SapakuPlugin(private val activity: Activity) : Plugin(activity) {
  @Command
  fun deviceName(invoke: Invoke) {
    val maker = Build.MANUFACTURER ?: ""
    val model = Build.MODEL ?: ""
    val name = if (model.lowercase().startsWith(maker.lowercase())) model else "$maker $model"
    val ret = JSObject()
    ret.put("name", name.trim().replaceFirstChar { it.uppercase() })
    invoke.resolve(ret)
  }

  // Match the system bar area and its icons to the app's light/dark theme.
  @Command
  fun setTheme(invoke: Invoke) {
    val args = invoke.parseArgs(ThemeArgs::class.java)
    activity.runOnUiThread {
      val w = activity.window
      w.decorView.setBackgroundColor(Color.parseColor(if (args.dark) "#0C0E11" else "#F4F5F7"))
      val c = WindowInsetsControllerCompat(w, w.decorView)
      c.isAppearanceLightStatusBars = !args.dark
      c.isAppearanceLightNavigationBars = !args.dark
    }
    invoke.resolve()
  }

  // Open (or share) a received file with another app through a content:// link.
  @Command
  fun openFile(invoke: Invoke) {
    try {
      val args = invoke.parseArgs(OpenFileArgs::class.java)
      val file = File(args.path)
      val uri = FileProvider.getUriForFile(activity, activity.packageName + ".fileprovider", file)
      val ext = file.extension.lowercase()
      val mime = MimeTypeMap.getSingleton().getMimeTypeFromExtension(ext) ?: "*/*"
      val intent = if (args.share) {
        Intent(Intent.ACTION_SEND).apply {
          type = mime
          putExtra(Intent.EXTRA_STREAM, uri)
        }
      } else {
        Intent(Intent.ACTION_VIEW).apply { setDataAndType(uri, mime) }
      }
      intent.addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
      val chooser = Intent.createChooser(intent, if (args.share) "Bagikan ${file.name}" else "Buka ${file.name}")
      activity.startActivity(chooser)
      invoke.resolve()
    } catch (e: ActivityNotFoundException) {
      invoke.reject("Tidak ada aplikasi untuk membuka file ini")
    } catch (e: Exception) {
      invoke.reject(e.message ?: "Gagal membuka file")
    }
  }

  // Newest released version whose APK is already on the server (off the main thread).
  // Desktop files can be published before the APK, so the APK itself is checked too.
  @Command
  fun latestVersion(invoke: Invoke) {
    Thread {
      try {
        val c = URL("$UPDATE_BASE/latest.json?t=${System.currentTimeMillis()}").openConnection() as HttpURLConnection
        c.connectTimeout = 8000
        c.readTimeout = 8000
        c.useCaches = false
        val ret = JSObject()
        try {
          if (c.responseCode != 200) throw Exception("server menjawab ${c.responseCode}")
          val body = c.inputStream.bufferedReader().use { it.readText() }
          val v = JSONObject(body).optString("version", "").trim().removePrefix("v")
          if (v.isNotEmpty() && v.all { it.isDigit() || it == '.' }) {
            val h = URL(apkUrl(v)).openConnection() as HttpURLConnection
            h.requestMethod = "HEAD"
            h.connectTimeout = 8000
            h.readTimeout = 8000
            h.useCaches = false
            try {
              if (h.responseCode == 200) ret.put("version", v)
            } finally {
              h.disconnect()
            }
          }
        } finally {
          c.disconnect()
        }
        invoke.resolve(ret)
      } catch (e: Exception) {
        invoke.reject(e.message ?: "Tidak bisa menghubungi server update")
      }
    }.start()
  }

  // Open the APK download in the browser; Android then offers to install it over this version.
  @Command
  fun openUpdatePage(invoke: Invoke) {
    try {
      val args = invoke.parseArgs(UpdateArgs::class.java)
      if (!args.version.all { it.isDigit() || it == '.' }) throw IllegalArgumentException("versi tidak dikenal")
      val intent = Intent(Intent.ACTION_VIEW, Uri.parse(apkUrl(args.version)))
      intent.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
      activity.startActivity(intent)
      invoke.resolve()
    } catch (e: ActivityNotFoundException) {
      invoke.reject("Tidak ada browser untuk mengunduh update")
    } catch (e: Exception) {
      invoke.reject(e.message ?: "Gagal membuka unduhan update")
    }
  }
}
