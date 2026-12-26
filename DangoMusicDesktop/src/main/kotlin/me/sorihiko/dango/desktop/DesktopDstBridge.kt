package me.sorihiko.dango.desktop

import com.google.gson.Gson
import java.math.BigDecimal
import com.google.gson.JsonObject
import com.google.gson.JsonParseException
import com.google.gson.JsonParser
import com.sun.jna.platform.win32.Shell32Util
import com.sun.jna.platform.win32.ShlObj
import com.sun.jna.platform.win32.User32
import com.sun.jna.ptr.IntByReference
import me.sorihiko.dango.lyrics.Lyrics
import me.sorihiko.dango.music.MusicPlayer
import me.sorihiko.dango.music.SoundTuning
import java.io.IOException
import java.nio.channels.FileChannel
import java.nio.channels.FileLock
import java.nio.channels.OverlappingFileLockException
import java.nio.file.AccessDeniedException
import java.nio.file.AtomicMoveNotSupportedException
import java.nio.file.Files
import java.nio.file.Path
import java.nio.file.StandardCopyOption.ATOMIC_MOVE
import java.nio.file.StandardCopyOption.REPLACE_EXISTING
import java.nio.file.StandardOpenOption.CREATE
import java.nio.file.StandardOpenOption.WRITE
import java.util.Locale
import java.util.UUID
import java.util.concurrent.Executors
import java.util.concurrent.TimeUnit

/** The desktop player owns playback. DST reads its clock and sends control commands. */
internal object DesktopDstBridge {
    enum class Status(val label: String) {
        WAITING("DST 等待进入世界"), CONNECTED("DST 已连接"), BUSY("DST 播放器占用"), ERROR("DST 连接失败"),
    }

    @Volatile var status = Status.WAITING
        private set

    @Volatile var showInGame = false
        private set

    private var started = false
    private var connection: DstFileSession? = null
    private var nextDiscovery = 0L
    private var target: Path? = null
    private var sync = 0L

    /** 诊断：把本进程的令牌组和 user.home 写进日志，用来判断是不是被沙箱组套住了 */
    private fun dumpIdentity() {
        runCatching {
            val text = StringBuilder()
            text.append("user.home=").append(System.getProperty("user.home"))
                .append(" | java=").append(System.getProperty("java.home")).append('\n')
            val process = ProcessBuilder("whoami", "/groups", "/fo", "csv", "/nh")
                .redirectErrorStream(true).start()
            text.append(process.inputStream.bufferedReader().readText())
            process.waitFor()
            text.append("--- net session ---\n")
            Files.writeString(
                Path.of("dst-bridge-id.log"), text.toString(),
                java.nio.file.StandardOpenOption.CREATE,
                java.nio.file.StandardOpenOption.TRUNCATE_EXISTING
            )
        }
    }

    @Synchronized
    fun start(override: Path?) {
        if (started) return
        started = true
        dumpIdentity()
        val scheduler = Executors.newSingleThreadScheduledExecutor { task ->
            Thread(task, "Dango-DST-Bridge").apply { isDaemon = true }
        }
        scheduler.scheduleWithFixedDelay({
            try {
                tick(override)
            } catch (error: Throwable) {
                // 打 Throwable 而不只是 IOException：别的运行时异常也会把调度线程打死，
                // 打死了以后 bridge 永远不动，界面上只会显示"连接失败"，看不出为什么。
                if (status != Status.ERROR) {
                    val text = "[Dango] DST bridge: " + error.javaClass.name + ": " + error.message
                    System.err.println(text)
                    // javaw 没有控制台，System.err 会丢；落到程序目录一份
                    runCatching {
                        Files.writeString(
                            Path.of("dst-bridge-error.log"),
                            text + System.lineSeparator() + error.stackTraceToString()
                        )
                    }
                }
                status = Status.ERROR
                showInGame = false
            }
        }, 0, 95, TimeUnit.MILLISECONDS)
    }

    private var lastLog = ""

    private fun logState(text: String) {
        if (text == lastLog) return
        lastLog = text
        runCatching {
            Files.writeString(
                Path.of("dst-bridge.log"),
                java.time.LocalTime.now().toString().take(8) + " " + text + System.lineSeparator(),
                java.nio.file.StandardOpenOption.CREATE,
                java.nio.file.StandardOpenOption.APPEND
            )
        }
    }

