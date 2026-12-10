package com.ytdl.desktop

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.Context
import android.content.Intent
import android.content.pm.ServiceInfo
import android.os.Build
import android.os.IBinder
import android.util.Log
import androidx.core.app.NotificationCompat

/**
 * Keeps downloads running while YTDL is in the background. yt-dlp itself runs
 * in the plugin's thread pool; this foreground service only tells Android the
 * app is doing user-visible work (so the process isn't killed) and shows one
 * notification with the overall progress. It stops when the last download ends.
 */
class DownloadService : Service() {
  override fun onBind(intent: Intent?): IBinder? = null

  override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
    val active = intent?.getIntExtra(EXTRA_ACTIVE, 0) ?: 0
    if (active <= 0) {
      stopForegroundCompat()
      stopSelf()
      return START_NOT_STICKY
    }
    val notification = build(this, active, intent?.getIntExtra(EXTRA_PERCENT, -1) ?: -1)
    try {
      if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
        startForeground(NOTIFICATION_ID, notification, ServiceInfo.FOREGROUND_SERVICE_TYPE_DATA_SYNC)
      } else {
        startForeground(NOTIFICATION_ID, notification)
      }
    } catch (e: Exception) {
      // Android 12+ refuses to start a foreground service from the background
      // in some states; the download still runs, just without protection.
      Log.w("YTDL-Service", "startForeground refused", e)
      stopSelf()
    }
    return START_NOT_STICKY
  }

  private fun stopForegroundCompat() {
    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.N) {
      stopForeground(STOP_FOREGROUND_REMOVE)
    } else {
      @Suppress("DEPRECATION")
      stopForeground(true)
    }
  }

  companion object {
    private const val CHANNEL_ID = "downloads"
    private const val NOTIFICATION_ID = 4711
    private const val EXTRA_ACTIVE = "active"
    private const val EXTRA_PERCENT = "percent"

    /** Show/refresh the notification for `active` downloads, or stop at 0. */
    fun update(context: Context, active: Int, percent: Int) {
      val intent = Intent(context, DownloadService::class.java)
        .putExtra(EXTRA_ACTIVE, active)
        .putExtra(EXTRA_PERCENT, percent)
      try {
        if (active > 0 && Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
          context.startForegroundService(intent)
        } else {
          context.startService(intent)
        }
      } catch (e: Exception) {
        Log.w("YTDL-Service", "could not update download service", e)
      }
    }

    private fun build(context: Context, active: Int, percent: Int): Notification {
      val manager = context.getSystemService(Context.NOTIFICATION_SERVICE) as NotificationManager
      if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O && manager.getNotificationChannel(CHANNEL_ID) == null) {
        manager.createNotificationChannel(
          NotificationChannel(
            CHANNEL_ID,
            context.getString(R.string.downloads_channel),
            NotificationManager.IMPORTANCE_LOW,
          ),
        )
      }
      val open = PendingIntent.getActivity(
        context,
        0,
        Intent(context, MainActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_SINGLE_TOP),
        PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
      )
      val title = context.resources.getQuantityString(R.plurals.downloads_active, active, active)
      return NotificationCompat.Builder(context, CHANNEL_ID)
        .setSmallIcon(android.R.drawable.stat_sys_download)
        .setContentTitle(title)
        .setContentText(if (percent >= 0) "$percent%" else null)
        .setProgress(100, percent.coerceAtLeast(0), percent < 0)
        .setOngoing(true)
        .setOnlyAlertOnce(true)
        .setSilent(true)
        .setContentIntent(open)
        .setCategory(NotificationCompat.CATEGORY_PROGRESS)
        .build()
    }
  }
}
