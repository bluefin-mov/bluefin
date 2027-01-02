//! Independent music pages keep a large artist index from hiding songs.
use crate::*;
use bluefin_universal::catalog::Request;
use uuid::Uuid;
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub(super) enum Page {
    #[default]
    Library,
    Collection,
    Transfer,
    Discover,
}

#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub(super) enum Lane {
    Recent,
    Albums,
    Artists,
    #[default]
    Songs,
    Playlists,
    Favorites,
}
impl Lane {
    pub(super) const ALL: [Self; 6] = [
        Self::Recent,
        Self::Albums,
        Self::Artists,
        Self::Songs,
        Self::Playlists,
        Self::Favorites,
    ];
    pub(super) fn name(self) -> &'static str {
        match self {
            Self::Recent => "Recently played",
            Self::Albums => "Albums",
            Self::Artists => "Artists",
            Self::Songs => "Songs",
            Self::Playlists => "Playlists",
            Self::Favorites => "Favorites",
        }
    }
    pub(super) fn empty_message(self) -> &'static str {
        match self {
            Self::Recent => "Songs you play will appear here.",
            Self::Favorites => "Favorite a song to see it here.",
            Self::Playlists => "No playlists yet. Import a playlist to get started.",
            _ => "No music in this section. Try another category or connect a music library.",
        }
    }
    fn kind(self) -> &'static str {
        match self {
            Self::Albums => "MusicAlbum",
            Self::Artists => "MusicArtist",
            Self::Playlists => "Playlist",
            _ => "Audio",
        }
    }
    pub(super) fn term(self, query: &str) -> String {
        format!("music:{}|{}", self.name(), query.trim())
    }
    pub(super) fn accepts(self, tile: &Tile) -> bool {
        match self {
            Self::Songs => {
                shuffle::song(tile)
                    || (tile.source == crate::apple_music::SOURCE && tile.category == "Audio")
            }
            Self::Recent | Self::Favorites => shuffle::song(tile),
            Self::Albums => tile.category == "MusicAlbum",
            Self::Artists => tile.category == "MusicArtist",
            Self::Playlists => tile.category == "Playlist",
        }
    }
    pub(super) fn collection(self) -> bool {
        matches!(self, Self::Albums | Self::Artists | Self::Playlists)
    }
}
// The empty key is the cached landing page. Explicit Albums remains alphabetical.
pub(super) fn latest_songs(user: Uuid) -> Request {
    let mut request = Request::items(user, "Audio", None);
    request
        .query
        .push(("SortBy", "DateCreated,SortName".into()));
    request.query.push(("SortOrder", "Descending".into()));
    request
}
pub(super) fn request(user: Uuid, term: &str) -> Request {
    let (lane, query) = term
        .strip_prefix("music:")
        .and_then(|s| s.split_once('|'))
        .and_then(|(name, q)| {
            Lane::ALL
                .into_iter()
                .find(|l| l.name() == name)
                .map(|l| (l, q))
        })
        .unwrap_or(if term == "music:Home|" {
            (Lane::Songs, "")
        } else {
            (Lane::Albums, "")
        });
    let mut request = Request::items(user, lane.kind(), None);
    request.query.push((
        "SortBy",
        if term.is_empty() {
            "DateCreated,SortName"
        } else if lane == Lane::Recent || term == "music:Home|" {
            "DatePlayed,SortName"
        } else {
            "SortName"
        }
        .into(),
    ));
    request.query.push((
        "SortOrder",
        if term.is_empty() || lane == Lane::Recent || term == "music:Home|" {
            "Descending"
        } else {
            "Ascending"
        }
        .into(),
    ));
    if lane == Lane::Recent {
        request.query.push(("Filters", "IsPlayed".into()));
    }
    if lane == Lane::Favorites {
        request.query.push(("Filters", "IsFavorite".into()));
    }
    if !query.is_empty() {
        request
            .query
            .push(("SearchTerm", query.chars().take(256).collect()));
    }
    request
}
#[path = "music_view.rs"]
mod presentation;
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn landing_is_recent_and_album_index_is_alphabetical() {
        for (term, order) in [
            (String::new(), "DateCreated,SortName"),
            (Lane::Albums.term(""), "SortName"),
            ("music:Home|".into(), "DatePlayed,SortName"),
        ] {
            let query = request(Uuid::nil(), &term).query;
            assert!(query.contains(&("SortBy", order.into())));
        }
        assert!(
            latest_songs(Uuid::nil())
                .query
                .contains(&("IncludeItemTypes", "Audio".into()))
        );
    }

    #[test]
    fn music_pages_are_independent_and_search_reaches_the_library() {
        for lane in Lane::ALL {
            let r = request(Uuid::nil(), &lane.term("earlier artist"));
            assert!(r.query.contains(&("IncludeItemTypes", lane.kind().into())));
            assert!(r.query.contains(&("SearchTerm", "earlier artist".into())));
            assert_eq!(
                r.page_query(100)
                    .iter()
                    .find(|(k, _)| *k == "StartIndex")
                    .unwrap()
                    .1,
                "100"
            );
        }
        assert!(
            request(Uuid::nil(), "")
                .query
                .contains(&("IncludeItemTypes", "MusicAlbum".into()))
        );
        assert!(
            request(Uuid::nil(), &Lane::Recent.term(""))
                .query
                .contains(&("Filters", "IsPlayed".into()))
        );
        assert!(
            request(Uuid::nil(), &Lane::Favorites.term(""))
                .query
                .contains(&("Filters", "IsFavorite".into()))
        );
    }
}

