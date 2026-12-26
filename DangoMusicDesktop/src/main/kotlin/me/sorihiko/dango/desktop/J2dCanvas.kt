package me.sorihiko.dango.desktop

import me.sorihiko.dango.gfx.GuiCanvas
import me.sorihiko.dango.gfx.Texture
import me.sorihiko.dango.ui.FontStyle
import me.sorihiko.dango.ui.GlassStyle
import me.sorihiko.dango.ui.LayoutBounds
import me.sorihiko.dango.ui.ShadowStyle
import me.sorihiko.dango.ui.ShapeStyle
import me.sorihiko.dango.utils.Color
import java.awt.AlphaComposite
import java.awt.BasicStroke
import java.awt.Graphics2D
import java.awt.RenderingHints
import java.awt.Shape
import java.awt.geom.AffineTransform
import java.awt.geom.Point2D
import java.awt.geom.Rectangle2D
import java.awt.geom.RoundRectangle2D
import java.awt.image.BufferedImage
import kotlin.math.max
import kotlin.math.min

/**
 * 桌面版的一块画布：Java2D 的 [Graphics2D] 上面套一层和 Minecraft 版一样的绘制模型
 * （逻辑坐标、变换栈、不透明度栈、裁剪栈、液态玻璃）。
 *
 * 逻辑坐标是 1280×800 排版后的那套；界面代码 pushScale(scale) 之后照旧用逻辑坐标，
 * 下面所有 API 都是 this.g 的 user space 坐标，跟着变换走。
 */
class J2dCanvas(internal val gfx: J2dGfx) : GuiCanvas {

    internal lateinit var g: Graphics2D
    internal lateinit var frame: BufferedImage
        private set

    private var backdrop: BufferedImage? = null
    private var blurBuffer: BufferedImage? = null
    private var freshFrame = true

    private val transforms = ArrayDeque<AffineTransform>()
    private val opacities = ArrayDeque<Float>()
    private val clips = ArrayDeque<Shape?>()
    private var opacity = 1f
    private var mouseX = 0f
    private var mouseY = 0f

    fun prepare(g2: Graphics2D, backbuffer: BufferedImage) {
        g = g2
        frame = backbuffer
        freshFrame = true
        backdrop = null
        applyHints(g)
        transforms.clear(); opacities.clear(); clips.clear()
        opacity = 1f
        g.composite = AlphaComposite.SrcOver
        g.setTransform(AffineTransform())
        g.setClip(null)
    }

    /** 当前逻辑坐标 → 设备像素的缩放（从变换矩阵读，没有 pushScale 就是 1） */
    internal fun scaleNow(): Float = g.transform.scaleX.toFloat().takeIf { it > 0f } ?: 1f

    // ---------------------------------------------------------------- GuiCanvas

    override fun begin(captureBackdrop: Boolean, mouseX: Int, mouseY: Int) {
        this.mouseX = mouseX.toFloat()
        this.mouseY = mouseY.toFloat()
        g.composite = AlphaComposite.getInstance(AlphaComposite.SRC_OVER, opacity)
        if (captureBackdrop && !freshFrame) capture() else backdrop = null
        freshFrame = false
    }

    override fun end() {
        g.setClip(null)
        g.setTransform(AffineTransform())
        g.composite = AlphaComposite.SrcOver
        opacity = 1f
        transforms.clear(); opacities.clear(); clips.clear()
    }

    override fun recaptureBackdrop() = capture()

    private fun capture() {
        val width = max(1, (frame.width + 3) / 4)
        val height = max(1, (frame.height + 3) / 4)
        val previous = blurBuffer
        val copy = if (previous?.width == width && previous.height == height) previous
            else BufferedImage(width, height, BufferedImage.TYPE_INT_ARGB_PRE)
        val cg = copy.createGraphics()
        try {
            cg.composite = AlphaComposite.Src
            cg.setRenderingHint(RenderingHints.KEY_INTERPOLATION, RenderingHints.VALUE_INTERPOLATION_BILINEAR)
            cg.drawImage(frame, 0, 0, width, height, null)
        } finally {
            cg.dispose()
        }
        blurBuffer = copy
        backdrop = copy
    }

    override fun scissor(x: Int, y: Int, width: Int, height: Int) {
        // 接口约定跟 glScissor 一样：窗口像素、原点在左下角
        val yTop = frame.height - (y + height)
        setClipDevice(Rectangle2D.Float(x.toFloat(), yTop.toFloat(), width.toFloat(), height.toFloat()))
    }

    override fun noScissor() {
        g.setClip(null)
    }

