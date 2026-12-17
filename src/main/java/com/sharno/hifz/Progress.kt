package com.sharno.hifz

import dev.tilawa.TilawaEvent
import dev.tilawa.WordRef

enum class Hint {
    Word,
    Line,
}

data class Mark(val word: WordRef, val reason: String)

data class Progress(
    val heard: Set<WordRef> = emptySet(),
    val hints: Set<WordRef> = emptySet(),
    val marks: Map<String, Mark> = emptyMap(),
) {
    val mistakes = marks.values.map { it.word }.toSet()
    val visible = heard + hints + mistakes

    // Resume hints just after the most recent revealed position. A jump in
    // recognition must not paint skipped words as correctly recited.
    fun next(selection: Selection) =
        (visible.mapNotNull(selection.positions::get).maxOrNull() ?: -1) + 1

    fun reveal(selection: Selection, hint: Hint): Progress {
        val rest = selection.words.drop(next(selection))
        val line = rest.firstOrNull()?.line ?: return this
        val reveal =
            when (hint) {
                Hint.Word -> rest.take(1)
                Hint.Line -> rest.takeWhile { it.line == line }
            }
        return copy(hints = hints + reveal.map { it.ref })
    }

    fun follow(selection: Selection, event: TilawaEvent): Progress =
        when (event) {
            is TilawaEvent.Position -> {
                val candidate = event.observed.firstOrNull()?.takeIf { event.state == "locked" }
                val start = candidate?.let { selection.positions[it.spanStart] }
                val end = candidate?.let { selection.positions[it.spanEnd] }
                val observed =
                    if (start != null && end != null && start <= end) {
                        selection.words.subList(start, end + 1).map { it.ref }
                    } else listOfNotNull(candidate?.word?.takeIf { it in selection.positions })
                copy(heard = (heard + observed) - event.withdrawn.toSet())
            }
            is TilawaEvent.Checker -> {
                val show = event.state == "confirmed" || (event.state == "suspected" && event.due)
                val updated =
                    if (show && event.location in selection.positions) {
                        marks + (event.id to Mark(event.location, event.errorClass))
                    } else marks - event.id
                copy(marks = updated)
            }
            is TilawaEvent.Capabilities,
            is TilawaEvent.Other -> this
        }
}
