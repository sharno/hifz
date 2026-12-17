package com.sharno.hifz

import androidx.test.platform.app.InstrumentationRegistry
import dev.tilawa.WordRef
import java.nio.ByteBuffer
import java.nio.ByteOrder
import kotlinx.coroutines.runBlocking
import org.junit.Assert.*
import org.junit.Test

class RecitationTest {
    @Test
    fun everyPageOpens() {
        val book = Mushaf(InstrumentationRegistry.getInstrumentation().targetContext.assets)
        val pages = (1..604).map { book.open(it) }
        assertEquals(114, book.chapters.size)
        assertEquals(77433, pages.sumOf { it.words.size })
        book.chapters.forEach { chapter ->
            val passage = pages[chapter.page - 1].selection(chapter.number).passage
            assertEquals(1, passage.fromAyah)
        }
        val missing =
            pages.mapNotNull { page ->
                val paint =
                    android.graphics.Paint().apply {
                        typeface = page.font
                        hinting = android.graphics.Paint.HINTING_OFF
                        isLinearText = true
                        textSize = 80f
                    }
                val chars =
                    page.lines.flatten().flatMap {
                        when (it) {
                            is Item.Word -> it.glyph.toList()
                            is Item.Marker -> it.glyph.toList()
                            is Item.Basmala,
                            is Item.Heading -> emptyList()
                        }
                    }
                // Paint.hasGlyph reports false for some zero-advance waqf signs.
                // They still need a visible outline above the preceding word.
                val gaps =
                    chars.filterNot { char ->
                        val glyph = char.toString()
                        val path = android.graphics.Path()
                        paint.getTextPath(glyph, 0, 1, 0f, 0f, path)
                        !path.isEmpty && (paint.hasGlyph(glyph) || paint.measureText(glyph) == 0f)
                    }
                if (gaps.isEmpty()) null
                else "${page.number} (${gaps.size} starting at ${gaps.first().code.toString(16)})"
            }
        assertTrue("Missing glyphs on pages $missing", missing.isEmpty())
    }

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
            val selection = Mushaf(instrumentation.targetContext.assets).open(440).selection(36)
            suspend fun recite(audio: List<FloatArray>): Progress {
                val session = engine.startMemorization(selection.passage, practicePolicy)
                return try {
                    val events = audio.flatMap { session.pushAudio(it) } + session.end()
                    events.fold(Progress()) { progress, event -> progress.follow(selection, event) }
                } finally {
                    session.dispose()
                }
            }
            val clean = recite(clip)
            assertTrue(clean.heard.any { it.ayah == 5 })
            assertFalse(clean.marks.values.any { it.reason == "skipped_passage" })
            val cut = recite(clip.take(98) + clip.drop(159))
            assertTrue(Mark(WordRef(36, 3, 1), "skipped_passage") in cut.marks.values)
        } finally {
            engine.dispose()
        }
    }
}
