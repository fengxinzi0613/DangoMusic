package me.sorihiko.dango.desktop

import com.sun.jna.platform.win32.Advapi32Util
import com.sun.jna.platform.win32.User32
import com.sun.jna.platform.win32.WinDef.HWND
import com.sun.jna.platform.win32.WinDef.RECT
import com.sun.jna.platform.win32.WinReg
import com.sun.jna.platform.win32.WinUser
import me.sorihiko.dango.gfx.CjkStyle
import me.sorihiko.dango.music.CoverCache
import me.sorihiko.dango.music.MusicPlayer
import java.awt.AlphaComposite
import java.awt.BorderLayout
import java.awt.Color
import java.awt.Dimension
import java.awt.Graphics
import java.awt.Graphics2D
import java.awt.GraphicsDevice.WindowTranslucency.PERPIXEL_TRANSLUCENT
import java.awt.GridLayout
import java.awt.Image
import java.awt.Rectangle
import java.awt.Window
import java.awt.event.MouseAdapter
import java.awt.event.MouseEvent
import java.awt.geom.Path2D
import java.awt.geom.RoundRectangle2D
import javax.swing.BorderFactory
import javax.swing.JButton
import javax.swing.JLabel
import javax.swing.JPanel
import javax.swing.JWindow
import javax.swing.SwingUtilities
import javax.swing.Timer

/** A non-activating player anchored to the free space in the Windows taskbar. */
internal class DesktopMiniPlayer : AutoCloseable {
    private val user = User32.INSTANCE
    private val widgetsEnabled = runCatching {
        Advapi32Util.registryGetIntValue(
            WinReg.HKEY_CURRENT_USER, "Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\Advanced", "TaskbarDa",
        ) != 0
    }.getOrDefault(true)
    private val card = MiniPlayerCard()
    private val window = JWindow().apply {
        name = "Dango Mini Player"
        type = Window.Type.UTILITY
        focusableWindowState = false
        isAutoRequestFocus = false
        isAlwaysOnTop = true
        background = if (graphicsConfiguration.device.isWindowTranslucencySupported(PERPIXEL_TRANSLUCENT)) {
            Color(0, 0, 0, 0)
        } else {
            Color(28, 29, 45)
        }
        contentPane = card
    }
    private val timer = Timer(100) { refresh() }.apply { start() }

    private fun refresh() {
        val track = MusicPlayer.shownTrack?.takeIf { MusicPlayer.shownActive }
        val bounds = track?.let { taskbarSlot() }
        if (track == null || bounds == null) {
            if (window.isVisible) {
                window.isVisible = false
                card.setHovered(false)
            }
            return
        }

        val lyrics = LyricEngine.lyricsOf(track)
        val line = lyrics?.let { it.lines.getOrNull(it.indexAt(MusicPlayer.shownPositionMs))?.text }
        CoverCache.upload()
        val cover = (CoverCache.track(track) as? J2dTexture)?.image ?: DesktopTray.appIcon
        card.update(
            title = track.name.ifBlank { "Dango Music" },
            subtitle = line?.takeIf(String::isNotBlank) ?: track.artists.joinToString(" / "),
            cover = cover,
            state = MusicPlayer.shownState,
        )

        if (window.bounds != bounds) window.bounds = bounds
        if (!window.isVisible) window.isVisible = true
    }

