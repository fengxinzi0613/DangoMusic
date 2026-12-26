package me.sorihiko.dango.desktop

import me.sorihiko.dango.gfx.CjkStyle
import me.sorihiko.dango.ui.GlassStyle
import me.sorihiko.dango.utils.Color as UiColor
import java.awt.BasicStroke
import java.awt.Color
import java.awt.Dimension
import java.awt.Graphics
import java.awt.Graphics2D
import java.awt.Point
import java.awt.event.MouseAdapter
import java.awt.event.MouseEvent
import java.awt.geom.Line2D
import java.awt.geom.Rectangle2D
import java.awt.geom.RoundRectangle2D
import javax.swing.JFrame
import javax.swing.JPanel
import javax.swing.Timer

/** Frameless window controls, painted with the same glass as the player. */
class GlassTitleBar(private val frame: JFrame) : JPanel() {

    private enum class Control { MINIMIZE, MAXIMIZE, CLOSE }

    private val margin = 24
    private val buttonWidth = 37
    private val controlsX: Int get() = width - margin - buttonWidth * Control.entries.size - 5
    private var hovered: Control? = null
    private var pressOnScreen: Point? = null
    private var pressLoc: Point? = null
    private val titleFont = Fonts.inter("Inter-SemiBold-cut.ttf").deriveFont(13f)

    init {
        isOpaque = false
        preferredSize = Dimension(0, 43)
        Timer(450) { repaint() }.start()
        val mouse = object : MouseAdapter() {
            override fun mousePressed(e: MouseEvent) {
                if (e.button != MouseEvent.BUTTON1 || controlAt(e.x) != null) return
                pressOnScreen = e.locationOnScreen
                pressLoc = frame.location
            }

            override fun mouseReleased(e: MouseEvent) {
                pressOnScreen = null
                pressLoc = null
            }

            override fun mouseClicked(e: MouseEvent) {
                if (e.button != MouseEvent.BUTTON1) return
                when (controlAt(e.x)) {
                    Control.MINIMIZE -> DesktopWindow.minimize()
                    Control.MAXIMIZE -> if (e.clickCount == 1) toggleMax()
                    Control.CLOSE -> DesktopWindow.hideToTray()
                    null -> if (e.clickCount == 2) toggleMax()
                }
            }

            override fun mouseDragged(e: MouseEvent) {
                val p0 = pressOnScreen ?: return
                val l0 = pressLoc ?: return
                frame.setLocation(
                    l0.x + e.xOnScreen - p0.x,
                    l0.y + e.yOnScreen - p0.y,
                )
            }

            override fun mouseMoved(e: MouseEvent) = updateHover(controlAt(e.x))

            override fun mouseExited(e: MouseEvent) = updateHover(null)
        }
        addMouseListener(mouse)
        addMouseMotionListener(mouse)
    }

    private fun controlAt(x: Int): Control? =
        if (x >= controlsX) Control.entries.getOrNull((x - controlsX) / buttonWidth) else null

    private fun updateHover(control: Control?) {
        if (hovered == control) return
        hovered = control
        repaint()
    }

    private fun toggleMax() {
        frame.extendedState =
            if (frame.extendedState and JFrame.MAXIMIZED_BOTH == JFrame.MAXIMIZED_BOTH) JFrame.NORMAL
            else JFrame.MAXIMIZED_BOTH
    }

    override fun paintComponent(g: Graphics) {
        val plateWidth = width - 2f * margin
        val plateHeight = height - 10f
        if (plateWidth <= 0f || plateHeight <= 0f) return
        val glass = g.create() as Graphics2D
        try {
            J2dCanvas.applyHints(glass)
            val top = 9f
            val midY = top + plateHeight / 2f
            paintGlassSurface(
                glass, RoundRectangle2D.Float(margin.toFloat(), top, plateWidth, plateHeight, 24f, 24f),
                TITLE_GLASS, 1f,
            )

            glass.font = titleFont
            glass.drawGlassText("Dango Music", margin + 14f, midY + 4f, Color(245, 249, 255))
            val dst = DesktopDstBridge.status
            val statusX = margin + 116f
            glass.color = when (dst) {
                DesktopDstBridge.Status.CONNECTED -> Color(106, 224, 183)
                DesktopDstBridge.Status.WAITING -> Color(158, 183, 206)
                else -> Color(249, 177, 111)
            }
            glass.fill(java.awt.geom.Ellipse2D.Float(statusX, midY - 2.5f, 5f, 5f))
            glass.font = Fonts.cjk(CjkStyle.PLAIN, 12f, dst.label)
            glass.drawGlassText(dst.label, statusX + 10f, midY + 4f, Color(218, 234, 244))
            glass.stroke = BasicStroke(1.35f, BasicStroke.CAP_ROUND, BasicStroke.JOIN_ROUND)
            for (control in Control.entries) {
                val cx = controlsX + (control.ordinal + 0.5f) * buttonWidth
                if (hovered == control) {
                    glass.color = if (control == Control.CLOSE) Color(244, 97, 125, 152) else Color(236, 245, 255, 46)
                    glass.fill(RoundRectangle2D.Float(cx - 15f, midY - 12f, 30f, 24f, 16f, 16f))
                }
                glass.color = Color(244, 249, 255, 230)
                when (control) {
                    Control.MINIMIZE -> glass.draw(Line2D.Float(cx - 4f, midY, cx + 4f, midY))
                    Control.MAXIMIZE -> glass.draw(Rectangle2D.Float(cx - 4f, midY - 4f, 8f, 8f))
                    Control.CLOSE -> {
                        glass.draw(Line2D.Float(cx - 4f, midY - 4f, cx + 4f, midY + 4f))
                        glass.draw(Line2D.Float(cx + 4f, midY - 4f, cx - 4f, midY + 4f))
                    }
                }
            }
        } finally {
            glass.dispose()
        }
    }

    private companion object {
        val TITLE_GLASS = GlassStyle(
            tint = UiColor(0.04f, 0.075f, 0.13f, 0.49f),
            bevel = 10f,
            highlight = 0.85f,
        )
    }
}

