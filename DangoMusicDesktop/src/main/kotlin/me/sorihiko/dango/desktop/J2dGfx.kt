package me.sorihiko.dango.desktop

import me.sorihiko.dango.gfx.CjkRun
import me.sorihiko.dango.gfx.CjkStyle
import me.sorihiko.dango.gfx.Gfx
import me.sorihiko.dango.gfx.GlassTextPass
import me.sorihiko.dango.gfx.GlassTextStyle
import me.sorihiko.dango.gfx.GlassTextView
import me.sorihiko.dango.gfx.GlowPass
import me.sorihiko.dango.gfx.GuiCanvas
import me.sorihiko.dango.gfx.HudCanvas
import me.sorihiko.dango.gfx.TextCanvas
import me.sorihiko.dango.gfx.Texture
import me.sorihiko.dango.gfx.Textures
import me.sorihiko.dango.gfx.ViewAngles
import me.sorihiko.dango.gfx.WorldView
import java.awt.AlphaComposite
import java.awt.BasicStroke
import java.awt.Font
import java.awt.Graphics2D
import java.awt.Shape
import java.awt.geom.AffineTransform
import java.awt.image.BufferedImage
import java.io.File

/** Java2D 的贴图：就是一张 BufferedImage（"GPU 贴图"在这里没必要） */
class J2dTexture(val image: BufferedImage) : Texture

class J2dTextures : Textures {
    override fun upload(name: String, image: BufferedImage): Texture = J2dTexture(image)
    override fun delete(texture: Texture) {}
}

/**
 * 桌面版的绘图接口：一张窗口画布 + 各个歌词层。和 Minecraft 版本共用同一套界面代码，
 * 区别只有底下的 Java2D。
 */
class J2dGfx : Gfx {

    internal val canvas = J2dCanvas(this)

    /**
     * Deep Glow 期间，文字要画到一块离屏画布上（[glowTarget]），再模糊叠加回来；
     * 其它时候画的都是窗口画布本身。
     */
    internal var glowTarget: Graphics2D? = null

    /** 当前该往哪张画布上画 */
    internal val activeG: Graphics2D get() = glowTarget ?: canvas.g

    override val textures: Textures = J2dTextures()

    override fun newCanvas(): GuiCanvas = canvas

    override val text: TextCanvas = J2dTextCanvas(this)
    override val world: WorldView = J2dWorldView(this)
    override val glow: GlowPass = J2dGlow(this)
    override val hud: HudCanvas = J2dHud(this)
    override val glassText: GlassTextPass = J2dGlassText(this)

    override fun uiTextWidth(text: String, size: Float, font: String): Float = Fonts.width(text, size, font)

    override fun cjkWidth(text: String, size: Float, style: Int): Float = Fonts.cjkWidth(text, size, style)

    override fun cjkPreload(c: Char, style: Int) {}

    /**
     * 画一批平滑字体（中日韩 / 图标符号）。坐标是逻辑坐标，[scale] 是逻辑→窗口像素的缩放；
     * 这批字是在玻璃层画完之后、变换已经弹回 identity 的时候统一画的。
     */
    override fun drawCjkRuns(runs: List<CjkRun>, scale: Float) {
        if (runs.isEmpty()) return
        val g = canvas.g
        val oldClip = g.clip
        val oldFont = g.font
        for (run in runs) {
            if (run.a <= 0.002f) continue
            g.clip = oldClip
            val f = Fonts.cjk(run.style, run.size * scale, run.s)
            g.font = f
            val ink = java.awt.Color(run.r.coerceIn(0f, 1f), run.g.coerceIn(0f, 1f), run.b.coerceIn(0f, 1f), run.a.coerceIn(0f, 1f))
            val clip = run.clip
            if (clip != null) {
                g.clip(java.awt.geom.Rectangle2D.Float(clip.x * scale, clip.y * scale, clip.width * scale, clip.height * scale))
            }
            var y = run.y * scale
            if (run.centered) {
                val fm = g.fontMetrics
                y = y + (fm.ascent - fm.descent) / 2f
            }
            g.drawGlassText(run.s, run.x * scale, y, ink)
        }
        g.setClip(oldClip)
        g.font = oldFont
    }

    /** 保存渲染状态 → 执行 → 原样恢复（HUD / 世界里画东西前后用） */
    override fun guarded(block: () -> Unit) {
        val g = canvas.g
        val a = AffineTransform(g.transform)
        val clip = g.clip
        val comp = g.composite
        val color = g.color
        val font = g.font
        val stroke = g.stroke
        try {
            block()
        } finally {
            g.transform = a
            g.setClip(clip)
            g.composite = comp
            g.color = color
            g.font = font
            g.stroke = stroke
        }
    }
}

