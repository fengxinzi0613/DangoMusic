package me.sorihiko.dango.desktop

import java.io.IOException
import java.nio.file.AtomicMoveNotSupportedException
import java.nio.file.Files
import java.nio.file.Path
import java.nio.file.StandardCopyOption.ATOMIC_MOVE
import java.nio.file.StandardCopyOption.REPLACE_EXISTING

internal object DesktopLyricsPreference {
    @Volatile var enabled = true
        private set
    private var file: Path? = null

    fun load(configDir: Path) {
        val path = configDir.resolve("desktop-lyrics.enabled")
        file = path
        enabled = !Files.isRegularFile(path) || runCatching { Files.readString(path).trim() != "false" }.getOrDefault(true)
    }

    fun set(value: Boolean) {
        if (enabled == value) return
        enabled = value
        val path = file ?: return
        try {
            val temporary = Files.createTempFile(path.parent, "desktop-lyrics-", ".tmp")
            try {
                Files.writeString(temporary, value.toString() + "\n")
                try {
                    Files.move(temporary, path, ATOMIC_MOVE, REPLACE_EXISTING)
                } catch (_: AtomicMoveNotSupportedException) {
                    Files.move(temporary, path, REPLACE_EXISTING)
                }
            } finally {
                Files.deleteIfExists(temporary)
            }
        } catch (error: IOException) {
            System.err.println("[Dango] 无法保存桌面歌词设置: " + error.message)
        }
    }
}
