package org.bluefin.android

import android.content.ClipData
import android.content.Context
import android.content.Intent
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.net.Uri
import android.os.PersistableBundle
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.Image
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.unit.dp
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.lifecycle.repeatOnLifecycle
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineStart
import java.io.InputStream
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.collect
import kotlinx.coroutines.flow.filterNotNull
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext

/** Presentation has no seed and never puts an invitation in saved instance state. */
internal class DeviceLinkUi(private val coordinator: DeviceLinkCoordinator) {
    var view by mutableStateOf<DeviceLinkView?>(null); private set
    var busy by mutableStateOf(false); private set
    private var actionProblem by mutableStateOf<String?>(null)
    private var refreshProblem by mutableStateOf<String?>(null)
    val problem: String? get() = actionProblem ?: refreshProblem
    private val operations = Mutex()
    private var attached = true
    val isAttached get() = attached
    fun detach() { attached = false }
    fun message(text: String) { if (attached) actionProblem = meshErrorMessage(text) }
    fun clearMessage() { actionProblem = null }
    private suspend fun change(showBusy: Boolean = true, work: suspend () -> DeviceLinkView) = operations.withLock {
        if (!attached) return@withLock
        if (showBusy) { busy = true; clearMessage() }
        try {
            val result = work()
            // A refresh often queues behind slow lookup. It cannot dismiss the user's error.
            if (attached) { view = result; refreshProblem = null }
        } catch (cancelled: CancellationException) { throw cancelled }
        catch (failure: Exception) {
            if (attached) {
                // Never leave an old QR visible after the host's custody becomes unknown.
                view = view?.copy(invitation = null)
                if (showBusy) actionProblem = meshErrorMessage(failure.message)
                else refreshProblem = meshErrorMessage(failure.message)
            }
        } finally { if (attached) busy = false }
    }
    suspend fun refresh() = change(false) { coordinator.refresh() }
    suspend fun showCode(lifetime: DeviceLinkCodeLifetime) = change { coordinator.showCode(lifetime) }
    suspend fun resume() = change { coordinator.resume() }
    suspend fun closeCode() = change { coordinator.closeCode() }
    suspend fun receive(code: String) = change { coordinator.receive(code) }
    suspend fun receiveManualCode(code: String, review: suspend (String) -> Boolean = { false },
        legacyPeer: Boolean = false, stillCurrent: () -> Boolean) = change {
        coordinator.receiveManualCode(code, review, legacyPeer) { attached && stillCurrent() }
    }
    suspend fun forget(peer: DeviceLinkPeer) = change { coordinator.forget(peer) }
    suspend fun clearExpiredClaim() = change { coordinator.clearExpiredClaim() }
}

/**
 * The primary Connect route drains one selected input under the inbox lock.
 * Recreation can keep a decoded draft for an explicit action, never an old prompt.
 */
internal class DeviceLinkImageReader(
    private val memory: MeshIntentInbox,
    private val currentAccount: () -> Account?
) {
    private var attached = true
    private var configurationRetired = false
    private var selection: MeshImageSelection? = memory.image

    fun own(value: MeshImageSelection) { if (attached && memory.image === value) selection = value }
    fun detach(changingConfigurations: Boolean) {
        attached = false
        configurationRetired = changingConfigurations
        if (!changingConfigurations) selection?.acceptsDecodedDraft = false
    }
    private fun eligible(value: MeshImageSelection): Boolean =
        (attached || configurationRetired) && value.acceptsDecodedDraft && memory.image === value &&
            memory.draft.revision == value.draftRevision && currentAccount() == value.account

    suspend fun read(value: MeshImageSelection, open: () -> InputStream,
        decode: suspend (ByteArray) -> String, retire: suspend () -> Unit): MeshDraft? =
        withContext(NonCancellable) {
            memory.operations.withLock {
                // A replacement may have waited for the retired reader's physical drain.
                // Recheck before opening: the old input may already have become a draft.
                if (memory.image !== value) return@withLock null
                own(value)
                var bytes: ByteArray? = null
                var decoded: String? = null
                var failure: Exception? = null
                try {
                    if (eligible(value)) {
                        bytes = withContext(Dispatchers.IO) { readMeshImage(open()) }
                        val code = decode(checkNotNull(bytes))
                        check(code.isNotBlank() && meshTextFits(code)) {
                            "Choose an image containing a Bluefin connection QR code."
                        }
                        decoded = code
                    }
                } catch (error: Exception) { failure = error }
                finally { bytes?.fill(0) }
                var result: MeshDraft? = null
                try {
                    // No replacement reader can enter until both file retirement and
                    // in-memory finalization finish inside this NonCancellable boundary.
                    retire()
                } finally {
                    try {
                        val code = decoded
                        if (failure == null && code != null && eligible(value) && memory.applyImage(value, code)) {
                            result = memory.draft
                            if (!attached) memory.retainedImageDraft(checkNotNull(result).revision)
                        }
                    } finally { memory.consumeImage(value) }
                }
                failure?.let { throw it }
                if (attached) result else null
            }
        }
}

