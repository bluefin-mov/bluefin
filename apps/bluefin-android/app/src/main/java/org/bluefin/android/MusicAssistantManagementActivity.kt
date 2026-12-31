package org.bluefin.android

import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.ui.Modifier

/** Non-exported process receives only a user-entered HTTPS URL, never either account's credentials. */
class MusicAssistantManagementActivity : ComponentActivity() {
    override fun onCreate(savedInstanceState:Bundle?) {
        super.onCreate(savedInstanceState)
        BrowserDisplayRefresh(this).attach()
        if(android.os.Build.VERSION.SDK_INT<28) { finish();return }
        val address=musicAssistantHttps(intent.getStringExtra("server").orEmpty())?:run{finish();return}
        val profile=intent.getStringExtra("profile")?.takeIf{it.matches(Regex("[0-9a-f]{64}"))}?:run{finish();return}
        if(initializedProfile==null) {
            android.webkit.WebView.setDataDirectorySuffix("music-assistant-$profile")
            initializedProfile=profile
        } else if(initializedProfile!=profile) { finish();return }
        setContent { MaterialTheme(colorScheme=bluefinColorScheme()) { Surface(Modifier.fillMaxSize()) {
            MusicAssistantManagement(address,::finish)
        } } }
    }
    override fun onDestroy() {
        super.onDestroy()
        // A closed provider pane releases its owned browser process; a later account gets a fresh profile.
        if(isFinishing)android.os.Process.killProcess(android.os.Process.myPid())
    }
    companion object { private var initializedProfile:String?=null }
}