    private fun taskbarSlot(): Rectangle? {
        val taskbar = user.FindWindow("Shell_TrayWnd", null) ?: return null
        if (!user.IsWindowVisible(taskbar)) return null
        val monitor = user.MonitorFromWindow(taskbar, WinUser.MONITOR_DEFAULTTONULL) ?: return null
        val monitorInfo = WinUser.MONITORINFO()
        if (!user.GetMonitorInfo(monitor, monitorInfo).booleanValue()) return null

        val bar = windowRect(taskbar)?.intersection(monitorInfo.rcMonitor.toRectangle()) ?: return null
        val height = minOf(CARD_HEIGHT, bar.height - 2 * TASKBAR_INSET)
        if (bar.width <= bar.height || height < MIN_HEIGHT || fullscreenCovers(bar, taskbar)) return null

        // Even on Windows 11, Explorer positions these window handles alongside the centered app buttons.
        val buttonsLeft = sequenceOf("Start", "ReBarWindow32")
            .mapNotNull { user.FindWindowEx(taskbar, null, it, null)?.let(::windowRect) }
            .filter { it.intersects(bar) }
            .minOfOrNull { it.x } ?: return null
        val widgetsWidth = if (widgetsEnabled) maxOf(128, bar.height * 3) else 0
        val x = bar.x + LEFT_MARGIN + widgetsWidth
        val width = minOf(CARD_WIDTH, buttonsLeft - LEFT_MARGIN - x)
        if (width < MIN_WIDTH) return null
        return Rectangle(x, bar.y + (bar.height - height) / 2, width, height)
    }

    private fun windowRect(handle: HWND): Rectangle? {
        val result = RECT()
        return if (user.GetWindowRect(handle, result)) result.toRectangle() else null
    }

    private fun fullscreenCovers(bar: Rectangle, taskbar: HWND): Boolean {
        val foreground = user.GetForegroundWindow() ?: return false
        if (foreground == taskbar || windowRect(foreground)?.contains(bar) != true) return false
        val name = CharArray(32)
        val length = user.GetClassName(foreground, name, name.size)
        return String(name, 0, length) !in listOf("Progman", "WorkerW", "Shell_TrayWnd")
    }

    override fun close() {
        timer.stop()
        window.dispose()
    }

    private class MiniPlayerCard : JPanel(BorderLayout(7, 0)) {
        private val titleLabel = textLabel()
        private val lyricLabel = textLabel()
        private val previous = TransportButton(Control.PREVIOUS, "上一首", MusicPlayer::prev)
        private val playback = TransportButton(Control.PLAY, "播放", MusicPlayer::togglePause)
        private val next = TransportButton(Control.NEXT, "下一首", MusicPlayer::next)
        private var cover: Image = DesktopTray.appIcon
        private var hovered = false

        init {
            isOpaque = false
            border = BorderFactory.createEmptyBorder(4, 56, 4, 8)
            val lines = JPanel(GridLayout(2, 1)).apply {
                isOpaque = false
                add(titleLabel)
                add(lyricLabel)
            }
            val controls = JPanel(GridLayout(1, 3, 2, 0)).apply {
                isOpaque = false
                add(previous)
                add(playback)
                add(next)
            }
            add(lines, BorderLayout.CENTER)
            add(controls, BorderLayout.EAST)

            val hover = object : MouseAdapter() {
                override fun mouseEntered(e: MouseEvent) = setHovered(true)

                override fun mouseExited(e: MouseEvent) {
                    val point = SwingUtilities.convertPoint(e.component, e.point, this@MiniPlayerCard)
                    if (!contains(point)) setHovered(false)
                }
            }
            listOf(this, lines, titleLabel, lyricLabel, controls, previous, playback, next).forEach {
                it.addMouseListener(hover)
            }
            applyColors()
        }

        fun update(title: String, subtitle: String, cover: Image, state: MusicPlayer.State) {
            if (titleLabel.text != title) {
                titleLabel.font = Fonts.cjk(CjkStyle.BOLD, 13f, title)
                titleLabel.text = title
            }
            if (lyricLabel.text != subtitle) {
                lyricLabel.font = Fonts.cjk(CjkStyle.PLAIN, 12f, subtitle)
                lyricLabel.text = subtitle
            }
            if (this.cover !== cover) {
                this.cover = cover
                repaint(10, 0, 36, height)
            }
            val playing = state == MusicPlayer.State.PLAYING
            playback.setControl(if (playing) Control.PAUSE else Control.PLAY, if (playing) "暂停" else "播放")
            playback.isEnabled = state != MusicPlayer.State.LOADING
        }

        fun setHovered(value: Boolean) {
            if (hovered == value) return
            hovered = value
            applyColors()
            repaint()
        }

