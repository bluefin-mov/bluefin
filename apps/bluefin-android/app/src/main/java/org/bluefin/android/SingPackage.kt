package org.bluefin.android

import java.io.File
import java.nio.ByteBuffer
import java.nio.ByteOrder
import java.nio.channels.FileChannel
import java.util.UUID
import kotlin.math.abs
import kotlin.math.roundToLong
import kotlinx.coroutines.*
import org.json.JSONObject

/** Only the canonical PCM layout verified by the library is supported. */
internal class SingWave(data: ByteBuffer, duration: Double) {
    private val bytes = data.asReadOnlyBuffer().order(ByteOrder.LITTLE_ENDIAN)
    val channels: Int
    val rate: Int
    val frames: Int
    init {
        require(bytes.limit() in 46..64 * 1024 * 1024 && duration.isFinite() && duration > 0 && duration <= 14400)
        fun tag(at: Int, value: String) = value.indices.all { bytes.get(at + it).toInt() == value[it].code }
        require(tag(0, "RIFF") && tag(8, "WAVEfmt ") && tag(36, "data"))
        channels = bytes.getShort(22).toInt()
        rate = bytes.getInt(24)
        val size = bytes.limit() - 44
        require(channels in 1..2 && rate in 8000..192000 && bytes.getInt(4) == size + 36 &&
            bytes.getInt(16) == 16 && bytes.getShort(20).toInt() == 1 && bytes.getShort(34).toInt() == 16 &&
            bytes.getInt(28) == rate * channels * 2 && bytes.getShort(32).toInt() == channels * 2 &&
            bytes.getInt(40) == size && size % (2 * channels) == 0)
        frames = size / (2 * channels)
        require(abs(frames.toDouble() / rate - duration) <= .05)
    }

    fun sample(frame: Int, channel: Int): Int =
        bytes.getShort(44 + (frame * channels + minOf(channel, channels - 1)) * 2).toInt()
}

internal class SingMix(val backing: SingWave, val lead: SingWave, val startMs: Long, val lines: List<SingLine>?) {
    init {
        require(backing.rate == lead.rate && backing.channels == lead.channels && backing.frames == lead.frames)
    }

    fun render(input: ByteBuffer, output: ByteBuffer, timeUs: Long, rate: Int, volume: Float, channels: Int = 2) {
        require(channels in 1..2 && rate > 0)
        val gain = if (volume.isFinite()) volume.coerceIn(0f, 1f) else 0f
        val first = (timeUs + startMs * 1000) * backing.rate / 1000000.0
        val step = backing.rate.toDouble() / rate
        val frameBytes = channels * 2
        fun sample(wave: SingWave, frame: Int, channel: Int): Float =
            if (channels == 1 && wave.channels == 2) (wave.sample(frame, 0) + wave.sample(frame, 1)) * .5f
            else wave.sample(frame, channel).toFloat()
        var index = 0
        while (input.remaining() >= frameBytes) {
            val pos = first + index++ * step
            if (pos < 0 || pos >= backing.frames) {
                repeat(channels) { output.putShort(input.short) }
                continue
            }
            input.position(input.position() + frameBytes)
            val frame = pos.toInt()
            val next = minOf(frame + 1, backing.frames - 1)
            val fraction = (pos - frame).toFloat()
            for (channel in 0 until channels) {
                val a = sample(backing, frame, channel) + sample(lead, frame, channel) * gain
                val b = sample(backing, next, channel) + sample(lead, next, channel) * gain
                output.putShort((a + (b - a) * fraction).toInt().coerceIn(-32768, 32767).toShort())
            }
        }
        output.put(input)
    }
}

