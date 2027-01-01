package org.bluefin.android

import android.graphics.Bitmap
import androidx.activity.compose.BackHandler
import androidx.compose.foundation.Image
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalUriHandler
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.window.Dialog
import androidx.compose.ui.window.DialogProperties
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.repeatOnLifecycle
import androidx.lifecycle.compose.LocalLifecycleOwner
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.currentCoroutineContext
import kotlinx.coroutines.ensureActive
import java.time.LocalDate
import java.time.Instant

@Stable
private class SportsLoad<T> {
    var feed by mutableStateOf<PublicSportsFeed<T>?>(null)
    var loading by mutableStateOf(false)
    var problem by mutableStateOf<String?>(null)
    var token: Any? = null
}
@Composable private fun <T> rememberSportsLoad(core: CoreClient, key: String, retry: Int, active: Boolean,
    fetch: suspend (() -> Boolean) -> PublicSportsFeed<T>): SportsLoad<T> {
    val owner = core.account
    val lifecycle = LocalLifecycleOwner.current.lifecycle
    val state = remember(core, owner, key) { SportsLoad<T>() }
    val foreground = rememberUpdatedState(active)
    val request = rememberUpdatedState(fetch)
    DisposableEffect(state) { onDispose { state.token = null } }
    LaunchedEffect(state, retry, active, lifecycle) {
        if (!active) return@LaunchedEffect
        lifecycle.repeatOnLifecycle(Lifecycle.State.STARTED) {
            val token = Any(); state.token = token
            val current = { state.token === token && foreground.value && core.account == owner }
            state.loading = true; state.problem = null
            try {
                val result = request.value(current)
                currentCoroutineContext().ensureActive()
                if (current()) state.feed = result
            } catch (cancelled: CancellationException) { throw cancelled }
            catch (_: Exception) { if (current()) state.problem = "ESPN could not be reached for this selection. Try again." }
            finally { if (state.token === token) state.loading = false }
        }
    }
    return state
}

@Composable internal fun BroadcastShelf(model: LibraryModel, play: (LibraryItem) -> Unit) {
    val owner = model.core.account ?: return
    val games = model.sportsListings
    if (games.isEmpty()) return
    var now by remember { mutableStateOf(Instant.now()) }
    LaunchedEffect(games) {
        while (true) {
            now = Instant.now()
            kotlinx.coroutines.delay(1_000)
        }
    }
    val visible = games.filter { it.end > now }
    if (visible.isEmpty()) return
    Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
        Text("Sports on your channels", style = MaterialTheme.typography.titleLarge)
        val (verified, scheduled) = visible.partition { it.canWatch(now) }
        for ((heading, entries) in listOf(
            "Verified live playback" to verified,
            "Channel guide and schedules" to scheduled
        )) {
            if (entries.isEmpty()) continue
            Text(heading, style = MaterialTheme.typography.titleMedium)
            LazyRow(horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                items(entries, key = { it.key }) { game ->
                    Card(onClick = {
                        if (model.core.account == owner && game in model.sportsListings) {
                            if (game.canWatch(Instant.now())) play(game.channel) else model.select(game.channel)
                        }
                    }, modifier = Modifier.width(252.dp)) {
                        Column(Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                            Text(if (game.canWatch(now)) "Live now" else game.timeLabel(), style = MaterialTheme.typography.labelLarge)
                            Text(game.title, style = MaterialTheme.typography.titleMedium, minLines = 2, maxLines = 2, overflow = TextOverflow.Ellipsis)
                            Text((if (game.canWatch(now)) "Watch " else "Guide · ") + game.channel.name, maxLines = 1, overflow = TextOverflow.Ellipsis)
                        }
                    }
                }
            }
        }
    }
}

internal data class SportsShortcut(val id: String, val title: String) {
    val league get() = PublicSportsLeague.entries.find { legacyDiscoveryCompetition(it.id) == id }
}

