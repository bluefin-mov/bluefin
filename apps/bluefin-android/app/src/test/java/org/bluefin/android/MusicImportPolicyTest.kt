package org.bluefin.android

import org.junit.Assert.*
import org.junit.Test

class MusicImportPolicyTest {
    @Test fun playlistDocumentsRequireExplicitContentSelectionAndKnownBoundedMetadata() {
        for (name in listOf("Spotify.json", "Apple Music.XML", "Songs.csv", "Songs.tsv", "Songs.txt", "Songs.xspf", "Songs.m3u", "Songs.m3u8", "Songs.pls")) {
            val selected = MusicPlaylistDocument.admit("content", name, MusicPlaylistDocument.maxBytes)!!
            assertEquals(name, selected.displayName)
            assertEquals(8L * 1024 * 1024, selected.byteCount)
        }
        assertNull(MusicPlaylistDocument.admit("https", "Songs.json", 1))
        assertNull(MusicPlaylistDocument.admit("file", "Songs.json", 1))
        assertNull(MusicPlaylistDocument.admit("content", "Songs.json", null))
        assertNull(MusicPlaylistDocument.admit("content", "Songs.json", 0))
        assertNull(MusicPlaylistDocument.admit("content", "Songs.json", MusicPlaylistDocument.maxBytes + 1))
    }
    @Test fun arbitraryFilesAndMalformedNamesAreRejected() {
        for (name in listOf("game.gb", "video.mp4", "Music.json.exe", "../Songs.json", "dir\\Songs.csv", "Bad\nSongs.json", "x".repeat(257) + ".json", ""))
            assertNull(name, MusicPlaylistDocument.admit("content", name, 1))
        assertNull(MusicPlaylistDocument.admit("content", null, 1))
    }
}
