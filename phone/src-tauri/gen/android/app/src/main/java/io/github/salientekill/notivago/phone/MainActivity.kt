package io.github.salientekill.notivago.phone

import android.content.Intent
import android.os.Build
import android.os.Bundle
import androidx.activity.enableEdgeToEdge

class MainActivity : TauriActivity() {
  override fun onCreate(savedInstanceState: Bundle?) {
    Link.open(this)
    enableEdgeToEdge()
    super.onCreate(savedInstanceState)
    if (savedInstanceState == null) take(intent)
    if (Build.VERSION.SDK_INT >= 33) requestPermissions(arrayOf("android.permission.POST_NOTIFICATIONS"), 1)
  }

  override fun onNewIntent(intent: Intent) {
    super.onNewIntent(intent)
    take(intent)
  }

  override fun onResume() {
    super.onResume()
    ListenService.start(this)
  }

  private fun take(intent: Intent?) {
    intent?.getStringExtra("open")?.let { Link.opened(it) }
  }
}