use bluefin_contract::music_services::{
    ImportFormat, ImportRequest, LibraryMatch, import_playlist, library_match, recording_key,
};
fn normalized(value: &str) -> String {
    value
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}
fn rank(row: &Tile) -> Option<music_policy::Source> {
    use music_policy::Source;
    let song =
        shuffle::song(row) || (row.source == crate::apple_music::SOURCE && row.category == "Audio");
    if !song || row.plan["playable"] == false {
        return None;
    }
    Some(match row.source.as_str() {
        super::apple_music::SOURCE => Source::AppleMusic,
        attached::SOURCE if row.plan["appleMusic"] == true => Source::AppleMusic,
        instance::LIBRARY | plex_source::SOURCE => Source::Nas,
        instance::DEVICE | attached::SOURCE | "browser-files" => Source::Device,
        _ => Source::Other,
    })
}

/// Preserve the earliest position and keep different editions. A title or
/// filename by itself is never an identity, even within a single provider.
pub(super) fn unify(rows: &mut Vec<&Tile>) {
    let mut first = std::collections::HashMap::new();
    let mut identities = std::collections::HashSet::new();
    let mut count = 0;
    for index in 0..rows.len() {
        let row = rows[index];
        // Paged service lists can repeat the same resource. Source namespaces
        // stay distinct until recording metadata proves a cross-source match.
        if !identities.insert((&row.source, &row.id)) {
            continue;
        }
        if let Some(record) = row.plan.get("recording").and_then(recording_key) {
            let position = *first.entry(record).or_insert(count);
            if position < count {
                if music_policy::prefer(rank(rows[position]), rank(row)) {
                    rows[position] = row;
                }
                continue;
            }
        }
        rows[count] = row;
        count += 1;
    }
    rows.truncate(count);
}
fn match_candidates(
    track: &bluefin_contract::music_services::Track,
    page: &serde_json::Value,
) -> Result<LibraryMatch, String> {
    let rows = page["Items"]
        .as_array()
        .ok_or("Invalid library search response.")?;
    if page["TotalRecordCount"]
        .as_u64()
        .map_or(rows.len() >= 60, |n| n > rows.len() as u64)
    {
        return Ok(LibraryMatch::Ambiguous);
    }
    Ok(library_match(track, rows))
}
#[derive(Debug)]
pub(super) struct Unresolved {
    pub(super) title: String,
    pub(super) artist: String,
    pub(super) album: Option<String>,
    pub(super) ambiguous: bool,
}