private class DeviceLinkTakePicture : ActivityResultContracts.TakePicture() {
    override fun createIntent(context: Context, input: Uri): Intent =
        super.createIntent(context, input).apply {
            addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_GRANT_WRITE_URI_PERMISSION)
            clipData = ClipData.newRawUri("Bluefin connection photo", input)
        }
}

/** The same approved full fin is a real button in both window orientations. */
@Composable internal fun DeviceLinkLogo(onClick: () -> Unit, modifier: Modifier = Modifier,
    enabled: Boolean = true, description: String = "Show one-use connection code") {
    IconButton(onClick = onClick, enabled = enabled, modifier = modifier.semantics { contentDescription = description }) {
        Image(painterResource(R.drawable.bluefin_official_logo), null,
            Modifier.fillMaxSize(), contentScale = ContentScale.Fit)
    }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable internal fun DeviceLinksScreen(core: CoreClient, television: Boolean, issueRequest: Long,
    inbox: MeshIntentInbox?, issueHandled: (Long) -> Unit, account: () -> Unit, done: () -> Unit) {
    val libraryProgress by core.libraryLinks.progress.collectAsState()
    var comparison by remember(core) { mutableStateOf<Pair<String, kotlinx.coroutines.CompletableDeferred<Boolean>>?>(null) }
    suspend fun review(value: String): Boolean {
        val answer = kotlinx.coroutines.CompletableDeferred<Boolean>()
        comparison = value to answer
        return try { kotlinx.coroutines.withTimeoutOrNull(20_000L) { answer.await() } == true }
        finally { if (comparison?.second === answer) comparison = null }
    }
    comparison?.let { (digits, answer) ->
        AlertDialog(onDismissRequest = { answer.complete(false) },
            title = { Text("Do the characters match?") },
            text = { Text("$digits\nOnly confirm if both devices show these characters.") },
            confirmButton = { TextButton(onClick = { answer.complete(true) }) { Text("Codes match") } },
            dismissButton = { TextButton(onClick = { answer.complete(false) }) { Text("Decline") } })
    }
    var connectedLibrary by remember(core) { mutableStateOf(false) }
    if (connectedLibrary) {
        ConnectedLibraryDevicesScreen(core, television) { connectedLibrary = false }
        return
    }
    val context = LocalContext.current
    val host = context as? MainActivity
    var storageRetry by remember { mutableIntStateOf(0) }
    val availability = remember(core, storageRetry) { runCatching { core.deviceLinks } }
    val coordinator = availability.getOrNull()
    if (coordinator == null) {
        Column(Modifier.fillMaxWidth(), verticalArrangement = Arrangement.spacedBy(12.dp)) {
            Text("bluefin Connect", style = MaterialTheme.typography.headlineMedium)
            Text("Protected device links could not be opened. Retry after device storage is available.")
            Button(onClick = { storageRetry++ }) { Text("Retry protected storage") }
            TextButton(onClick = account) { Text("Connect a library account") }
            if (core.account?.meshSessionId != null) TextButton(onClick = { connectedLibrary = true }) { Text("Connected library device") }
            TextButton(onClick = done) { Text("Done") }
        }
        return
    }
    val state = remember(coordinator) { DeviceLinkUi(coordinator) }
    val memory = inbox ?: remember { MeshIntentInbox() }
    val pickerOwner = remember(memory) { memory.attachImagePicker(MeshPickerRoute.DEVICE_LINK) }
    val imageReader = remember(memory, core) { DeviceLinkImageReader(memory) { core.account } }
    val scope = rememberCoroutineScope()
    val lifecycle = LocalLifecycleOwner.current
    val appearanceOwner = remember { Any() }
    var peerToForget by remember { mutableStateOf<DeviceLinkPeer?>(null) }
    var now by remember { mutableLongStateOf(System.currentTimeMillis()) }
    var codeLifetime by rememberSaveable { mutableStateOf(DeviceLinkCodeLifetime.ThirtyMinutes) }
    DisposableEffect(state, host) {
        host?.passkeyAppearanceOwner = appearanceOwner
        onDispose {
            state.detach()
            imageReader.detach(host?.isChangingConfigurations == true)
            if (host?.passkeyAppearanceOwner === appearanceOwner) host.passkeyAppearanceOwner = null
        }
    }
    LaunchedEffect(state, lifecycle) {
        lifecycle.lifecycle.repeatOnLifecycle(Lifecycle.State.STARTED) {
            while (true) { state.refresh(); delay(1_000) }
        }
    }
    // Expiration is independent of a slow status call and never creates a replacement.
    LaunchedEffect(state, lifecycle) {
        lifecycle.lifecycle.repeatOnLifecycle(Lifecycle.State.STARTED) {
            while (true) { now = System.currentTimeMillis(); delay(250) }
        }
    }
    LaunchedEffect(state, issueRequest) {
        if (issueRequest > 0) {
            try { state.showCode(codeLifetime) } finally { issueHandled(issueRequest) }
        }
    }

    suspend fun receive(raw: String, legacyPeer: Boolean = false) {
        val draft = memory.draft
        state.clearMessage()
        try {
            if (legacyPeer || normalizeDeviceLocator(raw) != null || normalizeDeviceLinkManualCode(raw) != null) {
                val owner = core.account
                memory.clearNotice()
                state.receiveManualCode(raw, ::review, legacyPeer) { memory.draft.revision == draft.revision && core.account == owner }
                if (state.isAttached && state.problem == null) memory.clearDraft(draft.revision)
                return
            }
            if (normalizeLibraryShortCode(raw) != null) {
                core.libraryLinks.approveShortCode(raw)
                if (state.isAttached && memory.draft.revision == draft.revision) memory.clearDraft(draft.revision)
                return
            }
            val checked = coordinator.inspect(raw)
            if (!state.isAttached) return
            if (memory.draft.revision != draft.revision) {
                state.message("The entered code changed. Connect using the current code.")
                return
            }
            if (!checked.isDeviceLink && (core.account != null || core.cleanupPending || core.legacyAccountRetained)) {
                state.message("Finish the current library connection before using another account invitation.")
                return
            }
            check(memory.editCode(checked.code)) { "The connection code is too long." }
            val submittedRevision = memory.draft.revision
            memory.clearNotice()
            if (checked.isDeviceLink) {
                // Keep the selected code in memory when another pending operation blocks it.
                state.receive(checked.code)
                if (state.isAttached && state.problem == null) memory.clearDraft(submittedRevision)
            } else {
                // A deliberate Connect/image action enters the same native account
                // flow once; the destination consumes this exact draft revision.
                if (memory.requestConnect(submittedRevision)) account()
            }
        } catch (cancelled: CancellationException) { throw cancelled }
        catch (failure: Exception) { state.message(failure.message ?: "The connection code could not be checked.") }
    }
    LaunchedEffect(state, inbox) {
        if (inbox != null) snapshotFlow { inbox.first }.filterNotNull().collect { link ->
            if (link.kind == MeshLinkKind.CALLBACK) {
                account() // The account screen owns callback consumption.
            } else {
                receive(link.raw)
                inbox.consume(link.sequence)
            }
        }
    }

    val files = remember(context) { MeshCaptureFiles(context.applicationContext) }
    var captureName by rememberSaveable { mutableStateOf<String?>(null) }
    val latestCapture by rememberUpdatedState(captureName)
    var importing by remember { mutableStateOf(false) }
    val documents = remember { ActivityResultContracts.OpenDocument() }
    val canImport = remember(context) { documents.createIntent(context, arrayOf("image/*"))
        .resolveActivity(context.packageManager) != null }
    val canCapture = remember(context) { Intent(android.provider.MediaStore.ACTION_IMAGE_CAPTURE)
        .resolveActivity(context.packageManager) != null }
    fun removeCapture(name: String) {
        scope.launch(start = CoroutineStart.UNDISPATCHED) {
            memory.retireUnownedCapture(name) {
                withContext(Dispatchers.IO) { runCatching { files.remove(name) } }
            }
        }
    }
    DisposableEffect(memory, pickerOwner, host) {
        onDispose { memory.releaseImagePicker(pickerOwner, host?.isChangingConfigurations == true) }
    }
    DisposableEffect(files, memory) {
        memory.cleanImagesWith { selected -> selected.captureName?.let(files::remove) }
        runCatching { files.removeAbandoned(setOfNotNull(captureName, memory.pickerCaptureName(pickerOwner), memory.image?.captureName)) }
            .onFailure { state.message("Temporary photo cleanup needs another try before taking a photo.") }
        onDispose {
            if (host?.isChangingConfigurations != true) latestCapture
                ?.takeIf { it != memory.image?.captureName }?.let { runCatching { files.remove(it) } }
        }
    }
    val import = rememberLauncherForActivityResult(documents) { uri ->
        if (uri == null) memory.cancelImagePicker(pickerOwner)
        else {
            val selected = if (state.isAttached && uri.scheme == "content")
                memory.completeImagePicker(pickerOwner, core.account, documentUri = uri.toString())?.also(imageReader::own) else null
            if (selected == null) {
                memory.cancelImagePicker(pickerOwner)
                state.message("This image no longer belongs to the current connection. Choose it again when ready.")
            }
        }
    }
    val photo = rememberLauncherForActivityResult(DeviceLinkTakePicture()) { success ->
        val name = captureName ?: memory.pickerCaptureName(pickerOwner)
        if (name != null) {
            val selected = if (state.isAttached && success)
                memory.completeImagePicker(pickerOwner, core.account, captureName = name)?.also(imageReader::own) else null
            if (selected == null) {
                memory.cancelImagePicker(pickerOwner, name)
                removeCapture(name)
                state.message(if (success) "This photo no longer belongs to the current connection. Take it again when ready." else "Photo canceled.")
            }
        }
        captureName = null
    }
    LaunchedEffect(state, imageReader) {
        snapshotFlow { memory.image }.filterNotNull().collect { selected ->
            importing = true
            try {
                val draft = imageReader.read(selected, {
                    selected.captureName?.let(files::open) ?: run {
                        val uri = Uri.parse(checkNotNull(selected.documentUri))
                        require(uri.scheme == "content")
                        checkNotNull(context.contentResolver.openInputStream(uri))
                    }
                }, core::decodeMeshImage, {
                    withContext(Dispatchers.IO) { selected.captureName?.let(files::remove) }
                })
                if (draft != null && state.isAttached && core.account == selected.account &&
                    memory.draft.revision == draft.revision) receive(draft.code)
            } catch (cancelled: CancellationException) { throw cancelled }
            catch (failure: Exception) { state.message(failure.message ?: "The selected QR image could not be read.") }
            finally { importing = false }
        }
    }

    val view = state.view
    val libraryScope = core.account?.takeIf { it.meshSessionId != null }?.scope
    var settings by remember(libraryScope) { mutableStateOf<Pair<Boolean, Set<DeviceLinkPeer>>?>(null) }
    var sharing by remember(libraryScope) { mutableStateOf(false) }
    var anotherPerson by remember(libraryScope) { mutableStateOf(false) }
    LaunchedEffect(libraryScope, view?.peers, libraryProgress) {
        if (libraryScope != null) {
            try { settings = core.sharingSettings(libraryScope) }
            catch (e: kotlinx.coroutines.CancellationException) { throw e }
            catch (_: Exception) { settings = null }
        }
    }
    fun changeSharing(peer: DeviceLinkPeer?, automatic: Boolean?) {
        val owner = libraryScope ?: return
        if (sharing) return
        sharing = true
        scope.launch {
            try {
                core.shareLibrary(owner, peer, automatic)
                settings = core.sharingSettings(owner)
            } catch (e: kotlinx.coroutines.CancellationException) { throw e }
            catch (_: Exception) { state.message("Could not update library access. Check the selected library and try again.") }
            finally { sharing = false }
        }
    }
    val invite = view?.invitation?.takeIf { it.expiresAtUnixMs > now }
    var locator by remember(invite?.handle) { mutableStateOf<String?>(null) }
    LaunchedEffect(invite?.handle) {
        if (invite != null) {
            try { coordinator.offerLocator(invite.handle, { locator = displayDeviceLocator(it) }, ::review) }
            catch (cancelled: CancellationException) { throw cancelled }
            catch (_: Exception) { state.message("Code unavailable. Use the QR or private link.") }
            finally { locator = null }
        }
    }
    val scroll = rememberScrollState()
    LaunchedEffect(invite?.handle) { if (invite != null) scroll.scrollTo(0) }
    val code: @Composable () -> Unit = {
        if (invite != null) key(invite.handle) { DeviceLinkQr(core, invite, television) }
    }
    val controls: @Composable ColumnScope.(Boolean) -> Unit = { inlineCode ->
        Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
            Text("bluefin Connect", Modifier.weight(1f), style = MaterialTheme.typography.headlineMedium)
            TextButton(onClick = done) { Text("Done") }
        }
        if (invite == null) {
            FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                FilterChip(selected = !anotherPerson, onClick = { anotherPerson = false },
                    label = { Text("My device") }, enabled = !state.busy && !importing)
                FilterChip(selected = anotherPerson, onClick = { anotherPerson = true },
                    label = { Text("Another person") }, enabled = !state.busy && !importing)
            }
            Text(if (anotherPerson) "Link their device, then choose a library under Share access."
                else "Use a private, single-use code to link your device. Linking shares nothing.")
        } else {
            if (inlineCode) code()
            if (invite.browserLink(now) != null) {
                OutlinedButton(onClick = {
                    val link = invite.browserLink(System.currentTimeMillis())
                    if (link == null) {
                        state.message("This code expired. Invite the device again.")
                    } else {
                        val share = Intent(Intent.ACTION_SEND).apply {
                            type = "text/plain"
                            putExtra(Intent.EXTRA_TEXT, link)
                        }
                        runCatching { context.startActivity(Intent.createChooser(share, "Share private link")) }
                            .onFailure { state.message("Sharing is unavailable. Scan the QR code instead.") }
                    }
                }, enabled = !state.busy && !importing) { Text("Share private link") }
            }
            val connectionCode = locator
            if (connectionCode != null) {
                Text(connectionCode, style = MaterialTheme.typography.titleLarge, fontFamily = FontFamily.Monospace)
                TextButton(onClick = {
                    val link = invite.browserLink(System.currentTimeMillis())
                    if (link == null) {
                        state.message("This code expired. Invite the device again.")
                        return@TextButton
                    }
                    val clip = ClipData.newPlainText("bluefin private invitation", link)
                    clip.description.extras = PersistableBundle().apply {
                        putBoolean(android.content.ClipDescription.EXTRA_IS_SENSITIVE, true)
                    }
                    (context.getSystemService(Context.CLIPBOARD_SERVICE) as android.content.ClipboardManager)
                        .setPrimaryClip(clip)
                }) { Text("Copy private invitation") }
                Text("Enter this code on the other device. Compare all eight characters on both screens before confirming.")
            } else {
                Text("Scan this QR code on the device you want to link.")
            }
        }
        if (libraryProgress.message.isNotEmpty()) Text(libraryProgress.message)
        libraryProgress.shortCode?.takeIf { invite == null }?.let {
            Text("Library approval code", style = MaterialTheme.typography.labelLarge)
            Text(it, style = MaterialTheme.typography.headlineSmall)
            Text("Your linked device approves this automatically. You can close this screen.")
        }
        if (state.busy || importing) LinearProgressIndicator(Modifier.fillMaxWidth())
        state.problem?.let { Text(it, color = MaterialTheme.colorScheme.error) }
        memory.notice?.let { notice ->
            Text(notice)
            TextButton(onClick = memory::clearNotice) { Text("Dismiss") }
        }
        view?.notice?.let { Text(it) }
        if (invite != null) {
            Text("You can leave this screen. bluefin resumes when the devices are available.")
            OutlinedButton(onClick = { scope.launch { state.closeCode() } }, enabled = !state.busy) { Text("Cancel one-time code") }
        } else {
            if (view?.pending != true) {
                Button(onClick = { scope.launch { state.showCode(codeLifetime) } },
                    enabled = view != null && !state.busy && !importing) {
                    Image(painterResource(R.drawable.bluefin_official_logo), null,
                        Modifier.size(44.dp), contentScale = ContentScale.Fit)
                    Spacer(Modifier.width(12.dp))
                    Text(if (anotherPerson) "Link their device" else "Link my device")
                }
                DeviceLinkLifetimePicker(codeLifetime, { codeLifetime = it }, !state.busy && !importing)
            } else {
                Text("Finish the saved connection before creating a new code.")
            }
        }
        if (view?.pending == true || view == null) {
            OutlinedButton(onClick = { scope.launch { state.resume() } }, enabled = !state.busy) { Text("Resume connection") }
        }
        if (view?.expiredClaim == true) {
            TextButton(onClick = { scope.launch { state.clearExpiredClaim() } }, enabled = !state.busy) {
                Text("Clear expired incoming request")
            }
        }
        HorizontalDivider()
        Text("Code or invitation link", style = MaterialTheme.typography.titleMedium)
        TextEntry(memory.draft.code, { state.clearMessage(); memory.editCode(deviceCodeEntry(it, memory.draft.code)) },
            "Three digits, older code or invitation link", television, Modifier.fillMaxWidth(), keyboardType = KeyboardType.Uri)
        val entered = memory.draft
        val libraryCode = normalizeLibraryShortCode(entered.code) != null
        fun submit(legacyPeer: Boolean) {
            scope.launch {
                if (memory.draft.revision == entered.revision) receive(entered.code, legacyPeer)
            }
        }
        Button(onClick = { submit(false) }, enabled = !state.busy && !importing && entered.code.isNotBlank()) {
            Text(if (libraryCode) "Approve library code" else "Connect")
        }
        if (libraryCode) {
            OutlinedButton(onClick = { submit(true) }, enabled = !state.busy && !importing) {
                Text("Connect to an older device")
            }
        }
        if (memory.draft.code.isNotEmpty()) TextButton(onClick = { state.clearMessage(); memory.clearDraft() },
            enabled = !state.busy && !importing) { Text("Use another code") }
        if (canCapture) OutlinedButton(onClick = cameraClick@{
            if (captureName != null || !memory.canLaunchImagePicker(pickerOwner)) return@cameraClick
            try {
                files.removeAbandoned(emptySet())
                val capture = files.create(); captureName = capture.first
                check(memory.prepareImagePicker(pickerOwner, core.account, capture.first))
                photo.launch(capture.second)
            } catch (_: Exception) {
                captureName?.let { memory.cancelImagePicker(pickerOwner, it); removeCapture(it) }; captureName = null
                state.message("The camera could not open. Import an image or enter the code.")
            }
        }, enabled = !state.busy && !importing && captureName == null && !memory.imagePickerPending(pickerOwner)) { Text("Take photo of QR code") }
        if (canImport) OutlinedButton(onClick = imageClick@{
            if (!memory.prepareImagePicker(pickerOwner, core.account)) return@imageClick
            runCatching {
                import.launch(arrayOf("image/*"))
            }.onFailure {
                memory.cancelImagePicker(pickerOwner)
                state.message("The image picker could not open. Enter the connection code.")
            }
        }, enabled = !state.busy && !importing && captureName == null && !memory.imagePickerPending(pickerOwner)) { Text("Import QR image") }
        if (!canCapture && !canImport) Text("Enter a connection code or open a bluefin link on this device.")
        HorizontalDivider()
        Text("Share access", style = MaterialTheme.typography.titleLarge)
        Text("Movie and music libraries", style = MaterialTheme.typography.titleMedium)
        Text(if (libraryScope == null) "Open a library to share it."
            else "Linking shares nothing. Share the selected library with one linked device.")
        Text("Computers", style = MaterialTheme.typography.titleMedium)
        Text("Remote requires separate approval on the computer.")
        Text("Private files", style = MaterialTheme.typography.titleMedium)
        Text("Library sharing excludes private files.")
        Text("Linked devices", style = MaterialTheme.typography.titleMedium)
        if (view?.peers?.isEmpty() == true) Text("No linked devices yet.")
        view?.peers?.forEach { peer ->
            Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
                Text(peer.label, Modifier.weight(1f))
                settings?.let { (_, grants) ->
                    if (peer in grants) Text("Sharing enabled")
                    else TextButton(onClick = { changeSharing(peer, null) },
                        enabled = !sharing && !state.busy && view?.pending != true) { Text("Share library") }
                }
                TextButton(onClick = { peerToForget = peer }, enabled = !state.busy && view?.pending != true) { Text("Remove") }
            }
        }
        Text("Shared libraries connect directly to their server. Your other device does not need to stay open for playback.")
        DeviceMeshProtocolsPanel(coordinator, view, television, state.busy || importing) { state.refresh() }
        DevicePeerMusicPanel(core, coordinator, view, television, state.busy || importing) { state.refresh() }

        SavedLibrarySelection(core)
        if (core.account?.meshSessionId != null) {
            HorizontalDivider()
            Text("Manage the connected library’s own device links and sharing permissions. Administrator access is required.")
            OutlinedButton(onClick = { connectedLibrary = true }, enabled = !state.busy && !importing) { Text("Connected library device") }
        }

        if (!anotherPerson) {
            OutlinedButton(onClick = account, enabled = !state.busy && !importing) { Text("Connect a library account") }
        }
        Spacer(Modifier.height(24.dp))
    }
    // Keep all four quiet margins in view even on 720p televisions. Only the
    // instructions scroll in landscape, including when new notices arrive.
    BoxWithConstraints(Modifier.fillMaxSize()) {
        val split = invite != null && maxWidth >= 600.dp && maxWidth > maxHeight && maxHeight >= 312.dp
        val side = minOf(maxWidth * .48f, maxHeight - 72.dp, 520.dp)
        Row(Modifier.fillMaxSize(), horizontalArrangement = Arrangement.spacedBy(24.dp)) {
            Column(Modifier.weight(1f).fillMaxHeight().verticalScroll(scroll)
                .semantics { contentDescription = "Bluefin standalone Connect" },
                verticalArrangement = Arrangement.spacedBy(12.dp)) { controls(!split) }
            if (split) Column(Modifier.width(side).align(Alignment.CenterVertically),
                horizontalAlignment = Alignment.CenterHorizontally) { code() }
        }
    }
    peerToForget?.let { peer ->
        AlertDialog(onDismissRequest = { peerToForget = null },
            title = { Text("Remove this saved device?") },
            text = { Text(peer.label + " will need a new code to link again. Its file grants, song shares and active downloads will stop, and it will be removed from your notification groups.") },
            confirmButton = { TextButton(onClick = { peerToForget = null; scope.launch { state.forget(peer) } }) { Text("Remove device") } },
            dismissButton = { TextButton(onClick = { peerToForget = null }) { Text("Keep device") } })
    }
}

