package org.bluefin.android

import android.app.Activity
import android.content.Intent
import android.content.pm.ComponentInfo
import android.content.pm.PackageManager
import android.net.Uri
import android.os.Bundle
import android.os.Process
import android.os.UserHandle

internal const val PERSONAL_REMOTE_URL = "https://bluefin.mov/#remote"
private const val CUSTOM_TABS_SERVICE = "android.support.customtabs.action.CustomTabsService"

// A null session requests a Custom Tab without a bound service, callback or session ID.
// Never copy an incoming intent, account data or the optional gateway URL into this intent.
internal fun personalRemoteIntent(browser: String): Intent =
    Intent(Intent.ACTION_VIEW, Uri.parse(PERSONAL_REMOTE_URL))
        .addCategory(Intent.CATEGORY_BROWSABLE)
        .setPackage(browser)
        .putExtras(Bundle().apply { putBinder("android.support.customtabs.extra.SESSION", null) })

internal data class RemoteBrowser(val name: String, val uid: Int)

private fun ComponentInfo.localBrowser(): RemoteBrowser? {
    if (!enabled || !exported || !applicationInfo.enabled ||
        UserHandle.getUserHandleForUid(applicationInfo.uid) != Process.myUserHandle()) return null
    return RemoteBrowser(packageName, applicationInfo.uid)
}

internal fun personalRemoteProvider(
    ownPackage: String, browser: RemoteBrowser?, tabsService: (String) -> RemoteBrowser?
): String? {
    if (browser == null || browser.name.isBlank() || browser.name == "android" || browser.name == ownPackage) return null
    return browser.name.takeIf { tabsService(it) == browser }
}

@Suppress("DEPRECATION")
internal fun Activity.openPersonalRemote(): Boolean {
    // Resolve a generic HTTPS link so a handler specific to bluefin.mov cannot choose
    // the provider. Never substitute another installed browser or a profile chooser.
    val generic = Intent(Intent.ACTION_VIEW, Uri.parse("https://")).addCategory(Intent.CATEGORY_BROWSABLE)
    val browser = packageManager.resolveActivity(generic, PackageManager.MATCH_DEFAULT_ONLY)
        ?.activityInfo?.localBrowser()
    val provider = personalRemoteProvider(packageName, browser) { name ->
        packageManager.resolveService(Intent(CUSTOM_TABS_SERVICE).setPackage(name), 0)?.serviceInfo?.localBrowser()
    } ?: return false
    startActivity(personalRemoteIntent(provider))
    return true
}
