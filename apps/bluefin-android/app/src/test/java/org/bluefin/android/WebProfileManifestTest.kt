package org.bluefin.android

import java.io.File
import javax.xml.parsers.DocumentBuilderFactory
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import org.w3c.dom.Element

class WebProfileManifestTest {
    @Test fun privateWebProcessesHaveInstallableNamesAndSeparateProfiles() {
        val factory = DocumentBuilderFactory.newInstance().apply {
            isNamespaceAware = true
            setFeature("http://apache.org/xml/features/disallow-doctype-decl", true)
        }
        val manifest = factory.newDocumentBuilder().parse(File("src/main/AndroidManifest.xml"))
        val android = "http://schemas.android.com/apk/res/android"
        val activities = manifest.getElementsByTagName("activity")
        val expected = mapOf(
            ".RemoteActivity" to "remote",
            ".MusicAssistantManagementActivity" to "music-assistant",
        )
        val found = mutableSetOf<String>()
        for (i in 0 until activities.length) {
            val activity = activities.item(i) as Element
            val name = activity.getAttributeNS(android, "name")
            val profile = expected[name] ?: continue
            val process = activity.getAttributeNS(android, "process")
            // Keep process identifiers separate from WebView data directory names.
            assertTrue(name, process.matches(Regex(":[A-Za-z][A-Za-z0-9_]*")))
            assertEquals("false", activity.getAttributeNS(android, "exported"))
            val appId = "org.bluefin.android.playerqa"
            assertEquals(profile, isolatedBluefinWebProfile(appId, appId + process))
            assertTrue(found.add(name))
        }
        assertEquals(expected.keys, found)
    }
}
