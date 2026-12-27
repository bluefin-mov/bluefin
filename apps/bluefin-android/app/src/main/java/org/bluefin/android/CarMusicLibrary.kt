package org.bluefin.android

import java.util.UUID

/** Browse IDs are scoped to this service and account. No source locations enter the browse tree. */
internal data class CarTrackInfo(val artist: String? = null, val album: String? = null)

internal class CarMusicLibrary {
    data class Selection(val owner: Account, val tracks: List<LibraryItem>, val index: Int, val info: CarTrackInfo = CarTrackInfo())

    private var owner: Account? = null
    private val issued = LinkedHashMap<String, Selection>()
    private val handles = mutableMapOf<String, String>()
    private val folders = LinkedHashMap<String, Pair<CarMusicFolder, String>>()

    fun folder(account: Account, value: CarMusicFolder, title: String = "Music"): String {
        bind(account)
        folders.entries.firstOrNull { it.value.first == value }?.let { return it.key }
        val handle = UUID.randomUUID().toString()
        folders[handle] = value to title.take(256)
        if (folders.size > 500) folders.remove(folders.keys.first())
        return handle
    }
    fun open(account: Account?, handle: String): CarMusicFolder? { bind(account); return folders[handle]?.first }
    fun folderTitle(account: Account?, handle: String): String? { bind(account); return folders[handle]?.second }

    private fun bind(account: Account?) {
        if (account != owner) {
            owner = account
            issued.clear()
            handles.clear()
            folders.clear()
        }
    }

    fun expose(account: Account, items: List<LibraryItem>, metadata: Map<String,CarTrackInfo> = emptyMap()): List<Pair<String, LibraryItem>> {
        bind(account)
        val tracks = items.asSequence().filter { it.audio && it.id.isNotBlank() }
            .distinctBy { it.id }.take(pageSize).toList()
        return tracks.mapIndexed { index, track ->
            val handle = handles.getOrPut(track.id) { UUID.randomUUID().toString() }
            issued.remove(handle)
            issued[handle] = Selection(account, tracks, index, metadata[track.id] ?: CarTrackInfo())
            if (issued.size > maxIssued) {
                val eldest = issued.entries.first()
                val previous = eldest.value
                handles.remove(previous.tracks[previous.index].id)
                issued.remove(eldest.key)
            }
            handle to track
        }
    }

    fun select(account: Account?, handle: String): Selection? {
        bind(account)
        return issued[handle]
    }

    companion object {
        const val pageSize = 50
        private const val maxIssued = 500
    }
}
