package com.sharno.hifz

import android.app.Activity
import android.app.PendingIntent
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.content.pm.PackageInstaller
import android.os.Build
import android.util.Log
import java.io.File
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

/**
 * Hands APKs the Rust core downloaded and verified to Android's package installer.
 * Android checks the signing key matches before it replaces the app, and kills
 * this process on success; [declined] hears about every other ending.
 */
class Installer(
    private val activity: Activity,
    private val scope: CoroutineScope,
    private val declined: (Declined) -> Unit,
) {
    enum class Declined { Cancelled, Failed }

    // Session installs report back here, on the main thread.
    private val status = object : BroadcastReceiver() {
        override fun onReceive(context: Context, intent: Intent) {
            when (val code = intent.getIntExtra(PackageInstaller.EXTRA_STATUS, PackageInstaller.STATUS_FAILURE)) {
                PackageInstaller.STATUS_PENDING_USER_ACTION ->
                    confirmation(intent)?.let(activity::startActivity) ?: declined(Declined.Failed)
                PackageInstaller.STATUS_SUCCESS -> Unit
                PackageInstaller.STATUS_FAILURE_ABORTED -> declined(Declined.Cancelled)
                else -> {
                    Log.e("Hifz", "Update failed ($code): ${intent.getStringExtra(PackageInstaller.EXTRA_STATUS_MESSAGE)}")
                    declined(Declined.Failed)
                }
            }
        }
    }

    val downloads: File get() = File(activity.cacheDir, "updates")

    fun register() {
        val filter = IntentFilter(STATUS)
        if (Build.VERSION.SDK_INT >= 33) {
            activity.registerReceiver(status, filter, Context.RECEIVER_NOT_EXPORTED)
        } else {
            @Suppress("UnspecifiedRegisterReceiverFlag")
            activity.registerReceiver(status, filter)
        }
    }

    fun unregister() = activity.unregisterReceiver(status)

    fun install(apk: File) {
        scope.launch {
            try {
                withContext(Dispatchers.IO) { commit(apk) }
            } catch (e: CancellationException) {
                throw e
            } catch (e: Exception) {
                Log.e("Hifz", "Update failed", e)
                declined(Declined.Failed)
            }
        }
    }

    private fun commit(apk: File) {
        val installer = activity.packageManager.packageInstaller
        val params = PackageInstaller.SessionParams(PackageInstaller.SessionParams.MODE_FULL_INSTALL).apply {
            setAppPackageName(activity.packageName)
            setSize(apk.length())
        }
        val id = installer.createSession(params)
        try {
            installer.openSession(id).use { session ->
                apk.inputStream().use { input ->
                    session.openWrite("Hifz.apk", 0, apk.length()).use { output ->
                        input.copyTo(output)
                        session.fsync(output)
                    }
                }
                // The system adds the status to this intent, so it must stay mutable.
                val mutable = if (Build.VERSION.SDK_INT >= 31) PendingIntent.FLAG_MUTABLE else 0
                val intent = Intent(STATUS).setPackage(activity.packageName)
                val pending = PendingIntent.getBroadcast(activity, id, intent, PendingIntent.FLAG_UPDATE_CURRENT or mutable)
                session.commit(pending.intentSender)
            }
        } catch (e: Exception) {
            installer.abandonSession(id)
            throw e
        }
    }

    @Suppress("DEPRECATION")
    private fun confirmation(intent: Intent): Intent? =
        if (Build.VERSION.SDK_INT >= 33) intent.getParcelableExtra(Intent.EXTRA_INTENT, Intent::class.java)
        else intent.getParcelableExtra(Intent.EXTRA_INTENT)

    private companion object {
        const val STATUS = "com.sharno.hifz.INSTALL_STATUS"
    }
}
