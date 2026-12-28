package org.bluefin.android

import android.content.Intent
import androidx.test.ext.junit.runners.AndroidJUnit4
import org.junit.Assert.*
import org.junit.Test
import org.junit.runner.RunWith

@RunWith(AndroidJUnit4::class)
class PersonalRemoteIntentTest {
    @Test fun exactCustomTabHasNoAccountOrGatewayPayload() {
        val intent = personalRemoteIntent("org.example.browser")
        assertEquals(Intent.ACTION_VIEW, intent.action)
        assertEquals(setOf(Intent.CATEGORY_BROWSABLE), intent.categories)
        assertEquals("org.example.browser", intent.`package`)
        assertEquals("https://bluefin.mov/#remote", intent.dataString)
        assertNull(intent.clipData)
        assertNull(intent.selector)
        assertEquals(0, intent.flags)
        val session = "android.support.customtabs.extra.SESSION"
        assertEquals(setOf(session), intent.extras!!.keySet())
        assertNull(intent.extras!!.getBinder(session))
    }
}
