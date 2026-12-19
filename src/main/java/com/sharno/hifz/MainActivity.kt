package com.sharno.hifz

import android.Manifest
import android.app.PendingIntent
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.content.pm.PackageInstaller
import android.content.pm.PackageManager
import android.media.AudioFormat
import android.media.AudioRecord
import android.media.MediaRecorder
import android.os.Build
import android.os.Bundle
import android.util.Log
import dev.rune.RuneActivity
import dev.tilawa.Passage
import dev.tilawa.Tilawa
import kotlinx.coroutines.*
import kotlinx.coroutines.channels.Channel
import java.io.File
import kotlin.math.sqrt

class MainActivity : RuneActivity() {
    private val scope = CoroutineScope(Dispatchers.Main + SupervisorJob())
    private val bookmark by lazy { getSharedPreferences("bookmark", MODE_PRIVATE) }
    private var permission: CompletableDeferred<Boolean>? = null
    private var recording: CompletableDeferred<Unit>? = null
    private var engine: Tilawa? = null

    private external fun attach(page: Int, surah: Int, ayah: Int)
    private external fun deliver(json: String)
    private external fun detach()
    private external fun declined(cancelled: Boolean)

    // Session installs report back here, on the main thread.
    private val installStatus = object : BroadcastReceiver() {
        override fun onReceive(context: Context, intent: Intent) {
            when (val status = intent.getIntExtra(PackageInstaller.EXTRA_STATUS, PackageInstaller.STATUS_FAILURE)) {
                PackageInstaller.STATUS_PENDING_USER_ACTION ->
                    confirmation(intent)?.let(::startActivity) ?: declined(false)
                PackageInstaller.STATUS_SUCCESS -> Unit
                PackageInstaller.STATUS_FAILURE_ABORTED -> declined(true)
                else -> {
                    Log.e("Hifz", "Update failed ($status): ${intent.getStringExtra(PackageInstaller.EXTRA_STATUS_MESSAGE)}")
                    declined(false)
                }
            }
        }
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        System.loadLibrary("hifz")
        attach(bookmark.getInt("page", 1), bookmark.getInt("surah", 1), bookmark.getInt("ayah", 1))
        super.onCreate(savedInstanceState)
        val filter = IntentFilter(INSTALL_STATUS)
        if (Build.VERSION.SDK_INT >= 33) {
            registerReceiver(installStatus, filter, RECEIVER_NOT_EXPORTED)
        } else {
            @Suppress("UnspecifiedRegisterReceiverFlag")
            registerReceiver(installStatus, filter)
        }
    }

    // Called by the Rune UI: the Rust core downloads and verifies the APK here.
    fun updates(): String = File(cacheDir, "updates").path

    fun install(path: String) {
        scope.launch {
            try {
                withContext(Dispatchers.IO) { commit(File(path)) }
            } catch (e: CancellationException) {
                throw e
            } catch (e: Exception) {
                Log.e("Hifz", "Update failed", e)
                declined(false)
            }
        }
    }

