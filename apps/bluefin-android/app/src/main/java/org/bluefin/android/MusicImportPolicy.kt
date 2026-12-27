package org.bluefin.android

/** Metadata admission only: a selected document never supplies a playback location or ID. */
internal class MusicPlaylistDocument private constructor(val displayName: String, val byteCount: Long) {
    companion object {
        const val maxBytes = 8L * 1024 * 1024
        private val extensions = setOf("csv", "tsv", "txt", "json", "xml", "xspf", "m3u", "m3u8", "pls")
        fun admit(scheme: String?, name: String?, bytes: Long?): MusicPlaylistDocument? {
            if (scheme != "content" || name == null || bytes == null || bytes !in 1..maxBytes) return null
            if (name.length !in 1..256 || name.any { it.isISOControl() || it == '/' || it == '\\' }) return null
            if (name.substringAfterLast('.', "").lowercase(java.util.Locale.ROOT) !in extensions) return null
            return MusicPlaylistDocument(name, bytes)
        }
    }
}
