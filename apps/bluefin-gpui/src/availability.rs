//! External destinations are opened only by an explicit action. These links
//! never confer library permissions or become a Bluefin playback plan.
use super::*;
use bluefin_catalog::CountryCode;
use bluefin_contract::public_catalog::CatalogId;
use url::Url;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Kind {
    Read,
    Download,
    SaveLocal,
    RemoveLinked,
    CancelDownload,
    Offer,
    Listing,
    Search,
    Prices(u64, bluefin_catalog::MediaKind),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Link {
    pub name: String,
    pub action: String,
    pub url: String,
    pub expires: u64,
    pub kind: Kind,
}

impl Link {
    pub fn listing(name: &str, action: &str, url: String) -> Self {
        Self {
            name: name.into(),
            action: action.into(),
            url,
            expires: u64::MAX,
            kind: Kind::Listing,
        }
    }

    pub fn label(&self) -> String {
        format!("{} · {}", self.name, self.action)
    }

    pub fn open(&self, _cx: &mut Context<Bluefin>) -> Result<(), &'static str> {
        if matches!(
            self.kind,
            Kind::Download | Kind::SaveLocal | Kind::RemoveLinked | Kind::CancelDownload
        ) {
            return Err("Choose an available file.");
        }
        if self.kind == Kind::Read {
            return Err("Choose the public edition in Bluefin.");
        }
        if self.expires <= chrono::Utc::now().timestamp() as u64 {
            return Err("This offer expired. Reopen the title to check again.");
        }
        #[cfg(target_os = "tvos")]
        if !crate::television::publisher(&self.url) {
            return Err("The provider couldn’t open on this TV.");
        }
        #[cfg(not(target_os = "tvos"))]
        _cx.open_url(&self.url);
        Ok(())
    }
}

pub(super) fn heading(tile: &Tile, region: Option<&CountryCode>) -> String {
    let title = match tile.shelf {
        Shelf::Books => "Where to read",
        Shelf::Audiobooks | Shelf::Podcasts | Shelf::Music => "Where to listen",
        Shelf::Radio => "Where to listen",
        Shelf::Live if tile.category == "Radio" => "Where to listen",
        _ => "Where to watch",
    };
    region.map_or_else(|| title.to_owned(), |code| format!("{title}  ·  {code}"))
}

pub(super) fn watch_page(kind: &str, id: u64, country: Option<&CountryCode>) -> Link {
    let mut url = format!("https://www.themoviedb.org/{kind}/{id}/watch");
    if let Some(code) = country {
        url.push_str(&format!("?locale={code}"));
    }
    Link::listing("TMDB · JustWatch", "Stream, rent or buy", url)
}

// Only public titles can become search terms. A private filename, source URL,
// user-entered query, subtitle or server label must never leave via this path.
pub(super) fn public_title(tile: &Tile) -> Option<&str> {
    if !matches!(
        tile.source.as_str(),
        requests::SOURCE
            | "blender"
            | "incompetech"
            | "dvids"
            | "ccmixter"
            | "librivox"
            | "loc"
            | "commons"
            | editions::ARCHIVE
            | "gutenberg"
            | "apple-books"
            | podcasts::SOURCE
            | youtube::SOURCE
            | "public-live"
            | "iptv-org"
    ) {
        return None;
    }
    let mut title = tile.title.trim();
    if tile.plan["wikidata"].is_u64()
        && let Some((name, suffix)) = title.rsplit_once(" (")
        && suffix.ends_with(')')
        && [
            "film)",
            "TV series)",
            "album)",
            "song)",
            "podcast)",
            "band)",
            "singer)",
        ]
        .iter()
        .any(|part| suffix.ends_with(part))
    {
        title = name.trim();
    }
    (!matches!(title, "" | "." | "..")
        && title.len() <= 512
        && !title.chars().any(char::is_control))
    .then_some(title)
}

#[cfg(all(target_family = "wasm", feature = "static-site"))]
pub(super) fn request_site(kind: &str, id: u64) -> Option<Link> {
    let raw = host::store().ok()?.get_item("bluefin.gpui.requestSite").ok()??;
    let mut site = Url::parse(&raw).ok()?;
    if !matches!(kind, "movie" | "tv") || id == 0 || site.scheme() != "https"
        || !site.username().is_empty() || site.password().is_some()
        || site.query().is_some() || site.fragment().is_some()
    {
        return None;
    }
    site.path_segments_mut().ok()?.pop_if_empty().push(kind).push(&id.to_string());
    Some(Link::listing(site.host_str()?, "Open request website", site.to_string()))
}

