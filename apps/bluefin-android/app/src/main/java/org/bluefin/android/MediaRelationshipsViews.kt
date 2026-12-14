package org.bluefin.android

import android.content.Intent
import android.net.Uri
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.dp

@Composable internal fun MediaRelationshipsSection(item: LibraryItem, model: LibraryModel) {
    if (item.type !in setOf("Episode", "Season", "Movie") || model.demo) return
    val current by model.relationships.collectAsState()
    val state = current.takeIf { it.itemId == item.id } ?: DetailRelationships(itemId = item.id, loading = true)
    var catalogDetail by remember(item.id, model.core.account?.scope) { mutableStateOf<FranchiseFilm?>(null) }
    val context = LocalContext.current
    Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
        if (state.loading) LinearProgressIndicator(Modifier.fillMaxWidth())
        if (item.type == "Episode" || item.type == "Season") {
            OutlinedButton(onClick = { state.series?.let(model::viewSeries) }, enabled = state.series != null) { Text("View series") }
            state.series?.let { Text(it.name, style = MaterialTheme.typography.titleMedium) }
            if (state.seriesResolved && state.series == null) Text("The full series is not available in this library.")
        } else {
            if (state.collections.isNotEmpty()) {
                Text("Collections", style = MaterialTheme.typography.titleLarge)
                state.collections.forEach { collection ->
                    OutlinedButton(onClick = { model.viewCollection(collection, item) }) { Text(collection.name) }
                }
                if (state.collectionsNext < state.collectionsTotal)
                    TextButton(onClick = model::moreCollections, enabled = !state.loading) { Text("More collections") }
            }
            state.filmsPage?.let { page ->
                Text("Other films in your library", style = MaterialTheme.typography.titleLarge)
                state.otherFilms.take(12).forEach { movie ->
                    OutlinedButton(onClick = { model.openRelatedFilm(movie, page) }) { Text(movie.name) }
                }
                if (state.filmsTotal > 0)
                    TextButton(onClick = { model.openRelationship(page) }) { Text("Browse all " + state.filmsTotal + " films") }
                else if (!state.loading && state.error == null) Text("No other films from this series are available in this library.")
            }
            state.franchise?.let { franchise ->
                Text(franchise.title, style = MaterialTheme.typography.titleLarge)
                if (state.catalogFilms.isNotEmpty()) Text("Catalog films · open a film to check library and provider availability.")
                state.catalogFilms.forEach { film ->
                    OutlinedButton(onClick = { catalogDetail = film }) {
                        Text(film.title + (film.year?.let { " · $it" } ?: "") + " · Catalog")
                    }
                }
                if (state.catalogNext != null)
                    TextButton(onClick = model::moreFranchiseCatalog, enabled = !state.loading) { Text("More films in this series") }
                CatalogSources(state.catalogSources) { url ->
                    if (safeCatalogHttpsUrl(url)) runCatching { context.startActivity(Intent(Intent.ACTION_VIEW, Uri.parse(url))) }
                }
            }
        }
        state.error?.let {
            Text(it, color = MaterialTheme.colorScheme.error)
            TextButton(onClick = model::retryRelationships, enabled = !state.loading) { Text("Retry relationships") }
        }
    }
    catalogDetail?.let { film ->
        AlertDialog(onDismissRequest = { catalogDetail = null }, title = { Text(film.title) },
            text = {
                Column(Modifier.heightIn(max = 540.dp).verticalScroll(rememberScrollState()),
                    verticalArrangement = Arrangement.spacedBy(12.dp)) {
                    film.year?.let { Text(it.toString()) }
                    if (film.summary.isNotBlank()) Text(film.summary)
                    CatalogLibrarySection(model.core, film.identity) { owned ->
                        catalogDetail = null
                        state.filmsPage?.let { model.openRelatedFilm(owned, it) }
                    }
                    CatalogOffersSection(model.core, film.identity)
                }
            },
            confirmButton = { TextButton(onClick = { catalogDetail = null }) { Text("Done") } })
    }
}