    private fun tick(override: Path?) {
        val now = System.currentTimeMillis()
        if (now >= nextDiscovery) {
            nextDiscovery = now + 900
            val desired = override ?: findProfile(now)
            if (desired != target) {
                connection?.close()
                connection = null
                target = desired
            }
            if (desired != null && connection == null) {
                connection = DstFileSession.open(desired)
                logState("open " + desired + " -> " + (connection != null))
            } else if (desired == null) {
                logState("no profile found (override=" + override + ")")
            }
            status = when {
                desired == null -> Status.WAITING
                connection == null -> Status.BUSY
                recentClient(desired, now) -> Status.CONNECTED
                else -> Status.WAITING
            }
            showInGame = status == Status.CONNECTED && dstInForeground()
            logState("status=" + status + " desired=" + desired)
        }
        val session = connection ?: return
        session.consume(::command)

        val track = MusicPlayer.shownTrack
        val position = MusicPlayer.shownPositionMs.coerceAtLeast(0)
        val duration = MusicPlayer.shownDurationMs.coerceAtLeast(0)
        val playback = MusicPlayer.shownState
        val lyrics = track?.let { LyricEngine.lyricsOf(it) }
        session.publish(mapOf(
            "source" to "desktop",
            "sync" to sync,
            "rate" to if (track != null && !MusicPlayer.external) SoundTuning.effective(track.key).speed else 1f,
            "status" to playback.name.lowercase(Locale.ROOT),
            "position" to position / 1000.0,
            "volume" to MusicPlayer.volume,
            "track" to track?.let {
                mapOf("id" to it.key, "title" to it.name, "artist" to it.artists.joinToString(" / "), "dur" to duration / 1000.0)
            },
            "lines" to lyricWindow(lyrics, position, duration),
            "err" to MusicPlayer.message.takeIf { playback == MusicPlayer.State.ERROR },
        ))
    }

    private fun command(name: String, arg: Double?) {
        when (name) {
            "toggle" -> MusicPlayer.togglePause()
            "pause" -> if (MusicPlayer.shownState == MusicPlayer.State.PLAYING) MusicPlayer.togglePause()
            "play" -> if (MusicPlayer.shownState == MusicPlayer.State.PAUSED) MusicPlayer.togglePause()
            "next" -> MusicPlayer.next()
            "prev" -> MusicPlayer.prev()
            "seek" -> if (arg != null) {
                MusicPlayer.seek((arg.coerceAtLeast(0.0) * 1000).toLong())
                sync++
            }
            "volume", "volume_delta" -> if (arg != null) {
                val value = if (name == "volume") arg else MusicPlayer.volume + arg
                MusicPlayer.volume = value.coerceIn(0.0, 1.0).toFloat()
            }
        }
    }

    private fun dstInForeground(): Boolean {
        val user32 = User32.INSTANCE
        val window = user32.GetForegroundWindow() ?: return false
        val title = CharArray(96)
        user32.GetWindowText(window, title, title.size)
        val label = com.sun.jna.Native.toString(title)
        if (label == "Don't Starve Together") return true
        val pid = IntByReference()
        user32.GetWindowThreadProcessId(window, pid)
        if (pid.value <= 0) return false
        return ProcessHandle.of(pid.value.toLong()).flatMap { it.info().command() }
            .map { Path.of(it).fileName.toString().startsWith("dontstarve_steam", ignoreCase = true) }
            .orElse(false)
    }

    private fun findProfile(now: Long): Path? {
        val documents = try {
            Path.of(Shell32Util.getFolderPath(ShlObj.CSIDL_PERSONAL))
        } catch (_: Throwable) {
            // JNA 解压 jnidispatch.dll 失败时抛的是 UnsatisfiedLinkError，不是 RuntimeException，
            // 以前这里漏了，整个 findProfile 直接冒泡成 "连接失败"。
            Path.of(System.getProperty("user.home"), "Documents")
        }
        val base = documents.resolve("Klei/DoNotStarveTogether")
        if (!Files.isDirectory(base)) return null
        val profiles = try {
            Files.list(base).use { directories ->
                directories.map { it.resolve("client_save") }.filter { Files.isDirectory(it) }.toList()
            }
        } catch (_: IOException) {
            return null
        }
        val active = profiles.map { it.resolve("unsafedata") }.filter { recentClient(it, now) }
        return active.maxByOrNull { mtime(it.resolve(CLIENT_FILE)) }
            ?: profiles.maxByOrNull { mtime(it) }?.resolve("unsafedata")
    }

    private fun recentClient(folder: Path, now: Long): Boolean {
        val timestamp = mtime(folder.resolve(CLIENT_FILE))
        return timestamp > 0 && now - timestamp in -1000L..5500L
    }

    private fun mtime(path: Path): Long = try {
        Files.getLastModifiedTime(path).toMillis()
    } catch (_: IOException) {
        0
    }

    private const val CLIENT_FILE = "dangomusic_client.json"
}