pub(super) fn options(tile: &Tile, country: Option<&CountryCode>) -> Vec<Link> {
    let mut links = Vec::new();
    if youtube::is_release(tile) {
        // The primary action already targets this exact publisher upload.
        return links;
    }
    // The identity, never a fuzzy title match, is enough to open the exact
    // comparison page. A provider listing alone is no evidence of an offer.
    match (tile.shelf, requests::catalog::identity(tile)) {
        (Shelf::Movies, Some(CatalogId::TmdbMovie(id))) if id > 0 => {
            #[cfg(all(target_family = "wasm", feature = "static-site"))]
            links.extend(request_site("movie", id));
            links.push(watch_page("movie", id, country));
        }
        (Shelf::Series, Some(CatalogId::TmdbSeries(id))) if id > 0 => {
            #[cfg(all(target_family = "wasm", feature = "static-site"))]
            links.extend(request_site("tv", id));
            links.push(watch_page("tv", id, country));
        }
        (Shelf::Music, Some(identity)) if tile.source != requests::SOURCE => {
            let (kind, id) = match identity {
                CatalogId::MusicBrainzArtist(id) => ("artist", id),
                CatalogId::MusicBrainzReleaseGroup(id) => ("release-group", id),
                CatalogId::MusicBrainzRelease(id) => ("release", id),
                CatalogId::MusicBrainzRecording(id) => ("recording", id),
                CatalogId::MusicBrainzWork(id) => ("work", id),
                _ => return links,
            };
            if !id.is_nil() {
                links.push(Link::listing(
                    "MusicBrainz",
                    "Catalog page",
                    format!("https://musicbrainz.org/{kind}/{id}"),
                ));
            }
        }
        _ => {}
    }
    let Some(title) = public_title(tile) else {
        return links;
    };
    let storefront = country.map_or_else(String::new, |c| format!("/{}", c.lower()));
    let spotify = || {
        // Keep punctuation in a single path component on every native host.
        let term = url::form_urlencoded::byte_serialize(title.as_bytes())
            .collect::<String>()
            .replace('+', "%20");
        Url::parse(&format!("https://open.spotify.com/search/{term}")).unwrap()
    };
    let mut search = |name: &str, url: Url| {
        links.push(Link {
            kind: Kind::Search,
            ..Link::listing(name, "Search", url.into())
        });
    };
    let query = |base: &str, key: &str| {
        let mut url = Url::parse(base).unwrap();
        url.query_pairs_mut().append_pair(key, title);
        url
    };
    match tile.shelf {
        Shelf::Movies | Shelf::Series | Shelf::Collections if tile.category != "People" => {
            if let Some(code) = country
                && !matches!(
                    requests::catalog::identity(tile),
                    Some(CatalogId::TmdbMovie(_) | CatalogId::TmdbSeries(_))
                )
            {
                let market = if code.as_str() == "GB" {
                    "uk".to_owned()
                } else {
                    code.lower()
                };
                search(
                    "JustWatch",
                    query(&format!("https://www.justwatch.com/{market}/search"), "q"),
                );
            }
            search("Plex", query("https://watch.plex.tv/search", "q"));
            if country.is_none_or(|c| c.as_str() == "US") {
                search("Reelgood", query("https://reelgood.com/search", "q"));
            }
            search(
                "Apple TV",
                query(&format!("https://tv.apple.com{storefront}/search"), "term"),
            );
        }
        Shelf::Music => {
            search(
                "Apple Music",
                query(
                    &format!("https://music.apple.com{storefront}/search"),
                    "term",
                ),
            );
            search("Spotify", spotify());
            search("Bandcamp", query("https://bandcamp.com/search", "q"));
        }
        Shelf::Books | Shelf::Audiobooks => {
            search(
                "Google Play Books",
                query("https://play.google.com/store/search?c=books", "q"),
            );
            search("Open Library", query("https://openlibrary.org/search", "q"));
            search("WorldCat", query("https://search.worldcat.org/search", "q"));
        }
        Shelf::Podcasts => {
            search("Spotify", spotify());
        }
        Shelf::Live | Shelf::Radio | Shelf::Sports | Shelf::YouTube => {
            search(
                "YouTube",
                query("https://www.youtube.com/results", "search_query"),
            );
        }
        _ => {}
    }
    links
}

pub(crate) fn library_download(
    library: &instance::Library,
    device: &instance::Library,
    tile: &Tile,
) -> Option<Link> {
    if tile.source == attached::SOURCE {
        if tile.plan["audioDownload"] != true || tile.category != "Audio" {
            return None;
        }
    } else {
        download_session(library, device, tile)?;
        #[cfg(target_family = "wasm")]
        if !host::can_save_media() {
            return None;
        }
        #[cfg(target_os = "tvos")]
        return None;
    }
    Some(Link {
        kind: Kind::Download,
        ..Link::listing("Download", "Save file", String::new())
    })
}

