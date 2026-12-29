package org.bluefin.android

import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import org.json.JSONArray

// The same application policy applies to all Connect operations. A saved
// route is never itself permission to use a relay.
internal val approvedMeshRelays get() =
    listOf("https://use1-1.relay.n0.iroh.link./", "https://usw1-1.relay.n0.iroh.link./")

/** The picker only retains the device pin and journal revision. */
internal data class NativeRemoteTarget(val peer: DeviceLinkPeer, val revision: Long)

internal fun DeviceLinkProfile.remoteRoute(peer: DeviceLinkPeer): DevicePeerRoute? {
    if (!meshEnabled || peer !in peers || seed.all { it == '0' } ||
        peer.endpointId.all { it == '0' } || peer.certificateSha256.all { it == '0' }) return null
    return peerRoutes.singleOrNull { it.peer == peer }?.takeIf { route ->
        (route.directAddresses.isNotEmpty() || route.relayUrls.isNotEmpty()) &&
            route.relayUrls.all { it in approvedMeshRelays }
    }
}

/** Only the coordinator's current device journal may supply a route and seed.
 * Neither the request dispatcher nor the browser has an entry point here. */
internal class NativeRemoteLink private constructor(
    private val seed: String, private val route: DevicePeerRoute, val stop: () -> Unit,
) {
    fun current(profile: DeviceLinkProfile) =
        profile.seed == seed && profile.remoteRoute(route.peer) == route

    fun connects(peer: DeviceLinkPeer) = route.peer == peer

    fun view(id: Long, key: ByteArray, saved: Boolean, video: NativeRemoteVideo): Boolean {
        val identity = ByteArray(32) { seed.substring(it * 2, it * 2 + 2).toInt(16).toByte() }
        try {
            return NativeRemoteJni.viewScoped(id, identity, key, saved, route.json().toString().toByteArray(),
                JSONArray(approvedMeshRelays).toString().toByteArray(), video)
        } finally { identity.fill(0) }
    }

    companion object {
        fun acquire(record: DeviceLinkSnapshot, target: NativeRemoteTarget, stop: () -> Unit): NativeRemoteLink {
            check(record.revision == target.revision)
            val profile = checkNotNull(record.profile)
            return NativeRemoteLink(profile.seed, checkNotNull(profile.remoteRoute(target.peer)), stop)
        }
    }
}

private object NativeRemoteJni {
    @JvmStatic external fun open(): Long
    @JvmStatic external fun stop(id: Long)
    @JvmStatic external fun viewScoped(id: Long, seed: ByteArray, key: ByteArray, saved: Boolean,
        route: ByteArray, approved: ByteArray, video: NativeRemoteVideo): Boolean
}

// Keep decoder creation, rendering and teardown on the same blocking worker.
// The UI can revoke the call even when no more frames are arriving.
internal suspend fun NativeRemoteSurface.viewLinkedScreen(links: DeviceLinkCoordinator,
    target: NativeRemoteTarget, key: ByteArray, saved: Boolean, onPicture: (Int, Int) -> Unit): Boolean =
    withContext(Dispatchers.IO) {
        val id = NativeRemoteJni.open()
        check(id > 0)
        var receiver: NativeRemoteVideo? = null
        try {
            withContext(Dispatchers.Main.immediate) {
                receiver = bind({ NativeRemoteJni.stop(id) }, onPicture)
            }
            val video = checkNotNull(receiver)
            links.withRemoteLink(target, video::revoke) { link ->
                video.use { link.view(id, key, saved, it) }
            }
        } finally {
            NativeRemoteJni.stop(id)
            receiver?.close()
        }
    }