    // Android checks the APK's signing key matches before it replaces the app.
    private fun commit(apk: File) {
        val installer = packageManager.packageInstaller
        val params = PackageInstaller.SessionParams(PackageInstaller.SessionParams.MODE_FULL_INSTALL).apply {
            setAppPackageName(packageName)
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
                val status = Intent(INSTALL_STATUS).setPackage(packageName)
                val pending = PendingIntent.getBroadcast(this, id, status, PendingIntent.FLAG_UPDATE_CURRENT or mutable)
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

    // Called by the Rune UI on Android's main thread.
    fun readAsset(path: String): ByteArray = assets.open(path).use { it.readBytes() }

    fun save(page: Int, surah: Int, ayah: Int) {
        bookmark.edit().putInt("page", page).putInt("surah", surah).putInt("ayah", ayah).apply()
    }

    fun begin(surah: Int, first: Int, last: Int) {
        val stop = CompletableDeferred<Unit>()
        recording = stop
        scope.launch {
            try {
                if (!requestMic()) {
                    deliver("""{"type":"denied"}""")
                    return@launch
                }
                val loaded = engine ?: run {
                    deliver("""{"type":"loading"}""")
                    loadEngine(applicationContext).also {
                        engine = it
                        deliver("""{"type":"starting"}""")
                    }
                }
                if (!stop.isCompleted) listen(loaded, Passage(surah, first, last), stop)
                deliver("""{"type":"finished"}""")
            } catch (e: CancellationException) {
                throw e
            } catch (e: Exception) {
                Log.e("Hifz", "Recitation failed", e)
                deliver("""{"type":"failed"}""")
            } finally {
                recording = null
            }
        }
    }

    private suspend fun listen(loaded: Tilawa, passage: Passage, stop: Deferred<Unit>) {
        val session = loaded.startMemorization(passage, practicePolicy)
        try {
            if (stop.isCompleted) return
            coroutineScope {
                // Keep capture independent of inference. Stop closes the channel
                // after the current read, so the last word still reaches Tilawa.
                val blocks = Channel<FloatArray>(40)
                launch(Dispatchers.IO) {
                    try {
                        capture(stop, blocks)
                    } finally {
                        blocks.close()
                    }
                }
                for (samples in blocks) {
                    session.pushAudio(samples).forEach { deliver(it.json) }
                }
                session.end().forEach { deliver(it.json) }
            }
        } finally {
            session.dispose()
        }
    }

    private suspend fun capture(stop: Deferred<Unit>, blocks: Channel<FloatArray>) {
        if (checkSelfPermission(Manifest.permission.RECORD_AUDIO) != PackageManager.PERMISSION_GRANTED) {
            throw SecurityException("Microphone permission revoked")
        }
        val rate = 16_000
        val mono = AudioFormat.CHANNEL_IN_MONO
        val format = AudioFormat.ENCODING_PCM_16BIT
        val bytes = maxOf(rate, AudioRecord.getMinBufferSize(rate, mono, format))
        val input = AudioRecord(MediaRecorder.AudioSource.VOICE_RECOGNITION, rate, mono, format, bytes)
        try {
            check(input.state == AudioRecord.STATE_INITIALIZED)
            if (stop.isCompleted) return
            input.startRecording()
            check(input.recordingState == AudioRecord.RECORDSTATE_RECORDING)
            withContext(Dispatchers.Main) { deliver("""{"type":"listening"}""") }
            val pcm = ShortArray(rate / 10)
            while (currentCoroutineContext().isActive && !stop.isCompleted) {
                val count = input.read(pcm, 0, pcm.size)
                check(count > 0) { "Microphone read failed ($count)" }
                val samples = FloatArray(count) { pcm[it] / 32768f }
                val rms = sqrt(samples.sumOf { it.toDouble() * it } / count)
                withContext(Dispatchers.Main) { deliver("""{"type":"level","rms":$rms}""") }
                check(blocks.trySend(samples).isSuccess) { "Audio queue full" }
            }
        } finally {
            input.release()
        }
    }

    fun finishTake() {
        recording?.complete(Unit)
    }

    override fun onStop() {
        finishTake()
        super.onStop()
    }

    override fun onDestroy() {
        scope.cancel()
        unregisterReceiver(installStatus)
        detach()
        engine?.let { loaded -> CoroutineScope(Dispatchers.IO).launch { loaded.dispose() } }
        super.onDestroy()
    }

    private suspend fun requestMic(): Boolean {
        if (checkSelfPermission(Manifest.permission.RECORD_AUDIO) == PackageManager.PERMISSION_GRANTED)
            return true
        val answer = CompletableDeferred<Boolean>()
        permission = answer
        requestPermissions(arrayOf(Manifest.permission.RECORD_AUDIO), 1)
        return answer.await()
    }

    override fun onRequestPermissionsResult(code: Int, permissions: Array<out String>, grants: IntArray) {
        super.onRequestPermissionsResult(code, permissions, grants)
        if (code == 1) permission?.complete(grants.firstOrNull() == PackageManager.PERMISSION_GRANTED)
    }

    private companion object {
        const val INSTALL_STATUS = "com.sharno.hifz.INSTALL_STATUS"
    }
}