// ---------------------------------------------------------------- 屏幕模式 / 歌词文字

/**
 * 歌词用的"笔"。桌面版没有世界里的 3D 歌词（平台层不在世界里），
 * 这块主要给 HUD、屏幕模式（文闪）用。
 */
class J2dTextCanvas(private val gfx: J2dGfx) : TextCanvas {

    private val stack = ArrayDeque<AffineTransform>()
    private var currentColor = java.awt.Color.WHITE

    private val g get() = gfx.activeG

    override fun push() {
        stack.addLast(AffineTransform(g.transform))
    }

    override fun pop() {
        val t = stack.removeLastOrNull() ?: return
        g.transform = t
    }

    override fun translate(x: Float, y: Float) {
        g.translate(x.toDouble(), y.toDouble())
    }

    override fun rotate(degrees: Float) {
        g.rotate(Math.toRadians(degrees.toDouble()))
    }

    override fun scale(x: Float, y: Float) {
        g.scale(x.toDouble(), y.toDouble())
    }

    override fun skewX(t: Float) {
        g.shear(-t.toDouble(), 0.0)
    }

    override fun color(r: Float, g: Float, b: Float, a: Float) {
        currentColor = java.awt.Color(r.coerceIn(0f, 1f), g.coerceIn(0f, 1f), b.coerceIn(0f, 1f), a.coerceIn(0f, 1f))
        this.g.color = currentColor
    }

    private var lyricFontFile: File? = null

    /** 用户自己的歌词字体（.ttf / .otf）：桌面版直接加载成 AWT 字体 */
    private var lyricAwt: Font? = null

    override fun lyricFont(file: File?) {
        if (file == lyricFontFile) return
        lyricFontFile = file
        lyricAwt = try {
            file?.let { Font.createFont(Font.TRUETYPE_FONT, it) }
        } catch (e: Exception) {
            System.err.println("[Dango] 歌词字体加载失败: ${file} — ${e.message}")
            null
        }
    }

    override fun smoothText(text: String, x: Float, baseline: Float, size: Float, style: Int) {
        if (text.isEmpty()) return
        g.font = lyricAwt?.deriveFont(Font.PLAIN, size) ?: Fonts.cjk(style, size)
        g.drawString(text, x, baseline)
    }

    override fun smoothWidth(text: String, size: Float, style: Int): Float =
        lyricAwt?.deriveFont(Font.PLAIN, size)?.getStringBounds(text, java.awt.font.FontRenderContext(null, true, true))?.width?.toFloat()
            ?: Fonts.cjkWidth(text, size, style)

    override fun beginSmooth() {}
    override fun endSmooth() {}

    override fun pixelText(text: String, x: Float, y: Float, argb: Int, shadow: Boolean) {
        val c = java.awt.Color(argb, true)
        g.font = Fonts.cjk(Font.PLAIN, 8f)
        if (shadow) {
            g.color = java.awt.Color(0f, 0f, 0f, (c.alpha / 255f) * 0.6f)
            g.drawString(text, x + 1f, y + g.fontMetrics.ascent + 1f)
        }
        g.color = c
        g.drawString(text, x, y + g.fontMetrics.ascent)
    }

    override fun pixelWidth(text: String): Float {
        g.font = Fonts.cjk(Font.PLAIN, 8f)
        return g.fontMetrics.stringWidth(text).toFloat()
    }

    override fun pixelCharWidth(c: Char): Float {
        g.font = Fonts.cjk(Font.PLAIN, 8f)
        return g.fontMetrics.charWidth(c).toFloat()
    }

    /** 屏幕模式：窗口像素、左上原点（画文闪用） */
    override fun beginScreen() {
        push()
        g.transform = AffineTransform()
    }

    override fun endScreen() = pop()
}

// ---------------------------------------------------------------- 世界 / 发光 / HUD / 玻璃字

/** 桌面版没有世界：镜头固定在原点，push/pop 全是空操作（3D 歌词不会走到这里） */
/**
 * 桌面版的"世界"：没有真的 3D 世界，但相机固定在原点朝 -Z，
 * 把世界坐标按透视投到画布上 —— 3D 歌词于是就漂在屏幕前面的空间里。
 *
 * 相机不动（镜头角度 0,0），玩家站在原点，歌词由 LyricsModule 生成在视线前方 distance 格处。
 */