internal object SportsShortcuts {
    private const val KEY = "scoreboardOrder"
    private fun prefs(context: android.content.Context) = context.getSharedPreferences("sports", 0)
    fun read(context: android.content.Context): List<SportsShortcut> {
        val defaults = PublicSportsLeague.entries.map { SportsShortcut(requireNotNull(legacyDiscoveryCompetition(it.id)), it.title) }
        val rows = runCatching { org.json.JSONArray(prefs(context).getString(KEY, "[]")) }.getOrNull() ?: return defaults
        val saved = (0 until rows.length()).mapNotNull { i ->
            runCatching {
                val row = rows.getJSONObject(i)
                val key = row.getString("id")
                DiscoveryContract.competition(key)
                SportsShortcut(key, requireNotNull(DiscoveryContract.text(row, "title", 512)))
            }.getOrNull()
        }
        return (saved + defaults).distinctBy { it.id }
    }
    fun save(context: android.content.Context, entries: List<SportsShortcut>) {
        val rows = org.json.JSONArray()
        entries.forEach { rows.put(org.json.JSONObject().put("id", it.id).put("title", it.title)) }
        prefs(context).edit().putString(KEY, rows.toString()).apply()
    }
}

@Composable internal fun PublicSportsScreen(model: LibraryModel, television: Boolean,
    connect: () -> Unit, selectLibraryChannel: (LibraryItem) -> Unit) {
    val context = LocalContext.current
    var shortcuts by remember { mutableStateOf(SportsShortcuts.read(context)) }
    var explore by remember(model.core.account) { mutableStateOf(false) }
    var start by remember(model.core.account) { mutableStateOf<SportsShortcut?>(null) }
    var more by remember { mutableStateOf(false) }
    var leagueId by rememberSaveable { mutableStateOf(shortcuts.firstNotNullOf { it.league }.id) }
    fun choose(item: SportsShortcut?) {
        more = false
        val league = item?.league
        if (league != null) leagueId = league.id
        else { start = item; explore = true }
    }
    if (explore) {
        PublicSportsDiscoveryScreen(model, television, connect, selectLibraryChannel, start) {
            shortcuts = SportsShortcuts.read(context)
            explore = false
        }
        return
    }
    if (more) Dialog(onDismissRequest = { more = false },
        properties = DialogProperties(usePlatformDefaultWidth = false)) {
        Surface(Modifier.fillMaxWidth(if (television) 0.7f else 0.95f).heightIn(max = 620.dp), shape = MaterialTheme.shapes.extraLarge) {
            var editing by remember { mutableStateOf(false) }
            LazyColumn(Modifier.padding(16.dp)) {
                item {
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        TextButton(onClick = { if (editing) editing = false else more = false }) { Text("Done") }
                        if (!editing) {
                            TextButton(onClick = { choose(null) }) { Text("All competitions") }
                            TextButton(onClick = { editing = true }) { Text("Edit") }
                        }
                    }
                }
                items(shortcuts, key = { it.id }) { item ->
                    val index = shortcuts.indexOf(item)
                    fun move(delta: Int) {
                        val target = index + delta
                        if (target !in shortcuts.indices || shortcuts.getOrNull(index) != item) return
                        shortcuts = shortcuts.toMutableList().apply { removeAt(index); add(target, item) }
                        SportsShortcuts.save(context, shortcuts)
                    }
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        if (editing) {
                            Text(item.title, Modifier.weight(1f), maxLines = 2)
                            TextButton(onClick = { move(-1) }, enabled = index > 0) { Text("Up") }
                            TextButton(onClick = { move(1) }, enabled = index < shortcuts.lastIndex) { Text("Down") }
                            if (item.league == null) TextButton(onClick = {
                                shortcuts = shortcuts - item
                                SportsShortcuts.save(context, shortcuts)
                            }) { Text("Remove") }
                        } else TextButton(onClick = { choose(item) }, modifier = Modifier.fillMaxWidth()) { Text(item.title) }
                    }
                }
            }
        }
    }
    val league = PublicSportsLeague.from(leagueId) ?: PublicSportsLeague.NHL
    var tab by rememberSaveable { mutableStateOf("Scores") }
    var date by rememberSaveable { mutableStateOf(LocalDate.now().toString()) }
    var selected by remember(model.core.account, leagueId) { mutableStateOf<PublicSportsEvent?>(null) }
    val following = rememberPublicSportsFollowing()
    Column(Modifier.fillMaxSize(), verticalArrangement = Arrangement.spacedBy(4.dp)) {
        Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
            LazyRow(Modifier.weight(1f), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                val visible = shortcuts.take(if (television) 6 else 4).toMutableList()
                if (visible.none { it.league == league }) visible[visible.lastIndex] = shortcuts.first { it.league == league }
                items(visible, key = { it.id }) { item ->
                    FilterChip(selected = item.league == league, onClick = { choose(item) },
                        label = { Text(item.title, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.widthIn(max = 180.dp)) })
                }
            }
            TextButton(onClick = { more = true }) { Text("More…") }
        }
        Row(Modifier.fillMaxWidth().horizontalScroll(rememberScrollState()), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            listOf("Scores", "Standings", "Following").forEach { value ->
                FilterChip(selected = tab == value, onClick = { tab = value }, label = { Text(value) })
            }
        }
        when (tab) {
            "Standings" -> SportsStandings(model.core, league, selected == null, television, following)
            "Following" -> SportsFollowing(model.core, league, selected == null, television, following)
            else -> SportsScores(model, league, date, { date = it }, selected == null, television, following,
                connect, selectLibraryChannel) { selected = it }
        }
    }
    selected?.let { event ->
        SportsGame(model.core, event, television, true, following) { if (selected == event) selected = null }
    }
}