        private fun applyColors() {
            val primary = if (hovered) Color(33, 32, 45) else Color(250, 248, 255)
            titleLabel.foreground = primary
            lyricLabel.foreground = if (hovered) Color(72, 69, 86) else Color(229, 225, 241)
            listOf(previous, playback, next).forEach {
                it.foreground = primary
                it.highlighted = hovered
            }
        }

        override fun paintComponent(graphics: Graphics) {
            val g = graphics.create() as Graphics2D
            try {
                J2dCanvas.applyHints(g)
                g.composite = AlphaComposite.Clear
                g.fillRect(0, 0, width, height)
                g.composite = AlphaComposite.SrcOver
                val shape = RoundRectangle2D.Float(.5f, .5f, width - 1f, height - 1f, 22f, 22f)
                g.color = if (hovered) Color(252, 251, 255, 249) else Color(28, 29, 45, 158)
                g.fill(shape)
                g.color = if (hovered) Color(255, 255, 255, 224) else Color(255, 255, 255, 55)
                g.draw(shape)

                val coverSize = minOf(36, height - 10)
                val coverX = 10 + (36 - coverSize) / 2
                val coverY = (height - coverSize) / 2
                g.clip(RoundRectangle2D.Float(coverX.toFloat(), coverY.toFloat(), coverSize.toFloat(), coverSize.toFloat(), 10f, 10f))
                g.drawImage(cover, coverX, coverY, coverSize, coverSize, this)
            } finally {
                g.dispose()
            }
        }

        private fun textLabel() = JLabel("").apply {
            putClientProperty("html.disable", true)
        }
    }

    private enum class Control { PREVIOUS, PLAY, PAUSE, NEXT }

    private class TransportButton(
        private var control: Control,
        label: String,
        action: () -> Unit,
    ) : JButton() {
        var highlighted = false

        init {
            preferredSize = Dimension(36, 30)
            isOpaque = false
            isFocusable = false
            isContentAreaFilled = false
            isBorderPainted = false
            getAccessibleContext().accessibleName = label
            addActionListener { action() }
        }

        fun setControl(value: Control, label: String) {
            if (control == value) return
            control = value
            getAccessibleContext().accessibleName = label
            repaint()
        }

        override fun paintComponent(graphics: Graphics) {
            val g = graphics.create() as Graphics2D
            try {
                J2dCanvas.applyHints(g)
                g.translate(width / 2.0, height / 2.0)
                val featured = control == Control.PLAY || control == Control.PAUSE
                if (model.isRollover || featured) {
                    val alpha = if (model.isRollover) 41 else 23
                    g.color = if (highlighted) Color(60, 51, 83, alpha) else Color(249, 244, 255, alpha)
                    g.fillRoundRect(-16, -15, 32, 30, 17, 17)
                }
                g.color = foreground
                if (!isEnabled) g.composite = AlphaComposite.SrcOver.derive(.38f)
                when (control) {
                    Control.PLAY -> triangle(g, -4.5, 6.5)
                    Control.PAUSE -> {
                        g.fillRoundRect(-5, -6, 3, 12, 2, 2)
                        g.fillRoundRect(2, -6, 3, 12, 2, 2)
                    }
                    Control.NEXT -> {
                        triangle(g, -6.0, 3.0)
                        g.fillRoundRect(5, -6, 2, 12, 2, 2)
                    }
                    Control.PREVIOUS -> {
                        triangle(g, 6.0, -3.0)
                        g.fillRoundRect(-7, -6, 2, 12, 2, 2)
                    }
                }
            } finally {
                g.dispose()
            }
        }

        private fun triangle(g: Graphics2D, base: Double, tip: Double) {
            val glyph = Path2D.Double().apply {
                moveTo(base, -6.0)
                lineTo(tip, 0.0)
                lineTo(base, 6.0)
                closePath()
            }
            g.fill(glyph)
        }
    }

    private companion object {
        const val CARD_WIDTH = 410
        const val CARD_HEIGHT = 54
        const val MIN_WIDTH = 260
        const val MIN_HEIGHT = 42
        const val LEFT_MARGIN = 12
        const val TASKBAR_INSET = 3
    }
}
