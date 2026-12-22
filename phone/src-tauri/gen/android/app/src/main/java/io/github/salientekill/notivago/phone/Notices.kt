package io.github.salientekill.notivago.phone

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import android.text.format.DateFormat
import org.json.JSONObject
import java.util.Date
import kotlin.math.roundToInt

/** Turns what the laptop says into notifications. */
object Notices {
  const val WAITING = 1
  private const val ALERT = 2

  fun show(context: Context, news: String) {
    val told = JSONObject(news)
    val manager = context.getSystemService(NotificationManager::class.java)
    when (told.getString("tell")) {
      "alert" -> manager.notify(ALERT, alert(context, told.getJSONObject("event")))
      "unpaired" -> {
        manager.cancel(ALERT)
        context.stopService(Intent(context, ListenService::class.java))
        return
      }
    }
    if (ListenService.running) manager.notify(WAITING, waiting(context)) else ListenService.start(context)
  }

  private fun channel(context: Context, id: String, name: Int, importance: Int): Notification.Builder {
    val channel = NotificationChannel(id, context.getString(name), importance)
    context.getSystemService(NotificationManager::class.java).createNotificationChannel(channel)
    return Notification.Builder(context, id).setSmallIcon(R.drawable.ic_owl).setColor(0xff0b6e8c.toInt())
  }

  private fun open(context: Context, code: Int, what: String): PendingIntent {
    val intent = Intent(context, MainActivity::class.java).setAction(what).putExtra("open", what).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
    return PendingIntent.getActivity(context, code, intent, PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE)
  }

  /** "CPU 52 °C · 100%", or nothing before the first news. */
  private fun numbers(context: Context, state: JSONObject?): String {
    val metrics = state?.optJSONObject("metrics") ?: return ""
    fun number(name: String) = if (metrics.isNull(name)) null else metrics.getDouble(name).roundToInt()
    return listOfNotNull(
      number("zone_c")?.let { "CPU $it °C" },
      number("gpu_c")?.let { "GPU $it °C" },
      number("battery_percent")?.let { context.getString(if (metrics.optBoolean("on_ac")) R.string.battery_ac else R.string.battery, it) },
    ).joinToString(" · ")
  }

  /** The discreet one that Android requires while we wait. */
  fun waiting(context: Context): Notification {
    val view = JSONObject(Link.view())
    val title = when {
      !view.optBoolean("connected") -> R.string.reconnecting
      view.optBoolean("working") -> R.string.working
      else -> R.string.resting
    }
    val at = view.optLong("state_at")
    val time = if (at > 0) DateFormat.getTimeFormat(context).format(Date(at)) else null
    return channel(context, "waiting", R.string.channel_waiting, NotificationManager.IMPORTANCE_MIN)
      .setContentTitle(context.getString(title))
      .setContentText(listOfNotNull(numbers(context, view.optJSONObject("state")).ifEmpty { null }, time).joinToString(" · "))
      .setContentIntent(open(context, 0, "home"))
      .setOngoing(true).setShowWhen(false).build()
  }

  private fun alert(context: Context, event: JSONObject): Notification {
    val state = JSONObject(Link.view()).optJSONObject("state")
    val busy = state?.optJSONArray("top")?.optJSONObject(0)
    val (title, text) = when (event.getString("kind")) {
      "hot" -> R.string.hot to listOfNotNull(numbers(context, state), busy?.let { context.getString(R.string.busiest, it.getString("name"), it.getDouble("cpu").roundToInt()) }).joinToString("\n")
      "on_battery" -> R.string.on_battery to numbers(context, state)
      "low_battery" -> R.string.low_battery to numbers(context, state)
      "stopping" -> R.string.stopping to context.getString(when (event.optString("reason")) {
        "StoppedOverheat" -> R.string.because_heat
        "StoppedLowBattery" -> R.string.because_battery
        else -> R.string.because_time
      })
      else -> R.string.lost to context.getString(R.string.lost_text)
    }
    val builder = channel(context, "alerts", R.string.channel_alerts, NotificationManager.IMPORTANCE_HIGH)
      .setContentTitle(context.getString(title)).setContentText(text)
      .setStyle(Notification.BigTextStyle().bigText(text))
      .setWhen(event.getLong("at")).setShowWhen(true).setAutoCancel(true)
      .setContentIntent(open(context, 1, "home"))
    // Both open the app, which asks for confirmation first.
    if (title == R.string.hot && busy != null && !busy.optBoolean("protected")) {
      val what = "end:${busy.getLong("pid")}:${busy.getLong("start_time")}"
      builder.addAction(Notification.Action.Builder(null, context.getString(R.string.end, busy.getString("name")), open(context, 2, what)).build())
    }
    if (title != R.string.stopping && title != R.string.lost) {
      builder.addAction(Notification.Action.Builder(null, context.getString(R.string.suspend), open(context, 3, "suspend")).build())
      val leave = Intent(context, ListenService::class.java).setAction(ListenService.LEAVE)
      builder.addAction(Notification.Action.Builder(null, context.getString(R.string.leave), PendingIntent.getForegroundService(context, 4, leave, PendingIntent.FLAG_IMMUTABLE)).build())
    }
    return builder.build()
  }

  fun dismiss(context: Context) = context.getSystemService(NotificationManager::class.java).cancel(ALERT)
}
