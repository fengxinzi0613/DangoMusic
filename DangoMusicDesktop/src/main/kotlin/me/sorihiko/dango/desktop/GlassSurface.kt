package me.sorihiko.dango.desktop

import me.sorihiko.dango.ui.GlassStyle
import java.awt.BasicStroke
import java.awt.Color
import java.awt.Graphics2D
import java.awt.LinearGradientPaint
import java.awt.geom.RoundRectangle2D
import kotlin.math.roundToInt

internal fun paintGlassSurface(g: Graphics2D, shape: RoundRectangle2D.Float, style: GlassStyle, scale: Float) {
    val tint = style.tint.toAwt()
    val highlight = style.highlight.coerceIn(0f, 1.5f)
    val haze = (1f - style.maxLuma) * style.frost * 0.095f
    g.color = Color(5, 11, 22, (255 * haze.coerceIn(0f, 1f)).roundToInt())
    g.fill(shape)

    // The body stays translucent. The pale cap and cooler base read as curved glass.
    g.paint = LinearGradientPaint(
        shape.x, shape.y, shape.x + shape.width * 0.2f, shape.y + shape.height,
        floatArrayOf(0f, 0.24f, 1f),
        arrayOf(
            tint.shifted(28, 40, 53, tint.alpha + (22 * highlight).roundToInt()),
            tint,
            tint.shifted(-4, -7, -10, tint.alpha + 7),
        ),
    )
    g.fill(shape)

    val rim = scale.coerceAtLeast(1f)
    val bevel = (style.bevel * scale * 0.2f).coerceIn(rim, rim * 5f)
    val inset = rim / 2f + bevel * 0.85f
    if (shape.width > 2 * inset && shape.height > 2 * inset) {
        val inner = inset(shape, inset)
        g.stroke = BasicStroke(bevel)
        g.paint = rimLight(shape, highlight * 0.28f)
        g.draw(inner)
    }

    if (shape.width > rim && shape.height > rim) {
        g.stroke = BasicStroke(rim)
        g.paint = rimLight(shape, highlight)
        g.draw(inset(shape, rim / 2f))
    }
}

private fun rimLight(shape: RoundRectangle2D.Float, strength: Float): LinearGradientPaint =
    LinearGradientPaint(
        shape.x, shape.y, shape.x + shape.width, shape.y + shape.height,
        floatArrayOf(0f, 0.25f, 0.62f, 0.88f, 1f),
        arrayOf(
            Color(244, 252, 255, (198 * strength).roundToInt().coerceAtMost(255)),
            Color(186, 219, 255, (57 * strength).roundToInt()),
            Color(141, 178, 244, (27 * strength).roundToInt()),
            Color(178, 203, 254, (110 * strength).roundToInt()),
            Color(221, 235, 255, (180 * strength).roundToInt().coerceAtMost(255)),
        ),
    )

private fun inset(shape: RoundRectangle2D.Float, amount: Float): RoundRectangle2D.Float =
    RoundRectangle2D.Float(
        shape.x + amount, shape.y + amount,
        shape.width - amount * 2f, shape.height - amount * 2f,
        (shape.arcwidth - amount * 2f).coerceAtLeast(0f),
        (shape.archeight - amount * 2f).coerceAtLeast(0f),
    )

private fun Color.shifted(r: Int, g: Int, b: Int, a: Int): Color =
    Color((red + r).coerceIn(0, 255), (green + g).coerceIn(0, 255), (blue + b).coerceIn(0, 255), a.coerceIn(0, 255))

internal fun Graphics2D.drawGlassText(text: String, x: Float, y: Float, ink: Color) {
    color = Color(3, 7, 15, (ink.alpha * 0.8f).roundToInt())
    drawString(text, x, y + 1f)
    color = ink
    drawString(text, x, y)
}

