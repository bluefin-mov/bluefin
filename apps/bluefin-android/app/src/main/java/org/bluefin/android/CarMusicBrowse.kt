package org.bluefin.android

import org.json.JSONObject

/** Descriptive browse choices only. Playback still requires a current account and library admission. */
internal sealed interface CarMusicFolder {
    data object Home : CarMusicFolder
    data object Library : CarMusicFolder
    data object Playlists : CarMusicFolder
    data object Imports : CarMusicFolder
    data class Page(val kind: CarMusicCollection, val source: String? = null, val offset: Int = 0) : CarMusicFolder
    data class Personal(val songs: List<LibraryItem>, val offset: Int = 0) : CarMusicFolder
}
internal enum class CarMusicCollection { SONGS, RECENT, ADDED, FAVORITES, ALBUMS, ARTISTS, SERVER_PLAYLISTS, ALBUM_SONGS, ARTIST_SONGS, PLAYLIST_SONGS }

internal fun carMusicQuery(folder: CarMusicFolder.Page, page: Int, requestedSize: Int, search: String? = null): JSONObject? {
    if (page < 0 || requestedSize < 1 || folder.offset < 0) return null
    val limit=minOf(requestedSize,CarMusicLibrary.pageSize)
    val start=folder.offset.toLong()+page.toLong()*limit
    if(start>1_000_000-limit)return null
    val source=folder.source
    val child=folder.kind in setOf(CarMusicCollection.ALBUM_SONGS,CarMusicCollection.ARTIST_SONGS,CarMusicCollection.PLAYLIST_SONGS)
    if(child && (source==null || !source.matches(Regex("[A-Za-z0-9_-]{1,128}"))))return null
    if(search!=null && validCarMusicSearch(search)==null)return null
    val kind=when(folder.kind){CarMusicCollection.ALBUMS->"albums";CarMusicCollection.ARTISTS->"artists";CarMusicCollection.SERVER_PLAYLISTS->"playlists";CarMusicCollection.PLAYLIST_SONGS->"playlistItems";else->"songs"}
    return JSONObject().put("kind",kind).put("startIndex",start.toInt()).put("limit",limit).apply {
        when(folder.kind){
            CarMusicCollection.RECENT->{put("sortBy","DatePlayed,SortName");put("sortOrder","Descending")}
            CarMusicCollection.ADDED->{put("sortBy","DateCreated");put("sortOrder","Descending")}
            CarMusicCollection.FAVORITES->put("isFavorite",true)
            CarMusicCollection.ALBUM_SONGS->{put("albumId",source);put("sortBy","ParentIndexNumber,IndexNumber")}
            CarMusicCollection.ARTIST_SONGS->put("artistId",source)
            CarMusicCollection.PLAYLIST_SONGS->put("playlistId",source)
            else->Unit
        }
        search?.let{put("searchTerm",it)}
    }
}
internal fun validCarMusicSearch(value:String):String?=value.trim().takeIf { it.isNotEmpty() && it.length<=200 && it.none(Char::isISOControl) }
