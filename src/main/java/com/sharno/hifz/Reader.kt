package com.sharno.hifz

import android.app.Application
import android.util.Log
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.core.content.edit
import androidx.lifecycle.AndroidViewModel
import androidx.lifecycle.viewModelScope
import dev.tilawa.Tilawa
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.CoroutineStart
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.awaitCancellation
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

sealed interface Take {
    data object Ready : Take

    class Preparing : Take

    data class Listening(val stop: CompletableDeferred<Unit>) : Take

    data object Finishing : Take

    data object Review : Take

    data class Failed(val message: String) : Take
}

enum class Display {
    Read,
    Recall,
}

data class Reading(val page: Page, val selection: Selection)

class Reader(app: Application) : AndroidViewModel(app) {
    val book = Mushaf(app.assets)
    private val saved = app.getSharedPreferences("bookmark", 0)
    var reading by
        mutableStateOf(book.open(saved.getInt("page", 1)).reading(saved.getInt("surah", 1)))
        private set

    var progress by mutableStateOf(Progress())
        private set

    var display by mutableStateOf(Display.Read)
        private set

    var take by mutableStateOf<Take>(Take.Ready)
        private set

    val busy
        get() =
            when (take) {
                is Take.Listening,
                is Take.Preparing,
                Take.Finishing -> true
                Take.Ready,
                Take.Review,
                is Take.Failed -> false
            }

    fun open(page: Int, surah: Int? = null) {
        if (busy || page !in 1..604) return
        reading = book.open(page).reading(surah)
        saved.edit {
            putInt("page", page)
            putInt("surah", reading.selection.passage.surah)
        }
        progress = Progress()
        take = Take.Ready
    }

    fun toggle() {
        display =
            when (display) {
                Display.Read -> Display.Recall
                Display.Recall -> Display.Read
            }
    }

    fun hint(hint: Hint) {
        display = Display.Recall
        progress = progress.reveal(reading.selection, hint)
    }

    private var engine = prepare()

    private fun prepare(): CompletableDeferred<Tilawa> {
        val ready = CompletableDeferred<Tilawa>()
        viewModelScope.launch {
            try {
                val loaded = loadEngine(getApplication())
                try {
                    ready.complete(loaded)
                    awaitCancellation()
                } finally {
                    withContext(NonCancellable) { loaded.dispose() }
                }
            } catch (e: Exception) {
                ready.completeExceptionally(e)
                if (e is CancellationException) throw e
            }
        }
        return ready
    }

    fun start() {
        if (busy) return
        display = Display.Recall
        progress = Progress()
        val preparing = Take.Preparing()
        take = preparing
        if (engine.isCancelled) engine = prepare()
        val selected = reading.selection
        viewModelScope.launch {
            try {
                val loaded = engine.await()
                if (take !== preparing) return@launch
                val session = loaded.startMemorization(selected.passage, practicePolicy)
                try {
                    if (take !== preparing) return@launch
                    coroutineScope {
                        val collector =
                            launch(start = CoroutineStart.UNDISPATCHED) {
                                session.events.collect { progress = progress.follow(selected, it) }
                            }
                        val mic = session.listen()
                        val listening = Take.Listening(CompletableDeferred())
                        take = listening
                        listening.stop.await()
                        mic.stop()
                        collector.join()
                    }
                    take = Take.Review
                } finally {
                    session.dispose()
                }
            } catch (e: CancellationException) {
                throw e
            } catch (e: Exception) {
                Log.e("Hifz", "Recitation failed", e)
                take = Take.Failed("Couldn’t start recitation. Try again.")
            }
        }
    }

    fun stop() {
        when (val current = take) {
            is Take.Listening -> {
                take = Take.Finishing
                current.stop.complete(Unit)
            }
            is Take.Preparing -> take = Take.Ready
            Take.Ready,
            Take.Finishing,
            Take.Review,
            is Take.Failed -> Unit
        }
    }
}
