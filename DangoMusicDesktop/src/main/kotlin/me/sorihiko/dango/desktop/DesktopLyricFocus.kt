package me.sorihiko.dango.desktop

import com.sun.jna.Native
import com.sun.jna.Pointer
import com.sun.jna.platform.win32.Kernel32
import com.sun.jna.platform.win32.User32
import com.sun.jna.platform.win32.WinDef.HINSTANCE
import com.sun.jna.platform.win32.WinDef.HWND
import com.sun.jna.platform.win32.WinDef.LPARAM
import com.sun.jna.platform.win32.WinDef.POINT
import com.sun.jna.platform.win32.WinDef.WPARAM
import com.sun.jna.platform.win32.WinUser
import com.sun.jna.win32.StdCallLibrary
import java.awt.Point
import java.awt.Rectangle
import java.lang.ref.Reference
import java.util.concurrent.ConcurrentLinkedQueue
import kotlin.math.abs

/** Observes a desktop click without taking focus or intercepting input. */
internal class DesktopLyricFocus : AutoCloseable {
    data class Click(val point: Point, val workArea: Rectangle)
    private data class Press(val point: POINT.ByValue, val hit: HWND?, val atNanos: Long)

    private val user = User32.INSTANCE
    private val pointer = POINT()
    private val pending = ConcurrentLinkedQueue<Press>()
    @Volatile private var hookThreadId = 0
    @Volatile private var closed = false
    private var lastNativeNanos = 0L
    private var down = false
    private var lastNativePress: Press? = null

    private val reader = Thread(::readClicks, "Dango-DesktopClicks").apply {
        isDaemon = true
        start()
    }

    private fun readClicks() {
        val kernel = Kernel32.INSTANCE
        val message = WinUser.MSG()
        val callback = WinUser.LowLevelMouseProc { code, kind, event ->
            if (code == 0 && kind.toInt() == WM_LBUTTONDOWN) recordPress(event.pt.x, event.pt.y)
            user.CallNextHookEx(null, code, kind, LPARAM(Pointer.nativeValue(event.pointer)))
        }
        // Create the message queue before publishing the thread ID for close().
        user.PeekMessage(message, null, 0, 0, 0)
        hookThreadId = kernel.GetCurrentThreadId()
        if (closed) return
        val module = HINSTANCE().apply { pointer = kernel.GetModuleHandle(null).pointer }
        RawMouseInput(::recordPress).use { raw ->
            val hasRawInput = raw.open()
            val hook = user.SetWindowsHookEx(WinUser.WH_MOUSE_LL, callback, module, 0)
            if (!hasRawInput && hook == null) return
            try {
                while (!closed && user.GetMessage(message, null, 0, 0) > 0) {
                    user.TranslateMessage(message)
                    user.DispatchMessage(message)
                }
            } finally {
                if (hook != null) user.UnhookWindowsHookEx(hook)
                Reference.reachabilityFence(callback)
            }
        }
    }

    private fun recordPress(x: Int, y: Int) {
        val now = System.nanoTime()
        val previous = lastNativePress
        if (previous != null && now - previous.atNanos < 32_000_000L &&
            abs(x - previous.point.x) <= 2 && abs(y - previous.point.y) <= 2) return
        val point = POINT.ByValue(x, y)
        val hit = lyricWindows.WindowFromPoint(point)
        val press = Press(point, hit ?: user.GetForegroundWindow()?.takeIf(::isDesktop), now)
        lastNativePress = press
        pending.add(press)
    }

    override fun close() {
        closed = true
        val id = hookThreadId
        if (id != 0) user.PostThreadMessage(id, 0x0012 /* WM_QUIT */, WPARAM(0), LPARAM(0))
        reader.join(250)
    }

    fun poll(): Click? {
        // Keep sampling as a fallback: Windows can drop a low-level hook after a timeout.
        val sampled = pollButton()
        var lastDesktopPress: Click? = null
        while (true) {
            val press = pending.poll() ?: break
            lastNativeNanos = press.atNanos
            desktopClick(press.point, press.hit)?.let { lastDesktopPress = it }
        }
        if (lastDesktopPress != null) return lastDesktopPress
        if (sampled == null || (lastNativeNanos != 0L && System.nanoTime() - lastNativeNanos < 80_000_000L)) return null
        return desktopClick(sampled, lyricWindows.WindowFromPoint(sampled))
    }

    private fun desktopClick(point: POINT.ByValue, hit: HWND?): Click? {
        if (hit == null || !isDesktop(hit)) return null
        val monitor = user.MonitorFromPoint(point, WinUser.MONITOR_DEFAULTTONULL) ?: return null
        val info = WinUser.MONITORINFO()
        if (!user.GetMonitorInfo(monitor, info).booleanValue()) return null
        val work = info.rcWork.toRectangle()
        if (work.isEmpty) return null
        val screenPoint = Point(point.x.coerceIn(work.x, work.x + work.width - 1),
            point.y.coerceIn(work.y, work.y + work.height - 1))
        return Click(screenPoint, work)
    }

    private fun pollButton(): POINT.ByValue? {
        val pressed = user.GetAsyncKeyState(VK_LBUTTON) < 0
        val firstPress = pressed && !down
        down = pressed
        if (!firstPress || !user.GetCursorPos(pointer)) return null
        return POINT.ByValue(pointer.x, pointer.y)
    }

    private fun isDesktop(hit: HWND): Boolean {
        if (hit == user.GetDesktopWindow()) return true
        val root = user.GetAncestor(hit, WinUser.GA_ROOT) ?: hit
        return windowClass(root) in DESKTOP_CLASSES
    }

    private fun windowClass(handle: HWND?): String {
        if (handle == null) return ""
        val className = CharArray(128)
        val count = user.GetClassName(handle, className, className.size)
        return String(className, 0, count)
    }
}

private interface LyricWindows : StdCallLibrary {
    fun WindowFromPoint(point: POINT.ByValue): HWND?
    fun EnableWindow(hwnd: HWND, enable: Boolean): Boolean
}

private val lyricWindows: LyricWindows by lazy { Native.load("user32", LyricWindows::class.java) }

private const val VK_LBUTTON = 0x01
private const val WM_LBUTTONDOWN = 0x0201
private const val WS_EX_APPWINDOW = 0x00040000
private const val WS_EX_NOACTIVATE = 0x08000000
private const val WS_EX_TOOLWINDOW = 0x00000080
private val DESKTOP_CLASSES = setOf("Progman", "WorkerW")

internal fun makeLyricOverlayClickThrough(hwnd: HWND) {
    val user = User32.INSTANCE
    val style = user.GetWindowLong(hwnd, WinUser.GWL_EXSTYLE)
    // Clear GLFW's app-window flag before the overlay is shown so it has no taskbar button.
    val overlayStyle = (style and WS_EX_APPWINDOW.inv()) or
        WinUser.WS_EX_LAYERED or WinUser.WS_EX_TRANSPARENT or WS_EX_NOACTIVATE or WS_EX_TOOLWINDOW
    user.SetWindowLong(hwnd, WinUser.GWL_EXSTYLE, overlayStyle)
    // WindowFromPoint skips disabled windows, including the visible part of this overlay.
    lyricWindows.EnableWindow(hwnd, false)
}
