package com.sharno.hifz

import android.Manifest
import android.content.pm.PackageManager
import android.media.AudioFormat
import android.media.AudioRecord
import android.media.MediaRecorder
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.util.Log
import android.view.WindowManager
import dev.rune.RuneActivity
import dev.tilawa.Passage
import dev.tilawa.SessionPolicy
import dev.tilawa.Tilawa
import dev.tilawa.TilawaEvent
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
    private val installer = Installer(this, scope) { why -> declined(why == Installer.Declined.Cancelled) }
    private val handler = Handler(Looper.getMainLooper())
    private val sleep = Runnable { window.clearFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON) }

    private external fun attach(page: Int, surah: Int, ayah: Int)
    private external fun deliver(json: String)
    private external fun detach()
    private external fun declined(cancelled: Boolean)

    override fun onCreate(savedInstanceState: Bundle?) {
        System.loadLibrary("hifz")
        attach(bookmark.getInt("page", 1), bookmark.getInt("surah", 1), bookmark.getInt("ayah", 1))
        super.onCreate(savedInstanceState)
        installer.register()
        stayAwake()
    }

    /** Keeps the screen on through a take, and for five minutes after it or the last touch. */
    private fun stayAwake() {
        window.addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
        handler.removeCallbacks(sleep)
        if (recording == null) handler.postDelayed(sleep, 5 * 60_000L)
    }

    override fun onUserInteraction() {
        super.onUserInteraction()
        stayAwake()
    }

    // Called by the Rune UI on Android's main thread. The Rust core downloads
    // and verifies the APK in this folder before it asks to install it.
    fun updates(): String = installer.downloads.path

    fun install(path: String) = installer.install(File(path))

    fun readAsset(path: String): ByteArray = assets.open(path).use { it.readBytes() }

    fun save(page: Int, surah: Int, ayah: Int) {
        bookmark.edit().putInt("page", page).putInt("surah", surah).putInt("ayah", ayah).apply()
    }

    fun begin(surah: Int, first: Int, last: Int, checks: String) {
        val policy = practicePolicy(Checks.valueOf(checks))
        val stop = CompletableDeferred<Unit>()
        recording = stop
        stayAwake()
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
                if (!stop.isCompleted) listen(loaded, Passage(surah, first, last), policy, stop)
                deliver("""{"type":"finished"}""")
            } catch (e: CancellationException) {
                throw e
            } catch (e: Exception) {
                Log.e("Hifz", "Recitation failed", e)
                deliver("""{"type":"failed"}""")
            } finally {
                recording = null
                stayAwake()
            }
        }
    }

    private suspend fun listen(loaded: Tilawa, passage: Passage, policy: SessionPolicy, stop: Deferred<Unit>) {
        val session = loaded.startMemorization(passage, policy)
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
                    session.pushAudio(samples).forEach(::report)
                }
                session.end().forEach(::report)
            }
        } finally {
            session.dispose()
        }
    }

    // Logged so a take on a phone can be diagnosed with `adb logcat -s Tilawa`.
    private fun report(event: TilawaEvent) {
        Log.d("Tilawa", event.json)
        deliver(event.json)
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
        handler.removeCallbacks(sleep)
        scope.cancel()
        installer.unregister()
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
}
