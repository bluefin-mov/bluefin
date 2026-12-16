package org.bluefin.android

import java.io.ByteArrayOutputStream
import java.net.URL
import javax.net.ssl.HttpsURLConnection
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import org.json.JSONObject

/** Only built-in, anonymous reads can cross the packaged document's private port. */
internal class GpuiPublicRead private constructor(
    val id: String,
    private val operation: String,
    private val fields: JSONObject,
    private val sports: Boolean
) {
    companion object {
        internal fun coverURL(fields: JSONObject): String? {
            if (fields.length() != 4 || fields.opt("enabled") != true || fields.opt("freeLibrariesEnabled") != true) return null
            val id = fields.opt("itemId") as? String ?: return null
            return when (fields.opt("sourceId")) {
                "internet-archive" -> {
                    if (!id.matches(Regex("archive-[a-zA-Z0-9_.-]{1,100}")) || ".." in id || id == "archive-.") return null
                    "https://archive.org/services/img/" + id.removePrefix("archive-")
                }
                "gutenberg" -> {
                    if (!id.matches(Regex("ebook-[1-9][0-9]{0,8}"))) return null
                    val number = id.removePrefix("ebook-")
                    "https://www.gutenberg.org/cache/epub/$number/pg$number.cover.medium.jpg"
                }
                else -> null
            }
        }

        private val sportsOps = publicSportsDiscoveryOperations + setOf("publicSportsEvent", "publicSportsScoreboard")
        private val libraryOps = setOf("publicLiveGuide", "publicLiveDirectoryBrowse", "publicLiveDirectoryPlan",
            "freeLibraryBrowse", "freeLibraryPlan", "freeLibraryResource")

        fun parse(message: String): GpuiPublicRead? = runCatching {
            require(message.length <= 16402 && message.startsWith("public:"))
            val id = message.substring(7).substringBefore(':')
            require(id.matches(Regex("[1-9][0-9]{0,8}")))
            val json = message.substring(8 + id.length)
            require(json.toByteArray().size <= 16384)
            val fields = JSONObject(json)
            val op = fields.remove("operation") as String
            val safe = when (op) {
                "freeLibraryCover" -> fields.also { require(coverURL(it) != null) }
                in sportsOps -> publicSportsRequestFields(op, fields)
                in libraryOps -> freeLibraryRequestFields(op, fields)
                else -> return null
            }
            GpuiPublicRead(id, op, safe, op in sportsOps)
        }.getOrNull()
    }

    private suspend fun cover(): String = withContext(Dispatchers.IO) {
        val connection = URL(requireNotNull(coverURL(fields))).openConnection() as HttpsURLConnection
        val limit = 256 * 1024
        try {
            connection.instanceFollowRedirects = false
            connection.useCaches = false
            connection.connectTimeout = 3000
            connection.readTimeout = 4000
            val deadline = android.os.SystemClock.elapsedRealtime() + 7000
            check(connection.responseCode == 200 && connection.contentLengthLong <= limit)
            check(connection.contentType?.substringBefore(';')?.trim() == "image/jpeg")
            val bytes = ByteArrayOutputStream()
            connection.inputStream.use { stream ->
                val buffer = ByteArray(16384)
                while (true) {
                    check(android.os.SystemClock.elapsedRealtime() < deadline)
                    val count = stream.read(buffer)
                    if (count == -1) break
                    check(count <= limit - bytes.size())
                    bytes.write(buffer, 0, count)
                }
            }
            val data = bytes.toByteArray()
            check(data.size >= 3 && data[0] == (-1).toByte() && data[1] == 0xd8.toByte() && data[2] == (-1).toByte())
            JSONObject().put("schema", 1).put("itemId", fields.getString("itemId"))
                .put("jpeg", android.util.Base64.encodeToString(data, android.util.Base64.NO_WRAP)).toString()
        } finally {
            connection.disconnect()
        }
    }

    suspend fun execute(core: CoreClient): String = withContext(Dispatchers.Default) {
        try {
            if (operation == "freeLibraryCover") return@withContext cover()
            val value = if (sports) core.publicSportsCall(operation, fields)
                else core.freeLibraryCall(operation, fields)
            value.toString().also { require(it.toByteArray().size <= 2 * 1024 * 1024) }
        } catch (cancelled: CancellationException) {
            throw cancelled
        } catch (_: Exception) {
            ""
        }
    }
}
