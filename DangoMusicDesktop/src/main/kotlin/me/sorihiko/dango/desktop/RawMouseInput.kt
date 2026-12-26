package me.sorihiko.dango.desktop

import com.sun.jna.Memory
import com.sun.jna.Native
import com.sun.jna.Pointer
import com.sun.jna.platform.win32.Kernel32
import com.sun.jna.platform.win32.User32
import com.sun.jna.platform.win32.WinDef.HINSTANCE
import com.sun.jna.platform.win32.WinDef.HWND
import com.sun.jna.platform.win32.WinDef.POINT
import com.sun.jna.platform.win32.WinUser
import com.sun.jna.ptr.IntByReference
import com.sun.jna.win32.StdCallLibrary
import java.lang.ref.Reference

/** Receives physical mouse presses even when the player is in the background. */
internal class RawMouseInput(private val press: (Int, Int) -> Unit) : AutoCloseable {
    private interface RawInputApi : StdCallLibrary {
        fun RegisterRawInputDevices(devices: Pointer, count: Int, size: Int): Boolean
        fun GetRawInputData(input: Pointer, kind: Int, buffer: Pointer, size: IntByReference, headerSize: Int): Int
    }

    private val kernel = Kernel32.INSTANCE
    private val user = User32.INSTANCE
    private val api = Native.load("user32", RawInputApi::class.java)
    private val className = "DangoRawMouse" + kernel.GetCurrentThreadId()
    private val instance = HINSTANCE().apply { pointer = kernel.GetModuleHandle(null).pointer }
    private val headerSize = 8 + Native.POINTER_SIZE * 2
    private val buffer = Memory((headerSize + 48).toLong())
    private val bytes = IntByReference()
    private val cursor = POINT()
    private var window: HWND? = null
    private var registered = false
    private val windowProc = WinUser.WindowProc { hwnd, message, wParam, lParam ->
        if (message == WM_INPUT && mouseDown(Pointer(lParam.toLong())) && user.GetCursorPos(cursor)) {
            press(cursor.x, cursor.y)
        }
        user.DefWindowProc(hwnd, message, wParam, lParam)
    }

    fun open(): Boolean {
        val cls = WinUser.WNDCLASSEX().apply {
            lpszClassName = className
            hInstance = instance
            lpfnWndProc = windowProc
        }
        if (user.RegisterClassEx(cls).toInt() == 0) return false
        window = user.CreateWindowEx(0, className, className, 0, 0, 0, 0, 0,
            HWND(Pointer.createConstant(-3L)), null, instance, null)
        val hwnd = window ?: return false
        registered = register(RIDEV_INPUTSINK, hwnd)
        return registered
    }

    private fun register(flags: Int, hwnd: HWND?): Boolean =
        Memory((8 + Native.POINTER_SIZE).toLong()).use { device ->
            device.setShort(0L, 1) // Generic Desktop usage page
            device.setShort(2L, 2) // Mouse
            device.setInt(4L, flags)
            device.setPointer(8L, hwnd?.pointer)
            api.RegisterRawInputDevices(device, 1, device.size().toInt())
        }

    private fun mouseDown(input: Pointer): Boolean {
        bytes.value = buffer.size().toInt()
        val read = api.GetRawInputData(input, RID_INPUT, buffer, bytes, headerSize)
        // RAWMOUSE's usButtonFlags is the first short in its DWORD-aligned button union.
        val buttonFlagsOffset = headerSize + 4L
        return read >= buttonFlagsOffset + 2 && buffer.getInt(0L) == RIM_TYPEMOUSE &&
            buffer.getShort(buttonFlagsOffset).toInt() and RI_MOUSE_LEFT_BUTTON_DOWN != 0
    }

    override fun close() {
        if (registered) register(RIDEV_REMOVE, null)
        window?.let(user::DestroyWindow)
        user.UnregisterClass(className, instance)
        buffer.close()
        Reference.reachabilityFence(windowProc)
    }

    private companion object {
        const val WM_INPUT = 0x00FF
        const val RIDEV_INPUTSINK = 0x100
        const val RIDEV_REMOVE = 0x01
        const val RID_INPUT = 0x10000003
        const val RIM_TYPEMOUSE = 0
        const val RI_MOUSE_LEFT_BUTTON_DOWN = 0x01
    }
}