// Only keep decisions for this import, never whole library search responses.
// Position within a playlist is not part of recording identity.
#[derive(Default)]
struct Lookup {
    decisions: std::collections::HashMap<[u8; 32], LibraryMatch>,
    review: Vec<Unresolved>,
}
impl Lookup {
    fn key(track: &bluefin_contract::music_services::Track) -> [u8; 32] {
        use sha2::{Digest, Sha256};
        let bytes = serde_json::to_vec(&(
            &track.title,
            &track.artists,
            &track.album,
            &track.version,
            &track.isrc,
            track.duration_ms,
            track.explicit,
            track.playable,
        ))
        .expect("serializable track fields");
        Sha256::digest(bytes).into()
    }
    fn remember(
        &mut self,
        key: [u8; 32],
        track: &bluefin_contract::music_services::Track,
        decision: LibraryMatch,
    ) {
        if self.decisions.insert(key, decision).is_none()
            && !matches!(decision, LibraryMatch::Matched(_))
        {
            self.review.push(Unresolved {
                title: track.title.clone(),
                artist: track.artists.join(", "),
                album: track.album.clone(),
                ambiguous: decision == LibraryMatch::Ambiguous,
            });
        }
    }
}

struct Preview {
    name: String,
    ids: Vec<Uuid>,
    missing: usize,
    ambiguous: usize,
}
// Automatic imports combine providers. Collapse only resolved recording IDs,
// keeping the first position and keeping distinct versions separate.
fn unique_recordings(ids: &mut Vec<Uuid>) {
    let mut seen = std::collections::HashSet::with_capacity(ids.len());
    ids.retain(|id| seen.insert(*id));
}

#[derive(Default)]
struct ImportResult {
    message: String,
    review: Vec<Unresolved>,
    retry: Vec<String>,
}

async fn match_playlist(
    session: bluefin_universal::protocol::Session,
    raw: String,
    lookup: &mut Lookup,
) -> Result<Preview, String> {
    use bluefin_universal::protocol::request as api;
    use futures_util::{StreamExt, TryStreamExt, stream};
    let input = import_playlist(&ImportRequest {
        format: ImportFormat::Json,
        text: raw,
    })?;
    if input.name.chars().count() > 200 || input.tracks.is_empty() || input.tracks.len() > 3000 {
        return Err("Choose a named playlist with 1–3,000 tracks.".into());
    }
    let mut ids = Vec::new();

    let mut missing = input.skipped;
    let mut ambiguous = 0;
    // Search each title once. Repeated tracks and songs shared between editions
    // still retain their original positions and receive independent matching.
    let keys: Vec<_> = input.tracks.iter().map(Lookup::key).collect();
    let mut titles = std::collections::BTreeMap::<String, Vec<usize>>::new();
    for (index, (track, key)) in input.tracks.iter().zip(&keys).enumerate() {
        if !lookup.decisions.contains_key(key) {
            titles
                .entry(normalized(&track.title))
                .or_default()
                .push(index);
        }
    }
    let mut pages = stream::iter(titles.into_values())
        .map(|indices| {
            let session = &session;
            let title = input.tracks[indices[0]].title.clone();
            async move {
                let query = vec![
                    ("UserId", session.user.to_string()),
                    ("Recursive", "true".into()),
                    ("IncludeItemTypes", "Audio".into()),
                    ("Fields", "ProviderIds".into()),
                    ("SearchTerm", title),
                    ("Limit", "60".into()),
                ];
                let page = api(&session.base, &session.token, "GET", "Items", &query, None).await?;
                Ok::<_, String>((indices, page))
            }
        })
        .buffered(4);
    while let Some((indices, page)) = pages.try_next().await? {
        for index in indices {
            let track = &input.tracks[index];
            let decision = match_candidates(track, &page)?;
            lookup.remember(keys[index], track, decision);
        }
    }
    for key in keys {
        match lookup.decisions[&key] {
            LibraryMatch::Matched(id) => ids.push(id),
            LibraryMatch::Missing => missing += 1,
            LibraryMatch::Ambiguous => ambiguous += 1,
        }
    }
    Ok(Preview {
        name: input.name.split_whitespace().collect::<Vec<_>>().join(" "),
        ids,
        missing,
        ambiguous,
    })
}
// The storage is account/library scoped. Exact content produces the same key
// across retries, while changing order or repeated occurrences changes the key.
fn playlist_identity(name: &str, ids: &[Uuid]) -> Uuid {
    use sha2::{Digest, Sha256};
    let bytes = serde_json::to_vec(&("bluefin-import-v1", normalized(name), ids)).unwrap();
    let digest = Sha256::digest(bytes);
    let mut id = [0u8; 16];
    id.copy_from_slice(&digest[..16]);
    // RFC 9562 custom UUID, with a domain-separated digest as the payload.
    id[6] = (id[6] & 0x0f) | 0x80;
    id[8] = (id[8] & 0x3f) | 0x80;
    Uuid::from_bytes(id)
}

