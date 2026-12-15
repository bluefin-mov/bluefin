package org.bluefin.android

import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.launch
import org.json.JSONArray
import org.json.JSONObject

internal data class CatalogAction(val id: String, val label: String)
internal data class CatalogListing(val title: String, val overview: String, val status: String, val actions: List<CatalogAction>)
internal data class CatalogRequest(val id: String, val title: String, val notice: String,
    val choices: List<CatalogAction>, val requiresSelection: Boolean) {
    fun submission(chosen: Set<String>, confirmed: Boolean): JSONObject {
        require(confirmed && (!requiresSelection || chosen.isNotEmpty()))
        require(choices.map { it.id }.containsAll(chosen))
        return JSONObject().put("actionId", id).put("selections", JSONArray(chosen.sorted()))
            .put("authorizedUseConfirmed", true)
    }

    companion object {
        fun parse(action: CatalogAction, value: JSONObject): CatalogRequest {
            require(value.getString("id") == action.id)
            return CatalogRequest(action.id, value.getString("title"), value.getString("notice"),
                value.catalogChoices("choices", 256), value.getBoolean("requiresSelection"))
        }
    }
}

private fun JSONObject.catalogChoices(field: String, limit: Int): List<CatalogAction> {
    val array = getJSONArray(field)
    require(array.length() <= limit)
    return List(array.length()) {
        val value = array.getJSONObject(it)
        CatalogAction(value.getString("id"), value.getString("label"))
    }.also { choices -> require(choices.distinctBy { it.id }.size == choices.size) }
}

internal fun catalogListings(response: JSONObject, requests: Boolean): List<CatalogListing> {
    val items = response.getJSONArray("results")
    require(items.length() <= 100)
    return List(items.length()) {
        val item = items.getJSONObject(it)
        val year = if (item.isNull("year")) "" else " · " + item.getString("year")
        val status = when (item.getString("availability")) {
            "available" -> "In your library"
            "partiallyAvailable" -> "Partially available"
            "requested" -> "Already requested"
            else -> "Available to explore"
        }
        CatalogListing(item.getString("title") + year, item.getString("overview"), status,
            if (requests) item.catalogChoices("actions", 4) else emptyList())
    }
}

// The parent keys this UI by account, query and media type. A previous account's
// action must never be submitted against the newly selected library.
@Composable internal fun ConnectedCatalogResults(core: CoreClient, owner: Account, query: String, scope: MediaSearchScope) {
    var listings by remember { mutableStateOf(emptyList<CatalogListing>()) }
    var detail by remember { mutableStateOf<CatalogListing?>(null) }
    var attempt by remember { mutableIntStateOf(0) }
    var failed by remember { mutableStateOf(false) }
    LaunchedEffect(attempt) {
        failed = false
        try {
            val capabilities = core.callOwned(owner, "bluefinCapabilities")
            val discovery = capabilities.optJSONObject("discovery") ?: return@LaunchedEffect
            if (capabilities.optInt("protocolVersion") != 1 || !discovery.optBoolean("search")) return@LaunchedEffect
            val scopes = if (scope == MediaSearchScope.ALL) listOf(scope, MediaSearchScope.MUSIC) else listOf(scope)
            val hits = mutableListOf<CatalogListing>()
            for (kind in scopes) {
                val page = core.callOwned(owner, "serverDiscoverySearch", JSONObject().put("query", query)
                    .put("scope", kind.wire).put("page", 1))
                hits += catalogListings(page, discovery.optBoolean("requests"))
                if (core.account == owner) listings = hits.distinct()
            }
        } catch (cancelled: CancellationException) { throw cancelled }
        catch (_: Exception) { failed = true }
    }
    if (listings.isNotEmpty() || failed) Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
        Text("Connected catalog", style = MaterialTheme.typography.titleLarge)
        listings.forEach { item ->
            TextButton(onClick = { detail = item }) {
                Column(Modifier.fillMaxWidth()) {
                    Text(item.title, style = MaterialTheme.typography.titleMedium)
                    Text(if (item.actions.isEmpty()) item.status else item.actions.joinToString(" · ") { it.label })
                }
            }
        }
        if (failed) TextButton(onClick = { attempt++ }) { Text("Retry connected catalog") }
    }
    detail?.let { CatalogDetailDialog(core, owner, it) { detail = null } }
}

@Composable private fun CatalogDetailDialog(core: CoreClient, owner: Account, item: CatalogListing, close: () -> Unit) {
    val coroutine = rememberCoroutineScope()
    var form by remember { mutableStateOf<CatalogRequest?>(null) }
    var action by remember { mutableStateOf<CatalogAction?>(null) }
    var chosen by remember { mutableStateOf(setOf<String>()) }
    var confirmed by remember { mutableStateOf(false) }
    var busy by remember { mutableStateOf(false) }
    var message by remember { mutableStateOf<String?>(null) }
    var submitted by remember { mutableStateOf(false) }
    AlertDialog(onDismissRequest = { if (!busy) close() }, title = { Text(item.title) }, text = {
        Column(Modifier.verticalScroll(rememberScrollState()), verticalArrangement = Arrangement.spacedBy(10.dp)) {
            Text(item.status)
            if (item.overview.isNotBlank()) Text(item.overview)
            if (form == null) item.actions.forEach { ticket ->
                Button(enabled = !busy, onClick = {
                    busy = true
                    message = null
                    coroutine.launch {
                        try {
                            val result = core.callOwned(owner, "serverDiscoveryAction", JSONObject().put("actionId", ticket.id))
                            form = CatalogRequest.parse(ticket, result)
                            action = ticket
                        } catch (cancelled: CancellationException) { throw cancelled }
                        catch (_: Exception) { message = "Couldn’t load request options. Try again." }
                        finally { busy = false }
                    }
                }) { Text(ticket.label) }
            }
            if (!submitted) form?.let { request ->
                Text(request.title, style = MaterialTheme.typography.titleMedium)
                Text(request.notice)
                request.choices.forEach { option ->
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        Checkbox(option.id in chosen, enabled = !busy, onCheckedChange = {
                            chosen = if (it) chosen + option.id else chosen - option.id
                        })
                        Text(option.label)
                    }
                }
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Checkbox(confirmed, onCheckedChange = { confirmed = it }, enabled = !busy)
                    Text("I am authorized to request this media")
                }
                Button(enabled = !busy && confirmed && (!request.requiresSelection || chosen.isNotEmpty()), onClick = {
                    if (busy || submitted) return@Button
                    val fields = request.submission(chosen, confirmed)
                    busy = true
                    coroutine.launch {
                        try {
                            val receipt = core.callOwned(owner, "submitServerAction", fields)
                            message = receipt.getString("message")
                        } catch (cancelled: CancellationException) { throw cancelled }
                        catch (_: Exception) { message = "Couldn’t confirm the request. Check its status before trying again." }
                        finally { submitted = true; busy = false }
                    }
                }) { Text(action?.label ?: "Submit request") }
            }
            if (busy) LinearProgressIndicator(Modifier.fillMaxWidth())
            message?.let { Text(it) }
        }
    }, confirmButton = { TextButton(onClick = close, enabled = !busy) { Text("Done") } })
}
