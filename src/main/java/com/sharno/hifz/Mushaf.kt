package com.sharno.hifz

import android.content.res.AssetManager
import android.graphics.Typeface
import android.graphics.fonts.Font
import android.os.Build
import dev.tilawa.Passage
import dev.tilawa.WordRef

data class Chapter(val number: Int, val page: Int, val arabic: String, val name: String)

sealed interface Item {
    data class Heading(val surah: Int) : Item

    data class Basmala(val glyph: String) : Item

    data class Marker(val glyph: String) : Item

    data class Word(val glyph: String, val ref: WordRef, val text: String, val line: Int) : Item
}

data class Page(val number: Int, val lines: List<List<Item>>, val font: Typeface) {
    val words = lines.flatten().filterIsInstance<Item.Word>()
    private val selections =
        words
            .groupBy { it.ref.surah }
            .mapValues { (surah, group) ->
                Selection(Passage(surah, group.first().ref.ayah, group.last().ref.ayah), group)
            }

    fun selection(surah: Int) = selections.getValue(surah)

    fun reading(surah: Int?) = Reading(this, selections[surah] ?: selections.values.first())
}

data class Selection(val passage: Passage, val words: List<Item.Word>) {
    val positions = words.mapIndexed { i, word -> word.ref to i }.toMap()
}

class Mushaf(private val assets: AssetManager) {
    private fun read(file: String) = assets.open(file).bufferedReader().use { it.readLines() }

    val chapters =
        read("chapters.tsv").zip(read("names.txt")) { row, name ->
            val (number, page, arabic) = row.split('\t')
            Chapter(number.toInt(), page.toInt(), arabic, name)
        }
    val basmala: Typeface = Typeface.createFromAsset(assets, "basmala.ttf")
    val titles by lazy {
        if (Build.VERSION.SDK_INT >= 31) Font.Builder(assets, "titles.ttf").build() else null
    }

    fun open(number: Int): Page {
        val lines =
            read("pages/$number.tsv")
                .map { it.split('\t') }
                .groupBy { it.first().toInt() }
                .map { (line, rows) ->
                    rows.map { fields ->
                        val glyph = fields[2]
                        when (fields[1]) {
                            "H" -> Item.Heading(glyph.toInt())
                            "B" -> Item.Basmala(glyph)
                            "M" -> Item.Marker(glyph)
                            "W" ->
                                Item.Word(
                                    glyph,
                                    WordRef(
                                        fields[3].toInt(),
                                        fields[4].toInt(),
                                        fields[5].toInt(),
                                    ),
                                    fields[6],
                                    line,
                                )
                            else -> error("Invalid page $number, line $line")
                        }
                    }
                }
        return Page(number, lines, Typeface.createFromAsset(assets, "pages/$number.ttf"))
    }
}
