package me.sorihiko.dango.desktop

import me.sorihiko.dango.DangoClient
import me.sorihiko.dango.DangoMusic
import me.sorihiko.dango.event.EventHandler
import me.sorihiko.dango.event.Listener
import me.sorihiko.dango.events.HudRenderEvent
import me.sorihiko.dango.events.TickEvent
import me.sorihiko.dango.events.WorldRenderEndEvent
import me.sorihiko.dango.music.MusicPlayer
import me.sorihiko.dango.music.MusicScreen
import me.sorihiko.dango.ui.Theme
import me.sorihiko.dango.utils.Color as UiColor
import java.awt.BorderLayout
import java.awt.AlphaComposite
import java.awt.Color
import java.awt.Graphics
import java.awt.Graphics2D
import java.awt.Rectangle
import java.awt.GraphicsDevice.WindowTranslucency.PERPIXEL_TRANSLUCENT
import java.awt.event.ComponentAdapter
import java.awt.event.ComponentEvent
import java.awt.event.KeyAdapter
import java.awt.event.WindowAdapter
import java.awt.event.WindowEvent
import java.awt.event.KeyEvent
import java.awt.event.MouseAdapter
import java.awt.event.MouseEvent
import java.awt.event.MouseMotionAdapter
import java.awt.event.MouseWheelEvent
import java.awt.im.InputMethodRequests
import java.awt.font.TextHitInfo
import java.text.AttributedCharacterIterator
import java.text.AttributedString
import java.awt.image.BufferedImage
import java.util.concurrent.Executors
import java.util.concurrent.TimeUnit
import javax.swing.JFrame
import javax.swing.JPanel
import javax.swing.JTextField
import javax.swing.SwingUtilities
import javax.swing.Timer
import kotlin.math.roundToInt

private val WINDOW_GLASS = Theme.GLASS_WINDOW.copy(tint = UiColor(0.035f, 0.063f, 0.11f, 0.55f))

/** 在 Swing 的透明窗口里绘制与 Minecraft 版共用的播放器。 */
fun main(args: Array<String>) {
    val instanceChannel = System.getProperty("dango.instanceChannel", "Desktop")
    val instance = DesktopInstance("Local\\DangoMusic.$instanceChannel")
    if (!instance.claim()) return

    // 别让 Windows 的显示缩放把逻辑坐标搞乱：窗口 1280×800 就是 1280×800
    System.setProperty("sun.java2d.uiScale", "1")
    System.setProperty("awt.useSystemAAFontSettings", "on")

    SwingUtilities.invokeLater {
        try {
            boot(args)
            instance.listen(DesktopWindow::show)
        } catch (t: Throwable) {
            instance.releaseOnStartupFailure()
            System.err.println("[Dango] 启动失败: ${t.javaClass.name}: ${t.message}")
            t.printStackTrace()
        }
    }
}

private const val DEBUG_EVENTS = true

