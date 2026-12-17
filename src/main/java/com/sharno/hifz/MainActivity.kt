package com.sharno.hifz

import android.Manifest
import android.content.pm.PackageManager
import android.os.Bundle
import android.util.Log
import dev.rune.RuneActivity
import dev.tilawa.Passage
import dev.tilawa.Tilawa
import kotlinx.coroutines.*

class MainActivity : RuneActivity() {
    private val scope = CoroutineScope(Dispatchers.Main + SupervisorJob())
    private val bookmark by lazy { getSharedPreferences("bookmark", MODE_PRIVATE) }
    private var permission: CompletableDeferred<Boolean>? = null
    private var recording: CompletableDeferred<Unit>? = null
    private var engine: Tilawa? = null

    private external fun attach(page: Int, surah: Int, ayah: Int)
    private external fun deliver(json: String)
    private external fun detach()

    override fun onCreate(savedInstanceState: Bundle?) {
        System.loadLibrary("hifz")
        attach(bookmark.getInt("page", 1), bookmark.getInt("surah", 1), bookmark.getInt("ayah", 1))
        super.onCreate(savedInstanceState)
    }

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
                val events = launch(start = CoroutineStart.UNDISPATCHED) {
                    session.events.collect { deliver(it.json) }
                }
                val mic = session.listen()
                deliver("""{"type":"listening"}""")
                stop.await()
                mic.stop()
                events.join()
            }
        } finally {
            session.dispose()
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
