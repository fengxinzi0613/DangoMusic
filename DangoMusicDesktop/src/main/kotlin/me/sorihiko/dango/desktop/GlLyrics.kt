package me.sorihiko.dango.desktop

import com.sun.jna.Pointer
import com.sun.jna.platform.win32.GDI32
import com.sun.jna.platform.win32.Kernel32
import com.sun.jna.platform.win32.User32
import com.sun.jna.platform.win32.WinDef.HBITMAP
import com.sun.jna.platform.win32.WinDef.HDC
import com.sun.jna.platform.win32.WinDef.HWND
import com.sun.jna.platform.win32.WinDef.POINT
import com.sun.jna.platform.win32.WinGDI
import com.sun.jna.platform.win32.WinNT.HANDLE
import com.sun.jna.platform.win32.WinUser
import com.sun.jna.ptr.PointerByReference
import org.joml.Matrix4f
import org.joml.Vector4f
import org.lwjgl.glfw.GLFW
import org.lwjgl.glfw.GLFWNativeWin32
import org.lwjgl.opengl.GL
import org.lwjgl.opengl.GL11
import org.lwjgl.opengl.GL12
import org.lwjgl.opengl.GL15
import org.lwjgl.opengl.GL20
import org.lwjgl.opengl.GL30
import org.lwjgl.system.MemoryStack
import org.lwjgl.system.MemoryUtil
import java.awt.BasicStroke
import java.awt.Color
import java.awt.GraphicsEnvironment
import java.awt.Rectangle
import java.awt.geom.Ellipse2D
import java.awt.image.BufferedImage
import java.nio.ByteBuffer
import java.util.concurrent.locks.LockSupport
import javax.swing.SwingUtilities
import kotlin.math.ceil
import kotlin.math.floor

/** The lyric scene is rendered offscreen. Windows composites only its visible bounds. */
internal object GlLyrics {
    @Volatile private var closing = false
    private var thread: Thread? = null

    fun start() {
        if (thread != null) return
        closing = false
        thread = Thread(::runGl, "Dango-GL-Lyrics").apply { isDaemon = true; start() }
    }

    fun close() {
        closing = true
    }

    private fun runGl() {
        var context = 0L
        var overlay = 0L
        var layer: LayerSurface? = null
        var renderer: Renderer? = null
        var fallback = false
        var clickListener: DesktopLyricFocus? = null
        try {
            check(GLFW.glfwInit()) { "glfwInit" }
            GLFW.glfwDefaultWindowHints()
            GLFW.glfwWindowHint(GLFW.GLFW_VISIBLE, GLFW.GLFW_FALSE)
            GLFW.glfwWindowHint(GLFW.GLFW_CONTEXT_VERSION_MAJOR, 3)
            GLFW.glfwWindowHint(GLFW.GLFW_CONTEXT_VERSION_MINOR, 3)
            GLFW.glfwWindowHint(GLFW.GLFW_OPENGL_PROFILE, GLFW.GLFW_OPENGL_CORE_PROFILE)
            context = GLFW.glfwCreateWindow(1, 1, "Dango Lyrics Renderer", 0, 0)
            check(context != 0L) { "OpenGL 3.3" }
            GLFW.glfwMakeContextCurrent(context)
            GL.createCapabilities()

            GLFW.glfwDefaultWindowHints()
            GLFW.glfwWindowHint(GLFW.GLFW_CLIENT_API, GLFW.GLFW_NO_API)
            GLFW.glfwWindowHint(GLFW.GLFW_VISIBLE, GLFW.GLFW_FALSE)
            GLFW.glfwWindowHint(GLFW.GLFW_FOCUSED, GLFW.GLFW_FALSE)
            GLFW.glfwWindowHint(GLFW.GLFW_FOCUS_ON_SHOW, GLFW.GLFW_FALSE)
            GLFW.glfwWindowHint(GLFW.GLFW_DECORATED, GLFW.GLFW_FALSE)
            GLFW.glfwWindowHint(GLFW.GLFW_FLOATING, GLFW.GLFW_TRUE)
            GLFW.glfwWindowHint(GLFW.GLFW_RESIZABLE, GLFW.GLFW_FALSE)
            overlay = GLFW.glfwCreateWindow(1, 1, "Dango Lyrics GL", 0, 0)
            check(overlay != 0L) { "歌词窗口" }
            layer = LayerSurface(overlay)
            renderer = Renderer()
            var area = GraphicsEnvironment.getLocalGraphicsEnvironment().maximumWindowBounds
            var nextFrame = System.nanoTime()
            println("[GL] 桌面 3D 歌词已就绪")
            while (!closing && !GLFW.glfwWindowShouldClose(overlay)) {
                GLFW.glfwPollEvents()
                val now = System.nanoTime()
                if (!DesktopLyricsPreference.enabled) {
                    clickListener?.let {
                        it.close()
                        clickListener = null
                        LyricEngine.hide()
                        layer.hide()
                    }
                } else {
                    (clickListener ?: DesktopLyricFocus().also { clickListener = it }).poll()?.let {
                        area = it.workArea
                        LyricEngine.moveFocus(
                            (it.point.x - area.x).toFloat() / area.width,
                            (it.point.y - area.y).toFloat() / area.height,
                            now,
                        )
                    }
                    LyricEngine.tick(now)
                    val pulse = LyricEngine.pulseProgress(now)
                    if (pulse < 1f || (!DesktopDstBridge.showInGame && LyricEngine.hasVisibleLyrics)) {
                        render(renderer, layer, area, now, pulse)
                    } else {
                        layer.hide()
                    }
                }
                nextFrame += 16_666_667L
                val remaining = nextFrame - System.nanoTime()
                if (remaining > 0L) LockSupport.parkNanos(remaining)
                else if (remaining < -45_000_000L) nextFrame = System.nanoTime()
            }
        } catch (error: Exception) {
            System.err.println("[GL] 桌面歌词切换到 Java2D: " + error.message)
            error.printStackTrace()
            fallback = !closing
        } catch (error: LinkageError) {
            System.err.println("[GL] OpenGL 运行库不可用: " + error.message)
            fallback = !closing
        } finally {
            clickListener?.close()
            layer?.close()
            renderer?.close()
            if (overlay != 0L) GLFW.glfwDestroyWindow(overlay)
            if (context != 0L) GLFW.glfwDestroyWindow(context)
            if (context != 0L || overlay != 0L) GLFW.glfwTerminate()
            if (fallback) SwingUtilities.invokeLater { DesktopLyrics3D.start() }
        }
    }

