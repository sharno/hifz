package com.sharno.hifz

import android.graphics.Canvas
import android.graphics.Paint
import android.graphics.Rect
import android.graphics.RectF
import android.graphics.Typeface
import android.os.Build
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.nativeCanvas
import androidx.compose.ui.graphics.toArgb
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.core.graphics.withSave
import kotlin.math.min

val Paper = Color(0xFFFAF8F1)
val Pine = Color(0xFF10594D)
val Ink = Color(0xFF192D29)
val Gold = Color(0xFFAE813B)
val Rust = Color(0xFFAE382B)
val Muted = Color(0xFF5E716B)

private fun Paint.bounds(text: String) = Rect().also { getTextBounds(text, 0, text.length, it) }

private fun Canvas.ornament(x: Float, y: Float, r: Float) = withSave {
    val paint = Paint(Paint.ANTI_ALIAS_FLAG)
    translate(x, y)
    paint.color = Gold.toArgb()
    repeat(2) {
        drawRect(-r, -r, r, r, paint)
        rotate(45f)
    }
    paint.color = Pine.toArgb()
    drawCircle(0f, 0f, r * .85f, paint)
    paint.color = Paper.toArgb()
    drawCircle(0f, 0f, r * .35f, paint)
}

private fun Canvas.title(text: String, font: Typeface, center: Float, y: Float, height: Float) {
    val paint =
        Paint(Paint.ANTI_ALIAS_FLAG).apply {
            typeface = font
            hinting = Paint.HINTING_OFF
            color = Pine.toArgb()
            textSize = 100f
        }
    val bounds = paint.bounds(text)
    paint.textSize *= min(height / bounds.height(), center * 1.55f / bounds.width())
    val adjusted = paint.bounds(text)
    drawText(text, center - adjusted.exactCenterX(), y - adjusted.exactCenterY(), paint)
}

private fun Canvas.heading(book: Mushaf, surah: Int, center: Float, y: Float, height: Float) {
    if (Build.VERSION.SDK_INT < 31) {
        title("سورة ${book.chapters[surah - 1].arabic}", Typeface.DEFAULT, center, y, height * .8f)
        return
    }
    // The pinned Surahs font maps 001..114 to ligatures 3..116. Android
    // treats digits alone as script-neutral and skips the Latin ligatures.
    val font = requireNotNull(book.titles)
    val id = surah + 2
    val paint =
        Paint(Paint.ANTI_ALIAS_FLAG).apply {
            textSize = 100f
            color = Pine.toArgb()
        }
    val bounds = RectF()
    font.getGlyphBounds(id, paint, bounds)
    paint.textSize *= min(height / bounds.height(), center / bounds.width())
    font.getGlyphBounds(id, paint, bounds)
    val pos = floatArrayOf(center - bounds.centerX(), y - bounds.centerY())
    drawGlyphs(intArrayOf(id), 0, pos, 0, 1, font, paint)
}

private fun lineHeight(width: Float, height: Float, page: Page): Float {
    val available = (height - width * .09f) / page.lines.size
    return min(available, width * if (page.number <= 2) .15f else .105f)
}

private fun Item.glyph() =
    when (this) {
        is Item.Word -> glyph
        is Item.Marker -> glyph
        is Item.Basmala,
        is Item.Heading -> ""
    }