impl Bluefin {
    pub(crate) fn download_link(&self, tile: &Tile) -> Option<Link> {
        if matches!(
            tile.source.as_str(),
            instance::LIBRARY | instance::DEVICE | attached::SOURCE
        ) {
            return library_download(&self.library, &self.on_device, tile);
        }
        #[cfg(not(target_family = "wasm"))]
        {
            None
        }
        #[cfg(target_family = "wasm")]
        {
            if !host::can_save_media() {
                return None;
            }
            let available = tile.plan["item"]["permittedActions"]
                .as_array()
                .is_some_and(|v| v.iter().any(|a| a == "download"))
                && self.preferences.download(tile).is_some();
            available.then(|| Link {
                kind: Kind::Download,
                ..Link::listing("Download", "Save file", String::new())
            })
        }
    }
}

fn download_session<'a>(
    library: &'a instance::Library,
    device: &'a instance::Library,
    tile: &Tile,
) -> Option<(&'a bluefin_universal::protocol::Session, uuid::Uuid)> {
    let library = match tile.source.as_str() {
        instance::LIBRARY => library,
        instance::DEVICE => device,
        _ => return None,
    };
    let id = uuid::Uuid::parse_str(&tile.id).ok()?;
    let item = library.objects.get(&id)?;
    (item.playable() && item.can_download).then_some((library.session.as_ref()?, id))
}