@Composable private fun DeviceLinkQr(core: CoreClient, invite: DeviceLinkInvite, television: Boolean) {
    val dark = isSystemInDarkTheme()
    var bitmap by remember(invite.handle, dark) { mutableStateOf<Bitmap?>(null) }
    var problem by remember(invite.handle, dark) { mutableStateOf("") }
    LaunchedEffect(core, invite.handle, dark) {
        var bytes: ByteArray? = null
        try {
            // Rendering another appearance never invokes issuance or consumes a code.
            bytes = core.deviceLinks.qr(invite, dark)
            val encoded = checkNotNull(bytes)
            bitmap = withContext(Dispatchers.IO) {
                check(encoded.size in 1..1024 * 1024)
                val bounds = BitmapFactory.Options().apply { inJustDecodeBounds = true }
                BitmapFactory.decodeByteArray(encoded, 0, encoded.size, bounds)
                check(meshQrBoundsAllowed(encoded.size, bounds.outMimeType, bounds.outWidth, bounds.outHeight))
                checkNotNull(BitmapFactory.decodeByteArray(encoded, 0, encoded.size))
            }
        } catch (cancelled: CancellationException) { throw cancelled }
        catch (failure: Exception) { problem = meshErrorMessage(failure.message) }
        finally { bytes?.fill(0) }
    }
    PasskeyQrImage(bitmap, problem, dark, television, title = "Connect devices",
        description = "Scan this one-use Bluefin device connection QR code", connect = true)
}