private fun boot(args: Array<String> = emptyArray()) {
    val platform = DesktopPlatform()
    DesktopLyricsPreference.load(platform.configDir)
    val gfx = J2dGfx()
    DangoClient.start(platform, gfx)
    val dstDir = args.firstOrNull { it.startsWith("--dst-unsafedata=") }
        ?.substringAfter("=")?.takeIf { it.isNotBlank() }?.let { java.nio.file.Path.of(it) }
    DesktopDstBridge.start(dstDir)

    if (DEBUG_EVENTS) {
        var n = 0
        DangoMusic.instance.eventManager.addListener(object : Listener {
            @EventHandler
            fun probe(e: HudRenderEvent) {
                if (n++ % 120 == 0) {
                    println("[Dango] HUD 事件 #" + n + "  shownActive=" + MusicPlayer.shownActive +
                        " track=" + (MusicPlayer.shownTrack?.name ?: "null") +
                        " pos=" + MusicPlayer.shownPositionMs)
                }
            }
        })
        println("[Dango] HUD 探针已挂上")
    }
    println("[Dango] 核心起来了，配置目录: ${platform.configDir}")

    val frame = JFrame("Dango Music")
    // 系统白标题栏和下面的玻璃完全不搭，去掉自绘
    frame.isUndecorated = true
    frame.iconImage = DesktopTray.appIcon
    frame.defaultCloseOperation = JFrame.DO_NOTHING_ON_CLOSE
    val translucent = frame.graphicsConfiguration.device.isWindowTranslucencySupported(PERPIXEL_TRANSLUCENT)
    frame.background = if (translucent) Color(0, 0, 0, 0) else Color(19, 25, 39)

    lateinit var panel: DangoPanel
    fun reopen() {
        val screen = DangoClient.newMusicScreen {
            DesktopWindow.minimize(screenClosed = true)
        }
        screen.attachDesktopLyrics({ DesktopLyricsPreference.enabled }, DesktopLyricsPreference::set)
        panel.screen = screen
        screen.opened()
    }

    panel = DangoPanel(gfx, platform) { screen ->
        // 窗口尺寸变了之后重新打开一次界面，让它按新尺寸排版
        screen.opened()
    }
    // 顶上一条自己的玻璃标题条，内容放中间
    val root = JPanel(BorderLayout()).apply {
        isOpaque = !translucent
        background = frame.background
        add(GlassTitleBar(frame), BorderLayout.NORTH)
        add(panel, BorderLayout.CENTER)
    }
    frame.contentPane = root
    panel.attachKeyHandlers(frame)
    frame.setSize(1280, 800)
    frame.setLocationRelativeTo(null)
    frame.isVisible = true
    frame.requestFocus()
    panel.requestFocusInWindow()
    DesktopWindow.attach(frame)

    // 系统关闭事件也把主窗口收进托盘。
    frame.addWindowListener(object : WindowAdapter() {
        override fun windowClosing(e: WindowEvent?) {
            DesktopWindow.hideToTray()
        }
    })
    DesktopWindow.rebuildScreen = { reopen() }
    val miniPlayer = DesktopMiniPlayer()
    DesktopTray.install(
        onShow = { DesktopWindow.show() },
        onQuit = {
            DesktopTray.remove()
            miniPlayer.close()
            frame.isVisible = false
            frame.dispose()
            System.exit(0)
        },
    )

    reopen()
    if (args.contains("--java2d")) DesktopLyrics3D.start() else GlLyrics.start()

    if (args.contains("--typetest")) {
        Thread {
            Thread.sleep(4500)
            SwingUtilities.invokeLater {
                panel.screen?.sidebar?.searchFocused = true
                panel.screen?.sidebar?.searchText = ""
            }
            SwingUtilities.invokeLater {
                frame.toFront()
                frame.requestFocus()
                panel.requestFocusInWindow()
            }
            Thread.sleep(1200)
            println("[typetest] focusOwner=" + java.awt.KeyboardFocusManager.getCurrentKeyboardFocusManager().focusOwner)
            val fg = com.sun.jna.platform.win32.User32.INSTANCE.GetForegroundWindow()
            val mine = com.sun.jna.platform.win32.User32.INSTANCE.FindWindow(null, "Dango Music")
            println("[typetest] foreground=" + fg + " mine=" + mine + " same=" + (fg == mine))
            try {
                val robot = java.awt.Robot()
                for (k in intArrayOf(KeyEvent.VK_J, KeyEvent.VK_A, KeyEvent.VK_Y)) {
                    robot.keyPress(k); Thread.sleep(70); robot.keyRelease(k); Thread.sleep(110)
                }
            } catch (t: Throwable) {
                println("[typetest] robot failed: " + t)
            }
            Thread.sleep(900)
            println("[typetest] searchText=" + (panel.screen?.sidebar?.searchText ?: "<no screen>"))
            SwingUtilities.invokeLater { panel.screen?.doSearch() }
            Thread.sleep(4500)
            println("[typetest] page=" + me.sorihiko.dango.musicui.ScreenState.page +
                " results=" + (me.sorihiko.dango.musicui.Library.searchResults?.size ?: -1) +
                " focused=" + (panel.screen?.sidebar?.searchFocused ?: false))
        }.start()
    }

    if (args.contains("--selftest")) {
        Thread {
            Thread.sleep(2500)
            for (q in listOf("周杰伦", "jay")) {
                me.sorihiko.dango.musicui.Library.search(q)
                var waited = 0
                while (me.sorihiko.dango.musicui.Library.searching && waited < 25000) { Thread.sleep(200); waited += 200 }
                val res = me.sorihiko.dango.musicui.Library.searchResults
                println("[selftest] q=" + q + " results=" + (res?.size ?: -1) +
                    " error=" + me.sorihiko.dango.musicui.Library.searchError +
                    " first=" + (res?.firstOrNull()?.name ?: "-"))
            }
        }.start()
    }

    // 调试用：--demo 启动后自己放推荐歌单的第一首，方便在没有鼠标操作的情况下验证歌词
    if (args.contains("--demo")) {
        Thread {
            try {
                // 歌单要等界面那边拉完，最多等 30 秒
                var pl: me.sorihiko.dango.music.NeteasePlaylist? = null
                for (i in 0 until 60) {
                    Thread.sleep(500)
                    pl = me.sorihiko.dango.musicui.Library.recommend?.firstOrNull()
                    if (pl != null) break
                }
                if (pl == null) {
                    println("[Dango] demo: 30 秒了推荐歌单还没加载出来（recommend 为空）")
                    return@Thread
                }
                val tracks = me.sorihiko.dango.music.NeteaseApi.playlistTracks(pl.id)
                println("[Dango] demo: 歌单《" + pl.name + "》拿到 " + tracks.size + " 首")
                if (tracks.isNotEmpty()) {
                    // 推荐歌单里不少歌是没有正文歌词的（纯音乐 / 版权），挑一首真的有的
                    var idx = 0
                    for ((i, t) in tracks.take(40).withIndex()) {
                        val ls = try {
                            me.sorihiko.dango.music.MusicSources.api(t.source).lyrics(t)
                        } catch (e: Throwable) {
                            null
                        }
                        if (ls != null && ls.lines.isNotEmpty()) {
                            idx = i
                            println("[Dango] demo: 找到有歌词的 " + t.name + " (" + ls.lines.size + " 行)")
                            break
                        }
                    }
                    MusicPlayer.playQueue(tracks, idx)
                    println("[Dango] demo: 开始播放 " + tracks[idx].name)
                }
            } catch (t: Throwable) {
                System.err.println("[Dango] demo 出错: " + t.javaClass.name + ": " + t.message)
                t.printStackTrace()
            }
        }.apply { isDaemon = true }.start()
    }

    // 探针：确认歌词到底拿没拿到、当前该显示第几句（调试完就删）
    Thread {
        Thread.sleep(6000)
        repeat(8) {
            try {
                val t = MusicPlayer.shownTrack
                val pos = MusicPlayer.shownPositionMs
                if (t == null) {
                    println("[probe] track=null")
                } else {
                    val ls = try {
                        me.sorihiko.dango.music.MusicSources.api(t.source).lyrics(t)
                    } catch (e: Throwable) {
                        println("[probe] lyrics threw " + e.javaClass.simpleName + ": " + e.message)
                        null
                    }
                    println("[probe] track=" + t.name + " source=" + t.source + " nativeId=" + t.nativeId +
                        " pos=" + pos + " lines=" + (ls?.lines?.size ?: -1) + " idx=" + (ls?.indexAt(pos) ?: -99))
                }
            } catch (e: Throwable) {
                println("[probe] failed: " + e.javaClass.simpleName + ": " + e.message)
            }
            Thread.sleep(3000)
        }
    }.apply { isDaemon = true }.start()

    // 20 tps 的"游戏 tick"：NeteaseMusicModule 靠它同步设置、快捷键、播放器状态
    val ticker = Executors.newSingleThreadScheduledExecutor { r ->
        Thread(r, "Dango-Tick").apply { isDaemon = true }
    }
    ticker.scheduleAtFixedRate({
        try {
            DangoMusic.callEvent(TickEvent)
        } catch (t: Throwable) {
            System.err.println("[Dango] tick 出错: ${t.javaClass.name}: ${t.message}")
            t.printStackTrace()
        }
    }, 0, 50, TimeUnit.MILLISECONDS)

    // 60 fps 重绘
    Timer(16) { frame.repaint() }.start()

    // 调试用：自动走一遍「关窗收托盘 → 托盘唤回 → 退出」，验证托盘链路
    if (args.contains("--traytest")) {
        Thread {
            try {
                Thread.sleep(6000)
                println("[traytest] tray available=" + DesktopTray.available +
                    " visible=" + frame.isVisible)
                SwingUtilities.invokeLater { frame.dispatchEvent(WindowEvent(frame, WindowEvent.WINDOW_CLOSING)) }
                Thread.sleep(1500)
                println("[traytest] after-hide visible=" + frame.isVisible + " displayable=" + frame.isDisplayable)
                SwingUtilities.invokeLater { DesktopWindow.show() }
                Thread.sleep(3000)
                println("[traytest] after-show visible=" + frame.isVisible + " screen=" + (panel.screen != null))
                Thread.sleep(1200)
                SwingUtilities.invokeLater {
                    DesktopTray.remove()
                    miniPlayer.close()
                    frame.isVisible = false
                    frame.dispose()
                    System.exit(0)
                }
            } catch (t: Throwable) {
                System.err.println("[traytest] 失败: " + t.javaClass.name + ": " + t.message)
                t.printStackTrace()
            }
        }.apply { isDaemon = true }.start()
    }
}

