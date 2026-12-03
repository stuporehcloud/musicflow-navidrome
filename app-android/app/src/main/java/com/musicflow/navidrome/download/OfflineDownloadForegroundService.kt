package com.musicflow.navidrome.download

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.Service
import android.content.Context
import android.content.Intent
import android.content.pm.ServiceInfo
import android.os.Build
import android.os.IBinder
import androidx.core.app.NotificationCompat
import com.musicflow.navidrome.MusicFlowApp
import com.musicflow.navidrome.R
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.delay
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import uniffi.navi_core.DownloadStatus

/**
 * Android Foreground Service (`dataSync`) that keeps `navi-core`'s download worker alive
 * while offline downloads are actively running, updating a system progress notification
 * and stopping immediately as soon as the queue completes or pauses (zero idle battery drain).
 */
class OfflineDownloadForegroundService : Service() {

    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.IO)
    private var monitorJob: Job? = null

    companion object {
        private const val CHANNEL_ID = "musicflow_offline_downloads"
        private const val NOTIFICATION_ID = 4201

        fun start(context: Context) {
            val intent = Intent(context, OfflineDownloadForegroundService::class.java)
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
                context.startForegroundService(intent)
            } else {
                context.startService(intent)
            }
        }
    }

    override fun onCreate() {
        super.onCreate()
        ensureChannel()
        val initial = buildNotification("Preparazione download offline...", 0, 100, true)
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
            startForeground(NOTIFICATION_ID, initial, ServiceInfo.FOREGROUND_SERVICE_TYPE_DATA_SYNC)
        } else {
            startForeground(NOTIFICATION_ID, initial)
        }

        monitorJob = scope.launch {
            val core = (application as MusicFlowApp).core
            val nm = getSystemService(Context.NOTIFICATION_SERVICE) as NotificationManager

            while (isActive) {
                val items = runCatching { core.listDownloads() }.getOrDefault(emptyList())
                val active = items.filter {
                    it.status == DownloadStatus.DOWNLOADING || it.status == DownloadStatus.QUEUED
                }
                if (active.isEmpty()) {
                    break
                }
                val current = active.firstOrNull { it.status == DownloadStatus.DOWNLOADING } ?: active.first()
                val pct = if (current.totalBytes > 0uL) {
                    ((current.bytesDownloaded.toDouble() / current.totalBytes.toDouble()) * 100.0)
                        .toInt()
                        .coerceIn(0, 100)
                } else {
                    0
                }
                val notif = buildNotification(
                    "${current.track.title} (${active.size} rimanenti)",
                    pct,
                    100,
                    current.totalBytes == 0uL
                )
                nm.notify(NOTIFICATION_ID, notif)
                delay(750)
            }
            stopForeground(STOP_FOREGROUND_REMOVE)
            stopSelf()
        }
    }

    private fun ensureChannel() {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
            val nm = getSystemService(Context.NOTIFICATION_SERVICE) as NotificationManager
            val ch = NotificationChannel(
                CHANNEL_ID,
                "Download Offline MusicFlow",
                NotificationManager.IMPORTANCE_LOW
            )
            nm.createNotificationChannel(ch)
        }
    }

    private fun buildNotification(
        text: String,
        progress: Int,
        max: Int,
        indeterminate: Boolean
    ): Notification {
        return NotificationCompat.Builder(this, CHANNEL_ID)
            .setSmallIcon(R.drawable.ic_launcher)
            .setContentTitle("MusicFlow • Download Offline")
            .setContentText(text)
            .setOnlyAlertOnce(true)
            .setOngoing(true)
            .setProgress(max, progress, indeterminate)
            .build()
    }

    override fun onBind(intent: Intent?): IBinder? = null

    override fun onDestroy() {
        monitorJob?.cancel()
        scope.cancel()
        super.onDestroy()
    }
}
