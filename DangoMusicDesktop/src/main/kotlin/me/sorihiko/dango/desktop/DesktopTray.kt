package me.sorihiko.dango.desktop

import me.sorihiko.dango.music.MusicPlayer
import java.awt.Image
import java.awt.MouseInfo
import java.awt.SystemTray
import java.awt.TrayIcon
import java.awt.event.MouseAdapter
import java.awt.event.MouseEvent
import java.awt.image.BufferedImage
import javax.imageio.ImageIO
import javax.swing.SwingUtilities
import javax.swing.Timer

/**
 * 系统托盘用于恢复窗口和退出播放器。
 * 双击托盘图标或选择「打开 DM」可恢复主窗口。
 */
object DesktopTray {

    private var icon: TrayIcon? = null
    private var tooltipTimer: Timer? = null
    private var menu: TrayMenu? = null

    val available: Boolean get() = icon != null
    internal val appIcon: Image by lazy(::loadIcon)

    /**
     * 安装托盘图标。
     * @param onShow 把主界面提回前台
     * @param onQuit 真正退出程序
     */
    fun install(onShow: () -> Unit, onQuit: () -> Unit) {
        if (available) return
        if (!SystemTray.isSupported()) {
            println("[Dango] 系统托盘不可用，关闭主窗口时会最小化到任务栏")
            return
        }

        val tray = TrayIcon(appIcon, "Dango Music").apply {
            isImageAutoSize = true
            addActionListener {
                menu?.hide()
                onShow()
            }
            addMouseListener(object : MouseAdapter() {
                override fun mouseReleased(e: MouseEvent) {
                    if (!e.isPopupTrigger && !SwingUtilities.isRightMouseButton(e)) return
                    val popup = menu ?: TrayMenu(onShow, onQuit).also { menu = it }
                    popup.showAt(MouseInfo.getPointerInfo()?.location ?: e.point)
                }
            })
        }

        try {
            SystemTray.getSystemTray().add(tray)
        } catch (e: Exception) {
            System.err.println("[Dango] 托盘图标添加失败: " + e.javaClass.name + ": " + e.message)
            return
        }

        icon = tray
        tray.toolTip = tooltip()

        // 托盘悬停提示跟着当前播放的歌走（每秒半刷新一次，开销可以忽略）
        tooltipTimer = Timer(1500) { tray.toolTip = tooltip() }.apply { start() }
        println("[Dango] 系统托盘已就绪")
    }

    /** 程序真正退出前把图标摘掉，免得托盘里留个死图标 */
    fun remove() {
        tooltipTimer?.stop()
        tooltipTimer = null
        menu?.close()
        menu = null
        val t = icon ?: return
        try {
            SystemTray.getSystemTray().remove(t)
        } catch (_: Exception) {
        }
        icon = null
    }

    private fun tooltip(): String {
        val track = MusicPlayer.shownTrack ?: return "Dango Music"
        val state = when (MusicPlayer.shownState) {
            MusicPlayer.State.PLAYING -> "正在播放"
            MusicPlayer.State.PAUSED -> "已暂停"
            MusicPlayer.State.LOADING -> "加载中"
            else -> ""
        }
        val name = track.name.orEmpty()
        val text = if (state.isEmpty()) name else "$state · $name"
        return text.take(120).ifEmpty { "Dango Music" }
    }

    private fun loadIcon(): Image {
        DesktopTray::class.java.getResourceAsStream("/dango-tray.png")?.use { stream ->
            try {
                ImageIO.read(stream)?.let { return it }
            } catch (e: Exception) {
                System.err.println("[Dango] 托盘图标读取失败: " + e.javaClass.name + ": " + e.message)
            }
        }
        // 兜底：画一个粉色小圆，保证托盘里至少有个能点的东西
        val fallback = BufferedImage(32, 32, BufferedImage.TYPE_INT_ARGB)
        val g = fallback.createGraphics()
        try {
            g.setRenderingHint(java.awt.RenderingHints.KEY_ANTIALIASING, java.awt.RenderingHints.VALUE_ANTIALIAS_ON)
            g.color = java.awt.Color(236, 92, 130)
            g.fillOval(2, 5, 28, 22)
        } finally {
            g.dispose()
        }
        return fallback
    }
}
