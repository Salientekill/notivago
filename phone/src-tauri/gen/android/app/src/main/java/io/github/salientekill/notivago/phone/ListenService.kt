package io.github.salientekill.notivago.phone

import android.app.Service
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.net.ConnectivityManager
import android.net.Network
import android.os.IBinder
import org.json.JSONObject

/** Keeps the app alive so that alerts arrive with the screen closed. */
class ListenService : Service() {
  private val network = object : ConnectivityManager.NetworkCallback() {
    override fun onAvailable(network: Network) = Link.nudge()
  }

  override fun onCreate() {
    super.onCreate()
    Link.open(this)
    startForeground(Notices.WAITING, Notices.waiting(this))
    running = true
    getSystemService(ConnectivityManager::class.java).registerDefaultNetworkCallback(network)
  }

  override fun onStartCommand(intent: Intent?, flags: Int, id: Int): Int {
    startForeground(Notices.WAITING, Notices.waiting(this))
    if (intent?.action == LEAVE) Notices.dismiss(this)
    return START_STICKY
  }

  override fun onDestroy() {
    running = false
    getSystemService(ConnectivityManager::class.java).unregisterNetworkCallback(network)
    super.onDestroy()
  }

  override fun onBind(intent: Intent?): IBinder? = null

  companion object {
    const val LEAVE = "leave"
    @Volatile var running = false

    fun start(context: Context) {
      if (running || !JSONObject(Link.view()).optBoolean("paired")) return
      try {
        context.startForegroundService(Intent(context, ListenService::class.java))
      } catch (_: IllegalStateException) {} // not allowed from the background; the next opening will
    }
  }
}

/** Starts waiting again after the phone restarts or the app is updated. */
class BootReceiver : BroadcastReceiver() {
  override fun onReceive(context: Context, intent: Intent) {
    Link.open(context)
    ListenService.start(context)
  }
}
