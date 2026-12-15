package org.bluefin.android

import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test

class ConnectedCatalogTest {
    @Test fun onlyTheSelectedTicketAndApprovedChoicesCanBeSubmitted() {
        val ticket = CatalogAction("t1", "Request")
        val value = JSONObject("""{"id":"t1","title":"A series","notice":"Needs approval",
            "choices":[{"id":"1","label":"Season 1"}],"requiresSelection":true}""")
        assertThrows(IllegalArgumentException::class.java) { CatalogRequest.parse(ticket.copy(id = "t2"), value) }
        val request = CatalogRequest.parse(ticket, value)
        assertThrows(IllegalArgumentException::class.java) { request.submission(emptySet(), true) }
        assertThrows(IllegalArgumentException::class.java) { request.submission(setOf("1"), false) }
        assertThrows(IllegalArgumentException::class.java) { request.submission(setOf("2"), true) }
        val sent = request.submission(setOf("1"), true)
        assertEquals("1", sent.getJSONArray("selections").getString(0))
        assertEquals("t1", sent.getString("actionId"))
        assertTrue(sent.getBoolean("authorizedUseConfirmed"))
    }

    @Test fun catalogWithoutRequestCapabilityOnlyExposesDetails() {
        val page = JSONObject("""{"results":[{"title":"Sample","overview":"Example","year":"2025",
            "availability":"unknown","actions":[{"id":"t1","label":"Request"}]}]}""")
        assertTrue(catalogListings(page, requests = false).single().actions.isEmpty())
        val listing = catalogListings(page, requests = true).single()
        assertEquals("t1", listing.actions.single().id)
        assertEquals("Sample · 2025", listing.title)
    }
}