    /** 设备像素矩形裁剪：反变换到当前 user space，免得被 pushScale 又缩一遍 */
    private fun setClipDevice(rect: Rectangle2D.Float) {
        val inv = try {
            g.transform.createInverse()
        } catch (e: Exception) {
            g.setClip(rect)
            return
        }
        g.setClip(inv.createTransformedShape(rect))
    }

    // ---------------------------------------------------------------- 变换 / 不透明度 / 裁剪

    internal fun pushTransform() {
        transforms.addLast(g.transform)
    }

    override fun popTransform() {
        val t = transforms.removeLastOrNull() ?: return
        g.transform = t
    }

    override fun pushTranslate(x: Float, y: Float, z: Float) {
        pushTransform()
        g.translate(x.toDouble(), y.toDouble())
    }

    override fun pushScale(x: Float, y: Float, z: Float) {
        pushTransform()
        g.scale(x.toDouble(), y.toDouble())
    }

    override fun pushRotate(angle: Float, x: Float, y: Float, z: Float) {
        pushTransform()
        // Java2D 只有平面：绕 Z 轴（或没指定轴）才是有意义的旋转
        if (z != 0f || (x == 0f && y == 0f)) g.rotate(Math.toRadians(angle.toDouble()))
    }

    override fun pushOpacity(value: Float) {
        opacities.addLast(opacity)
        opacity *= value
        g.composite = AlphaComposite.getInstance(AlphaComposite.SRC_OVER, opacity.coerceIn(0f, 1f))
    }

    override fun popOpacity() {
        opacity = opacities.removeLastOrNull() ?: 1f
        g.composite = AlphaComposite.getInstance(AlphaComposite.SRC_OVER, opacity.coerceIn(0f, 1f))
    }

    override fun getOpacity(): Float = opacity

    override fun pushClip(bounds: LayoutBounds) {
        clips.addLast(g.clip)
        g.clip(rectShape(bounds))
    }

    override fun popClip() {
        g.setClip(clips.removeLastOrNull())
    }

    override fun getMouseX(): Int = (mouseX / scaleNow()).toInt()
    override fun getMouseY(): Int = (mouseY / scaleNow()).toInt()
    override fun isMouseOver(bounds: LayoutBounds): Boolean = bounds.contains(getMouseX(), getMouseY())

    // ---------------------------------------------------------------- 形状

    override fun drawShape(bounds: LayoutBounds, style: ShapeStyle) {
        if (bounds.width <= 0f || bounds.height <= 0f) return
        val shape = if (style.radius > 0.01f) {
            RoundRectangle2D.Float(bounds.x, bounds.y, bounds.width, bounds.height, style.radius * 2f, style.radius * 2f)
        } else {
            Rectangle2D.Float(bounds.x, bounds.y, bounds.width, bounds.height)
        }
        val shadow = style.shadow
        if (shadow.size > 0f && shadow.color.a > 0f) drawShadow(shape, style.radius, shadow)
        g.color = style.fillColor.toAwt()
        g.fill(shape)
        if (style.borderWidth > 0f && style.borderColor.a > 0f) {
            g.color = style.borderColor.toAwt()
            g.stroke = BasicStroke(style.borderWidth)
            g.draw(shape)
            g.stroke = BasicStroke(1f)
        }
    }

    /** Java2D 没有滤镜模糊，用几层放大的圆角矩形叠出阴影 */
    private fun drawShadow(shape: Shape, radius: Float, shadow: ShadowStyle) {
        val b = shape.bounds2D
        val layers = 6
        for (i in layers downTo 1) {
            val k = i.toFloat() / layers
            val grow = shadow.size * k
            val alpha = shadow.color.a * (1f - k) * 0.35f
            if (alpha <= 0.002f) continue
            val r = RoundRectangle2D.Float(
                (b.x - grow + shadow.offset.x).toFloat(),
                (b.y - grow + shadow.offset.y).toFloat(),
                (b.width + grow * 2f).toFloat(),
                (b.height + grow * 2f).toFloat(),
                radius * 2f + grow,
                radius * 2f + grow,
            )
            g.color = java.awt.Color(shadow.color.r, shadow.color.g, shadow.color.b, alpha)
            g.fill(r)
        }
    }

    // ---------------------------------------------------------------- 文字 / 图片

    override fun drawText(text: String, x: Float, y: Float, style: FontStyle) {
        if (text.isEmpty() || style.color.a <= 0.001f) return
        g.font = Fonts.size(style.font, style.fontSize)
        g.drawGlassText(text, x, y, style.color.toAwt())
    }

    override fun drawImage(bounds: LayoutBounds, image: Texture) {
        if (bounds.width <= 0f || bounds.height <= 0f) return
        val tex = image as? J2dTexture ?: return
        val old = g.clip
        val shape = RoundRectangle2D.Float(bounds.x, bounds.y, bounds.width, bounds.height, 16f, 16f)
        g.clip(shape)
        g.drawImage(tex.image, bounds.x.toInt(), bounds.y.toInt(), bounds.width.toInt(), bounds.height.toInt(), null)
        g.setClip(old)
    }

