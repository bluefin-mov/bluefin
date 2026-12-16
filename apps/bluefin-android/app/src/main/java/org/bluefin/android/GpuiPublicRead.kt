package org.bluefin.android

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
                in sportsOps -> publicSportsRequestFields(op, fields)
                in libraryOps -> freeLibraryRequestFields(op, fields)
                else -> return null
            }
            GpuiPublicRead(id, op, safe, op in sportsOps)
        }.getOrNull()
    }

    suspend fun execute(core: CoreClient): String = withContext(Dispatchers.Default) {
        try {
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
