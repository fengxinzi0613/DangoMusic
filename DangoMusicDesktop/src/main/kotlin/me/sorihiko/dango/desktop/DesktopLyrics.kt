package me.sorihiko.dango.desktop

import me.sorihiko.dango.gfx.CjkStyle
import me.sorihiko.dango.lyrics.LyricLine
import me.sorihiko.dango.lyrics.Lyrics
import me.sorihiko.dango.music.MusicPlayer
import me.sorihiko.dango.music.MusicSources
import me.sorihiko.dango.music.NeteaseTrack
import java.awt.Color
import java.awt.Font
import java.awt.Graphics
import java.awt.Graphics2D
import java.awt.RenderingHints
import java.awt.Toolkit
import java.awt.Window
import java.awt.event.MouseAdapter
import java.awt.event.MouseEvent
import javax.swing.JFrame
import javax.swing.JPanel
import javax.swing.Timer

/**
 * 桌面歌词：一个独立的、透明的、置顶的小窗口，浮在桌面上。
 *
 * 跟播放器窗口是两个窗口 —— 播放器最小化了、被别的窗口盖住了，歌词还在。
 * 只画当前这一句（逐字点亮）+ 翻译，鼠标按住能拖动，不会抢焦点。
 */
object DesktopLyrics {

    private const val WIDTH = 1000
    private const val HEIGHT = 150
    private const val BOTTOM_MARGIN = 40

    private var frame: JFrame? = null
    private var panel: Panel? = null

    fun start() {
        if (frame != null) return
        val f = JFrame()
        f.isUndecorated = true
        f.type = Window.Type.UTILITY            // 不进任务栏
        f.background = Color(0, 0, 0, 0)        // 每个像素自己带透明度
        f.isAlwaysOnTop = true
        f.isResizable = false
        f.setFocusableWindowState(false)
        val p = Panel()
        f.contentPane = p
        f.setSize(WIDTH, HEIGHT)
        // 用最大窗口区域（逻辑坐标），别用 Toolkit.screenSize —— 后者在 125% 缩放下给的是物理像素，
        // 算出来的 y 会跑到屏幕外面去
        val bounds = java.awt.GraphicsEnvironment.getLocalGraphicsEnvironment().maximumWindowBounds
        f.setLocation(
            bounds.x + (bounds.width - WIDTH) / 2,
            bounds.y + bounds.height - HEIGHT - BOTTOM_MARGIN,
        )
        println("[Dango] lyric window: screen bounds=" + bounds + " at " + f.x + "," + f.y + " size=" + f.width + "x" + f.height)
        f.isVisible = true
        frame = f
        panel = p
        Timer(33) { p.repaint() }.start()
        drag(f, p)
        println("[Dango] lyric window shown at " + f.x + "," + f.y + " " + f.width + "x" + f.height + " visible=" + f.isVisible +
            " translucent=" + java.awt.GraphicsEnvironment.getLocalGraphicsEnvironment().defaultScreenDevice.isWindowTranslucencySupported(java.awt.GraphicsDevice.WindowTranslucency.PERPIXEL_TRANSLUCENT))
    }

    fun close() {
        frame?.isVisible = false
        frame = null
        panel = null
    }

    /** 按住歌词条拖动整个窗口 */
    private fun drag(f: JFrame, p: JPanel) {
        var grabX = 0
        var grabY = 0
        p.addMouseListener(object : MouseAdapter() {
            override fun mousePressed(e: MouseEvent) {
                grabX = e.x
                grabY = e.y
            }
        })
        p.addMouseMotionListener(object : MouseAdapter() {
            override fun mouseDragged(e: MouseEvent) {
                f.setLocation(e.xOnScreen - grabX, e.yOnScreen - grabY)
            }
        })
    }

    // ---------------------------------------------------------------- 绘制

    private class Panel : JPanel() {

        @Volatile private var cache: Lyrics? = null
        @Volatile private var cachedKey = ""
        @Volatile private var loadingKey = ""

        init {
            isOpaque = false
            isDoubleBuffered = true
        }

        /** 换歌了就去要歌词（后台线程，拿到就重画） */
        private fun ensureLyrics(track: NeteaseTrack) {
            val key = track.key
            if (key == cachedKey || key == loadingKey) return
            loadingKey = key
            Thread({
                val result = try {
                    MusicSources.api(track.source).lyrics(track)
                } catch (e: Exception) {
                    System.err.println("[Dango] desk lyrics fetch failed: " + e.javaClass.simpleName + ": " + e.message)
                    null
                }
                cachedKey = key
                cache = result
                loadingKey = ""
                javax.swing.SwingUtilities.invokeLater { repaint() }
            }, "Dango-Desk-lyrics").apply { isDaemon = true }.start()
        }