    // ---------------------------------------------------------------- 液态玻璃

    /** 背板只有应用自己画过的内容。窗口后面的像素由系统合成。 */
    override fun drawGlass(bounds: LayoutBounds, style: GlassStyle) {
        if (bounds.width <= 0f || bounds.height <= 0f || opacity <= 0f) return
        val scale = scaleNow()
        val dev = deviceRect(bounds)
        if (dev.width < 1f || dev.height < 1f) return
        val radius = minOf(style.radius * scale, dev.width / 2f, dev.height / 2f)
        val shape = RoundRectangle2D.Float(dev.x, dev.y, dev.width, dev.height, radius * 2f, radius * 2f)
        val glass = g.create() as Graphics2D
        try {
            glass.transform = AffineTransform()
            val shadow = style.shadow
            if (shadow.size > 0f && shadow.color.a > 0f) {
                val offsetX = shadow.offset.x * scale
                val offsetY = -shadow.offset.y * scale
                for (step in 3 downTo 1) {
                    val spread = shadow.size * scale * step / 9f
                    glass.color = shadow.color.copy(a = shadow.color.a * 0.14f).toAwt()
                    glass.fill(RoundRectangle2D.Float(
                        dev.x + offsetX - spread, dev.y + offsetY - spread,
                        dev.width + 2f * spread, dev.height + 2f * spread,
                        shape.arcwidth + 2f * spread, shape.archeight + 2f * spread,
                    ))
                }
            }
            backdrop?.let { sample ->
                val lens = glass.create() as Graphics2D
                try {
                    lens.clip(shape)
                    // Replace the sharp UI behind a fully open pane with its blurred snapshot.
                    // The snapshot's alpha still lets the real desktop show through.
                    lens.composite = if (opacity >= 0.99f) AlphaComposite.Src
                        else AlphaComposite.SrcOver.derive(opacity * 0.4f)
                    lens.drawImage(sample, 0, 0, frame.width, frame.height, null)
                } finally {
                    lens.dispose()
                }
            }
            paintGlassSurface(glass, shape, style, scale)
        } finally {
            glass.dispose()
        }
    }

    /** 逻辑坐标 → 设备像素矩形 */
    private fun deviceRect(b: LayoutBounds): Rectangle2D.Float {
        val t = g.transform
        var minX = Double.MAX_VALUE; var maxX = -Double.MAX_VALUE
        var minY = Double.MAX_VALUE; var maxY = -Double.MAX_VALUE
        for (x in doubleArrayOf(b.x.toDouble(), b.right.toDouble())) {
            for (y in doubleArrayOf(b.y.toDouble(), b.bottom.toDouble())) {
                val p = t.transform(Point2D.Double(x, y), null)
                minX = min(minX, p.x); maxX = max(maxX, p.x)
                minY = min(minY, p.y); maxY = max(maxY, p.y)
            }
        }
        return Rectangle2D.Float(minX.toFloat(), minY.toFloat(), (maxX - minX).toFloat(), (maxY - minY).toFloat())
    }

    companion object {
        internal fun applyHints(g: Graphics2D) {
            g.setRenderingHint(RenderingHints.KEY_ANTIALIASING, RenderingHints.VALUE_ANTIALIAS_ON)
            g.setRenderingHint(RenderingHints.KEY_TEXT_ANTIALIASING, RenderingHints.VALUE_TEXT_ANTIALIAS_ON)
            g.setRenderingHint(RenderingHints.KEY_RENDERING, RenderingHints.VALUE_RENDER_QUALITY)
            g.setRenderingHint(RenderingHints.KEY_STROKE_CONTROL, RenderingHints.VALUE_STROKE_PURE)
            g.setRenderingHint(RenderingHints.KEY_INTERPOLATION, RenderingHints.VALUE_INTERPOLATION_BILINEAR)
            g.setRenderingHint(RenderingHints.KEY_COLOR_RENDERING, RenderingHints.VALUE_COLOR_RENDER_QUALITY)
        }
    }
}

/** 逻辑坐标的矩形 → Java2D 形状 */
internal fun rectShape(b: LayoutBounds): Shape = Rectangle2D.Float(b.x, b.y, max(0f, b.width), max(0f, b.height))

/** 主题里的 Color（0..1 浮点）→ AWT Color */
internal fun Color.toAwt(): java.awt.Color =
    java.awt.Color(this.r.coerceIn(0f, 1f), this.g.coerceIn(0f, 1f), this.b.coerceIn(0f, 1f), this.a.coerceIn(0f, 1f))
