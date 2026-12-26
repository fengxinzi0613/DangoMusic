package me.sorihiko.dango.desktop

import me.sorihiko.dango.lyrics.LyricLine
import me.sorihiko.dango.lyrics.Lyrics
import me.sorihiko.dango.music.MusicPlayer
import me.sorihiko.dango.music.MusicSources
import me.sorihiko.dango.music.NeteaseTrack
import java.text.BreakIterator
import java.util.concurrent.ConcurrentHashMap
import java.util.concurrent.Executors
import kotlin.math.PI
import kotlin.math.abs
import kotlin.math.atan2
import kotlin.math.sin
import kotlin.math.tan

/** Playback data, screen-space staging and rasterized text shared by the desktop renderers. */
internal object LyricEngine {
    data class Focus(val x: Float = 0.5f, val y: Float = 0.51f, val atNanos: Long = 0L)

    data class Cue(
        val line: LyricLine,
        val showMs: Long,
        val fadeMs: Long,
        val hideMs: Long,
        val letters: List<String>,
        val starts: LongArray,
    )

    private data class LineTiming(
        val line: LyricLine,
        val letters: List<String>,
        val letterCount: Int,
        val exactStarts: LongArray?,
    ) {
        val start: Long get() = exactStarts?.firstOrNull() ?: line.timeMs
    }

    class Verse(
        val cue: Cue,
        val origin: Focus,
        val x: Float,
        val y: Float,
        val depth: Float,
        val startNanos: Long,
    ) {
        val line: LyricLine get() = cue.line
    }

    data class Pose(
        val x: Float, val y: Float, val depth: Float, val scale: Float,
        val yaw: Float, val pitch: Float, val alpha: Float,
    )

    data class LetterMotion(val offsetX: Float, val offsetY: Float, val scale: Float, val alpha: Float)

    var focus = Focus()
        private set
    val verses = ArrayList<Verse>(3)
    var positionMs = 0L
        private set
    val hasVisibleLyrics: Boolean get() = verses.any { it.cue.starts.firstOrNull()?.let { start -> positionMs >= start } == true }

    private val slots = listOf(
        -0.109f to -0.117f, 0.109f to -0.117f,
        0.105f to 0.106f, -0.105f to 0.106f,
        0f to -0.188f, 0f to 0.169f,
    )
    private val lyricsCache = ConcurrentHashMap<String, Any>()
    private val pending = ConcurrentHashMap.newKeySet<String>()
    private val missing = Any()
    private val pool = Executors.newSingleThreadExecutor { task ->
        Thread(task, "Dango-Lyrics").apply { isDaemon = true }
    }
    private var trackKey = ""
    private var scheduledLines: List<LyricLine>? = null
    private var cues: List<Cue> = emptyList()

    fun moveFocus(x: Float, y: Float, now: Long) {
        focus = Focus(x.coerceIn(0f, 1f), y.coerceIn(0f, 1f), now)
        verses.clear()
    }

    fun hide() {
        verses.clear()
        focus = focus.copy(atNanos = 0L)
    }

    fun tick(now: Long) {
        val track = MusicPlayer.shownTrack
        val key = track?.let { it.source.name + ":" + it.key }.orEmpty()
        if (key != trackKey) {
            trackKey = key
            verses.clear()
        }
        if (track == null) return
        val lyrics = lyricsOf(track) ?: return
        update(lyrics, MusicPlayer.shownPositionMs, now)
    }

    internal fun update(lyrics: Lyrics, position: Long, now: Long) {
        positionMs = position
        val lines = lyrics.lines
        if (scheduledLines !== lines) {
            scheduledLines = lines
            cues = buildCues(lines)
            verses.clear()
        }

        // Stage the next line out of sight. Each letter uses its own playback onset.
        verses.removeAll { position < it.cue.showMs || position >= it.cue.hideMs }
        val latest = lastVisibleCue(position)
        if (latest < 0) return
        for (index in (latest - 2).coerceAtLeast(0)..latest) {
            val cue = cues[index]
            if (position >= cue.hideMs || cue.starts.isEmpty() || verses.any { it.cue === cue }) continue
            addVerse(cue, index, now)
        }
    }