    private fun render(renderer: Renderer, layer: LayerSurface, area: Rectangle, now: Long, pulse: Float) {
        val w = area.width
        val h = area.height
        if (w <= 0 || h <= 0) return
        renderer.begin(w, h)
        val position = LyricEngine.positionMs
        if (pulse < 1f) {
            val focus = LyricEngine.focus
            val size = pulseDiameter(pulse) * (h / 1000f).coerceIn(0.8f, 1.45f)
            renderer.plane(focus.x * w, focus.y * h, 20f, 0f, 0f)
            renderer.sprite(pulseImage, 0f, 0f, size, size, pulseOpacity(pulse))
        }

        for (verse in LyricEngine.verses.sortedByDescending { it.depth }) {
            val layout = LyricEngine.layout(verse, w, h)
            val pose = LyricEngine.pose(verse, layout, w, h, now)
            if (pose.alpha <= 0.008f) continue
            renderer.plane(pose.x, pose.y, pose.depth, pose.yaw, pose.pitch)
            for (letter in layout.letters) {
                val motion = LyricEngine.letterMotion(verse, letter.index, position) ?: continue
                val opacity = pose.alpha * motion.alpha
                if (opacity <= 0.008f) continue
                val scale = pose.scale * motion.scale
                val x = letter.x + letter.image.width * motion.offsetX
                val y = letter.y + letter.image.height * motion.offsetY
                renderer.sprite(letter.image, x * pose.scale, y * pose.scale,
                    letter.image.width * scale, letter.image.height * scale, opacity)
            }
        }

        val crop = renderer.visibleBounds()
        val exclusion = DesktopWindow.lyricExclusion?.intersection(area)?.takeUnless { it.isEmpty }
            ?.apply { translate(-area.x, -area.y) }
        if (crop == null || exclusion?.contains(crop) == true) {
            layer.hide()
        } else {
            if (exclusion != null && exclusion.intersects(crop)) {
                GL11.glEnable(GL11.GL_SCISSOR_TEST)
                GL11.glScissor(exclusion.x, h - exclusion.y - exclusion.height, exclusion.width, exclusion.height)
                GL11.glClear(GL11.GL_COLOR_BUFFER_BIT)
                GL11.glDisable(GL11.GL_SCISSOR_TEST)
            }
            layer.present(area, crop)
        }
    }

    private class LayerSurface(window: Long) : AutoCloseable {
        private val user = User32.INSTANCE
        private val gdi = GDI32.INSTANCE
        private val hwnd = HWND(Pointer(GLFWNativeWin32.glfwGetWin32Window(window)))
        private val dc: HDC = checkNotNull(gdi.CreateCompatibleDC(null))
        private var bitmap: HBITMAP? = null
        private var original: HANDLE? = null
        private var pixels: ByteBuffer? = null
        private var width = 0
        private var height = 0

