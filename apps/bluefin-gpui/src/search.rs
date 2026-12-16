//! One set of search facets for touch, keyboard and remote.
use super::*;
use std::collections::HashSet;
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub(super) enum Scope {
    #[default]
    All,
    Library,
    Media(Shelf),
    People,
    Year,
    Genre,
    Studio,
    Artists,
    Albums,
    Songs,
}
use Scope::*;
const FACETS: &[(Scope, &str)] = &[
    (All, "All"),
    (Media(Shelf::Movies), "Movies"),
    (Media(Shelf::Series), "TV Shows"),
    (Media(Shelf::Music), "Music"),
    (People, "People"),
    (Library, "My library"),
    (Artists, "Artists"),
    (Albums, "Albums"),
    (Songs, "Songs"),
    (Media(Shelf::Live), "Channels"),
    (Media(Shelf::Sports), "Sports"),
    (Media(Shelf::Books), "Books"),
    (Media(Shelf::Audiobooks), "Audiobooks"),
    (Media(Shelf::Podcasts), "Podcasts"),
    (Media(Shelf::YouTube), "YouTube"),
    (Media(Shelf::Collections), "Collections"),
    (Year, "Year"),
    (Genre, "Genre"),
    (Studio, "Studio"),
];
impl Scope {
    pub fn matches(self, t: &Tile) -> bool {
        match self {
            All => true,
            Year | Genre | Studio => {
                t.plan["wikidata"].is_u64()
                    || matches!(
                        t.source.as_str(),
                        attached::SOURCE | instance::LIBRARY | instance::DEVICE
                    )
            }
            Library => matches!(
                t.source.as_str(),
                attached::SOURCE | instance::LIBRARY | instance::DEVICE | plex_source::SOURCE
            ),
            Media(s) => t.shelf == s && t.category != "People",
            People => t.category == "People",
            Artists => matches!(
                t.category.as_str(),
                "MusicArtist" | "Artists" | "Artist" | "artist"
            ),
            Albums => matches!(
                t.category.as_str(),
                "MusicAlbum" | "Albums" | "Album" | "album"
            ),
            Songs => {
                matches!(t.category.as_str(), "Audio" | "Songs" | "Track" | "track")
                    && t.shelf == Shelf::Music
            }
        }
    }
    pub fn facet(self) -> Option<&'static str> {
        match self {
            Year => Some("year"),
            Genre => Some("genre"),
            Studio => Some("studio"),
            _ => None,
        }
    }
    pub fn catalog(self) -> Option<&'static str> {
        match self {
            Media(Shelf::Movies) => Some("movie"),
            Media(Shelf::Series) => Some("series"),
            People => Some("person"),
            Media(Shelf::Music) | Artists => Some("artist"),
            Albums => Some("album"),
            Songs => Some("recording"),
            _ => None,
        }
    }
}
#[derive(Default)]
pub(super) struct Finder {
    pub scope: Scope,
    pub cursor: Option<usize>,
    scroll: ScrollHandle,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Control {
    Filter(Scope),
    Public,
    Catalog,
    Everywhere,
    Next,
    Channels,
}
impl Bluefin {
    pub(super) fn library_term(&self) -> String {
        if self.shelf == Shelf::Settings {
            return String::new();
        }
        if self.shelf == Shelf::Search
            && self.parent.is_none()
            && let Some(facet) = self.finder.scope.facet()
        {
            let q = self.query.trim();
            if q.is_empty()
                || q.len() > 96
                || q.contains(['|', ','])
                || facet == "year" && !(q.len() == 4 && q.bytes().all(|b| b.is_ascii_digit()))
            {
                return String::new();
            }
            return format!("{facet}:{q}");
        }
        self.query.clone()
    }
    pub(super) fn search_live(&self) -> bool {
        self.shelf == Shelf::Search
            && self.parent.is_none()
            && self.finder.scope == Media(Shelf::Live)
    }
    pub(super) fn public_search_shelf(&self) -> Option<Shelf> {
        let selected = if self.shelf == Shelf::Search {
            match self.finder.scope {
                All => Shelf::Search,
                Media(s) => s,
                _ => return None,
            }
        } else {
            self.shelf
        };
        matches!(
            selected,
            Shelf::Search | Shelf::Books | Shelf::Audiobooks | Shelf::Podcasts
        )
        .then_some(selected)
    }
    pub(super) fn refine_results(&self, rows: &mut Vec<&Tile>) {
        let mut seen = HashSet::new();
        rows.retain(|r| seen.insert((r.source.clone(), r.id.clone())));
        // A directory can return both an audio feed and an otherwise identical
        // video feed. Keep distinct artwork, editions and publisher identities.
        let mut shows = HashSet::new();
        rows.retain(|r| {
            r.source != podcasts::SOURCE
                || r.parent.is_some()
                || shows.insert((&r.title, &r.subtitle, &r.preview))
        });
        if self.shelf != Shelf::Search || self.parent.is_some() {
            return;
        }
        rows.retain(|r| self.finder.scope.matches(r));
        // Collapse a discovery listing only on an exact provider and type match.
        let owned: HashSet<_> = rows
            .iter()
            .filter(|t| Library.matches(t))
            .filter_map(|t| requests::catalog::identity(t))
            .collect();
        rows.retain(|r| {
            r.source != requests::SOURCE
                || !requests::catalog::identity(r).is_some_and(|id| owned.contains(&id))
        });
        let q = self.query.trim().to_lowercase();
        // Keep a stable ordering within a section while independent sources arrive.
        // Exact matches lead their section. A franchise or artist leads children.
        let rank = |r: &Tile| match r.shelf {
            Shelf::Collections if r.category != "People" => 0,
            Shelf::Movies => 1,
            Shelf::Series => 2,
            Shelf::Music => 3,
            Shelf::Collections => 4,
            Shelf::Books => 5,
            Shelf::Audiobooks => 6,
            Shelf::Podcasts => 7,
            Shelf::Live => 8,
            Shelf::Sports => 9,
            _ => 10,
        };
        let mut exact = [false; 11];
        for r in rows.iter() {
            if r.title.to_lowercase() == q {
                exact[rank(r)] = true;
            }
        }
        rows.sort_by_cached_key(|r| {
            let group = rank(r);
            let child = if Artists.matches(r) {
                0
            } else if Albums.matches(r) {
                1
            } else if r.category == "Episode" || Songs.matches(r) {
                3
            } else {
                2
            };
            (
                !exact[group],
                group,
                r.title.to_lowercase() != q,
                child,
                !Library.matches(r),
            )
        });
    }
    fn finder_controls(&self) -> Vec<(Control, &'static str)> {
        let mut actions = Vec::new();
        if self.shelf == Shelf::Search {
            actions.extend(
                FACETS
                    .iter()
                    .map(|(s, label)| (Control::Filter(*s), *label)),
            );
        }
        let public = self.public_search_label();
        let catalog = self.open_catalog_label();
        if catalog == Some("More from Wikipedia") && public == Some("More online results") {
            actions.push((Control::Everywhere, "More results"));
        } else if catalog == Some("Search Wikipedia")
            && public.is_some_and(|s| s.starts_with("Search "))
        {
            actions.push((Control::Everywhere, "Search all catalogs"));
        } else {
            if let Some(label) = catalog {
                actions.push((Control::Catalog, label));
            }
            if let Some(label) = public {
                actions.push((Control::Public, label));
            }
        }
        if self.shelf == Shelf::Search && self.requests.more() {
            actions.push((Control::Next, "More results"));
        }
        if self.search_live() && self.guide.directory.more() {
            actions.push((Control::Channels, "More channels"));
        }
        actions
    }
    fn finder_action(&mut self, action: Control, cx: &mut Context<Self>) {
        self.searching = false;
        self.finder.cursor = None;
        self.marked = None;
        match action {
            Control::Filter(scope) => {
                if scope != self.finder.scope
                    && (scope.facet().is_some() || self.finder.scope.facet().is_some())
                {
                    self.query.clear();
                    self.text_selection = 0..0;
                    self.searching = true;
                }
                self.finder.scope = scope;
                self.selected = 0;
                self.source.clear();
                self.category.clear();
                self.reset_scroll();
            }
            Control::Next => self.requests.load_more(),
            Control::Channels => self.guide.directory.load(&self.preferences),
            Control::Public => self.start_public_search(cx),
            Control::Catalog => self.start_catalog(cx),
            Control::Everywhere => {
                self.start_catalog(cx);
                self.start_public_search(cx);
            }
        }
        self.changed(cx);
    }
    pub(super) fn submit_search(&mut self, cx: &mut Context<Self>) {
        if self.open_catalog_label() == Some("Search Wikipedia") {
            self.start_catalog(cx);
        }
        if self
            .public_search_label()
            .is_some_and(|label| label.starts_with("Search "))
        {
            self.start_public_search(cx);
        }
    }
    pub(super) fn finder_key(&mut self, key: &str, cx: &mut Context<Self>) -> bool {
        if self.parent.is_some()
            || !(self.shelf == Shelf::Search
                || self.public_search_shelf().is_some() && !self.query.is_empty())
        {
            return false;
        }
        if self.finder.cursor.is_none() && (key != "up" || self.selected > 0) {
            return false;
        }
        let actions = self.finder_controls();
        if actions.is_empty() {
            self.finder.cursor = None;
            return false;
        }
        let last = actions.len() - 1;
        let i = if let Some(cursor) = self.finder.cursor {
            let i = cursor.min(last);
            match key {
                "up" | "back" | "escape" => {
                    self.finder.cursor = None;
                    self.in_menu = true;
                    return true;
                }
                "down" if i < FACETS.len() && last >= FACETS.len() => FACETS.len(),
                "down" | "tab" => {
                    self.finder.cursor = None;
                    return true;
                }
                "left" => i.saturating_sub(1),
                "right" => (i + 1).min(last),
                "space" | "enter" => {
                    self.finder_action(actions[i].0, cx);
                    return true;
                }
                _ => return false,
            }
        } else {
            self.scroll.set_offset(Default::default());
            actions
                .iter()
                .position(|(action, _)| *action == Control::Filter(self.finder.scope))
                .unwrap_or(0)
        };
        self.finder.cursor = Some(i);
        if i < FACETS.len() {
            self.finder.scroll.scroll_to_item(i);
        }
        true
    }
    pub(super) fn search_shortcuts(
        &self,
        width: f32,
        ink: u32,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let categories = [
            (Shelf::Movies, "Movies"),
            (Shelf::Series, "TV Shows"),
            (Shelf::Music, "Music"),
            (Shelf::Live, "Channels"),
            (Shelf::Podcasts, "Podcasts"),
            (Shelf::Books, "Books"),
            (Shelf::Audiobooks, "Audiobooks"),
            (Shelf::Sports, "Sports"),
        ];
        let cols = if width < 305. {
            1
        } else if width < 730. {
            2
        } else {
            4
        };
        let mut group = div().flex().flex_col().flex_none().gap_2().child(
            div()
                .font_weight(FontWeight::SEMIBOLD)
                .text_lg()
                .child("Browse by category"),
        );
        for chunk in categories.chunks(cols) {
            let mut row = div().flex().gap_2();
            for &(shelf, title) in chunk {
                row = row.child(
                    div()
                        .id(("shortcut", shelf as usize))
                        .relative()
                        .overflow_hidden()
                        .flex_1()
                        .min_w_0()
                        .h(px(66.))
                        .flex()
                        .items_center()
                        .gap_2()
                        .px_3()
                        .cursor_pointer()
                        .rounded(px(20.))
                        .bg(rgba((ink << 8) | 22))
                        .when(self.preferences.glass, |d| {
                            d.child(material::glass(20., ink, false))
                        })
                        .hover(|d| d.bg(rgba((PERIWINKLE << 8) | 78)))
                        .child(
                            nav_icon(shelf)
                                .size(px(20.))
                                .flex_none()
                                .text_color(rgb(ink)),
                        )
                        .child(
                            div()
                                .text_sm()
                                .font_weight(FontWeight::SEMIBOLD)
                                .truncate()
                                .child(title),
                        )
                        .on_click(cx.listener(move |v, _, _, cx| {
                            v.browse(if shelf == Shelf::Live {
                                Shelf::Guide
                            } else {
                                shelf
                            });
                            v.changed(cx);
                        })),
                );
            }
            group = group.child(row);
        }
        group
    }
    pub(super) fn finder_bar(&self, ink: u32, cx: &mut Context<Self>) -> impl IntoElement {
        let mut facets = div()
            .id("search-scopes")
            .restrict_scroll_to_axis()
            .track_scroll(&self.finder.scroll)
            .w_full()
            .min_w_0()
            .overflow_x_scroll()
            .flex()
            .gap_2();
        let mut bar = div().flex().flex_col().gap_2().min_w_0();
        let mut filters = false;
        for (index, (action, title)) in self.finder_controls().into_iter().enumerate() {
            let selected = action == Control::Filter(self.finder.scope);
            // Keep the focused chip and neighbours on screen even on renderers
            // where scroll_to_item only tracks the vertical axis.
            if self.television && matches!(action, Control::Filter(_)) {
                let focus = self
                    .finder
                    .cursor
                    .filter(|i| *i < FACETS.len())
                    .or_else(|| FACETS.iter().position(|(s, _)| *s == self.finder.scope))
                    .unwrap_or(0);
                let start = focus.saturating_sub(4).min(FACETS.len().saturating_sub(9));
                if !(start..start + 9).contains(&index) {
                    continue;
                }
            }
            let focused = self.finder.cursor == Some(index);
            let button = div()
                .id(("finder", index))
                .flex_none()
                .cursor_pointer()
                .px_3()
                .py_2()
                .text_sm()
                .rounded_2xl()
                .bg(rgba((ink << 8) | 18))
                .when(selected, |d| {
                    d.bg(rgba((PERIWINKLE << 8) | 55)).text_color(rgb(ink))
                })
                .when(focused || selected && self.finder.cursor.is_none(), |d| {
                    d.bg(rgb(PERIWINKLE)).text_color(rgb(NAVY))
                })
                .child(title)
                .on_click(cx.listener(move |v, _, _, cx| v.finder_action(action, cx)));
            if matches!(action, Control::Filter(_)) {
                facets = facets.child(button);
                filters = true;
            } else {
                let submit = title.starts_with("Search ");
                bar = bar.child(
                    button
                        .min_h(px(42.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .when(submit && !focused, |d| {
                            d.rounded_full()
                                .bg(rgb(PERIWINKLE))
                                .text_color(rgb(NAVY))
                                .font_weight(FontWeight::SEMIBOLD)
                        }),
                );
                if action == Control::Everywhere && submit {
                    let providers = self
                        .public_search_label()
                        .unwrap_or("")
                        .trim_start_matches("Search ");
                    bar = bar.child(
                        div()
                            .text_xs()
                            .text_center()
                            .child(format!("Wikipedia, {providers}")),
                    );
                }
            }
        }
        div()
            .flex()
            .flex_col()
            .gap_2()
            .min_w_0()
            .when(filters, |d| d.child(facets))
            .child(bar)
            .when(
                !self.public_search.status.is_empty()
                    && !self.public_search.status.ends_with("online results")
                    && self.public_search.status != "1 online result",
                |d| d.child(div().text_sm().child(self.public_search.status.clone())),
            )
    }
}
