package me.sorihiko.dango.desktop

import com.sun.jna.Native
import com.sun.jna.platform.win32.User32
import com.sun.jna.platform.win32.WinUser
import com.sun.jna.platform.win32.WinDef.HWND
import java.awt.AlphaComposite
import java.awt.Color
import java.awt.Graphics
import java.awt.Graphics2D
import java.awt.GraphicsEnvironment
import java.awt.Rectangle
import java.awt.Window
import java.awt.geom.AffineTransform
import java.awt.geom.Area
import javax.swing.JFrame
import javax.swing.JPanel
import javax.swing.Timer
import kotlin.math.cos
import kotlin.math.sin

/** Java2D fallback with the same desktop focus, line positions and playback timing. */
internal object DesktopLyrics3D {
    private var frame: JFrame? = null
    private var timer: Timer? = null
    private var listener: DesktopLyricFocus? = null

    fun start() {
        if (frame != null) return
        val panel = LyricsPanel()
        val overlay = JFrame("Dango Lyrics 3D").apply {
            isUndecorated = true
            background = Color(0, 0, 0, 0)
            type = Window.Type.UTILITY
            isAlwaysOnTop = true
            focusableWindowState = false
            contentPane = panel
            bounds = GraphicsEnvironment.getLocalGraphicsEnvironment().maximumWindowBounds
            addNotify()
        }
        frame = overlay
        val user = User32.INSTANCE
        val hwnd = HWND(Native.getWindowPointer(overlay))
        makeLyricOverlayClickThrough(hwnd)
        timer = Timer(16) {
            if (!DesktopLyricsPreference.enabled) {
                listener?.let {
                    it.close()
                    listener = null
                    LyricEngine.hide()
                    overlay.isVisible = false
                }
                return@Timer
            }
            val now = System.nanoTime()
            val focus = listener ?: DesktopLyricFocus().also { listener = it }
            focus.poll()?.let { click ->
                val area = click.workArea
                if (overlay.bounds != area) overlay.bounds = area
                LyricEngine.moveFocus((click.point.x - area.x).toFloat() / area.width,
                    (click.point.y - area.y).toFloat() / area.height, now)
            }
            LyricEngine.tick(now)
            val show = LyricEngine.pulseProgress(now) < 1f || (!DesktopDstBridge.showInGame && LyricEngine.hasVisibleLyrics)
            if (overlay.isVisible != show) overlay.isVisible = show
            if (show) {
                if (!user.IsWindowVisible(hwnd)) user.ShowWindow(hwnd, WinUser.SW_SHOWNOACTIVATE)
                panel.repaint()
            }
        }.apply { start() }
    }

    fun close() {
        timer?.stop()
        timer = null
        listener?.close()
        listener = null
        frame?.dispose()
        frame = null
    }

    private class LyricsPanel : JPanel() {
        init {
            isOpaque = false
        }

        override fun paintComponent(graphics: Graphics) {
            if (width <= 0 || height <= 0) return
            val g = graphics.create() as Graphics2D
            try {
                g.composite = AlphaComposite.Clear
                g.fillRect(0, 0, width, height)
                J2dCanvas.applyHints(g)
                if (isShowing) {
                    DesktopWindow.lyricExclusion?.let { excluded ->
                        val origin = locationOnScreen
                        val clip = Area(Rectangle(0, 0, width, height))
                        clip.subtract(Area(Rectangle(excluded).apply { translate(-origin.x, -origin.y) }))
                        g.clip(clip)
                    }
                }
                val now = System.nanoTime()
                val pulse = LyricEngine.pulseProgress(now)
                if (pulse < 1f) {
                    val focus = LyricEngine.focus
                    val size = pulseDiameter(pulse)
                    g.composite = AlphaComposite.SrcOver.derive(pulseOpacity(pulse))
                    g.drawImage(pulseImage, (focus.x * width - size / 2f).toInt(),
                        (focus.y * height - size / 2f).toInt(), size.toInt(), size.toInt(), null)
                }
                val position = LyricEngine.positionMs
                for (verse in LyricEngine.verses.sortedByDescending { it.depth }) {
                    val layout = LyricEngine.layout(verse, width, height)
                    val pose = LyricEngine.pose(verse, layout, width, height, now)
                    if (pose.alpha <= 0.008f) continue
                    val plane = AffineTransform.getTranslateInstance(pose.x.toDouble(), pose.y.toDouble())
                    plane.shear(0.15 * sin(pose.yaw), -0.34 * sin(pose.yaw))
                    plane.scale((pose.scale * cos(pose.yaw)).toDouble(), (pose.scale * cos(pose.pitch)).toDouble())
                    for (letter in layout.letters) {
                        val motion = LyricEngine.letterMotion(verse, letter.index, position) ?: continue
                        val opacity = pose.alpha * motion.alpha
                        if (opacity <= 0.008f) continue
                        val transform = AffineTransform(plane)
                        val x = letter.x + letter.image.width * motion.offsetX
                        val y = letter.y + letter.image.height * motion.offsetY
                        transform.translate(x.toDouble(), y.toDouble())
                        transform.scale(motion.scale.toDouble(), motion.scale.toDouble())
                        transform.translate(-letter.image.width * 0.5, -letter.image.height * 0.5)
                        g.composite = AlphaComposite.SrcOver.derive(opacity)
                        g.drawImage(letter.image, transform, null)
                    }
                }
            } finally {
                g.dispose()
            }
        }
    }
}