@Composable
internal fun DeviceLinkLifetimePicker(
    selected: DeviceLinkCodeLifetime,
    onSelected: (DeviceLinkCodeLifetime) -> Unit,
    enabled: Boolean
) {
    var expanded by remember { mutableStateOf(false) }
    Box {
        OutlinedButton(onClick = { expanded = true }, enabled = enabled) {
            Text("Expires in ${selected.label}")
        }
        DropdownMenu(expanded = expanded && enabled, onDismissRequest = { expanded = false }) {
            DeviceLinkCodeLifetime.entries.forEach { lifetime ->
                DropdownMenuItem(text = { Text(lifetime.label) }, onClick = {
                    expanded = false
                    onSelected(lifetime)
                })
            }
        }
    }
}

@Composable private fun SavedLibrarySelection(core: CoreClient) {
    val libraries by core.savedLibraries.collectAsState()
    val selected by core.meshRecoveryOwner.collectAsState()
    val scope = rememberCoroutineScope()
    var busy by remember { mutableStateOf(false) }
    var problem by remember { mutableStateOf<String?>(null) }
    LaunchedEffect(core) {
        try { core.refreshSavedLibraries() } catch (failure: Exception) { problem = failure.message }
    }
    if (libraries.isNotEmpty()) {
        Text("Your libraries", style = MaterialTheme.typography.titleMedium)
        for (library in libraries) {
            OutlinedButton(enabled = !busy && selected != library.account, onClick = {
                busy = true; problem = null
                scope.launch {
                    try { core.selectSavedLibrary(library.account) }
                    catch (cancelled: CancellationException) { throw cancelled }
                    catch (failure: Exception) { problem = failure.message }
                    finally { busy = false }
                }
            }) { Text(library.label + if (selected == library.account) " · Selected" else "") }
        }
    }
    problem?.let { Text(it, style = MaterialTheme.typography.bodySmall) }
}