/** 窗口那块画布：把 Java2D 交给 DangoMusic 的界面代码去画，然后贴到屏幕上 */
class DangoPanel(
    private val gfx: J2dGfx,
    private val platform: DesktopPlatform,
    private val onResize: (MusicScreen) -> Unit,
) : JPanel() {

    @Volatile var screen: MusicScreen? = null

    /**
     * 中文输入法在 AWT 里只把合成/提交事件派发给 TextComponent 的子类。
     * 普通 JPanel 就算实现了 InputMethodRequests，拼音也进不来（实测一条 [ime] 都没有）。
     * 所以藏一个 1x1 的 JTextField 当真正的输入通道：它拿到什么文本，就逐字喂给界面。
     */
    private val imeField = JTextField(8).apply {
        isOpaque = false
        border = null
        foreground = Color(0, 0, 0, 0)
        background = Color(0, 0, 0, 0)
        isFocusable = true
        isEditable = true
        caret.isVisible = false
        setBounds(0, 0, 1, 1)
    }

    private var searchScreen: MusicScreen? = null
    private val searchEditor = DesktopSearchField(
        changed = { text ->
            searchScreen?.sidebar?.takeIf { it.searchFocused }?.searchText = text
        },
        submit = {
            searchScreen?.doSearch()
            syncKeyboardFocus()
        },
        cancel = {
            searchScreen?.sidebar?.searchFocused = false
            syncKeyboardFocus()
        },
    )

    private var buffer: BufferedImage? = null

    init {
        isOpaque = false
        background = Color(0, 0, 0, 0)
        isFocusable = true
        // 中文要靠输入法：Swing 只把输入法的提交结果交给实现了 InputMethodRequests 的组件，
        // 光有 KeyListener 的话拼音永远进不来（只有 ASCII 能打）。
        enableInputMethods(true)
        layout = null
        add(imeField)
        add(searchEditor)
        searchEditor.addKeyListener(object : KeyAdapter() {
            override fun keyReleased(e: KeyEvent) {
                val key = DesktopInput.toLwjgl(e.keyCode)
                if (key != 0) DesktopInput.setKey(key, false)
                screen?.keyReleased(key)
            }
        })
        imeField.document.addDocumentListener(object : javax.swing.event.DocumentListener {
            override fun insertUpdate(e: javax.swing.event.DocumentEvent) = drainImeField()
            override fun removeUpdate(e: javax.swing.event.DocumentEvent) {}
            override fun changedUpdate(e: javax.swing.event.DocumentEvent) = drainImeField()
        })
        System.getenv("DANGO_IMETEST")?.takeIf { it.isNotBlank() }?.let { payload ->
            val timer = Timer(4000) { testIme(payload) }
            timer.isRepeats = false
            timer.start()
        }
        imeField.addKeyListener(object : KeyAdapter() {
            override fun keyPressed(e: KeyEvent) {
                val lw = DesktopInput.toLwjgl(e.keyCode)
                if (lw != 0) DesktopInput.setKey(lw, true)
                if (e.isControlDown && e.keyCode == KeyEvent.VK_V) {
                    pasteFromClipboard()
                    e.consume()
                    return
                }
                // 特殊键交给界面（回车、退格、Esc、方向键），普通字符放行让 JTextField 自己收，
                // 收完经 DocumentListener 转出来 —— consume 掉的话输入法就再也插不进字了。
                when (e.keyCode) {
                    KeyEvent.VK_ESCAPE, KeyEvent.VK_ENTER, KeyEvent.VK_BACK_SPACE, KeyEvent.VK_DELETE,
                    KeyEvent.VK_UP, KeyEvent.VK_DOWN, KeyEvent.VK_LEFT, KeyEvent.VK_RIGHT, KeyEvent.VK_TAB -> {
                        println("[ime] special vk=" + e.keyCode)
                        screen?.keyTyped('\u0000', lw)
                        syncKeyboardFocus()
                        e.consume()
                    }
                }
            }

            override fun keyReleased(e: KeyEvent) {
                val lw = DesktopInput.toLwjgl(e.keyCode)
                if (lw != 0) DesktopInput.setKey(lw, false)
                screen?.keyReleased(lw)
            }
        })
        addMouseMotionListener(object : MouseMotionAdapter() {
            override fun mouseMoved(e: MouseEvent) = track(e)
            override fun mouseDragged(e: MouseEvent) {
                track(e)
                screen?.mouseDragged()
            }
        })
        addMouseListener(object : MouseAdapter() {
            override fun mousePressed(e: MouseEvent) {
                println("[Dango] mouse press button=${e.button} at ${e.x},${e.y} (screen ${e.xOnScreen},${e.yOnScreen})")
                track(e)
                when (e.button) {
                    MouseEvent.BUTTON1 -> DesktopInput.leftDown = true
                    MouseEvent.BUTTON2 -> DesktopInput.middleDown = true
                    MouseEvent.BUTTON3 -> DesktopInput.rightDown = true
                }
                screen?.mouseClicked(if (e.button == MouseEvent.BUTTON3) 1 else if (e.button == MouseEvent.BUTTON2) 2 else 0)
                syncKeyboardFocus()
            }

            override fun mouseReleased(e: MouseEvent) {
                when (e.button) {
                    MouseEvent.BUTTON1 -> DesktopInput.leftDown = false
                    MouseEvent.BUTTON2 -> DesktopInput.middleDown = false
                    MouseEvent.BUTTON3 -> DesktopInput.rightDown = false
                }
                screen?.mouseReleased()
            }
        })
        addMouseWheelListener { e: MouseWheelEvent ->
            track(e)
            screen?.scroll(-e.wheelRotation, e.x, e.y)
        }
    }


    /**
     * 输入法提交结果（拼音选完字）时走这里。AWT 不会把汉字做成 KeyEvent，
     * 所以没有这一层，搜索框里就永远只能敲 ASCII。
     */
    override fun processInputMethodEvent(e: java.awt.event.InputMethodEvent) {
        // JDK 的做法：getText() 返回整段（已提交 + 还在组合的），
        // getCommittedCharacterCount() 说明前几个字已经定下来了。
        val text = e.text ?: return
        val committed = e.committedCharacterCount
        println("[ime] committed=" + committed)
        var c = text.first()
        var i = 0
        while (c != AttributedCharacterIterator.DONE && i < committed) {
            if (!Character.isISOControl(c)) screen?.keyTyped(c, 0)
            c = text.next()
            i++
        }
    }

    /** 输法候选窗要地方：贴在鼠标右下 */
    private val imeRequests = object : InputMethodRequests {
        override fun getTextLocation(offset: TextHitInfo?): Rectangle =
            Rectangle(DesktopInput.mouseX, DesktopInput.mouseY + 10, 1, 24)

        override fun getLocationOffset(x: Int, y: Int): TextHitInfo? = TextHitInfo.leading(0)
        override fun getInsertPositionOffset(): Int = 0
        override fun getCommittedText(beginIndex: Int, endIndex: Int,
                                      attributes: Array<AttributedCharacterIterator.Attribute>): AttributedCharacterIterator =
            AttributedString("").iterator
        override fun getCommittedTextLength(): Int = 0
        override fun cancelLatestCommittedText(
            attributes: Array<AttributedCharacterIterator.Attribute>): AttributedCharacterIterator? = null
        override fun getSelectedText(
            attributes: Array<AttributedCharacterIterator.Attribute>): AttributedCharacterIterator? = null
    }

    override fun getInputMethodRequests(): InputMethodRequests = imeRequests

    private fun syncSearchEditor(): Boolean {
        val target = screen?.takeIf { it.sidebar.searchFocused && it.sidebar.searchRect.width > 44f }
        val switched = searchScreen !== target
        if (switched) {
            searchScreen?.sidebar?.searchTextDrawnByPlatform = false
            searchScreen = target
            if (target != null) searchEditor.load(target.sidebar.searchText)
            searchEditor.isVisible = target != null
        }
        if (target != null) {
            target.sidebar.searchTextDrawnByPlatform = true
            val rect = target.sidebar.searchRect
            val scale = target.ui.scale
            searchEditor.setBounds(
                ((rect.x + 30f) * scale).roundToInt(), (rect.y * scale).roundToInt(),
                ((rect.width - 40f) * scale).roundToInt(), (rect.height * scale).roundToInt(),
            )
            searchEditor.updateFont((12f * scale).coerceAtLeast(8f))
        }
        return switched
    }

    private fun syncKeyboardFocus() {
        syncSearchEditor()
        when {
            searchEditor.isVisible -> searchEditor.requestFocusInWindow()
            screen?.textInputActive == true -> imeField.requestFocusInWindow()
            else -> requestFocusInWindow()
        }
    }

    /** 自测入口走搜索框本身的编辑和提交路径。 */
    fun testIme(text: String) {
        val active = screen ?: return
        active.sidebar.searchFocused = true
        syncKeyboardFocus()
        searchEditor.text = text
        searchEditor.postActionEvent()
        println("[test] search submitted: " + me.sorihiko.dango.musicui.ScreenState.lastQuery)
    }

    /** 把隐藏输入框里刚进来的字符转给界面，然后立刻清空，避免累积 */
    private fun drainImeField() {
        val txt = imeField.text
        if (txt.isEmpty()) return
        println("[ime] text=" + txt + " (len=" + txt.length + ")")
        for (c in txt) if (!Character.isISOControl(c)) screen?.keyTyped(c, 0)
        // 不能在 DocumentListener 的回调里直接改同一个 Document：Swing 会扔
        // IllegalStateException("Attempt to mutate in notification")，后面的代码就全断了。
        javax.swing.SwingUtilities.invokeLater { imeField.text = "" }
    }

    /** Ctrl+V：把剪贴板里的文本当逐字输入喂进去 */
    private fun pasteFromClipboard() {
        try {
            val cb = java.awt.Toolkit.getDefaultToolkit().systemClipboard
            val text = cb.getData(java.awt.datatransfer.DataFlavor.stringFlavor) as? String
            if (text.isNullOrEmpty()) { println("[key] paste: empty"); return }
            println("[key] paste len=" + text.length)
            for (c in text) if (!Character.isISOControl(c)) screen?.keyTyped(c, 0)
        } catch (t: Throwable) {
            println("[key] paste failed: " + t.javaClass.simpleName + ": " + t.message)
        }
    }

    private fun track(e: MouseEvent) {
        DesktopInput.mouseX = e.x
        DesktopInput.mouseY = e.y
    }

    fun attachKeyHandlers(frame: JFrame) {
        val handler = object : KeyAdapter() {
            override fun keyPressed(e: KeyEvent) {
                val lw = DesktopInput.toLwjgl(e.keyCode)
                if (lw != 0) DesktopInput.setKey(lw, true)
                // KEY_PRESSED 里的 keyChar 在 AWT 上永远是 CHAR_UNDEFINED，
                // 真正打出来的字符只会出现在 KEY_TYPED 里（见下面的 keyTyped）。
                // 这一路只负责特殊键：回车、退格、Esc、Ctrl+V 这些。
                println("[key] pressed vk=" + e.keyCode + " lw=" + lw + " screen=" + (screen != null))
                // 输入法还没通之前，中文歌名至少能靠粘贴进来
                if (e.isControlDown && e.keyCode == KeyEvent.VK_V) {
                    pasteFromClipboard()
                    return
                }
                screen?.keyTyped('\u0000', lw)
                syncKeyboardFocus()
            }

            override fun keyTyped(e: KeyEvent) {
                val ch = e.keyChar
                println("[key] typed ch=" + ch + "(" + ch.code + ")")
                if (ch != KeyEvent.CHAR_UNDEFINED && !Character.isISOControl(ch)) {
                    screen?.keyTyped(ch, 0)
                }
            }

            override fun keyReleased(e: KeyEvent) {
                val lw = DesktopInput.toLwjgl(e.keyCode)
                if (lw != 0) DesktopInput.setKey(lw, false)
                screen?.keyReleased(lw)
            }
        }
        frame.addKeyListener(handler)
        // 点回窗口时焦点可能落在 rootPane 上，键盘和输入法都得重新挂到面板
        frame.addWindowFocusListener(object : java.awt.event.WindowAdapter() {
            override fun windowGainedFocus(e: java.awt.event.WindowEvent?) {
                SwingUtilities.invokeLater {
                    if (frame.isFocused) syncKeyboardFocus()
                }
            }
        })
        // 焦点在内容面板上时也要收得到按键
        addKeyListener(handler)
        isFocusable = true
        addComponentListener(object : ComponentAdapter() {
            override fun componentResized(ev: ComponentEvent) {
                platform.windowWidth = width
                platform.windowHeight = height
                screen?.let { onResize(it) }
            }
        })
    }

    override fun addNotify() {
        super.addNotify()
        // 组件真正挂进窗口树之后输入法上下文才存在，构造函数里调的那次是空转。
        enableInputMethods(true)
        platform.windowWidth = width
        platform.windowHeight = height
        println("[ime] addNotify: requests=" + (getInputMethodRequests() != null))
    }

    override fun paintComponent(g: Graphics) {
        val w = width
        val h = height
        if (w <= 0 || h <= 0) return
        platform.windowWidth = w
        platform.windowHeight = h

        var buf = buffer
        if (buf == null || buf.width != w || buf.height != h) {
            buf = BufferedImage(w, h, BufferedImage.TYPE_INT_ARGB_PRE)
            buffer = buf
        }

        val bg = buf.createGraphics()
        try {
            bg.composite = AlphaComposite.Clear
            bg.fillRect(0, 0, w, h)
            gfx.canvas.prepare(bg, buf)
            screen?.render(menuBackdropReady = true, windowGlass = WINDOW_GLASS, scrimOpacity = 0.025f)
            if (syncSearchEditor()) SwingUtilities.invokeLater { syncKeyboardFocus() }
            val exclusion = screen?.nowPlayingBounds?.takeIf { isShowing }?.let { card ->
                val origin = locationOnScreen
                val scale = screen?.ui?.scale ?: 1f
                Rectangle(origin.x + (card.x * scale).roundToInt(), origin.y + (card.y * scale).roundToInt(),
                    (card.width * scale).roundToInt(), (card.height * scale).roundToInt())
            }
            DesktopWindow.updateLyricExclusion(exclusion)
            if (screen?.nowPlayingVisible != true) {
                DangoMusic.callEvent(WorldRenderEndEvent(0f))
                DangoMusic.callEvent(HudRenderEvent)
            }
        } catch (t: Throwable) {
            System.err.println("[Dango] 渲染出错: ${t.javaClass.name}: ${t.message}")
            t.printStackTrace()
            bg.color = Color(40, 0, 0)
            bg.fillRect(0, 0, w, h)
        } finally {
            bg.dispose()
        }
        g.drawImage(buf, 0, 0, null)
    }
}