        private val blend = WinUser.BLENDFUNCTION().apply {
            SourceConstantAlpha = 255.toByte()
            AlphaFormat = 1
        }

        init {
            makeLyricOverlayClickThrough(hwnd)
        }

        fun present(area: Rectangle, crop: Rectangle) {
            if (width != crop.width || height != crop.height) resize(crop.width, crop.height)
            // Positive DIB height and OpenGL both store the bottom row first.
            GL11.glReadPixels(crop.x, area.height - crop.y - height, width, height,
                GL12.GL_BGRA, GL11.GL_UNSIGNED_BYTE, checkNotNull(pixels))
            val size = WinUser.SIZE().apply {
                cx = width
                cy = height
            }
            val point = POINT(area.x + crop.x, area.y + crop.y)
            check(user.UpdateLayeredWindow(hwnd, null, point, size, dc, POINT(), 0, blend, WinUser.ULW_ALPHA)) {
                "UpdateLayeredWindow: " + Kernel32.INSTANCE.GetLastError()
            }
            // Explorer can temporarily hide the overlay when switching to the desktop.
            if (!user.IsWindowVisible(hwnd)) user.ShowWindow(hwnd, WinUser.SW_SHOWNOACTIVATE)
        }

        fun hide() {
            if (user.IsWindowVisible(hwnd)) user.ShowWindow(hwnd, WinUser.SW_HIDE)
        }

        private fun resize(w: Int, h: Int) {
            val info = WinGDI.BITMAPINFO()
            info.bmiHeader.apply {
                biSize = size()
                biWidth = w
                biHeight = h
                biPlanes = 1
                biBitCount = 32
                biCompression = WinGDI.BI_RGB
            }
            val address = PointerByReference()
            val next = checkNotNull(gdi.CreateDIBSection(dc, info, WinGDI.DIB_RGB_COLORS, address, null, 0))
            val previous = gdi.SelectObject(dc, next)
            if (bitmap == null) original = previous else gdi.DeleteObject(bitmap)
            bitmap = next
            pixels = MemoryUtil.memByteBuffer(Pointer.nativeValue(address.value), w * h * 4)
            width = w
            height = h
        }

        override fun close() {
            hide()
            original?.let { gdi.SelectObject(dc, it) }
            bitmap?.let(gdi::DeleteObject)
            gdi.DeleteDC(dc)
        }
    }

    private class Renderer : AutoCloseable {
        private val program = shaderProgram()
        private val projectionUniform = GL20.glGetUniformLocation(program, "projection")
        private val modelUniform = GL20.glGetUniformLocation(program, "model")
        private val opacityUniform = GL20.glGetUniformLocation(program, "opacity")
        private val vao = GL30.glGenVertexArrays()
        private val vbo = GL15.glGenBuffers()
        private val fbo = GL30.glGenFramebuffers()
        private val color = GL11.glGenTextures()

        private val textures = object : LinkedHashMap<BufferedImage, Int>(32, 0.75f, true) {
            override fun removeEldestEntry(eldest: MutableMap.MutableEntry<BufferedImage, Int>?): Boolean {
                if (size <= 140 || eldest == null) return false
                GL11.glDeleteTextures(eldest.value)
                return true
            }
        }
        private val projection = Matrix4f()
        private val model = Matrix4f()
        private val plane = Matrix4f()
        private var planeUnit = 1f
        private val projected = Vector4f()
        private var width = 0
        private var height = 0
        private var focal = 1f
        private var left = 0f
        private var top = 0f
        private var right = 0f
        private var bottom = 0f

        init {
            GL30.glBindVertexArray(vao)
            GL15.glBindBuffer(GL15.GL_ARRAY_BUFFER, vbo)
            GL15.glBufferData(GL15.GL_ARRAY_BUFFER, QUAD, GL15.GL_STATIC_DRAW)
            GL20.glEnableVertexAttribArray(0)
            GL20.glVertexAttribPointer(0, 2, GL11.GL_FLOAT, false, 16, 0L)
            GL20.glEnableVertexAttribArray(1)
            GL20.glVertexAttribPointer(1, 2, GL11.GL_FLOAT, false, 16, 8L)
        }

