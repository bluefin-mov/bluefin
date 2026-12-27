package org.bluefin.android

import org.junit.Assert.*
import org.junit.Test
import org.json.JSONArray

class PersonalPlaylistsTest {
    @Test fun spotifyMetadataAndAmbiguity() {
        val track = parseMusicExport("""{"playlists":[{"name":"A","items":[{"track":{"trackName":"A","artistName":"B","id":"untrusted"}}]}]}""")
            .single().songs.single()
        assertEquals("", track.id)
        val result = JSONArray("""[{"Type":"Audio","Name":"a","Artists":["B"],"Id":"library"}]""")
        assertEquals("library", matchMusicSong(track, result)?.id)
        assertNull(matchMusicSong(track.copy(artists = listOf("C")), result))
        result.put(result.getJSONObject(0))
        assertNull(matchMusicSong(track, result))
    }
    @Test fun providerTablesShareReviewableMetadataAndSkipIncompleteRows() {
        val apple=parseMusicExport("Name\tArtist\tLocation\nA\tB\thttps://provider.invalid/file\nIncomplete").single().songs.single()
        assertEquals("A",apple.name);assertEquals("",apple.id)
        val generic=parseMusicExport("Song Title,Artist(s)\nC,D").single().songs.single()
        assertEquals("C",generic.name);assertEquals(listOf("D"),generic.artists)
    }
    @Test fun tablesKeepFields() {
        assertEquals("A, B", parseMusicExport("Title,Artist\n\"A, B\",C").single().songs.single().name)
        assertEquals(listOf("C"), parseMusicExport("Name\tArtist\tLocation\rA\tC\tignore").single().songs.single().artists)
    }
}
