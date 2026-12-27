package org.bluefin.android

import org.junit.Assert.*
import org.junit.Test

class CarMusicBrowseTest {
    @Test fun categoriesUseAdmittedMusicOperationsAndFinitePages() {
        val favorites=carMusicQuery(CarMusicFolder.Page(CarMusicCollection.FAVORITES),0,Int.MAX_VALUE)!!
        assertEquals("songs",favorites.getString("kind"));assertTrue(favorites.getBoolean("isFavorite"));assertEquals(50,favorites.getInt("limit"))
        val recent=carMusicQuery(CarMusicFolder.Page(CarMusicCollection.RECENT),1,50)!!
        assertEquals("DatePlayed,SortName",recent.getString("sortBy"));assertEquals("Descending",recent.getString("sortOrder"));assertEquals(50,recent.getInt("startIndex"))
        assertNull(carMusicQuery(CarMusicFolder.Page(CarMusicCollection.SONGS),Int.MAX_VALUE,Int.MAX_VALUE))
        assertNull(carMusicQuery(CarMusicFolder.Page(CarMusicCollection.SONGS),-1,50))
    }
    @Test fun childFoldersCannotCarryUrlsOrCredentialSelectors() {
        val album=carMusicQuery(CarMusicFolder.Page(CarMusicCollection.ALBUM_SONGS,"album"),0,50)!!
        assertEquals("album",album.getString("albumId"));assertEquals("ParentIndexNumber,IndexNumber",album.getString("sortBy"))
        assertNull(carMusicQuery(CarMusicFolder.Page(CarMusicCollection.PLAYLIST_SONGS,"https://other.test/private"),0,50))
        assertNull(carMusicQuery(CarMusicFolder.Page(CarMusicCollection.ARTIST_SONGS),0,50))
        assertNull(validCarMusicSearch("\n"));assertNull(validCarMusicSearch("a".repeat(201)))
        assertEquals("A song",validCarMusicSearch(" A song "))
    }
    @Test fun importedSelectionsAreDistinctMatchedLibraryIds() {
        val list=ExportList("Imported",listOf(ExportSong("A",listOf("Artist"),"id"),ExportSong("A",listOf("Artist"),"id"),ExportSong("B",listOf("Artist"),"https://other.test/media")))
        assertEquals(listOf("id"),personalCarSongs(list).map{it.id})
    }
    @Test fun opaqueFoldersAreStableAndExpireWithAccountCredentials() {
        val owner=Account("https://example.test","one","token","device")
        val library=CarMusicLibrary()
        val folder=CarMusicFolder.Page(CarMusicCollection.ALBUM_SONGS,"album")
        val handle=library.folder(owner,folder,"An album")
        assertNotEquals("album",handle)
        assertEquals(handle,library.folder(owner,folder,"An album"))
        assertEquals(folder,library.open(owner,handle));assertEquals("An album",library.folderTitle(owner,handle))
        assertNull(library.open(owner.copy(token="changed"),handle));assertNull(library.open(owner,handle))
    }
}