        override fun paintComponent(g0: Graphics) {
            val g = g0 as Graphics2D
            g.setRenderingHint(RenderingHints.KEY_ANTIALIASING, RenderingHints.VALUE_ANTIALIAS_ON)
            g.setRenderingHint(RenderingHints.KEY_TEXT_ANTIALIASING, RenderingHints.VALUE_TEXT_ANTIALIAS_ON)
            // 调试底板：先确认窗口真的在那个位置（回头再拿掉）
            g.color = Color(0, 0, 0, 120)
            g.fillRoundRect(0, 0, width, height, 24, 24)

            val track = MusicPlayer.shownTrack
            if (track == null || !MusicPlayer.shownActive) return
            ensureLyrics(track)

            val w = width
            val lyrics = cache
            val pos = MusicPlayer.shownPositionMs
            val idx = if (lyrics != null && cachedKey == track.key) lyrics.indexAt(pos) else -1

            if (lyrics == null || lyrics.lines.isEmpty()) {
                // 还没歌词 / 纯音乐：就报个歌名
                drawCenter(g, "\u266a " + track.name, w / 2f, height / 2f + 8f, 22f, 210, CjkStyle.BOLD)
                return
            }

            if (idx < 0) {
                val sub = track.artists.joinToString(" / ")
                drawCenter(g, "\u266a " + track.name, w / 2f, height / 2f - 6f, 24f, 220, CjkStyle.BOLD)
                if (sub.isNotEmpty()) drawCenter(g, sub, w / 2f, height / 2f + 26f, 14f, 130, CjkStyle.PLAIN)
                return
            }

            val line = lyrics.lines[idx]
            val next = lyrics.lines.getOrNull(idx + 1)?.timeMs ?: (line.timeMs + 6000L)
            val sung = sungCharacters(line, pos, next)

            // 上一句：小字、压暗，浮在上面
            lyrics.lines.getOrNull(idx - 1)?.text?.takeIf { it.isNotBlank() }?.let {
                drawCenter(g, it, w / 2f, height / 2f - 34f, 15f, 70, CjkStyle.PLAIN)
            }

            // 当前句：逐字点亮
            drawSung(g, line.text, w / 2f, height / 2f + 14f, 30f, sung)

            // 翻译
            line.translation?.takeIf { it.isNotBlank() }?.let {
                drawCenter(g, it, w / 2f, height / 2f + 46f, 15f, 150, CjkStyle.PLAIN)
            }
        }

        /** 一行字，居中，带一点黑色描边保证在亮背景上也看得清 */
        private fun drawCenter(g: Graphics2D, text: String, cx: Float, baseY: Float, size: Float, alpha: Int, style: Int) {
            if (text.isEmpty()) return
            g.font = me.sorihiko.dango.desktop.Fonts.cjk(style, size, text)
            val fm = g.fontMetrics
            val x = cx - fm.stringWidth(text) / 2f
            g.color = Color(0, 0, 0, (alpha * 0.55f).toInt().coerceIn(0, 255))
            g.drawString(text, x + 1f, baseY + 1f)
            g.drawString(text, x - 1f, baseY + 1f)
            g.color = Color(255, 248, 244, alpha)
            g.drawString(text, x, baseY)
        }

        /** 当前句：唱过的字是亮的，还没唱到的字暗着，正在唱的那个字按进度亮起来 */
        private fun drawSung(g: Graphics2D, text: String, cx: Float, baseY: Float, size: Float, sung: Float) {
            if (text.isEmpty()) return
            g.font = me.sorihiko.dango.desktop.Fonts.cjk(CjkStyle.BOLD, size, text)
            val fm = g.fontMetrics

            // 按代码点拆，emoji 不会被拆成两半
            val chars = ArrayList<String>(text.length)
            var i = 0
            while (i < text.length) {
                val cp = text.codePointAt(i)
                val n = Character.charCount(cp)
                chars.add(text.substring(i, i + n))
                i += n
            }
            var total = 0
            for (c in chars) total += fm.stringWidth(c)

            var pen = cx - total / 2f
            val whole = sung.toInt()
            val frac = sung - whole
            var counted = 0
            for (c in chars) {
                val cw = fm.stringWidth(c).toFloat()
                val blank = c.isBlank()
                val level: Int = if (blank) 255 else when {
                    counted < whole -> 255
                    counted == whole -> (70 + 185 * frac).toInt().coerceIn(0, 255)
                    else -> 70
                }
                if (!blank) {
                    g.color = Color(0, 0, 0, (level * 0.6f).toInt().coerceIn(0, 255))
                    g.drawString(c, pen + 1f, baseY + 1f)
                    g.color = Color(255, 248, 244, level)
                    g.drawString(c, pen, baseY)
                    counted++
                } else {
                    g.color = Color(255, 248, 244, 0)
                }
                pen += cw
            }
        }

        /** 这一句唱到第几个字（小数是正在唱的那个字唱了多少） */
        private fun sungCharacters(line: LyricLine, pos: Long, nextMs: Long): Float {
            val length = line.text.count { !it.isWhitespace() }
            if (length == 0 || pos < line.timeMs) return 0f
            val timed = line.words.orEmpty()
            if (timed.isEmpty()) {
                if (nextMs <= line.timeMs) return length.toFloat()
                val t = ((pos - line.timeMs).toFloat() / (nextMs - line.timeMs)).coerceIn(0f, 1f)
                return length * t
            }
            var sung = 0f
            for (w in timed) {
                val count = w.text.count { !it.isWhitespace() }
                val progress = ((pos - w.startMs).toFloat() / w.durMs.coerceAtLeast(1L)).coerceIn(0f, 1f)
                sung += count * progress
                if (progress < 1f) break
            }
            return sung.coerceAtMost(length.toFloat())
        }
    }
}