async fn commit_playlist(
    session: bluefin_universal::protocol::Session,
    p: Preview,
) -> Result<String, String> {
    use bluefin_universal::protocol::request as api;
    use serde_json::json;
    if p.ids.is_empty() {
        return Err("No matching songs to import.".into());
    }
    #[cfg(all(target_family = "wasm", feature = "static-site"))]
    if bluefin_universal::mesh::is_mesh(&session.token) {
        return bluefin_universal::mesh::personal_music_lists(
            &session.token,
            Some(
                json!({"id":playlist_identity(&p.name, &p.ids),"name":p.name,"ids":p.ids})
                    .to_string(),
            ),
        )
        .await;
    }
    let query = vec![
        ("UserId", session.user.to_string()),
        ("Recursive", "true".into()),
        ("IncludeItemTypes", "Playlist".into()),
        ("SearchTerm", p.name.clone()),
        ("Limit", "60".into()),
    ];
    let lists = api(&session.base, &session.token, "GET", "Items", &query, None).await?;
    let rows = lists["Items"]
        .as_array()
        .ok_or("Invalid playlist library response.")?;
    if lists["TotalRecordCount"]
        .as_u64()
        .is_some_and(|n| n > rows.len() as u64)
    {
        return Err(
            "More playlists match this name than can be checked. Choose a unique name.".into(),
        );
    }
    let mut collision = false;
    for row in lists["Items"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|r| normalized(r["Name"].as_str().unwrap_or_default()) == normalized(&p.name))
    {
        let Some(id) = row["Id"].as_str().and_then(|s| Uuid::parse_str(s).ok()) else {
            continue;
        };
        collision = true;
        if let Ok(existing) = api(
            &session.base,
            &session.token,
            "GET",
            &format!("Playlists/{id}"),
            &[],
            None,
        )
        .await
        {
            let old: Vec<_> = if let Some(ids) = existing["ItemIds"].as_array() {
                ids.iter()
                    .filter_map(|v| v.as_str().and_then(|s| Uuid::parse_str(s).ok()))
                    .collect()
            } else {
                let page = api(
                    &session.base,
                    &session.token,
                    "GET",
                    &format!("Playlists/{id}/Items"),
                    &[
                        ("UserId", session.user.to_string()),
                        ("Limit", "3001".into()),
                    ],
                    None,
                )
                .await?;
                let rows = page["Items"]
                    .as_array()
                    .ok_or("Could not verify existing playlist songs.")?;
                if page["TotalRecordCount"]
                    .as_u64()
                    .is_some_and(|n| n > rows.len() as u64)
                {
                    continue;
                }
                rows.iter()
                    .filter_map(|row| row["Id"].as_str().and_then(|s| Uuid::parse_str(s).ok()))
                    .collect()
            };
            if old == p.ids {
                return Ok(format!(
                    "Already imported · {} songs. No duplicates added.",
                    p.ids.len()
                ));
            }
        }
    }
    if collision {
        return Err(
            "A different playlist has this name. Existing playlist preserved; choose a new name."
                .into(),
        );
    }
    api(&session.base,&session.token,"POST","Playlists",&[],Some(json!({"Name":p.name,"UserId":session.user,"Ids":p.ids,"MediaType":"Audio","IsPublic":false}))).await?;
    Ok(format!(
        "Imported {} songs · {} unmatched · {} ambiguous.",
        p.ids.len(),
        p.missing,
        p.ambiguous
    ))
}
#[derive(Default)]
pub(super) struct ImportState {
    #[cfg(not(any(target_family = "wasm", target_os = "tvos")))]
    choices: Vec<(String, String)>,
    matching: Option<instance::Job<(Preview, Vec<Unresolved>)>>,
    saving: Option<instance::Job<ImportResult>>,
    pub(super) retry: Vec<String>,
    pub(super) review: Vec<Unresolved>,
    pub(super) review_offset: usize,
    preview: Option<Preview>,
    pub(super) notice: String,
    session: Option<bluefin_universal::protocol::Session>,
}
#[cfg(not(any(target_family = "wasm", target_os = "tvos")))]
impl ImportState {
    pub(super) fn choose(
        &mut self,
        choices: Vec<(String, String)>,
        session: Option<bluefin_universal::protocol::Session>,
    ) {
        if self.matching.is_none() && self.saving.is_none() {
            *self = Self {
                choices,
                session,
                notice: "Choose a playlist to match.".into(),
                ..Default::default()
            };
        }
    }
}
impl ImportState {
    pub(super) fn busy(&self) -> bool {
        self.matching.is_some() || self.saving.is_some()
    }
}
impl Bluefin {
    #[cfg(not(target_os = "tvos"))]
    pub(super) fn import_music_batch(&mut self, lists: Vec<String>, cx: &mut Context<Self>) {
        if self.music_import.busy() {
            return;
        }
        if lists.is_empty()
            || lists.len() > 200
            || lists.iter().map(String::len).sum::<usize>() > 8 * 1024 * 1024
        {
            self.music_import.notice = "Import 1–200 playlists up to 8 MiB at once.".into();
            self.changed(cx);
            return;
        }
        let Some(session) = self
            .library
            .session
            .as_ref()
            .or(self.on_device.session.as_ref())
            .cloned()
        else {
            self.music_import.notice =
                "Connect your Bluefin library before importing playlists.".into();
            self.changed(cx);
            return;
        };
        self.music_import.retry.clear();
        self.music_import.preview = None;
        self.music_import.review.clear();
        self.music_import.review_offset = 0;
        self.music_import.session = Some(session.clone());
        self.music_import.notice = format!("Importing {} playlists…", lists.len());
        // The Job cancels on an account/library change. Every request uses the
        // captured authenticated session and never uploads provider credentials.
        let mut job = instance::run(async move {
            let (mut saved, mut unavailable, mut failed) = (0usize, 0usize, 0usize);
            let mut seen = std::collections::HashSet::new();
            let mut lookup = Lookup::default();
            let mut retry = Vec::new();
            for raw in lists {
                let Ok(mut preview) =
                    match_playlist(session.clone(), raw.clone(), &mut lookup).await
                else {
                    retry.push(raw);
                    continue;
                };
                unique_recordings(&mut preview.ids);
                unavailable += preview.missing + preview.ambiguous;
                if preview.ids.is_empty() {
                    failed += 1;
                    continue;
                }
                if !seen.insert(playlist_identity(&preview.name, &preview.ids)) {
                    continue;
                }
                match commit_playlist(session.clone(), preview).await {
                    Ok(_) => saved += 1,
                    Err(_) => retry.push(raw),
                }
            }
            Ok(ImportResult {
                message: format!(
                    "{saved} playlists available · {unavailable} unavailable songs · {failed} without matches · {} not saved. Existing playlists preserved.",
                    retry.len()
                ),
                review: lookup.review,
                retry,
            })
        });
        job.notify_on_completion(cx);
        self.music_import.saving = Some(job);
        self.changed(cx);
    }