        fun begin(w: Int, h: Int) {
            GL30.glBindFramebuffer(GL30.GL_FRAMEBUFFER, fbo)
            if (width != w || height != h) {
                width = w
                height = h
                focal = LyricEngine.focal(h)
                projection.setPerspective(Math.toRadians(LyricEngine.FOV_DEG).toFloat(), w.toFloat() / h, 0.2f, 100f)
                GL11.glBindTexture(GL11.GL_TEXTURE_2D, color)
                GL11.glTexImage2D(GL11.GL_TEXTURE_2D, 0, GL11.GL_RGBA8, w, h,
                    0, GL11.GL_RGBA, GL11.GL_UNSIGNED_BYTE, null as ByteBuffer?)
                GL30.glFramebufferTexture2D(GL30.GL_FRAMEBUFFER, GL30.GL_COLOR_ATTACHMENT0, GL11.GL_TEXTURE_2D, color, 0)
                check(GL30.glCheckFramebufferStatus(GL30.GL_FRAMEBUFFER) == GL30.GL_FRAMEBUFFER_COMPLETE) { "GL framebuffer" }
            }
            left = w.toFloat()
            top = h.toFloat()
            right = 0f
            bottom = 0f
            GL11.glViewport(0, 0, w, h)
            GL11.glClearColor(0f, 0f, 0f, 0f)
            GL11.glClear(GL11.GL_COLOR_BUFFER_BIT)
            GL11.glEnable(GL11.GL_BLEND)
            GL11.glBlendFunc(GL11.GL_ONE, GL11.GL_ONE_MINUS_SRC_ALPHA)
            GL20.glUseProgram(program)
            GL30.glBindVertexArray(vao)
            MemoryStack.stackPush().use { stack ->
                GL20.glUniformMatrix4fv(projectionUniform, false, projection.get(stack.mallocFloat(16)))
            }
        }

        fun plane(x: Float, y: Float, depth: Float, yaw: Float, pitch: Float) {
            planeUnit = depth / focal
            plane.translation((x - width * 0.5f) * planeUnit, (height * 0.5f - y) * planeUnit, -depth)
                .rotateY(yaw)
                .rotateX(pitch)
        }

        fun sprite(image: BufferedImage, x: Float, y: Float, w: Float, h: Float, opacity: Float) {
            model.set(plane).translate(x * planeUnit, -y * planeUnit, 0f)
                .scale(w * planeUnit, h * planeUnit, 1f)
            GL11.glBindTexture(GL11.GL_TEXTURE_2D, textures.getOrPut(image) { upload(image) })
            MemoryStack.stackPush().use { stack ->
                GL20.glUniformMatrix4fv(modelUniform, false, model.get(stack.mallocFloat(16)))
            }
            GL20.glUniform1f(opacityUniform, opacity)
            GL11.glDrawArrays(GL11.GL_TRIANGLE_STRIP, 0, 4)

            for (i in QUAD.indices step 4) {
                projected.set(QUAD[i], QUAD[i + 1], 0f, 1f)
                model.transform(projected)
                projection.transform(projected)
                if (projected.w > 0f) {
                    val sx = (projected.x / projected.w + 1f) * width * 0.5f
                    val sy = (1f - projected.y / projected.w) * height * 0.5f
                    left = minOf(left, sx)
                    top = minOf(top, sy)
                    right = maxOf(right, sx)
                    bottom = maxOf(bottom, sy)
                }
            }
        }

        fun visibleBounds(): Rectangle? {
            if (left >= right || top >= bottom) return null
            // Align the crop to avoid reallocating the DIB on every pixel of movement.
            val l = ((floor(left).toInt() - 4) and -32).coerceAtLeast(0)
            val t = ((floor(top).toInt() - 4) and -32).coerceAtLeast(0)
            val r = ((ceil(right).toInt() + 35) and -32).coerceAtMost(width)
            val b = ((ceil(bottom).toInt() + 35) and -32).coerceAtMost(height)
            if (r <= l || b <= t) return null
            return Rectangle(l, t, r - l, b - t)
        }

