//! External destinations are opened only by an explicit action. These links
//! never confer library permissions or become a Bluefin playback plan.
use super::*;
use bluefin_catalog::CountryCode;
use bluefin_contract::public_catalog::CatalogId;
use url::Url;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Kind {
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
    Link::listing("TMDB · JustWatch", "Compare options", url)
}

// Only public titles can become search terms. A private filename, source URL,
// user-entered query, subtitle or server label must never leave via this path.
fn public_title(tile: &Tile) -> Option<&str> {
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
        && ["film)", "TV series)", "album)", "song)", "band)", "singer)"]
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

pub(super) fn options(tile: &Tile, country: Option<&CountryCode>) -> Vec<Link> {
    let mut links = Vec::new();
    // The identity, never a fuzzy title match, is enough to open the exact
    // comparison page. A provider listing alone is no evidence of an offer.
    match (tile.shelf, requests::catalog::identity(tile)) {
        (Shelf::Movies, Some(CatalogId::TmdbMovie(id))) if id > 0 => {
            links.push(watch_page("movie", id, country));
        }
        (Shelf::Series, Some(CatalogId::TmdbSeries(id))) if id > 0 => {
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
            search("WorldCat", query("https://search.worldcat.org/search", "q"));
        }
        Shelf::Podcasts => {
            search("Spotify", spotify());
        }
        Shelf::Live | Shelf::Sports | Shelf::YouTube => {
            search(
                "YouTube",
                query("https://www.youtube.com/results", "search_query"),
            );
        }
        _ => {}
    }
    links
}

impl Bluefin {
    fn detail_links(&self, tile: &Tile) -> Vec<Link> {
        if !matches!(
            tile.source.as_str(),
            attached::SOURCE | instance::LIBRARY | instance::DEVICE | plex_source::SOURCE
        ) && !self.preferences.permits(tile)
        {
            return Vec::new();
        }
        options(
            tile,
            CountryCode::parse(&self.preferences.country).ok().as_ref(),
        )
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
                            }) && let Err(e) = link.open(cx)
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
                .child(actions),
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
                    && let Err(e) = link.open(cx)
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
    1 + usize::from(series::direct(tile))
        + usize::from(!tile.source_url.is_empty() && tile.action != Action::Open)
}