    pub(super) fn import_music_playlist(&mut self, raw: String, cx: &mut Context<Self>) {
        if raw.len() > 1_000_000 {
            self.music_import.notice = "Playlist file exceeds 1 MB.".into();
            self.changed(cx);
            return;
        }
        if self.music_import.busy() {
            return;
        }
        let Some(session) = self
            .library
            .session
            .as_ref()
            .or(self.on_device.session.as_ref())
            .cloned()
        else {
            self.music_import.notice =
                "Connect your library to match and import these songs.".into();
            self.changed(cx);
            return;
        };
        self.music_import.retry.clear();
        self.music_import.preview = None;
        self.music_import.review.clear();
        self.music_import.review_offset = 0;
        self.music_import.session = Some(session.clone());
        self.music_import.notice = "Matching songs in your library…".into();
        let mut job = instance::run(async move {
            let mut lookup = Lookup::default();
            let preview = match_playlist(session, raw, &mut lookup).await?;
            Ok((preview, lookup.review))
        });
        job.notify_on_completion(cx);
        self.music_import.matching = Some(job);
        self.changed(cx);
    }
    pub(super) fn confirm_music_playlist(&mut self, cx: &mut Context<Self>) {
        self.poll_music_import();
        let (Some(session), Some(preview)) = (
            self.music_import.session.clone(),
            self.music_import.preview.take(),
        ) else {
            return;
        };
        if preview.ids.is_empty() {
            return;
        }
        let mut job = instance::run(async move {
            Ok(ImportResult {
                message: commit_playlist(session, preview).await?,
                ..Default::default()
            })
        });
        job.notify_on_completion(cx);
        self.music_import.saving = Some(job);
        self.music_import.notice = "Creating private playlist…".into();
        self.changed(cx);
    }
    pub(super) fn poll_music_import(&mut self) {
        let current = self
            .library
            .session
            .as_ref()
            .or(self.on_device.session.as_ref());
        if self.music_import.session.as_ref().is_some_and(|s| {
            !current.is_some_and(|c| c.base == s.base && c.user == s.user && c.token == s.token)
        }) {
            self.music_import = Default::default();
            return;
        }
        if let Some(result) = self
            .music_import
            .matching
            .as_ref()
            .and_then(instance::Job::poll)
        {
            self.music_import.matching = None;
            match result {
                Ok((p, review)) => {
                    self.music_import.review = review;
                    self.music_import.notice = format!(
                        "{} · {} matched · {} unavailable · {} ambiguous. Save matched songs in playlist order.",
                        p.name,
                        p.ids.len(),
                        p.missing,
                        p.ambiguous
                    );
                    self.music_import.preview = Some(p);
                }
                Err(e) => self.music_import.notice = format!("Matching failed · {e}"),
            }
        }
        if let Some(result) = self
            .music_import
            .saving
            .as_ref()
            .and_then(instance::Job::poll)
        {
            self.music_import.saving = None;
            let result = result.map(|outcome| {
                if !outcome.review.is_empty() {
                    self.music_import.review = outcome.review;
                }
                self.music_import.retry = outcome.retry;
                outcome.message
            });
            if result.is_ok()
                && self.music_import.retry.is_empty()
                && self.music_import.review.is_empty()
                && self.shelf == Shelf::Music
                && self.parent.is_none()
                && self.music_page == Page::Transfer
            {
                self.music_page = Page::Collection;
                self.music_lane = Lane::Playlists;
                self.all_titles = true;
                self.source.clear();
                self.category.clear();
                self.searching = false;
                self.query.clear();
                self.selected = 0;
                self.reset_scroll();
            }
            self.music_import.notice =
                result.unwrap_or_else(|e| format!("Playlist import failed · {e}"));
            self.library.refresh();
            self.on_device.refresh();
        }
    }
}
#[cfg(test)]
mod import_tests {
    #[test]
    fn one_decision_per_recording_retains_missing_editions() {
        let mut track: bluefin_contract::music_services::Track = serde_json::from_value(
            serde_json::json!({"id":"one","title":"Fixture","artists":["Performer"]}),
        )
        .unwrap();
        let mut lookup = super::Lookup::default();
        let key = super::Lookup::key(&track);
        lookup.remember(key, &track, super::LibraryMatch::Missing);
        track.id = "two".into();
        assert_eq!(key, super::Lookup::key(&track));
        lookup.remember(key, &track, super::LibraryMatch::Missing);
        track.album = Some("Concert".into());
        let other = super::Lookup::key(&track);
        assert_ne!(key, other);
        lookup.remember(other, &track, super::LibraryMatch::Ambiguous);
        assert_eq!(lookup.review.len(), 2);
        assert!(lookup.review[1].ambiguous);
    }