        private fun upload(image: BufferedImage): Int {
            val id = GL11.glGenTextures()
            GL11.glBindTexture(GL11.GL_TEXTURE_2D, id)
            GL11.glTexParameteri(GL11.GL_TEXTURE_2D, GL11.GL_TEXTURE_MIN_FILTER, GL11.GL_LINEAR)
            GL11.glTexParameteri(GL11.GL_TEXTURE_2D, GL11.GL_TEXTURE_MAG_FILTER, GL11.GL_LINEAR)
            GL11.glTexParameteri(GL11.GL_TEXTURE_2D, GL11.GL_TEXTURE_WRAP_S, GL12.GL_CLAMP_TO_EDGE)
            GL11.glTexParameteri(GL11.GL_TEXTURE_2D, GL11.GL_TEXTURE_WRAP_T, GL12.GL_CLAMP_TO_EDGE)
            val rgb = image.getRGB(0, 0, image.width, image.height, null, 0, image.width)
            val data = MemoryUtil.memAlloc(rgb.size * 4)
            try {
                // Filter premultiplied colors to preserve highlights between opaque and clear pixels.
                for (pixel in rgb) {
                    val alpha = pixel ushr 24
                    val red = ((pixel ushr 16 and 0xff) * alpha + 127) / 255
                    val green = ((pixel ushr 8 and 0xff) * alpha + 127) / 255
                    val blue = ((pixel and 0xff) * alpha + 127) / 255
                    data.put(red.toByte())
                    data.put(green.toByte())
                    data.put(blue.toByte())
                    data.put(alpha.toByte())
                }
                data.flip()
                GL11.glTexImage2D(GL11.GL_TEXTURE_2D, 0, GL11.GL_RGBA8, image.width, image.height,
                    0, GL11.GL_RGBA, GL11.GL_UNSIGNED_BYTE, data)
            } finally {
                MemoryUtil.memFree(data)
            }
            return id
        }

        override fun close() {
            GL11.glDeleteTextures(textures.values.toIntArray())
            GL11.glDeleteTextures(color)
            GL30.glDeleteFramebuffers(fbo)
            GL15.glDeleteBuffers(vbo)
            GL30.glDeleteVertexArrays(vao)
            GL20.glDeleteProgram(program)
        }
    }

    private fun shaderProgram(): Int {
        fun compile(type: Int, source: String): Int {
            val shader = GL20.glCreateShader(type)
            GL20.glShaderSource(shader, source)
            GL20.glCompileShader(shader)
            check(GL20.glGetShaderi(shader, GL20.GL_COMPILE_STATUS) == GL11.GL_TRUE) { GL20.glGetShaderInfoLog(shader) }
            return shader
        }
        val vertex = compile(GL20.GL_VERTEX_SHADER, VERT)
        val fragment = compile(GL20.GL_FRAGMENT_SHADER, FRAG)
        val program = GL20.glCreateProgram()
        GL20.glAttachShader(program, vertex)
        GL20.glAttachShader(program, fragment)
        GL20.glLinkProgram(program)
        GL20.glDeleteShader(vertex)
        GL20.glDeleteShader(fragment)
        check(GL20.glGetProgrami(program, GL20.GL_LINK_STATUS) == GL11.GL_TRUE) { GL20.glGetProgramInfoLog(program) }
        return program
    }

    private val QUAD = floatArrayOf(
        -0.5f, -0.5f, 0f, 1f,
         0.5f, -0.5f, 1f, 1f,
        -0.5f,  0.5f, 0f, 0f,
         0.5f,  0.5f, 1f, 0f,
    )

    private const val VERT = """
#version 330 core
layout(location=0) in vec2 point;
layout(location=1) in vec2 texCoord;
uniform mat4 projection;
uniform mat4 model;
out vec2 uv;
void main() {
    gl_Position = projection * model * vec4(point, 0.0, 1.0);
    uv = texCoord;
}
"""

    private const val FRAG = """
#version 330 core
in vec2 uv;
uniform sampler2D image;
uniform float opacity;
out vec4 fragColor;
void main() {
    fragColor = texture(image, uv) * opacity;
}
"""
}

internal fun pulseDiameter(t: Float): Float = 21f + (1f - (1f - t) * (1f - t)) * 92f

internal fun pulseOpacity(t: Float): Float = (1f - t * t) * (1f - t) * 0.92f

internal val pulseImage: BufferedImage by lazy {
    BufferedImage(128, 128, BufferedImage.TYPE_INT_ARGB).apply {
        val g = createGraphics()
        try {
            J2dCanvas.applyHints(g)
            val ring = Ellipse2D.Float(13f, 13f, 102f, 102f)
            for (i in 5 downTo 1) {
                g.stroke = BasicStroke(i * 3f)
                g.color = Color(110, 166, 255, 11 + (5 - i) * 5)
                g.draw(ring)
            }
            g.stroke = BasicStroke(5f)
            g.color = Color(25, 58, 110, 170)
            g.draw(ring)
            g.stroke = BasicStroke(2.5f)
            g.color = Color(231, 249, 255, 244)
            g.draw(ring)
            g.color = Color(220, 240, 255, 192)
            g.fill(Ellipse2D.Float(59f, 59f, 10f, 10f))
        } finally {
            g.dispose()
        }
    }
}