internal fun lyricWindow(lyrics: Lyrics?, position: Long, duration: Long): List<Map<String, Any>> {
    if (lyrics == null) return emptyList()
    val lines = lyrics.lines
    val index = lyrics.indexAt(position)
    val first = (index - 1).coerceAtLeast(0)
    val last = (index + 9).coerceAtMost(lines.size)
    return (first until last).mapNotNull { i ->
        val line = lines[i]
        val start = line.timeMs.coerceAtLeast(0)
        val end = minOf(lines.getOrNull(i + 1)?.timeMs ?: start + 8000,
            duration.takeIf { it > 0 } ?: Long.MAX_VALUE)
        if (end <= start) return@mapNotNull null
        val text = line.text.trim()
        val result = mutableMapOf<String, Any>("start" to start / 1000.0, "end" to end / 1000.0, "text" to text)
        val words = line.words.orEmpty().mapNotNull { word ->
            val from = word.startMs.coerceAtLeast(start)
            val until = (word.startMs + word.durMs).coerceAtMost(end)
            if (until > from && word.text.isNotEmpty())
                mapOf("start" to from / 1000.0, "end" to until / 1000.0, "text" to word.text)
            else null
        }
        if (words.isNotEmpty() && words.joinToString("") { it["text"] as String } == text) {
            result["words"] = words
        }
        result
    }
}

/** One writer per profile, shared with the optional local demo player. */
internal class DstFileSession private constructor(
    private val folder: Path,
    private val channel: FileChannel,
    private val lock: FileLock,
) : AutoCloseable {
    private val commandPath = folder.resolve("dangomusic_cmd.json")
    private val statePath = folder.resolve("dangomusic_state.json")
    private val tempPath = folder.resolve("dangomusic_state.desktop.tmp")
    private val initial = readPacket()
    private var commandSession = initial?.text("session").orEmpty()
    private var commandSeq = initial?.integer("seq") ?: 0L
    private val session = UUID.randomUUID().toString()
    private val gson = Gson()

    fun consume(dispatch: (String, Double?) -> Unit) {
        val packet = readPacket() ?: return
        val incoming = packet.text("session").orEmpty()
        if (incoming != commandSession) {
            commandSession = incoming
            commandSeq = 0
        }
        val batch = packet.get("commands")?.takeIf { it.isJsonArray }?.asJsonArray
        for (entry in batch ?: listOf(packet)) {
            if (!entry.isJsonObject) continue
            val command = entry.asJsonObject
            val seq = command.integer("seq") ?: continue
            val name = command.text("cmd") ?: continue
            if (seq <= commandSeq) continue
            val arg = command.get("arg")?.takeIf { it.isJsonPrimitive && it.asJsonPrimitive.isNumber }?.asDouble
            dispatch(name, arg?.takeIf { it.isFinite() })
            commandSeq = seq
        }
    }

    fun publish(frame: Map<String, Any?>) {
        val packet = frame + mapOf(
            "v" to 1, "ts" to BigDecimal.valueOf(System.currentTimeMillis(), 3), "session" to session,
            "command_session" to commandSession, "command_seq" to commandSeq,
        )
        Files.writeString(tempPath, gson.toJson(packet))
        try {
            try {
                Files.move(tempPath, statePath, REPLACE_EXISTING, ATOMIC_MOVE)
            } catch (_: AtomicMoveNotSupportedException) {
                Files.move(tempPath, statePath, REPLACE_EXISTING)
            }
        } catch (_: AccessDeniedException) {
            // DST can briefly hold the file open on Windows. The next sample replaces this one.
        }
    }

    private fun readPacket(): JsonObject? = try {
        Files.newBufferedReader(commandPath).use { reader ->
            JsonParser.parseReader(reader).takeIf { it.isJsonObject }?.asJsonObject?.takeIf { it.integer("v") == 1L }
        }
    } catch (_: IOException) {
        null
    } catch (_: JsonParseException) {
        null
    }

    private fun JsonObject.text(key: String): String? =
        get(key)?.takeIf { it.isJsonPrimitive && it.asJsonPrimitive.isString }?.asString

    private fun JsonObject.integer(key: String): Long? =
        get(key)?.takeIf { it.isJsonPrimitive && it.asJsonPrimitive.isNumber }?.asString?.toLongOrNull()

    override fun close() {
        try {
            lock.release()
        } finally {
            channel.close()
        }
    }

    companion object {
        fun open(folder: Path): DstFileSession? {
            Files.createDirectories(folder)
            val channel = FileChannel.open(folder.resolve("dangomusic_player.lock"), CREATE, WRITE)
            try {
                val lock = try {
                    channel.tryLock(0, 1, false)
                } catch (_: OverlappingFileLockException) {
                    null
                }
                if (lock != null) return DstFileSession(folder, channel, lock)
            } catch (error: IOException) {
                channel.close()
                throw error
            }
            channel.close()
            return null
        }
    }
}