impl Bluefin {
    #[cfg(target_family = "wasm")]
    pub(crate) fn save_file(&self, tile: &Tile) -> Result<(), &'static str> {
        use bluefin_universal::protocol;
        const DENIED: &str = "This file is unavailable for download.";
        self.download_link(tile).ok_or(DENIED)?;
        let (url, auth, ext) =
            if let Some((session, id)) = download_session(&self.library, &self.on_device, tile) {
                let url = protocol::api_url(&session.base, &format!("Items/{id}/Download"), &[])
                    .map_err(|_| DENIED)?;
                (
                    url.to_string(),
                    if bluefin_universal::mesh::is_mesh(&session.token) {
                        session.token.clone()
                    } else {
                        protocol::authorization(&session.token).map_err(|_| DENIED)?
                    },
                    "",
                )
            } else {
                let plan = host::preferences()
                    .ok()
                    .and_then(|p| p.download(tile))
                    .ok_or(DENIED)?;
                let ext = match plan.mime_type.as_deref() {
                    Some("video/mp4") => ".mp4",
                    Some("video/webm") => ".webm",
                    Some("audio/mpeg") => ".mp3",
                    Some("text/plain") => ".txt",
                    _ => "",
                };
                (plan.stream_url, String::new(), ext)
            };
        let name: String = tile
            .title
            .chars()
            .filter(|c| c.is_alphanumeric() || matches!(c, ' ' | '-' | '_'))
            .take(72)
            .collect();
        let name = if name.trim().is_empty() {
            "Media"
        } else {
            name.trim()
        };
        host::save_media(&url, &auth, &format!("{name}{ext}"));
        Ok(())
    }

    fn alternate_book(&self, tile: &Tile) -> Option<&Tile> {
        editions::alternate(
            tile,
            self.items.iter().chain(&self.public_search.rows),
            &self.preferences,
        )
    }
    fn follow_link(&mut self, link: &Link, cx: &mut Context<Self>) -> Result<(), &'static str> {
        if link.kind == Kind::Read {
            let edition = self
                .detail
                .as_ref()
                .and_then(|tile| self.alternate_book(tile))
                .filter(|t| t.id == link.action && t.source_title == link.name)
                .cloned()
                .ok_or("This edition is no longer available.")?;
            self.close_detail();
            self.open_reader(edition);
            self.changed(cx);
            return Ok(());
        }
        if matches!(
            link.kind,
            Kind::Download | Kind::SaveLocal | Kind::RemoveLinked | Kind::CancelDownload
        ) {
            let tile = self.detail.clone().ok_or("Choose a file.")?;
            return self.download_action(&tile, link.kind, cx);
        }
        link.open(cx)
    }
    fn detail_links(&self, tile: &Tile) -> Vec<Link> {
        if !matches!(
            tile.source.as_str(),
            attached::SOURCE | instance::LIBRARY | instance::DEVICE | plex_source::SOURCE
        ) && !self.preferences.permits(tile)
        {
            return Vec::new();
        }
        let mut links = options(
            tile,
            self.market_hint.country(&self.preferences.country).as_ref(),
        );
        if let Some(book) = self.alternate_book(tile) {
            links.insert(
                0,
                Link {
                    name: book.source_title.clone(),
                    action: book.id.clone(),
                    url: String::new(),
                    expires: u64::MAX,
                    kind: Kind::Read,
                },
            );
        }
        if let Some(download) = self.download_link(tile) {
            if self.downloads.matches(tile) && self.downloads.job.is_some() {
                links.insert(
                    0,
                    Link {
                        kind: Kind::CancelDownload,
                        ..download
                    },
                );
            } else {
                if self.downloads.matches(tile) && self.downloads.linked {
                    links.insert(
                        0,
                        Link {
                            kind: Kind::RemoveLinked,
                            ..download.clone()
                        },
                    );
                }
                if tile.source == attached::SOURCE
                    || (!cfg!(target_family = "wasm")
                        && download_session(&self.library, &self.on_device, tile)
                            .is_some_and(|(s, _)| bluefin_universal::mesh::is_mesh(&s.token)))
                {
                    links.insert(
                        0,
                        Link {
                            kind: Kind::SaveLocal,
                            ..download.clone()
                        },
                    );
                }
                links.insert(0, download);
            }
        }
        links
    }

    pub(super) fn availability_section(
        &self,
        tile: &Tile,
        ink: u32,
        cx: &mut Context<Self>,
    ) -> Option<gpui::Div> {
        let links = self.detail_links(tile);
        if links.is_empty() {
            return None;
        }
        let country = CountryCode::parse(&self.preferences.country).ok();
        let mut actions = div().flex().flex_wrap().gap_2();
        for (index, link) in links.into_iter().enumerate() {
            let selected = self.detail_choice == start(tile) + index;
            let label = match link.kind {
                Kind::Download => "Download ↓".to_owned(),
                Kind::SaveLocal => "Save on this device".to_owned(),
                Kind::CancelDownload => "Cancel download".to_owned(),
                Kind::RemoveLinked if self.downloads.confirm => "Confirm removal".to_owned(),
                Kind::RemoveLinked => "Remove linked copy".to_owned(),
                Kind::Read => format!("Read in Bluefin · {}", link.name),
                Kind::Search => format!("Search {} ↗", link.name),
                _ => format!("{} ↗", link.label()),
            };
            actions =
                actions.child(
                    div()
                        .id(("access", index))
                        .flex()
                        .items_center()
                        .min_h(px(44.))
                        .px_4()
                        .rounded_full()
                        .text_sm()
                        .font_weight(FontWeight::SEMIBOLD)
                        .cursor_pointer()
                        .bg(rgba((ink << 8) | 22))
                        .when(selected, |d| d.bg(rgb(PERIWINKLE)).text_color(rgb(NAVY)))
                        .when(!selected, |d| d.hover(|d| d.bg(rgba((ink << 8) | 38))))
                        .child(label)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if this.detail.as_ref().is_some_and(|tile| {
                                this.detail_links(tile).get(index) == Some(&link)
                            }) && let Err(e) = this.follow_link(&link, cx)
                            {
                                this.error = e.into();
                                this.changed(cx);
                            }
                        })),
                );
        }
        Some(
            div()
                .flex()
                .flex_col()
                .gap_2()
                .flex_none()
                .child(
                    div()
                        .text_lg()
                        .font_weight(FontWeight::BOLD)
                        .child(heading(tile, country.as_ref())),
                )
                .child(actions)
                .when(
                    self.downloads.matches(tile) && !self.downloads.note.is_empty(),
                    |d| d.child(div().text_sm().child(self.downloads.note.clone())),
                ),
        )
    }

    // Existing primary and publisher actions come first in the same focus order.
    pub(super) fn availability_key(&mut self, key: &str, cx: &mut Context<Self>) -> bool {
        let Some(tile) = self.detail.as_ref() else {
            return false;
        };
        let base = start(tile);
        if self.detail_choice < base && !(key == "right" && self.detail_choice + 1 == base) {
            return false;
        }
        let links = self.detail_links(tile);
        if links.is_empty() {
            return false;
        }
        match key {
            "right" => {
                self.detail_choice = (self.detail_choice + 1).min(base + links.len() - 1);
                // feature, metadata, then provider actions
                self.detail_scroll.scroll_to_item(2);
            }
            "left" | "up" => {
                self.detail_choice -= 1;
                if self.detail_choice < base {
                    self.detail_scroll.set_offset(Default::default());
                }
            }
            "enter" | "space" => {
                if let Some(link) = links.get(self.detail_choice - base)
                    && let Err(e) = self.follow_link(link, cx)
                {
                    self.error = e.into();
                }
            }
            _ => return false,
        }
        true
    }
}

fn start(tile: &Tile) -> usize {
    1 + usize::from(series::direct(tile)) + usize::from(cinema::source_action(tile))
}

#[path = "download_actions.rs"]
mod downloads;
pub(super) use downloads::Downloads;
