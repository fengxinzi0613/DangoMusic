package me.sorihiko.dango.desktop

import me.sorihiko.dango.gfx.CjkStyle
import java.awt.Font
import java.awt.FontFormatException
import java.awt.font.FontRenderContext
import java.awt.geom.AffineTransform
import java.io.IOException

/**
 * 桌面版的字体：Inter（菜单拉丁字，和 Minecraft 版同一批 ttf）直接交给 Java2D；
 * 中日韩和图标符号用系统字体 —— MC 版是自己光栅化到贴图上，桌面版没这个必要。
 */
object Fonts {

    private val inter = HashMap<String, Font>()
    private val metricsCache = HashMap<String, Float>()
    private val frc = FontRenderContext(AffineTransform(), true, true)

    /** 歌词字体：行楷这类手写体才有笔锋，规规矩矩的黑体怎么加特效都像贴纸 */
    private val cjkLyric: Font by lazy {
        pickSystem(arrayOf("华文行楷", "STXingkai", "方正舒体", "FZShuTi", "楷体", "KaiTi", "Microsoft YaHei UI"))
    }

    val cjkPlain: Font by lazy { pickSystem(arrayOf("Microsoft YaHei UI", "Microsoft YaHei", "SimHei", "Dialog")) }
    val cjkBold: Font by lazy { cjkPlain.deriveFont(Font.BOLD) }

    /** 图标符号（♫ ▶ ⚙ ⌕ …）在雅黑里不一定有字形，缺字时按顺序往后找 */
    private val symbolFallbacks: List<Font> by lazy {
        listOf("Segoe UI Symbol", "Segoe MDL2 Assets", "Segoe UI Emoji", "Dialog")
            .map { Font(it, Font.PLAIN, 12) }
    }

    private fun pickSystem(names: Array<String>): Font {
        val available = java.awt.GraphicsEnvironment.getLocalGraphicsEnvironment().availableFontFamilyNames.toHashSet()
        for (n in names) if (n in available) return Font(n, Font.PLAIN, 12)
        return Font("Dialog", Font.PLAIN, 12)
    }

    /** 菜单字体；找不到就退回 Regular（和 MC 版"第一个注册的是默认字体"一致） */
    @Synchronized
    fun inter(name: String): Font = inter.getOrPut(name) {
        load(name) ?: load("Inter-Regular-cut.ttf") ?: Font("Dialog", Font.PLAIN, 12)
    }

    private fun load(name: String): Font? = try {
        Fonts::class.java.getResourceAsStream("/assets/dangomusic/fonts/$name")?.use {
            Font.createFont(Font.TRUETYPE_FONT, it)
        }
    } catch (e: FontFormatException) {
        System.err.println("[Dango] 字体格式不对: $name — ${e.message}")
        null
    } catch (e: IOException) {
        System.err.println("[Dango] 字体读不出来: $name — ${e.message}")
        null
    }

    fun size(font: String, px: Float): Font = inter(font).deriveFont(Font.PLAIN, px)

    /**
     * 画一段中日韩文字 / 图标用的字体。Java2D 不会自己做字形回退（少一个字就画成方块），
     * 所以这里按 [text] 里每个字都在不在这个字体里，挑一个全都能画的。
     */
    fun cjk(style: Int, px: Float, text: String = ""): Font {
        if (style == CjkStyle.LYRIC) {
            val lyric = cjkLyric.deriveFont(Font.PLAIN, px)
            // 行楷里少数字形没有（数字、标点偶尔缺），缺就退回雅黑，别画方块
            if (text.isEmpty() || text.all { lyric.canDisplay(it) }) return lyric
        }
        val bold = style == CjkStyle.BOLD || style == CjkStyle.DISPLAY
        val sized = (if (bold) cjkBold else cjkPlain).deriveFont(if (style == CjkStyle.DISPLAY) Font.BOLD else Font.PLAIN, px)
        if (text.isEmpty() || text.all { sized.canDisplay(it) }) return sized
        for (fb in symbolFallbacks) {
            val s = fb.deriveFont(px)
            if (text.all { s.canDisplay(it) }) return s
        }
        return sized
    }

    fun width(text: String, size: Float, font: String): Float {
        val key = font + "@" + size + "#" + text
        metricsCache[key]?.let { return it }
        val w = inter(font).deriveFont(Font.PLAIN, size).getStringBounds(text, frc).width.toFloat()
        if (metricsCache.size < 4000) metricsCache[key] = w
        return w
    }

    fun cjkWidth(text: String, size: Float, style: Int): Float {
        val f = cjk(style, size)
        return f.getStringBounds(text, frc).width.toFloat()
    }
}