internal fun packageLines(manifest: JSONObject): List<SingLine>? {
    if (manifest.optString("timingKind") == "none") {
        require(manifest.isNull("timeline"))
        return null
    }
    require(manifest.optString("timingKind", "word") in setOf("word", "syllable"))
    val timeline = manifest.getJSONObject("timeline")
    val offset = timeline.getDouble("offsetSeconds")
    val lines = timeline.getJSONArray("lines")
    val duration = manifest.getDouble("durationSeconds")
    require(lines.length() in 1..4096 && offset.isFinite() && abs(offset) <= 14400)
    var previous = -1.0
    var count = 0
    var length = 0
    val ids = mutableSetOf<String>()
    return List(lines.length()) { index ->
        val line = lines.getJSONObject(index)
        val id = line.get("id") as String
        val tokens = line.getJSONArray("tokens")
        require(id.length in 1..128 && ids.add(id) && tokens.length() in 1..1000)
        val text = StringBuilder()
        var last = 0.0
        val cues = List(tokens.length()) { i ->
            val token = tokens.getJSONObject(i)
            val word = token.get("text") as String
            val start = token.getDouble("start")
            val end = token.getDouble("end")
            length += word.length
            require(++count <= 16384 && length <= 262144 && word.length in 1..4096 && text.length + word.length <= 8192)
            require(start >= last && end > start && end + offset <= duration + .05)
            if (i == 0) { require(start >= previous); previous = start }
            last = end
            val from = text.length
            text.append(word)
            SingCue(from, text.length, ((start + offset) * 1000).roundToLong(), ((end + offset) * 1000).roundToLong())
        }
        val voice = when (line.optString("voice", "lead")) {
            "lead" -> SingVoice.Lead
            "partner" -> SingVoice.Partner
            "together" -> SingVoice.Together
            "backing" -> SingVoice.Backing
            else -> throw IllegalArgumentException("Unknown singing part")
        }
        SingLine(text.toString(), cues.first().startMs, cues, voice)
    }
}

internal suspend fun prepareSing(core: CoreClient, owner: Account, track: SingTrack, cache: File,
    current: () -> Boolean, status: (String) -> Unit): SingMix {
    val item = requireNotNull(track.libraryId)
    val source = requireNotNull(track.sourceId)
    fun fields() = JSONObject().put("itemId", item).put("mediaSourceId", source)
    suspend fun call(operation: String, data: JSONObject = fields()): JSONObject {
        currentCoroutineContext().ensureActive()
        if (!current()) throw CancellationException()
        val result = core.callOwned(owner, operation, data)
        currentCoroutineContext().ensureActive()
        if (!current()) throw CancellationException()
        return result
    }
    val manifest = try { call("karaokeManifest") } catch (error: Exception) {
        if (error is CancellationException || error.message?.contains("HTTP 404") != true) throw error
        val request = fields().put("requestId", UUID.randomUUID().toString())
        var pending = true
        try {
            val deadline = System.nanoTime() + 610_000_000_000L
            var job = call("prepareKaraoke", request)
            while (job.getString("state") in setOf("queued", "preparing")) {
                check(System.nanoTime() < deadline)
                status(if (job.getString("state") == "queued") "Waiting to prepare vocals…" else "Preparing vocals…")
                delay(job.optLong("retryAfterMilliseconds", 1000).coerceIn(500, 5000))
                job = call("karaokePreparationStatus", request)
            }
            pending = false
            check(job.getString("state") == "ready")
        } finally {
            if (pending) withContext(NonCancellable) {
                runCatching { core.callOwned(owner, "cancelKaraokePreparation", request) }
            }
        }
        call("karaokeManifest")
    }
    fun same(a: String, b: String) = a.replace("-", "").equals(b.replace("-", ""), ignoreCase = true)
    require(same(manifest.getString("itemId"), item) && same(manifest.getString("mediaSourceId"), source))
    val duration = manifest.getDouble("durationSeconds")
    val lines = packageLines(manifest)
    suspend fun wave(role: String, key: String): SingWave {
        val stem = manifest.getJSONObject(key)
        val size = stem.getLong("bytes")
        require(size in 46L..64L * 1024 * 1024)
        val file = File(cache, "sing-" + UUID.randomUUID() + ".wav")
        // The core creates the private file and verifies both size and SHA-256. Unlink it
        // immediately after mapping so a track change leaves no playable download.
        try {
            call("karaokeStem", fields().put("revision", manifest.getString("revision")).put("role", role)
                .put("sha256", stem.getString("sha256")).put("bytes", size).put("destination", file.absolutePath))
            return withContext(Dispatchers.IO) {
                file.inputStream().channel.use { channel ->
                    require(channel.size() == size)
                    SingWave(channel.map(FileChannel.MapMode.READ_ONLY, 0, size), duration)
                }
            }
        } finally { file.delete() }
    }
    status("Loading backing track…")
    val backing = wave("accompaniment", "accompaniment")
    status("Loading lead vocal…")
    return SingMix(backing, wave("lead-vocal", "leadVocal"), track.startMs, lines)
}
