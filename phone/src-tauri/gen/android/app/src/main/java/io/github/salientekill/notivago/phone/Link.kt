package io.github.salientekill.notivago.phone

import android.annotation.SuppressLint
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.net.Uri
import android.os.Build
import android.provider.Settings
import androidx.annotation.Keep

/** The Rust side: it talks to the laptop and remembers what it said. */
@Keep
@SuppressLint("StaticFieldLeak") // the application context lives as long as we do
object Link {
  init { System.loadLibrary("notivago_phone_lib") }

  private lateinit var context: Context

  @JvmStatic private external fun start(folder: String, name: String)
  @JvmStatic external fun nudge()
  @JvmStatic external fun view(): String
  @JvmStatic external fun opened(what: String)

  @Synchronized
  fun open(from: Context) {
    if (::context.isInitialized) return
    context = from.applicationContext
    val brand = Build.MANUFACTURER.replaceFirstChar { it.uppercase() }
    val name = if (Build.MODEL.startsWith(brand, true)) Build.MODEL else "$brand ${Build.MODEL}"
    start(context.filesDir.path, name)
  }

  /** Called from Rust, on any thread. */
  @Keep @JvmStatic
  fun tell(news: String) = Notices.show(context, news)

  /** Called from Rust when the screen asks for a system setting. */
  @Keep @JvmStatic
  fun settings(which: String) {
    val app = Uri.parse("package:${context.packageName}")
    val autostart = Intent().setComponent(ComponentName("com.miui.securitycenter", "com.miui.permcenter.autostart.AutoStartManagementActivity"))
    val wanted = if (which == "autostart") autostart else Intent(Settings.ACTION_REQUEST_IGNORE_BATTERY_OPTIMIZATIONS, app)
    for (intent in listOf(wanted, Intent(Settings.ACTION_APPLICATION_DETAILS_SETTINGS, app))) {
      try {
        context.startActivity(intent.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
        return
      } catch (_: Exception) {} // not every maker has the first one
    }
  }
}
