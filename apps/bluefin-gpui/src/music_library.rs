//! Independent music pages keep a large artist index from hiding songs.
use crate::*;
use bluefin_universal::catalog::Request;
use uuid::Uuid;
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(super) enum Lane {
    Recent,
    #[default]
    Albums,
    Artists,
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
        if self == Self::Albums && query.trim().is_empty() {
            String::new()
        } else {
            format!("music:{}|{}", self.name(), query.trim())
        }
    }
    pub(super) fn accepts(self, tile: &Tile) -> bool {
        match self {
            Self::Songs | Self::Recent | Self::Favorites => shuffle::song(tile),
            Self::Albums => tile.category == "MusicAlbum",
            Self::Artists => tile.category == "MusicArtist",
            Self::Playlists => tile.category == "Playlist",
        }
    }
    pub(super) fn collection(self) -> bool {
        matches!(self, Self::Albums | Self::Artists | Self::Playlists)
    }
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
        .unwrap_or((Lane::Albums, ""));
    let mut request = Request::items(user, lane.kind(), None);
    request.query.push((
        "SortBy",
        if lane == Lane::Recent {
            "DatePlayed,SortName"
        } else {
            "SortName"
        }
        .into(),
    ));
    request.query.push((
        "SortOrder",
        if lane == Lane::Recent {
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
impl Bluefin {
    pub(super) fn music_library_controls(&self, ink: u32, cx: &Context<Self>) -> gpui::Div {
        let mut lanes = div().flex().flex_wrap().gap_2();
        for (i, lane) in Lane::ALL.into_iter().enumerate() {
            lanes = lanes.child(
                self.button(
                    [
                        "music-recent",
                        "music-albums",
                        "music-artists",
                        "music-songs",
                        "music-playlists",
                        "music-favorites",
                    ][i],
                    lane.name(),
                    ink,
                )
                .when(self.my_library() && lane == self.music_lane, |d| {
                    d.bg(rgba((PERIWINKLE << 8) | 85))
                })
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.music_lane = lane;
                    this.all_titles = true;
                    this.category.clear();
                    this.source.clear();
                    this.selected = 0;
                    this.reset_scroll();
                    this.changed(cx);
                })),
            );
        }
        lanes = lanes.child(
            self.button("music-explore", "Explore", ink)
                .when(!self.my_library(), |d| d.bg(rgba((PERIWINKLE << 8) | 85)))
                .on_click(cx.listener(|this, _, _, cx| {
                    this.all_titles = false;
                    this.selected = 0;
                    this.reset_scroll();
                    this.changed(cx);
                })),
        );
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(lanes)
            .when(!self.music_import.notice.is_empty(), |d| {
                d.child(div().text_sm().child(self.music_import.notice.clone()))
            })
            .when(
                self.music_import
                    .preview
                    .as_ref()
                    .is_some_and(|p| !p.ids.is_empty()),
                |d| {
                    d.child(
                        self.button(
                            "music-import-confirm",
                            if cfg!(feature = "static-site") {
                                "Save in this browser"
                            } else {
                                "Create private playlist"
                            },
                            ink,
                        )
                        .on_click(cx.listener(|this, _, _, cx| this.confirm_music_playlist(cx))),
                    )
                },
            )
            .when(self.music_import.preview.is_some(), |d| {
                d.child(
                    self.button("music-import-cancel", "Cancel import", ink)
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.music_import = Default::default();
                            this.changed(cx);
                        })),
                )
            })
            .child(
                div().flex().flex_wrap().gap_2().child(
                    self.button(
                        "music-services-import",
                        if attached::available() {
                            "Apple Music & imports"
                        } else {
                            "Import playlist"
                        },
                        ink,
                    )
                    .on_click(cx.listener(|this, _, _, cx| this.open_music_services(cx))),
                ),
            )
    }
}
#[cfg(test)]
mod tests {
    use super::*;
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
    ImportFormat, ImportRequest, Track as ImportTrack, import_playlist,
};
fn normalized(value: &str) -> String {
    value
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}
fn choose(track: &ImportTrack, rows: &[serde_json::Value]) -> Option<Uuid> {
    let mut matches = rows
        .iter()
        .filter(|row| row["Type"] == "Audio")
        .filter(|row| {
            if let Some(isrc) = track.isrc.as_deref().filter(|s| !s.is_empty()) {
                if let Some(code) = row["ProviderIds"].as_object().and_then(|p| {
                    p.iter()
                        .find(|(k, _)| k.eq_ignore_ascii_case("isrc"))
                        .and_then(|(_, v)| v.as_str())
                }) {
                    return code.replace('-', "").eq_ignore_ascii_case(isrc);
                }
            }
            if normalized(row["Name"].as_str().unwrap_or_default()) != normalized(&track.title)
                || track.artists.is_empty()
            {
                return false;
            }
            let mut artists = row["Artists"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|s| s.as_str())
                .map(normalized)
                .collect::<Vec<_>>();
            artists.extend(
                row["ArtistItems"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|v| v["Name"].as_str())
                    .map(normalized),
            );
            track
                .artists
                .iter()
                .all(|a| artists.contains(&normalized(a)))
        })
        .filter_map(|row| row["Id"].as_str().and_then(|id| Uuid::parse_str(id).ok()));
    let id = matches.next()?;
    matches.next().is_none().then_some(id)
}
struct Preview {
    name: String,
    ids: Vec<Uuid>,
    missing: usize,
    duplicates: usize,
}
async fn match_playlist(
    session: bluefin_universal::protocol::Session,
    raw: String,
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
    let mut seen = std::collections::HashSet::new();
    let mut missing = 0;
    let mut duplicates = 0;
    // Limit simultaneous searches without reordering the user's playlist.
    let matches: Vec<_> = stream::iter(input.tracks)
        .map(|track| {
            let session = &session;
            async move {
                let query = vec![
                    ("UserId", session.user.to_string()),
                    ("Recursive", "true".into()),
                    ("IncludeItemTypes", "Audio".into()),
                    ("Fields", "ProviderIds".into()),
                    ("SearchTerm", track.title.clone()),
                    ("Limit", "60".into()),
                ];
                let page = api(&session.base, &session.token, "GET", "Items", &query, None).await?;
                let rows = page["Items"]
                    .as_array()
                    .ok_or("Invalid library search response.")?;
                Ok::<_, String>(choose(&track, rows))
            }
        })
        .buffered(4)
        .try_collect()
        .await?;
    for result in matches {
        if let Some(id) = result {
            if seen.insert(id) {
                ids.push(id);
            } else {
                duplicates += 1;
            }
        } else {
            missing += 1;
        }
    }
    Ok(Preview {
        name: input.name.trim().into(),
        ids,
        missing,
        duplicates,
    })
}
async fn commit_playlist(
    session: bluefin_universal::protocol::Session,
    p: Preview,
) -> Result<String, String> {
    use bluefin_universal::protocol::request as api;
    use serde_json::json;
    #[cfg(all(target_family = "wasm", feature = "static-site"))]
    if bluefin_universal::mesh::is_mesh(&session.token) {
        return bluefin_universal::mesh::personal_music_lists(
            &session.token,
            Some(json!({"id":Uuid::new_v4(),"name":p.name,"ids":p.ids}).to_string()),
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
    for row in lists["Items"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|r| normalized(r["Name"].as_str().unwrap_or_default()) == normalized(&p.name))
    {
        let Some(id) = row["Id"].as_str().and_then(|s| Uuid::parse_str(s).ok()) else {
            continue;
        };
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
            let old: Vec<_> = existing["ItemIds"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|v| v.as_str().and_then(|s| Uuid::parse_str(s).ok()))
                .collect();
            if old == p.ids {
                return Ok(format!(
                    "Already imported · {} songs. No duplicates added.",
                    p.ids.len()
                ));
            }
        }
    }
    api(&session.base,&session.token,"POST","Playlists",&[],Some(json!({"Name":p.name,"UserId":session.user,"Ids":p.ids,"MediaType":"Audio","IsPublic":false}))).await?;
    Ok(format!(
        "Imported {} songs · {} unmatched · Duplicates removed · {}.",
        p.ids.len(),
        p.missing,
        p.duplicates
    ))
}
#[derive(Default)]
pub(super) struct ImportState {
    #[cfg(not(any(target_family = "wasm", target_os = "tvos")))]
    choices: Vec<(String, String)>,
    matching: Option<instance::Job<Preview>>,
    saving: Option<instance::Job<String>>,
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
impl Bluefin {
    pub(super) fn import_music_playlist(&mut self, raw: String, cx: &mut Context<Self>) {
        if raw.len() > 1_000_000 {
            self.music_import.notice = "Playlist file exceeds 1 MB.".into();
            self.changed(cx);
            return;
        }
        if self.music_import.matching.is_some() || self.music_import.saving.is_some() {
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
        self.music_import.preview = None;
        self.music_import.session = Some(session.clone());
        self.music_import.notice = "Matching songs in your library…".into();
        let mut job = instance::run(match_playlist(session, raw));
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
        let mut job = instance::run(commit_playlist(session, preview));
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
                Ok(p) => {
                    self.music_import.notice = format!(
                        "{} · {} matched songs · {} unmatched or ambiguous · Duplicates removed · {}. Only matched songs will be saved.",
                        p.name,
                        p.ids.len(),
                        p.missing,
                        p.duplicates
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
            if result.is_ok() {
                self.music_lane = Lane::Playlists;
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
    use super::*;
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