class J2dWorldView(private val gfx: J2dGfx) : WorldView {
    override val cameraX: Double get() = 0.0
    override val cameraY: Double get() = DesktopPlatform.EYE_Y
    override val cameraZ: Double get() = 0.0

    private val g get() = gfx.activeG
    private val saved = ArrayDeque<java.awt.geom.AffineTransform>()

    override fun cameraAngles(): ViewAngles = ViewAngles(0f, 0f)

    override fun begin() {
        g.transform = java.awt.geom.AffineTransform()
    }

    override fun push(rx: Double, ry: Double, rz: Double, yaw: Float, pitch: Float, scale: Float) {
        saved.addLast(java.awt.geom.AffineTransform(g.transform))
        // Minecraft 的 yaw=0 朝 +Z，所以 z 越大越远。跑到镜头后面的就不画
        val depth = rz
        if (depth <= 0.25 || !rx.isFinite() || !ry.isFinite() || !depth.isFinite()) {
            g.scale(0.0, 0.0)
            return
        }
        val w = me.sorihiko.dango.DangoClient.platform.windowWidth.toDouble()
        val h = me.sorihiko.dango.DangoClient.platform.windowHeight.toDouble()
        val fovRad = Math.toRadians(me.sorihiko.dango.DangoClient.platform.fov.toDouble())
        // 焦距：让水平方向也对得上（用高度算，跟游戏里一样）
        val focal = (h / 2.0) / Math.tan(fovRad / 2.0)
        val px = focal / depth
        // 朝 +Z 看时 +X 在屏幕左边，所以 x 减
        g.translate(w / 2.0 - rx * px, h / 2.0 - ry * px)
        g.scale(px * scale, px * scale)
    }

    override fun pop() {
        val t = saved.removeLastOrNull() ?: return
        g.transform = t
    }

    override fun resync() {}
}

/**
 * Deep Glow：和原版的思路一样 —— 先把字画到一张透明画布上，
 * 模糊之后按 [exposure] 的强度叠回窗口，字本身再画一遍清晰的，就成了"字在发光"。
 *
 * 模糊用降采样再放大（比逐像素卷积快得多，效果在发光这件事上够用）。
 */
class J2dGlow(private val gfx: J2dGfx) : GlowPass {

    override var available: Boolean = true
        private set

    private var buf: BufferedImage? = null
    private var bg: Graphics2D? = null

    override fun begin(): Boolean {
        if (!available) return false
        val frame = gfx.canvas.frame
        val w = frame.width.coerceAtLeast(1)
        val h = frame.height.coerceAtLeast(1)
        var b = buf
        if (b == null || b.width != w || b.height != h) {
            b = BufferedImage(w, h, BufferedImage.TYPE_INT_ARGB)
            buf = b
        }
        val g2 = bg ?: b.createGraphics().also {
            it.setRenderingHint(java.awt.RenderingHints.KEY_ANTIALIASING, java.awt.RenderingHints.VALUE_ANTIALIAS_ON)
            it.setRenderingHint(java.awt.RenderingHints.KEY_TEXT_ANTIALIASING, java.awt.RenderingHints.VALUE_TEXT_ANTIALIAS_ON)
            it.setRenderingHint(java.awt.RenderingHints.KEY_INTERPOLATION, java.awt.RenderingHints.VALUE_INTERPOLATION_BILINEAR)
            bg = it
        }
        g2.composite = java.awt.AlphaComposite.Clear
        g2.fillRect(0, 0, w, h)
        g2.composite = java.awt.AlphaComposite.SrcOver
        g2.transform = java.awt.geom.AffineTransform()
        gfx.glowTarget = g2
        return true
    }

    override fun end(r: Float, g: Float, b: Float, exposure: Float, spread: Float) {
        gfx.glowTarget = null
        val src = buf ?: return
        val strength = (exposure * 0.18f).coerceIn(0f, 0.75f)
        if (strength <= 0.005f) return
        // spread 是 0..1 的"扩散多少"，换成降采样倍数
        val k = (3f + spread * 9f).toInt().coerceAtLeast(2)
        val gone = blur(blur(src, k), 2)
        val g2 = gfx.canvas.g
        val oldT = java.awt.geom.AffineTransform(g2.transform)
        val oldC = g2.composite
        g2.transform = java.awt.geom.AffineTransform()
        g2.composite = java.awt.AlphaComposite.getInstance(java.awt.AlphaComposite.SRC_OVER, strength)
        // 光晕颜色按原版的做法染色（这里传进来的基本是白色，等于不染）
        g2.drawImage(gone, 0, 0, null)
        g2.composite = oldC
        g2.transform = oldT
    }