@Composable
fun PageView(reader: Reader, modifier: Modifier) {
    val (page, selection) = reader.reading
    val practice = reader.progress
    val read = reader.display == Display.Read
    fun shown(word: Item.Word) = read || word.ref in practice.visible
    val text = page.words.filter(::shown).joinToString(" ") { it.text }
    val taps =
        Modifier.pointerInput(page.number, reader.busy) {
            if (!reader.busy)
                detectTapGestures { tap ->
                    val step = lineHeight(size.width.toFloat(), size.height.toFloat(), page)
                    val top = (size.height - step * page.lines.size) / 2
                    val line =
                        page.lines.getOrNull(((tap.y - top) / step).toInt())
                            ?: return@detectTapGestures
                    val surah =
                        when (val first = line.first()) {
                            is Item.Heading -> {
                                reader.open(reader.book.chapters[first.surah - 1].page, first.surah)
                                return@detectTapGestures
                            }
                            is Item.Word -> first.ref.surah
                            is Item.Marker,
                            is Item.Basmala -> return@detectTapGestures
                        }
                    if (surah != reader.reading.selection.passage.surah)
                        reader.open(page.number, surah)
                }
        }
    Canvas(modifier.then(taps).semantics { contentDescription = "Page ${page.number}. $text" }) {
        val canvas = drawContext.canvas.nativeCanvas
        val center = size.width / 2
        val edge = size.width * .018f
        val width = size.width - edge * 5
        val opening = page.number <= 2
        val step = lineHeight(size.width, size.height, page)
        val top = (size.height - step * page.lines.size) / 2
        val frame = Paint(Paint.ANTI_ALIAS_FLAG).apply { style = Paint.Style.STROKE }
        for (inset in listOf(edge, edge * 1.46f)) {
            frame.color = if (inset == edge) Pine.toArgb() else Gold.toArgb()
            frame.strokeWidth = if (inset == edge) edge * .15f else edge * .09f
            val y = top - 2.2f * edge + inset
            canvas.drawRect(inset, y, size.width - inset, size.height - y, frame)
        }
        for (x in listOf(edge * 1.23f, size.width - edge * 1.23f)) {
            canvas.ornament(x, top - edge, edge * .72f)
            canvas.ornament(x, size.height - top + edge, edge * .72f)
        }

        // Measure the original glyphs even when hidden. Hints must never move a word.
        val paint =
            Paint(Paint.ANTI_ALIAS_FLAG or Paint.SUBPIXEL_TEXT_FLAG).apply {
                typeface = page.font
                // QPC's embedded TrueType hints distort strokes on Android.
                hinting = Paint.HINTING_OFF
                isLinearText = true
                textSize = 100f
            }
        val longest =
            page.lines
                .maxOf { row -> row.sumOf { paint.measureText(it.glyph()).toDouble() } }
                .toFloat()
        paint.textSize = min(100f * width / longest, step * .76f)
        val wash = Paint(Paint.ANTI_ALIAS_FLAG)
        page.lines.forEachIndexed { index, row ->
            val y = top + (index + .5f) * step
            when (val item = row.first()) {
                is Item.Heading -> {
                    wash.color = 0xFFE1ECE4.toInt()
                    val h = step * .42f
                    canvas.drawRoundRect(edge * 2, y - h, size.width - edge * 2, y + h, h, h, wash)
                    for (x in listOf(center * .26f, center * 1.74f)) {
                        canvas.ornament(x, y, h * .36f)
                    }
                    canvas.heading(reader.book, item.surah, center, y, h * 1.65f)
                }
                is Item.Basmala ->
                    canvas.title(item.glyph, reader.book.basmala, center, y, step * .8f)
                is Item.Word,
                is Item.Marker -> {
                    val widths = row.map { paint.measureText(it.glyph()) }
                    val length = widths.sum()
                    val space =
                        if (!opening && length > width * .82f && row.size > 1) {
                            (width - length) / (row.size - 1)
                        } else 0f
                    var right = center + (length + space * (row.size - 1)) / 2
                    row.forEachIndexed { i, token ->
                        val left = right - widths[i]
                        val word = token as? Item.Word
                        val bad = word?.ref in practice.mistakes
                        val hidden = word != null && !shown(word)
                        val outside = word != null && word.ref !in selection.positions
                        if (hidden || bad) {
                            wash.color =
                                when {
                                    bad -> 0xFFFBE1D9.toInt()
                                    outside -> 0xFFEAE7DF.toInt()
                                    else -> 0xFFD8E2DB.toInt()
                                }
                            val half = step * if (bad) .43f else .13f
                            val pad = min(widths[i] * .1f, step * .055f)
                            canvas.drawRoundRect(
                                left + pad,
                                y - half,
                                right - pad,
                                y + half,
                                half / 2,
                                half / 2,
                                wash,
                            )
                        }
                        if (!hidden) {
                            paint.color =
                                when {
                                    bad -> Rust
                                    token is Item.Marker -> Gold
                                    outside -> Muted
                                    word?.ref in practice.hints -> Color(0xFF936019)
                                    word?.ref in practice.heard -> Pine
                                    else -> Ink
                                }.toArgb()
                            canvas.drawText(token.glyph(), left, y + paint.textSize * .34f, paint)
                        }
                        right = left - space
                    }
                }
            }
        }
    }
}
