package me.sorihiko.dango.desktop

import com.sun.jna.Platform
import com.sun.jna.platform.win32.Kernel32
import com.sun.jna.platform.win32.WinBase
import com.sun.jna.platform.win32.WinError
import com.sun.jna.platform.win32.WinNT.HANDLE

/** 同一 Windows 会话中再次启动时，用事件唤回现有窗口。 */
internal class DesktopInstance(private val name: String) {
    private var mutex: HANDLE? = null
    private var activation: HANDLE? = null

    fun claim(): Boolean {
        if (!Platform.isWindows()) return true
        val windows = Kernel32.INSTANCE
        // 先创建自动复位事件，启动期间发出的唤回请求会等主窗口准备好。
        val event = windows.CreateEvent(null, false, false, "$name.Activate") ?: return true
        val handle = windows.CreateMutex(null, false, "$name.Instance")
        val alreadyRunning = windows.GetLastError() == WinError.ERROR_ALREADY_EXISTS
        if (handle == null || alreadyRunning) {
            if (alreadyRunning) windows.SetEvent(event)
            if (handle != null) windows.CloseHandle(handle)
            windows.CloseHandle(event)
            return !alreadyRunning
        }
        activation = event
        mutex = handle
        return true
    }

    fun listen(restore: () -> Unit) {
        val event = activation ?: return
        Thread({
            val windows = Kernel32.INSTANCE
            while (windows.WaitForSingleObject(event, WinBase.INFINITE) == WinBase.WAIT_OBJECT_0) {
                restore()
            }
        }, "Dango-Window-Activation").apply { isDaemon = true }.start()
    }

    fun releaseOnStartupFailure() {
        activation?.let { Kernel32.INSTANCE.CloseHandle(it) }
        mutex?.let { Kernel32.INSTANCE.CloseHandle(it) }
        activation = null
        mutex = null
    }
}