    use super::*;
    use bluefin_contract::music_services::Track as ImportTrack;
    #[test]
    fn automatic_retry_deduplicates_resolved_tracks_without_reordering_editions() {
        let (a, b, c) = (Uuid::from_u128(17), Uuid::from_u128(2), Uuid::from_u128(9));
        let mut ids = vec![b, a, b, c, c, a];
        unique_recordings(&mut ids);
        assert_eq!(ids, vec![b, a, c]);
        let before = playlist_identity(" MIX ", &ids);
        unique_recordings(&mut ids);
        assert_eq!(before, playlist_identity("mix", &[b, a, c]));
        assert_eq!(before, playlist_identity("mix", &ids));
    }

    #[test]
    fn playlist_import_identity_is_idempotent_and_preserves_repetitions() {
        let a = Uuid::from_u128(1);
        let b = Uuid::from_u128(2);
        let id = playlist_identity(" Shared  Mix ", &[a, b, a]);
        assert_eq!(id, playlist_identity("shared mix", &[a, b, a]));
        assert_ne!(id, playlist_identity("shared mix", &[a, b]));
        assert_ne!(id, playlist_identity("shared mix", &[b, a, a]));
        assert_ne!(id, playlist_identity("another mix", &[a, b, a]));
        assert_eq!(Uuid::parse_str(&id.to_string()), Ok(id));
    }
    #[test]
    fn safe_merges_keep_editions_and_unidentified_songs_separate() {
        use serde_json::json;
        let song = |id: u128, source: &str, explicit: bool| {
            let mut t = instance::tile(
                &bluefin_universal::protocol::Item {
                    kind: "Audio".into(),
                    name: "Test tone".into(),
                    id: Uuid::from_u128(id),
                    ..Default::default()
                },
                String::new(),
                Shelf::Music,
                None,
            )
            .unwrap();
            t.source = source.into();
            t.plan = json!({"recording":{"Type":"Audio","Id":Uuid::from_u128(id),"Name":"Test tone",
                "Artists":["Test signal"],"Album":"Calibration","IsExplicit":explicit,
                "ProviderIds":{"ISRC":"USABC2400001"},"RunTimeTicks":1200000000}});
            t
        };
        let local = song(1, instance::DEVICE, false);
        let server = song(2, instance::LIBRARY, false);
        let alternate = song(3, instance::LIBRARY, true);
        let mut unknown = song(4, instance::LIBRARY, false);
        unknown.plan["recording"]["ProviderIds"] = json!({});
        let mut preferred = song(5, attached::SOURCE, false);
        preferred.plan["appleMusic"] = true.into();
        let mut visible = vec![&local, &unknown, &unknown, &server, &alternate, &alternate];
        unify(&mut visible);
        assert_eq!(
            visible.iter().map(|item| &item.id).collect::<Vec<_>>(),
            [&server.id, &unknown.id, &alternate.id]
        );
        visible.push(&preferred);
        unify(&mut visible);
        assert_eq!(visible.len(), 3);
        assert_eq!(visible[0].id, preferred.id);
        preferred.plan["playable"] = false.into();
        let mut fallback = vec![&preferred, &server];
        unify(&mut fallback);
        assert_eq!(fallback[0].id, server.id);
    }
    fn choose(track: &ImportTrack, rows: &[serde_json::Value]) -> Option<Uuid> {
        match library_match(track, rows) {
            LibraryMatch::Matched(id) => Some(id),
            _ => None,
        }
    }
    #[test]
    fn partial_pages_cannot_masquerade_as_unique_matches() {
        let track: ImportTrack = serde_json::from_value(
            serde_json::json!({"id":"x","title":"Song","artists":["Artist"]}),
        )
        .unwrap();
        let page = serde_json::json!({"TotalRecordCount":2,"Items":[{"Id":Uuid::from_u128(1),"Type":"Audio","Name":"Song","Artists":["Artist"]}]});
        assert_eq!(match_candidates(&track, &page), Ok(LibraryMatch::Ambiguous));
    }
    use serde_json::json;
    #[test]
    fn import_requires_matching_artists_and_rejects_ambiguous_releases() {
        let track: ImportTrack =
            serde_json::from_value(json!({"id":"song","title":"Song","artists":["The Artist"]}))
                .unwrap();
        let row = json!({"Type":"Audio","Id":Uuid::from_u128(1),"Name":" Song ","Artists":["The Artist"]});
        assert_eq!(choose(&track, &[row.clone()]), Some(Uuid::from_u128(1)));
        assert_eq!(
            choose(
                &track,
                &[
                    row.clone(),
                    json!({"Id":Uuid::from_u128(2),"Type":"Audio","Name":"Song","Artists":["Other"]})
                ]
            ),
            Some(Uuid::from_u128(1))
        );
        assert!(choose(&track, &[row.clone(), row]).is_none());
        assert!(
            choose(
                &ImportTrack {
                    artists: vec![],
                    ..track
                },
                &[json!({"Type":"Audio","Id":Uuid::from_u128(1),"Name":"Song"})]
            )
            .is_none()
        );
    }
}
