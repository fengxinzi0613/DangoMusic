package me.sorihiko.dango.desktop

import me.sorihiko.dango.music.AudioOutput
import me.sorihiko.dango.platform.Keys
import me.sorihiko.dango.platform.ListenerEnvironment
import me.sorihiko.dango.platform.Platform
import me.sorihiko.dango.platform.PlayerPose
import java.awt.Toolkit
import java.awt.datatransfer.DataFlavor
import java.awt.datatransfer.StringSelection
import java.nio.file.Path
import java.nio.file.Paths

/**
 * 桌面版的地基：Minecraft 平台层要从游戏里拿的东西，这里换成从窗口 / 系统里拿。
 *
 * 关键一条：[player] 恒为 null，而且 [inGame] 为 true —— MusicScreen 一看到 player 为 null
 * 就会自己铺一层背景再开画（否则液态玻璃会反复采样自己、越来越粉），
 * 那正是"没有世界"的时候该走的路径。
 */
class DesktopPlatform : Platform {

    /**
     * 配置、登录凭证、缓存目录。默认放在用户目录下的 ~/.dangomusic；
     * 在受限环境里（比如被沙箱管的进程）那里可能建不出来，就退到程序自己的 data/ 目录。
     */
    override val configDir: Path = pickConfigDir()
    override val playerName: String = System.getProperty("user.name") ?: "Player"
    override val languageCode: String? = "zh_cn"

    @Volatile override var windowWidth: Int = 1280
    @Volatile override var windowHeight: Int = 800

    /** 窗口最小化了 / 被别的窗口挡住时，界面照样按最后一帧的鼠标画 */
    override val mouseX: Int get() = DesktopInput.mouseX
    override val mouseY: Int get() = DesktopInput.mouseY

    override fun isMouseDown(button: Int): Boolean = when (button) {
        0 -> DesktopInput.leftDown
        1 -> DesktopInput.rightDown
        2 -> DesktopInput.middleDown
        else -> false
    }

    override fun isKeyDown(key: Int): Boolean = DesktopInput.isDown(key)

    override val ctrlDown: Boolean get() = DesktopInput.isDown(29) || DesktopInput.isDown(157)

    override var clipboard: String
        get() = try {
            val c = Toolkit.getDefaultToolkit().systemClipboard
            if (c.isDataFlavorAvailable(DataFlavor.stringFlavor)) c.getData(DataFlavor.stringFlavor) as? String ?: "" else ""
        } catch (e: Exception) {
            System.err.println("[Dango] 读剪贴板失败: ${e.message}")
            ""
        }
        set(value) {
            try {
                Toolkit.getDefaultToolkit().systemClipboard.setContents(StringSelection(value), null)
            } catch (e: Exception) {
                System.err.println("[Dango] 写剪贴板失败: ${e.message}")
            }
        }

    // ---------------------------------------------------------------- "游戏状态"

    /** 桌面版：窗口开着就算是"在游戏里"，播放快捷键要能响应 */
    override val inGame: Boolean get() = true
    override val inMainMenu: Boolean get() = false
    override val chatOpen: Boolean get() = false
    override val guiScale: Int get() = 2
    override val fps: Int get() = 60
    override val fov: Float get() = 70f
    override val pingMs: Int get() = 0

    /**
     * 没有真的世界，但 3D 歌词要靠一个"玩家站在哪儿、朝哪儿看"才能生成。
     * 这里给一个永远不动的人：站在 [EYE_Y] 高、朝 -Z（屏幕正前方）看。
     * 相机的 cameraX/Y/Z 用的是同一组值，所以歌词的距离/朝向都对得上。
     */
    override val player: PlayerPose get() = PlayerPose(0.0, EYE_Y, 0.0, 0f, 0f)
    override val skyDarken: Int? get() = null
    override val environment: ListenerEnvironment? get() = null

    /** -1 = 声音能直接穿过去（空气），房间回声不做任何衰减 */
    override fun soundAbsorption(x: Int, y: Int, z: Int): Float = -1f

    // ---------------------------------------------------------------- 界面 / 声音

    override fun showChatMessage(message: String, copyText: String, copyHint: String): Boolean {
        println("[Dango] $message")
        return true
    }

    override fun openMusicScreen() {
        DesktopWindow.show()
    }

    /** null：让播放器走 Java Sound（电脑上本来就该用它，MC 版那个 OpenAL 输出是给安卓用的） */
    override fun openAudioOutput(sampleRate: Int, channels: Int): AudioOutput? = null
    override val hasGameAudio: Boolean get() = false

    override fun holdVanillaMusic(hold: Boolean) {}

    companion object {
        /** 假玩家的眼睛高度：相机和 3D 歌词的基准都取它 */
        const val EYE_Y = 64.0
    }
}

private fun pickConfigDir(): Path {
    System.getProperty("dango.configDir")?.let {
        val p = Paths.get(it)
        java.nio.file.Files.createDirectories(p)
        return p
    }
    val home = Paths.get(System.getProperty("user.home") ?: ".", ".dangomusic")
    try {
        java.nio.file.Files.createDirectories(home)
        return home
    } catch (e: Exception) {
        val fallback = Paths.get(System.getProperty("user.dir"), "data").toAbsolutePath()
        System.err.println("[Dango] 用户目录下的配置目录建不了 ($home): ${e.message}")
        System.err.println("[Dango] 改用 $fallback")
        java.nio.file.Files.createDirectories(fallback)
        return fallback
    }
}