    private fun buildCues(lines: List<LyricLine>): List<Cue> {
        val timings = lines.mapNotNull { line ->
            val letters = letters(line.text)
            val visible = letters.filter(String::isNotBlank)
            if (visible.isEmpty()) null else LineTiming(line, letters, visible.size, exactStarts(line, visible))
        }.asReversed().distinctBy { it.start }.sortedBy { it.start }

        return timings.mapIndexed { index, timing ->
            val start = timing.start
            val previous = timings.getOrNull(index - 1)?.start
            val next = timings.getOrNull(index + 1)?.start
            val lead = if (previous == null) PREVIEW_MS else minOf(PREVIEW_MS, (start - previous) * 2 / 3)
            val starts = timing.exactStarts ?: groupedStarts(start, next ?: start + FINAL_LINE_MS, timing.letterCount)
            val hide: Long
            val fade: Long
            if (next == null) {
                hide = finalLineEnd(timing.line, start, starts.last())
                fade = hide - LINE_FADE_MS
            } else {
                // Begin fading at the next onset and finish by the following onset.
                fade = next
                val following = timings.getOrNull(index + 2)?.start
                hide = minOf(fade + LINE_FADE_MS, following ?: Long.MAX_VALUE)
            }
            Cue(timing.line, start - lead, fade, hide, timing.letters, starts)
        }
    }

    private fun groupedStarts(start: Long, next: Long, count: Int): LongArray {
        val groupSize = when {
            count <= 6 -> 2
            count <= 12 -> 3
            else -> 4
        }
        val intervals = ((count - 1) / groupSize).coerceAtLeast(1)
        val step = minOf(220L, (next - start) / 2 / intervals)
        return LongArray(count) { index -> start + (index / groupSize) * step }
    }

    private fun finalLineEnd(line: LyricLine, start: Long, lastLetter: Long): Long {
        val sungEnd = line.words?.maxOfOrNull { it.startMs + it.durMs.coerceAtLeast(0) }?.takeIf { it > start }
        return maxOf(sungEnd?.plus(FINAL_LINE_HOLD_MS) ?: start + FINAL_LINE_MS, lastLetter + FINAL_LINE_HOLD_MS)
    }

    private fun lastVisibleCue(position: Long): Int {
        var lo = 0
        var hi = cues.size
        while (lo < hi) {
            val mid = (lo + hi) ushr 1
            if (cues[mid].showMs <= position) lo = mid + 1 else hi = mid
        }
        return lo - 1
    }

    private fun addVerse(cue: Cue, index: Int, now: Long) {
        val first = Math.floorMod(index + cue.line.text.hashCode(), slots.size)
        val positions = slots.indices.map { offset ->
            val (dx, dy) = slots[(first + offset) % slots.size]
            val x = (focus.x + dx).coerceIn(0.18f, 0.82f)
            val y = (focus.y + dy).coerceIn(0.12f, 0.86f)
            x to y
        }
        val (x, y) = positions.firstOrNull { (x, y) ->
            verses.none { abs(it.x - x) < 0.21f && abs(it.y - y) < 0.125f }
        } ?: positions.maxBy { (x, y) ->
            verses.minOf { abs(it.x - x) + abs(it.y - y) * 1.4f }
        }
        val depth = listOf(11.3f, 13.4f, 12.1f)[Math.floorMod(index, 3)]
        verses += Verse(cue, focus, x, y, depth, now)
    }

    fun lyricsOf(track: NeteaseTrack): Lyrics? {
        val key = track.source.name + ":" + track.key
        val known = lyricsCache[key]
        if (known != null) return known as? Lyrics
        if (pending.add(key)) {
            pool.execute {
                try {
                    lyricsCache[key] = MusicSources.api(track.source).lyrics(track) ?: missing
                } catch (error: Exception) {
                    System.err.println("[Dango] 3D 歌词拉取失败: " + error.message)
                    lyricsCache[key] = missing
                } finally {
                    pending.remove(key)
                }
            }
        }
        return null
    }

    internal fun letters(text: String): List<String> {
        val iterator = BreakIterator.getCharacterInstance()
        iterator.setText(text)
        val result = ArrayList<String>()
        var left = iterator.first()
        var right = iterator.next()
        while (right != BreakIterator.DONE) {
            result += text.substring(left, right)
            left = right
            right = iterator.next()
        }
        return result
    }

    private fun exactStarts(line: LyricLine, visible: List<String>): LongArray? {
        val words = line.words ?: return null
        val starts = LongArray(visible.size)
        var index = 0
        for (word in words) {
            val text = word.text.trim()
            if (text.isEmpty()) continue
            if (visible.getOrNull(index) != text || (index > 0 && word.startMs < starts[index - 1])) return null
            starts[index++] = word.startMs
        }
        return starts.takeIf { index == visible.size }
    }

    private fun fontSize(verse: Verse, height: Int) =
        (focal(height) * WORLD_LETTER_HEIGHT / verse.depth).toInt().coerceIn(19, 75)

    fun layout(verse: Verse, width: Int, height: Int): DesktopLyricType.Layout {
        val size = fontSize(verse, height)
        val lineWidth = (width * 0.34f).toInt().coerceAtLeast(80).coerceAtMost(size * 17)
        return DesktopLyricType.layout(verse.line.text, verse.line.translation, verse.cue.letters, size, lineWidth)
    }

