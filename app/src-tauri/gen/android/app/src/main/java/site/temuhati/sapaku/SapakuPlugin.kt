package site.temuhati.sapaku

import android.app.Activity
import android.content.ActivityNotFoundException
import android.content.Intent
import android.graphics.Color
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
}
