package com.sharno.hifz

import dev.tilawa.Passage
import dev.tilawa.TilawaEvent
import dev.tilawa.WordRef
import org.junit.Assert.*
import org.junit.Test

class ProgressTest {
    private val words = (1..6).map { WordRef(2, 2, it) }
    private val selection =
        Selection(
            Passage(2, 2, 2),
            words.mapIndexed { index, word -> Item.Word("", word, "", index / 3) },
        )

    private fun position(state: String, withdrawn: List<WordRef> = emptyList()) =
        TilawaEvent.Position(
            0,
            "ref-v3",
            state,
            null,
            listOf(TilawaEvent.Candidate(words[2], words[1], words[2], 1.0, 0.0, 0.0, null)),
            null,
            null,
            false,
            withdrawn,
            emptyList(),
            "",
        )

    private fun checker(state: String, due: Boolean = false) =
        TilawaEvent.Checker("1", 0, state, "wrong_word", words[1], null, null, 1.0, null, due, "")

    @Test
    fun hintsAdvanceOnlyWithinSelectedLine() {
        val one = Progress().reveal(selection, Hint.Word)
        assertEquals(setOf(words.first()), one.visible)
        val line = one.reveal(selection, Hint.Line)
        assertEquals(words.take(3).toSet(), line.hints)
        val all = line.reveal(selection, Hint.Line)
        assertEquals(words.toSet(), all.visible)
        assertEquals(all, all.reveal(selection, Hint.Word))
        assertEquals(all, all.reveal(selection, Hint.Line))
        assertTrue(all.heard.isEmpty())
    }

    @Test
    fun onlyLockedSpansCountAndWithdrawnWordsCanBeHidden() {
        for (state in listOf("acquiring", "ambiguous", "lost")) {
            assertEquals(Progress(), Progress().follow(selection, position(state)))
        }
        val heard = Progress().follow(selection, position("locked"))
        assertEquals(words.slice(1..2).toSet(), heard.heard)
        assertEquals(setOf(words[3]), heard.reveal(selection, Hint.Word).hints)
        val revised = heard.follow(selection, position("lost", listOf(words[2])))
        assertEquals(setOf(words[1]), revised.visible)
    }

    @Test
    fun selfCorrectionRemovesOnlyItsOwnMark() {
        val pending = Progress().follow(selection, checker("suspected"))
        assertTrue(pending.visible.isEmpty())
        val due = pending.follow(selection, checker("suspected", true))
        assertEquals(setOf(words[1]), due.mistakes)
        val confirmed = due.follow(selection, checker("confirmed"))
        assertEquals(1, confirmed.marks.size)
        val two =
            confirmed.follow(selection, checker("confirmed").copy(id = "2", errorClass = "shadda"))
        val resolved = two.follow(selection, checker("resolved"))
        assertEquals(setOf("2"), resolved.marks.keys)
        assertEquals(Progress(), resolved.follow(selection, checker("uncertain").copy(id = "2")))
    }

    @Test
    fun foreignWordsDoNotAdvanceHints() {
        val outside = checker("confirmed").copy(location = WordRef(2, 3, 1))
        assertEquals(Progress(), Progress().follow(selection, outside))
    }
}
