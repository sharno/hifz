package com.sharno.hifz

import androidx.test.platform.app.InstrumentationRegistry
import dev.tilawa.Passage
import dev.tilawa.TilawaEvent
import dev.tilawa.WordRef
import java.nio.ByteBuffer
import java.nio.ByteOrder
import kotlinx.coroutines.runBlocking
import org.junit.Assert.*
import org.junit.Test

class RecitationTest {
    @Test
    fun offlineRecitation() = runBlocking {
        val instrumentation = InstrumentationRegistry.getInstrumentation()
        val engine = loadEngine(instrumentation.targetContext)
        try {
            // SDK 2.5.1 silently falls back when the verifier fails to load.
            // Its public Kotlin model info only exposes the listener.
            fun field(owner: Any, name: String) =
                requireNotNull(
                    owner.javaClass.getDeclaredField(name).apply { isAccessible = true }.get(owner)
                )
            val models = field(field(engine, "engine"), "models")
            assertTrue(
                "Expected both listener and v5 verifier",
                models is Map<*, *> && models.size == 2,
            )

            val wav = instrumentation.context.assets.open("yasin.wav").use { it.readBytes() }
            // Pinned mono PCM16 fixture, 78-byte RIFF header, 100 ms per chunk.
            val samples =
                ByteBuffer.wrap(wav, 78, wav.size - 78)
                    .order(ByteOrder.LITTLE_ENDIAN)
                    .asShortBuffer()
            val clip =
                List((samples.remaining() + 1599) / 1600) {
                    FloatArray(minOf(1600, samples.remaining())) { samples.get() / 32768f }
                }
            suspend fun recite(audio: List<FloatArray>, passage: Passage = Passage(36, 1, 12)): List<TilawaEvent> {
                val session = engine.startMemorization(passage, practicePolicy)
                return try {
                    audio.flatMap { session.pushAudio(it) } + session.end()
                } finally {
                    session.dispose()
                }
            }
            val clean = recite(clip)
            assertTrue(
                clean.filterIsInstance<TilawaEvent.Position>().any {
                    it.state == "locked" && it.observed.firstOrNull()?.word?.ayah == 5
                }
            )
            assertFalse(
                clean.filterIsInstance<TilawaEvent.Checker>().any {
                    it.state == "confirmed" && it.errorClass == "skipped_passage"
                }
            )
            // The reader must be able to report a different surah even in
            // memorization mode, where the selected passage gets priority.
            val elsewhere = recite(clip, Passage(1, 1, 7))
            assertTrue(
                elsewhere.filterIsInstance<TilawaEvent.Position>().any {
                    it.state == "locked" && it.observed.firstOrNull()?.word?.surah == 36
                }
            )
            val cut = recite(clip.take(98) + clip.drop(159))
            assertTrue(
                cut.filterIsInstance<TilawaEvent.Checker>().any {
                    it.location == WordRef(36, 3, 1) &&
                        it.errorClass == "skipped_passage" &&
                        (it.state == "confirmed" || (it.state == "suspected" && it.due))
                }
            )
        } finally {
            engine.dispose()
        }
    }
}
