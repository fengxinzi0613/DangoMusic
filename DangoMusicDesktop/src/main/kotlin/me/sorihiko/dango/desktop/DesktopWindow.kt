package me.sorihiko.dango.desktop

import java.awt.Rectangle
import java.awt.event.WindowAdapter
import java.awt.event.WindowEvent
import javax.swing.JFrame
import javax.swing.SwingUtilities

/** 主窗口在托盘和任务栏之间切换，播放与桥接由应用继续维护。 */
object DesktopWindow {
    @Volatile private var frame: JFrame? = null

    @Volatile var lyricExclusion: Rectangle? = null
        private set

    private var needsRebuild = false
    private var windowState = JFrame.NORMAL
    var rebuildScreen: (() -> Unit)? = null

    fun attach(f: JFrame) {
        frame = f
        f.addWindowFocusListener(object : WindowAdapter() {
            override fun windowLostFocus(e: WindowEvent) {
                lyricExclusion = null
            }
        })
    }

    fun updateLyricExclusion(bounds: Rectangle?) {
        lyricExclusion = bounds?.takeIf { frame?.isFocused == true }
    }

    fun minimize(screenClosed: Boolean = false) = parkWindow(screenClosed, toTray = false)

    fun hideToTray() = parkWindow(screenClosed = false, toTray = true)

    private fun parkWindow(screenClosed: Boolean, toTray: Boolean) {
        SwingUtilities.invokeLater {
            val f = frame ?: return@invokeLater
            needsRebuild = needsRebuild || screenClosed
            lyricExclusion = null
            if (f.isVisible) windowState = f.extendedState and JFrame.ICONIFIED.inv()
            if (toTray && DesktopTray.available) {
                f.isVisible = false
            } else {
                rebuildIfNeeded()
                f.extendedState = windowState or JFrame.ICONIFIED
            }
        }
    }

    fun show() {
        SwingUtilities.invokeLater {
            val f = frame ?: return@invokeLater
            rebuildIfNeeded()
            val restoreState = if (f.isVisible) {
                f.extendedState and JFrame.ICONIFIED.inv()
            } else {
                windowState
            }
            f.isVisible = true
            f.extendedState = restoreState
            f.toFront()
            f.requestFocus()
        }
    }

    private fun rebuildIfNeeded() {
        if (!needsRebuild) return
        try {
            rebuildScreen?.invoke()
            needsRebuild = false
        } catch (error: Exception) {
            System.err.println("[Dango] 重建界面失败: " + error.message)
            error.printStackTrace()
        }
    }
}