@Composable private fun SportsScores(model: LibraryModel, league: PublicSportsLeague, date: String,
    changeDate: (String) -> Unit, active: Boolean, television: Boolean, following: Set<String>,
    connect: () -> Unit, selectLibraryChannel: (LibraryItem) -> Unit, select: (PublicSportsEvent) -> Unit) {
    val listingOwner = model.core.account
    var retry by remember { mutableIntStateOf(0) }
    var followedOnly by rememberSaveable { mutableStateOf(false) }
    var datePicker by rememberSaveable { mutableStateOf(false) }
    var editDate by remember(date) { mutableStateOf(date) }
    var dateProblem by remember(date) { mutableStateOf<String?>(null) }
    val load = rememberSportsLoad(model.core, "scores/" + league.id + "/" + date, retry, active) { current ->
        model.core.publicSportsScoreboard(league, date, current)
    }
    val events = load.feed?.data?.filter { !followedOnly || it.follows(following) }
    LazyColumn(Modifier.fillMaxSize(), verticalArrangement = Arrangement.spacedBy(12.dp),
        contentPadding = PaddingValues(bottom = 24.dp)) {
        item {
            Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
                TextButton(onClick = { changeDate(LocalDate.parse(date).minusDays(1).toString()) },
                    enabled = date > "1900-01-01", modifier = Modifier.semantics { contentDescription = "Previous day" }) { Text("‹") }
                TextButton(onClick = { datePicker = !datePicker }, modifier = if (television) Modifier.widthIn(min = 130.dp) else Modifier.weight(1f)) {
                    val day = LocalDate.parse(date)
                    Text(if (day == LocalDate.now()) "Today" else day.format(java.time.format.DateTimeFormatter.ofLocalizedDate(java.time.format.FormatStyle.MEDIUM)))
                }
                TextButton(onClick = { changeDate(LocalDate.parse(date).plusDays(1).toString()) },
                    enabled = date < "2200-12-31", modifier = Modifier.semantics { contentDescription = "Next day" }) { Text("›") }
                if (television) {
                    Spacer(Modifier.weight(1f))
                    FilterChip(selected = followedOnly, onClick = { followedOnly = !followedOnly }, label = { Text("Followed teams") })
                    TextButton(onClick = { retry++ }, enabled = !load.loading) { Text("Refresh") }
                }
            }
            if (datePicker) {
                TextEntry(editDate, { editDate = it.take(10) }, "Game date · YYYY-MM-DD", television, modifier = Modifier.fillMaxWidth())
                Row {
                    TextButton(onClick = { changeDate(LocalDate.now().toString()); datePicker = false }) { Text("Today") }
                    Button(onClick = {
                        if (publicSportsDate(editDate)) { dateProblem = null; changeDate(editDate); datePicker = false }
                        else dateProblem = "Enter a valid date from 1900 through 2200."
                    }) { Text("Go") }
                }
                dateProblem?.let { Text(it) }
            }
            if (!television) Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
                FilterChip(selected = followedOnly, onClick = { followedOnly = !followedOnly }, label = { Text("Followed teams") })
                Spacer(Modifier.weight(1f))
                TextButton(onClick = { retry++ }, enabled = !load.loading) { Text("Refresh") }
            }
        }
        item { BroadcastShelf(model, selectLibraryChannel) }
        item { SportsLoadStatus(load.loading, load.problem, load.feed?.fetchedAt, load.feed?.stale == true) { retry++ } }
        if (events != null && events.isEmpty()) item {
            Text(if (load.feed?.data?.isEmpty() == true)
                "ESPN reports no " + league.title + " games for " + date + "."
                else "No games for your followed teams on this date. Turn off Followed teams to see all games.")
        }
        val columns = if (television) 2 else 1
        items(events.orEmpty().chunked(columns), key = { it.first().key }) { games ->
            Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(14.dp)) {
                games.forEach { event ->
                    val upcoming = event.status.state == "pre"
                    Card(onClick = { select(event) }, modifier = Modifier.weight(1f),
                        colors = CardDefaults.cardColors(containerColor = MaterialTheme.colorScheme.onSurface.copy(alpha = .08f),
                            contentColor = MaterialTheme.colorScheme.onSurface)) {
                        Column(Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                            Text(if (upcoming) event.startLabel() else event.status.detail ?: event.startLabel(),
                                style = MaterialTheme.typography.labelLarge, maxLines = 1, overflow = TextOverflow.Ellipsis)
                            SportsTeamLine(if (upcoming) event.away.copy(score = null) else event.away, Modifier.fillMaxWidth())
                            SportsTeamLine(if (upcoming) event.home.copy(score = null) else event.home, Modifier.fillMaxWidth())
                            Text(event.broadcasts.joinToString(" · ").ifBlank { "Game details" }, maxLines = 1,
                                overflow = TextOverflow.Ellipsis, style = MaterialTheme.typography.labelLarge)
                        }
                    }
                }
                if (games.size < columns) Spacer(Modifier.weight(1f))
            }
        }
        if (listingOwner == null) item { TextButton(onClick = connect) { Text("Connect your library channels") } }
        item { SportsSource(league) }
    }
}
@Composable private fun SportsTeamLine(team: PublicSportsTeam, modifier: Modifier = Modifier) {
    Row(modifier, verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(12.dp)) {
        SportsLogo(team, Modifier.size(40.dp))
        Text(team.name, Modifier.weight(1f), style = MaterialTheme.typography.titleMedium)
        team.score?.let { Text(it, style = MaterialTheme.typography.headlineSmall) }
    }
}
@Composable private fun SportsLogo(team: PublicSportsTeam, modifier: Modifier) {
    var bitmap by remember(team.id, team.logo) { mutableStateOf<Bitmap?>(null) }
    LaunchedEffect(team.id, team.logo) {
        team.logo?.takeIf(::publicSportsLogo)?.let { url ->
            val result = Artwork.publicSourcePortrait(url)
            currentCoroutineContext().ensureActive()
            bitmap = result
        }
    }
    Box(modifier, contentAlignment = Alignment.Center) {
        bitmap?.let { Image(it.asImageBitmap(), contentDescription = team.name + " logo", modifier = Modifier.fillMaxSize(), contentScale = ContentScale.Fit) }
            ?: Text(team.abbreviation ?: team.name.take(3), style = MaterialTheme.typography.labelMedium)
    }
}
@Composable private fun SportsLoadStatus(loading: Boolean, problem: String?, fetchedAt: String?, stale: Boolean, retry: () -> Unit) {
    if (loading) LinearProgressIndicator(Modifier.fillMaxWidth())
    problem?.let { Text(it); TextButton(onClick = retry, enabled = !loading) { Text("Retry sports feed") } }
    fetchedAt?.let { value ->
        val time = runCatching { java.time.Instant.parse(value).atZone(java.time.ZoneId.systemDefault())
            .format(java.time.format.DateTimeFormatter.ofLocalizedTime(java.time.format.FormatStyle.SHORT)) }.getOrNull()
        Text("ESPN" + (time?.let { " · Updated " + it } ?: "") + if (stale) " · Saved scores" else "",
            style = MaterialTheme.typography.bodySmall)
    }
}
@Composable private fun SportsSource(league: PublicSportsLeague) {
    val uri = LocalUriHandler.current
    var failure by remember { mutableStateOf(false) }
    TextButton(onClick = { runCatching { uri.openUri("https://www.espn.com/" + when (league) {
        PublicSportsLeague.EPL, PublicSportsLeague.MLS -> "soccer/"
        else -> league.id + "/"
    }) }.onFailure { failure = true } }) { Text("Scores and information: ESPN") }
    if (failure) Text("This device could not open ESPN. Visit www.espn.com.")
}
@Composable private fun SportsFollowing(core: CoreClient, league: PublicSportsLeague, active: Boolean,
    television: Boolean, following: Set<String>) {
    val context = LocalContext.current
    var retry by remember { mutableIntStateOf(0) }
    val load = rememberSportsLoad(core, "teams/" + league.id, retry, active) { current -> core.publicSportsTeams(league, current) }
    LazyColumn(Modifier.fillMaxSize(), verticalArrangement = Arrangement.spacedBy(12.dp), contentPadding = PaddingValues(bottom = 24.dp)) {
        item {
            Text("Follow " + league.title + " teams", style = MaterialTheme.typography.titleLarge)
            Text("Saved on this device. Your follows filter Scores without a library account.")
            SportsLoadStatus(load.loading, load.problem, load.feed?.fetchedAt, load.feed?.stale == true) { retry++ }
            PublicSportsFollowing.problem?.let { Text(it) }
        }
        items(load.feed?.data.orEmpty(), key = { it.id }) { team ->
            Card(Modifier.fillMaxWidth()) {
                Column(Modifier.padding(if (television) 20.dp else 16.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    SportsTeamLine(team)
                    val saved = team.followKey(league) in following
                    OutlinedButton(onClick = { PublicSportsFollowing.set(context, team, league, !saved) }) {
                        Text(if (saved) "Unfollow " + team.name else "Follow " + team.name)
                    }
                }
            }
        }
        item { SportsSource(league) }
    }
}
@Composable private fun SportsStandings(core: CoreClient, league: PublicSportsLeague, active: Boolean,
    television: Boolean, following: Set<String>) {
    var retry by remember { mutableIntStateOf(0) }
    val load = rememberSportsLoad(core, "standings/" + league.id, retry, active) { current -> core.publicSportsStandings(league, current) }
    LazyColumn(Modifier.fillMaxSize(), verticalArrangement = Arrangement.spacedBy(12.dp), contentPadding = PaddingValues(bottom = 24.dp)) {
        item {
            Text(league.title + " standings", style = MaterialTheme.typography.titleLarge)
            SportsLoadStatus(load.loading, load.problem, load.feed?.fetchedAt, load.feed?.stale == true) { retry++ }
            TextButton(onClick = { retry++ }, enabled = !load.loading) { Text("Refresh standings") }
        }
        if (load.feed?.data?.isEmpty() == true) item { Text("ESPN has not reported standings for this league.") }
        load.feed?.data.orEmpty().forEach { group ->
            item(key = "group/" + group.id) { Text(group.name, style = MaterialTheme.typography.titleLarge) }
            items(group.entries, key = { group.id + "/" + it.team.id }) { standing ->
                Card(Modifier.fillMaxWidth()) {
                    Column(Modifier.padding(if (television) 20.dp else 16.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                        standing.rank?.let { Text("Rank " + it, style = MaterialTheme.typography.labelLarge) }
                        SportsTeamLine(standing.team)
                        if (standing.team.followKey(league) in following) Text("Following", color = MaterialTheme.colorScheme.primary)
                        standing.stats.forEach { (label, value) -> Text(label + ": " + value, style = MaterialTheme.typography.bodyMedium) }
                    }
                }
            }
        }
        item { SportsSource(league) }
    }
}
@Composable private fun SportsGame(core: CoreClient, selected: PublicSportsEvent, television: Boolean, active: Boolean,
    following: Set<String>, dismiss: () -> Unit) {
    var tab by rememberSaveable(selected.key) { mutableStateOf("Summary") }
    var retry by remember { mutableIntStateOf(0) }
    val context = LocalContext.current
    val uri = LocalUriHandler.current
    var sourceProblem by remember(selected.key) { mutableStateOf(false) }
    val load = rememberSportsLoad(core, "game/" + selected.key + "/" + selected.home.id + "/" + selected.away.id,
        retry, active) { current -> core.publicSportsEvent(selected, current) }
    val event = load.feed?.data ?: selected
    Dialog(onDismissRequest = dismiss, properties = DialogProperties(usePlatformDefaultWidth = false)) {
        BackHandler(onBack = dismiss)
        Surface(Modifier.fillMaxSize()) {
            Column(Modifier.fillMaxSize().padding(if (television) 28.dp else 16.dp), verticalArrangement = Arrangement.spacedBy(12.dp)) {
                TextButton(onClick = dismiss) { Text("Back to scores") }
                Text(event.name, style = MaterialTheme.typography.headlineSmall)
                Text(event.startLabel(), maxLines = 1, overflow = TextOverflow.Ellipsis)
                Row(Modifier.fillMaxWidth().horizontalScroll(rememberScrollState()), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    listOf("Summary", "Stats", "Plays").forEach { value ->
                        FilterChip(selected = tab == value, onClick = { tab = value }, label = { Text(value) })
                    }
                    TextButton(onClick = { retry++ }, enabled = !load.loading) { Text("Refresh game") }
                }
                LazyColumn(Modifier.fillMaxSize(), verticalArrangement = Arrangement.spacedBy(12.dp), contentPadding = PaddingValues(bottom = 24.dp)) {
                    item { SportsLoadStatus(load.loading, load.problem, load.feed?.fetchedAt, load.feed?.stale == true) { retry++ } }
                    when (tab) {
                        "Stats" -> {
                            if (load.feed != null && event.stats.isEmpty()) item { Text("ESPN has not reported team statistics for this game.") }
                            items(event.stats, key = { it.name }) { stat ->
                                Card(Modifier.fillMaxWidth()) { Column(Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                                    Text(stat.label, style = MaterialTheme.typography.titleMedium)
                                    Text(event.away.name + ": " + (stat.away ?: "Not reported"))
                                    Text(event.home.name + ": " + (stat.home ?: "Not reported"))
                                } }
                            }
                        }
                        "Plays" -> {
                            if (load.feed != null && event.plays.isEmpty()) item { Text("ESPN has not reported play-by-play for this game.") }
                            items(event.plays, key = { it.id }) { play ->
                                Card(Modifier.fillMaxWidth()) { Column(Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                                    Text(listOfNotNull(play.period?.let { "Period " + it }, play.clock).joinToString(" · "),
                                        style = MaterialTheme.typography.labelLarge)
                                    Text(play.text, style = MaterialTheme.typography.bodyLarge)
                                    if (play.homeScore != null || play.awayScore != null)
                                        Text(event.away.abbreviation.orEmpty() + " " + play.awayScore.orEmpty() + " · " +
                                            event.home.abbreviation.orEmpty() + " " + play.homeScore.orEmpty())
                                    if (play.scoring) Text("Scoring play", color = MaterialTheme.colorScheme.primary)
                                } }
                            }
                        }
                        else -> {
                            item {
                                SportsTeamLine(event.away, Modifier.fillMaxWidth())
                                SportsTeamLine(event.home, Modifier.fillMaxWidth())
                                Text(event.status.detail ?: "Game status not reported", style = MaterialTheme.typography.titleMedium)
                                event.venue?.let { Text(it) }
                                if (event.broadcasts.isNotEmpty()) Text("Reported broadcasts: " + event.broadcasts.joinToString(", "))
                                load.feed?.detail?.rows?.forEach { (label, value) ->
                                    Text(label, style = MaterialTheme.typography.labelLarge)
                                    Text(value)
                                }
                            }
                            items(listOf(event.away, event.home), key = { it.id }) { team ->
                                val saved = team.followKey(event.league) in following
                                OutlinedButton(onClick = { PublicSportsFollowing.set(context, team, event.league, !saved) }) {
                                    Text(if (saved) "Unfollow " + team.name else "Follow " + team.name)
                                }
                            }
                            item {
                                Text("Your library determines access to its channels.")
                                val detail = load.feed?.detail
                                if (detail?.offers?.isNotEmpty() == true) {
                                    Text("Reported coverage", style = MaterialTheme.typography.titleMedium)
                                    detail.coverageObservedAt?.let { Text("ESPN · $it", style = MaterialTheme.typography.bodySmall) }
                                    detail.offers.forEach { offer ->
                                        Text(offer.broadcaster + " · " + offer.medium)
                                        Text(offer.note, style = MaterialTheme.typography.bodySmall)
                                        TextButton(onClick = { runCatching { uri.openUri(offer.sourceUrl) }.onFailure { sourceProblem = true } }) {
                                            Text("View publisher listing")
                                        }
                                        offer.watchUrl?.let { url ->
                                            TextButton(onClick = { runCatching { uri.openUri(url) }.onFailure { sourceProblem = true } }) { Text(if (url == "https://www.twitch.tv/primevideo") "Open on Twitch" else "Open on Prime Video") }
                                        }
                                        offer.twitchUrl?.takeIf { it != offer.watchUrl }?.let { url ->
                                            TextButton(onClick = { runCatching { uri.openUri(url) }.onFailure { sourceProblem = true } }) { Text("Open on Twitch") }
                                        }
                                        if (offer.watchUrl != null || offer.twitchUrl != null) Text("Opens the provider website. Regional and subscription access may apply.")
                                    }
                                    if (sourceProblem) Text("This device could not open the provider page.")
                                } else Text("The provider has not supplied event-specific broadcast listings.")
                                Text("Provider listings do not establish a playable stream or subscription access.")
                            }
                        }
                    }
                    item { SportsSource(event.league) }
                }
            }
        }
    }
}