    fun pose(verse: Verse, layout: DesktopLyricType.Layout, width: Int, height: Int, now: Long): Pose {
        val age = secondsSince(verse, now)
        val lead = (verse.cue.starts.first() - verse.cue.showMs).coerceIn(100L, 650L) / 1000f
        val arrival = easeOut((age / (lead * 0.78f)).coerceAtMost(1f))
        val fadeDuration = (verse.cue.hideMs - verse.cue.fadeMs).coerceAtLeast(1L)
        val exiting = ((positionMs - verse.cue.fadeMs).toFloat() / fadeDuration).coerceIn(0f, 1f)
        val depth = verse.depth * (1.23f - 0.23f * arrival) + exiting * 1.5f
        val pixelScale = (focal(height) * WORLD_LETTER_HEIGHT / (depth * fontSize(verse, height)))
            .coerceAtMost(minOf(width * 0.46f / layout.width, height * 0.45f / layout.height))
        val marginX = (layout.width * pixelScale * 0.58f + 15f).coerceAtMost(width * 0.5f)
        val marginY = (layout.height * pixelScale * 0.60f + 16f).coerceAtMost(height * 0.5f)
        val endX = (verse.x * width).coerceIn(marginX, width - marginX)
        val endY = (verse.y * height).coerceIn(marginY, height - marginY)
        val drift = sin(age * 1.4f + verse.x * 8f) * 2.2f * arrival
        val x = lerp(verse.origin.x * width, endX, arrival) + drift
        val y = lerp(verse.origin.y * height, endY, arrival) - exiting * 10f - drift * 0.45f
        val screenYaw = (atan2(endX - width * 0.5f, focal(height)) * 0.40f).coerceIn(-0.18f, 0.18f)
        val direction = if (verse.x >= verse.origin.x) 1f else -1f
        val yaw = screenYaw + direction * (1f - arrival) * 0.22f
        val pitch = 0.05f + (1f - arrival) * 0.15f - (endY / height - 0.5f) * 0.10f
        val alpha = (1f - exiting) * (1f - exiting * 0.30f)
        return Pose(x, y, depth, pixelScale, yaw, pitch, alpha)
    }

    fun letterMotion(verse: Verse, index: Int, position: Long): LetterMotion? {
        val starts = verse.cue.starts
        val onset = if (index < 0) starts.lastOrNull() else starts.getOrNull(index)
        if (onset == null || position < onset || onset >= verse.cue.fadeMs) return null

        val age = position - onset
        val reveal = easeOut((age / 145f).coerceAtMost(1f))
        if (index < 0) return LetterMotion(0f, (1f - reveal) * 0.10f, 1f, 0.50f + reveal * 0.14f)
        val alpha = 0.82f + reveal * 0.18f

        // Hold each pose relative to the letter's onset. Reveal still follows the exact audio time.
        val frameAge = age / LETTER_FRAME_MS * LETTER_FRAME_MS
        if (frameAge == 0L) return LetterMotion(0f, 0f, 1f, alpha)
        val seconds = frameAge / 1000f
        val linePhase = (verse.line.timeMs % 1000L) / 1000f * (2f * PI.toFloat())
        val phase = linePhase + index * 2.4f
        val pace = 1f + sin(phase) * 0.23f
        val sway = sin(seconds * 5.8f * pace + phase) * 0.063f * pace
        val lift = sin(seconds * 8.1f * pace - phase * 1.7f) * (0.082f / pace)
        val pulse = sin(seconds * 6.8f / pace + phase * 0.75f + 0.9f) * 0.095f
        return LetterMotion(sway, lift, 1f + pulse, alpha)
    }

    private fun secondsSince(verse: Verse, now: Long) = ((now - verse.startNanos) / 1e9f).coerceAtLeast(0f)

    fun focal(height: Int): Float = (height / 2.0 / tan(Math.toRadians(FOV_DEG / 2.0))).toFloat()

    fun pulseProgress(now: Long): Float =
        if (focus.atNanos == 0L) 1f else ((now - focus.atNanos) / 920_000_000f).coerceIn(0f, 1f)

    private fun lerp(a: Float, b: Float, t: Float) = a + (b - a) * t
    private fun easeOut(t: Float) = 1f - (1f - t) * (1f - t) * (1f - t)

    const val FOV_DEG = 58.0
    private const val WORLD_LETTER_HEIGHT = 0.54f
    private const val LETTER_FRAME_MS = 160L
    private const val PREVIEW_MS = 750L
    private const val FINAL_LINE_MS = 4200L
    private const val FINAL_LINE_HOLD_MS = 800L
    private const val LINE_FADE_MS = 320L
}
