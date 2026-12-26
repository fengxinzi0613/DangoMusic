package me.sorihiko.dango.desktop

import me.sorihiko.dango.gfx.CjkStyle
import java.awt.BasicStroke
import java.awt.Color
import java.awt.Font
import java.awt.GradientPaint
import java.awt.font.FontRenderContext
import java.awt.image.BufferedImage
import kotlin.math.ceil

/** Padded glyph textures let each letter scale around its own center. */
internal object DesktopLyricType {
    data class Letter(val image: BufferedImage, val x: Float, val y: Float, val index: Int)
    data class Layout(val width: Float, val height: Float, val letters: List<Letter>)

    private data class LineKey(val text: String, val translation: String?, val size: Int, val maxWidth: Int)
    private data class GlyphKey(val text: String, val font: Font)
    private data class Glyph(val image: BufferedImage, val centerX: Float, val centerY: Float)

    private val context = FontRenderContext(null, true, true)
    private val layouts = object : LinkedHashMap<LineKey, Layout>(24, 0.75f, true) {
        override fun removeEldestEntry(eldest: MutableMap.MutableEntry<LineKey, Layout>?) = size > 24
    }
    private val glyphs = object : LinkedHashMap<GlyphKey, Glyph>(200, 0.75f, true) {
        override fun removeEldestEntry(eldest: MutableMap.MutableEntry<GlyphKey, Glyph>?) = size > 240
    }

    fun layout(text: String, translation: String?, letters: List<String>, size: Int, maxWidth: Int): Layout {
        val key = LineKey(text, translation, size, maxWidth)
        return layouts.getOrPut(key) { build(key, letters) }
    }

    private fun build(key: LineKey, letters: List<String>): Layout {
        var font = Fonts.cjk(CjkStyle.PLAIN, key.size.toFloat(), key.text)
        var widths = letters.map { font.getStringBounds(it, context).width.toFloat() }
        var rows = wrap(letters, widths, key.maxWidth.toFloat())
        while (rows.size > 3 && font.size2D > 17f) {
            font = font.deriveFont(font.size2D * 0.87f)
            widths = letters.map { font.getStringBounds(it, context).width.toFloat() }
            rows = wrap(letters, widths, key.maxWidth.toFloat())
        }

        val size = font.size2D
        val lineHeight = size * 1.18f
        val sub = key.translation.orEmpty().trim()
        val subFont = Fonts.cjk(CjkStyle.PLAIN, (size * 0.43f).coerceAtLeast(11f), sub)
        val subRows = if (sub.isEmpty()) emptyList() else {
            val pieces = LyricEngine.letters(sub)
            val advances = pieces.map { subFont.getStringBounds(it, context).width.toFloat() }
            wrap(pieces, advances, key.maxWidth.toFloat()).take(2)
                .map { row -> row.joinToString("") { pieces[it] }.trim() }.filter { it.isNotEmpty() }
        }
        val subStep = subFont.size2D * 1.27f
        val height = lineHeight * rows.size + (if (subRows.isEmpty()) 0f else size * 0.20f + subStep * subRows.size)
        val placements = ArrayList<Letter>(letters.size + subRows.size)
        var maxWidth = 1f
        var index = 0
        for ((rowIndex, row) in rows.withIndex()) {
            val lineWidth = row.sumOf { widths[it].toDouble() }.toFloat()
            maxWidth = maxOf(lineWidth, maxWidth)
            var x = -lineWidth / 2f
            val baseline = -height / 2f + size * 0.90f + rowIndex * lineHeight
            for (i in row) {
                val value = letters[i]
                if (value.isNotBlank()) {
                    glyph(value, font)?.let { placements += Letter(it.image, x + it.centerX, baseline + it.centerY, index) }
                    index++
                }
                x += widths[i]
            }
        }
        for ((i, line) in subRows.withIndex()) {
            val lineWidth = subFont.getStringBounds(line, context).width.toFloat()
            maxWidth = maxOf(lineWidth, maxWidth)
            val y = -height / 2f + lineHeight * rows.size + size * 0.16f + (i + 1) * subStep
            glyph(line, subFont)?.let { placements += Letter(it.image, -lineWidth / 2f + it.centerX, y + it.centerY, -1) }
        }
        return Layout(maxWidth + size * 0.37f, height + size * 0.20f, placements)
    }

    private fun glyph(text: String, font: Font): Glyph? {
        val key = GlyphKey(text, font)
        glyphs[key]?.let { return it }
        val outline = font.layoutGlyphVector(context, text.toCharArray(), 0, text.length, Font.LAYOUT_LEFT_TO_RIGHT).outline
        val bounds = outline.bounds2D
        if (bounds.isEmpty) return null
        val padding = (font.size2D * 0.15f).coerceAtLeast(4f)
        val left = bounds.x.toFloat() - padding
        val top = bounds.y.toFloat() - padding
        val width = ceil(bounds.width + padding * 2).toInt()
        val height = ceil(bounds.height + padding * 2).toInt()
        val image = BufferedImage(width, height, BufferedImage.TYPE_INT_ARGB)
        val g = image.createGraphics()
        try {
            J2dCanvas.applyHints(g)
            g.translate(-left.toDouble(), -top.toDouble())
            val shadowX = font.size2D * 0.038f
            val shadowY = font.size2D * 0.071f
            g.translate(shadowX.toDouble(), shadowY.toDouble())
            for (i in 3 downTo 1) {
                g.stroke = BasicStroke((font.size2D * (i + 1) * 0.025f).coerceAtLeast(1f),
                    BasicStroke.CAP_ROUND, BasicStroke.JOIN_ROUND)
                g.color = Color(17, 15, 20, 30)
                g.draw(outline)
            }
            g.color = Color(20, 17, 21, 116)
            g.fill(outline)
            g.translate(-shadowX.toDouble(), -shadowY.toDouble())
            g.stroke = BasicStroke((font.size2D * 0.028f).coerceAtLeast(0.7f),
                BasicStroke.CAP_ROUND, BasicStroke.JOIN_ROUND)
            g.color = Color(23, 21, 24, 123)
            g.draw(outline)
            g.paint = GradientPaint(0f, bounds.minY.toFloat(), Color(255, 252, 247),
                0f, bounds.maxY.toFloat(), Color(229, 218, 210))
            g.fill(outline)
        } finally {
            g.dispose()
        }
        return Glyph(image, left + width / 2f, top + height / 2f).also { glyphs[key] = it }
    }

    private fun wrap(letters: List<String>, widths: List<Float>, maxWidth: Float): List<IntRange> {
        val rows = ArrayList<IntRange>()
        var start = 0
        while (start < letters.size) {
            var end = start
            var wordBreak = start
            var width = 0f
            while (end < letters.size && (end == start || width + widths[end] <= maxWidth)) {
                width += widths[end]
                if (letters[end].isBlank()) wordBreak = end + 1
                end++
            }
            if (end < letters.size && wordBreak > start) end = wordBreak
            rows += start until end
            start = end
        }
        return rows
    }
}