    override fun disable(reason: Throwable) {
        available = false
        gfx.glowTarget = null
        System.err.println("[Dango] 关闭 Deep Glow: " + reason)
    }

    private fun blur(src: BufferedImage, factor: Int): BufferedImage {
        val w = (src.width / factor).coerceAtLeast(1)
        val h = (src.height / factor).coerceAtLeast(1)
        val small = BufferedImage(w, h, BufferedImage.TYPE_INT_ARGB)
        val g1 = small.createGraphics()
        g1.setRenderingHint(java.awt.RenderingHints.KEY_INTERPOLATION, java.awt.RenderingHints.VALUE_INTERPOLATION_BILINEAR)
        g1.drawImage(src, 0, 0, w, h, null)
        g1.dispose()
        val out = BufferedImage(src.width, src.height, BufferedImage.TYPE_INT_ARGB)
        val g2 = out.createGraphics()
        g2.setRenderingHint(java.awt.RenderingHints.KEY_INTERPOLATION, java.awt.RenderingHints.VALUE_INTERPOLATION_BILINEAR)
        g2.drawImage(small, 0, 0, src.width, src.height, null)
        g2.dispose()
        return out
    }
}

/** 左上角"正在播放"那种原版风格 HUD */
class J2dHud(private val gfx: J2dGfx) : HudCanvas {

    private val g get() = gfx.canvas.g

    override fun begin() {}
    override fun end() {}

    override fun rect(x1: Int, y1: Int, x2: Int, y2: Int, argb: Int) {
        g.color = java.awt.Color(argb, true)
        g.fillRect(x1, y1, x2 - x1, y2 - y1)
    }

    override fun texture(texture: Texture, x: Int, y: Int, width: Int, height: Int, alpha: Float) {
        val tex = texture as? J2dTexture ?: return
        val old = g.composite
        g.composite = AlphaComposite.getInstance(AlphaComposite.SRC_OVER, alpha.coerceIn(0f, 1f))
        g.drawImage(tex.image, x, y, width, height, null)
        g.composite = old
    }

    override fun text(text: String, x: Float, y: Float, argb: Int, shadow: Boolean) {
        val c = java.awt.Color(argb, true)
        g.font = Fonts.cjk(Font.PLAIN, 9f)
        if (shadow) {
            g.color = java.awt.Color(0f, 0f, 0f, 0.6f)
            g.drawString(text, x + 1f, y + 1f + g.fontMetrics.ascent)
        }
        g.color = c
        g.drawString(text, x, y + g.fontMetrics.ascent)
    }
}

/** 驾驶舱歌词的玻璃字：桌面版没有驾驶舱，先退化成一帧画不出来 */
/**
 * 玻璃字（驾驶舱歌词用）。桌面版走 Java2D，没有离屏着色器，
 * 所以按接口说明的最后一条兜底：字直接按遮罩里那个颜色画到屏幕上 ——
 * 也就是"实心的发光字"，透视也照样生效（这里不做玻璃折射）。
 */
class J2dGlassText(private val gfx: J2dGfx) : GlassTextPass {

    /** 这一帧是不是在画（begin 到 end 之间） */
    private var active = false

    override fun begin(view: GlassTextView): Boolean {
        active = true
        // 侧边歌词那点透视倾斜先不做：桌面版没有 3D 管线，字正着排反而更清楚
        return true
    }

    override fun bar(x: Float, y: Float, w: Float, h: Float, r: Float, g: Float, b: Float, alphaTop: Float, alphaBottom: Float) {
        if (!active || (alphaTop <= 0.002f && alphaBottom <= 0.002f)) return
        val g2 = gfx.canvas.g
        val at = alphaTop.coerceIn(0f, 1f)
        val ab = alphaBottom.coerceIn(0f, 1f)
        g2.paint = java.awt.GradientPaint(
            x, y, java.awt.Color(r.coerceIn(0f, 1f), g.coerceIn(0f, 1f), b.coerceIn(0f, 1f), at),
            x, y + h, java.awt.Color(r.coerceIn(0f, 1f), g.coerceIn(0f, 1f), b.coerceIn(0f, 1f), ab),
            false,
        )
        g2.fill(java.awt.geom.Rectangle2D.Float(x, y, w.coerceAtLeast(0.5f), h.coerceAtLeast(0.5f)))
    }

    override fun end(style: GlassTextStyle) {
        active = false
    }
}
