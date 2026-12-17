//! Public browsing is keyed by a section, a fixed topic and a page. Never use
//! a library label, a private title or a partially typed query for these reads.
use super::*;
use crate::public_search::apple;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct Browse {
    shelf: Shelf,
    topic: usize,
    offset: u32,
}

fn topics(shelf: Shelf) -> &'static [&'static str] {
    match shelf {
        Shelf::Movies => &[
            "All genres",
            "Drama",
            "Comedy",
            "Thriller",
            "Sci-fi",
            "Animation",
            "Documentary",
            "Horror",
            "Romance",
            "Action",
            "Disney",
            "Pixar",
            "Warner Bros.",
            "Universal",
            "Paramount",
            "A24",
            "Studio Ghibli",
            "Netflix",
            "Prime Video",
            "Apple TV+",
            "Disney+",
            "Hulu",
        ],
        Shelf::Series => &[
            "All genres",
            "Drama",
            "Comedy",
            "Thriller",
            "Sci-fi",
            "Animation",
            "Documentary",
            "Mystery",
            "Crime",
            "Reality",
            "BBC",
            "HBO",
            "NBC",
            "CBS",
            "ABC",
            "FX",
            "AMC",
            "Netflix",
            "Prime Video",
            "Apple TV+",
            "Disney+",
            "Hulu",
        ],
        Shelf::Music => &[
            "Albums",
            "Songs",
            "Rock",
            "Pop",
            "Jazz",
            "Classical",
            "Hip hop",
        ],
        Shelf::Books | Shelf::Audiobooks => &[
            "Fiction",
            "Mystery",
            "Fantasy",
            "Biography",
            "History",
            "Science",
        ],
        Shelf::Podcasts => &["Explore", "Comedy", "News", "History", "Sports", "Science"],
        _ => &[],
    }
}

impl Browse {
    fn store(self) -> bool {
        matches!(self.shelf, Shelf::Books | Shelf::Audiobooks)
    }

    fn query(self) -> Option<String> {
        let topic = match *topics(self.shelf).get(self.topic)? {
            "All genres" | "Explore" | "Albums" | "Songs" => "",
            "Netflix" => "Netflix",
            "Universal" => "Universal Pictures",
            "Disney" => "Walt Disney Pictures",
            "Prime Video" if self.shelf == Shelf::Movies => "Amazon MGM Studios",
            "Prime Video" => "Amazon Prime Video",
            "Sci-fi" => "science fiction",
            name => name,
        };
        let kind = match self.shelf {
            Shelf::Movies => "film",
            Shelf::Series => "television",
            Shelf::Music if self.topic == 1 => "song",
            Shelf::Music => "album",
            Shelf::Podcasts => "podcast",
            _ => return None,
        };
        if self.shelf == Shelf::Music {
            return Some(format!(r#"hastemplate:"Infobox {kind}" {kind} -hastemplate:"Infobox film" -hastemplate:"Infobox television" {topic}"#).trim_end().into());
        }
        // Match a studio or original broadcaster on the work's own page.
        // Rights and regional offers are checked separately in its detail.
        if self.shelf.cinema() && self.topic >= 10 {
            let field = if self.shelf == Shelf::Series {
                "network"
            } else if self.topic >= 17 {
                "distributor"
            } else {
                "studio"
            };
            let term = topic.replace('+', r"\+").replace('.', r"\.");
            return Some(format!(
                r#"hastemplate:"Infobox {kind}" "{topic}" insource:/{field}[^\n=]*=[^\n]*{term}/i"#
            ));
        }
        let prefix = if self.shelf == Shelf::Podcasts {
            "podcast "
        } else {
            ""
        };
        Some(
            format!("{prefix}hastemplate:\"Infobox {kind}\" {topic}")
                .trim_end()
                .into(),
        )
    }

    fn decode(self, body: &Value) -> Result<catalog::Page, String> {
        let mut candidates: Vec<_> = body["query"]["pages"]
            .as_array()
            .filter(|_| body.get("error").is_none())
            .ok_or(open::OFFLINE)?
            .iter()
            .take(open::BATCH as usize)
            .collect();
        candidates.sort_by_key(|p| p["index"].as_u64());
        let mut seen = BTreeSet::new();
        let rows = candidates
            .into_iter()
            .filter_map(|p| open::title_page(p, None))
            .filter(|t| {
                self.shelf.accepts_title(t)
                    && (self.shelf != Shelf::Music
                        || t.category == if self.topic == 1 { "Songs" } else { "Albums" })
                    && seen.insert(t.id.clone())
            })
            .map(|mut t| {
                t.source_title = match self.shelf {
                    Shelf::Movies => "Explore movies",
                    Shelf::Series => "Explore TV shows",
                    Shelf::Podcasts => "Explore podcasts",
                    Shelf::Music if self.topic == 1 => "Explore songs",
                    _ => "Explore albums",
                }
                .into();
                t
            })
            .collect();
        let next = body["continue"]["gsroffset"]
            .as_u64()
            .filter(|&n| n == u64::from(self.offset) + u64::from(open::BATCH))
            .and_then(|n| u32::try_from(n).ok());
        Ok((rows, next))
    }

    async fn fetch(self, country: Option<CountryCode>) -> Result<catalog::Page, String> {
        if self.store() {
            let market = country.map_or_else(|| "US".into(), |c| c.to_string());
            let limit = (self.offset as usize + open::BATCH as usize).min(200);
            let url = apple::url(self.shelf, topics(self.shelf)[self.topic], &market, limit)?;
            let body = podcasts::directory::search(url).await?;
            let (mut rows, more) = apple::page(self.shelf, &market, limit, &body)?;
            let offset = self.offset as usize;
            rows = rows
                .into_iter()
                .skip(offset)
                .take(open::BATCH as usize)
                .collect();
            return Ok((rows, more.filter(|_| limit < 200).map(|_| limit as u32)));
        }
        let mut url = open::pages();
        url.query_pairs_mut().extend_pairs([
            ("generator", "search"),
            ("gsrsearch", &self.query().ok_or(open::OFFLINE)?),
            ("gsrlimit", &open::BATCH.to_string()),
            ("gsroffset", &self.offset.to_string()),
        ]);
        self.decode(&open::read(url).await?)
    }
}

impl Directory {
    fn load_world(&mut self, page: Browse, country: Option<CountryCode>) {
        self.rows.clear();
        self.world = Some(page);
        self.open_next = None;
        self.status = "Finding titles…".into();
        self.metadata = Some(instance::run(page.fetch(country)));
    }

    pub(super) fn world_tick(
        &mut self,
        item: Option<&Tile>,
        country: Option<CountryCode>,
        prefs: &Availability,
        cx: &mut Context<Bluefin>,
    ) {
        self.update_public(item, country, cx);
        self.rows.retain(|t| prefs.permits(t));
    }

    pub fn next_world(&self) -> Option<u32> {
        self.world.and(self.open_next)
    }
}

impl Bluefin {
    pub(crate) fn world_shelf(&self) -> Option<Shelf> {
        let shelf = self.shelf;
        let source = if matches!(shelf, Shelf::Books | Shelf::Audiobooks) {
            apple::BOOKS
        } else {
            "wikimedia"
        };
        (!self.my_library()
            && !topics(shelf).is_empty()
            && self.parent.is_none()
            && self.query.is_empty()
            && self.marked.is_none()
            && self.preferences.source_enabled(source)
            && (shelf != Shelf::Podcasts || self.preferences.source_enabled(podcasts::SOURCE))
            && editions::index(shelf).is_none_or(|i| self.editions[i].topic.is_empty()))
        .then_some(shelf)
    }

    pub(super) fn begin_world(
        &mut self,
        shelf: Shelf,
        owner: Option<Owner>,
        cx: &mut Context<Self>,
    ) {
        let state = &mut self.requests;
        let country = self.market_hint.country(&self.preferences.country);
        if state.world.is_none_or(|page| page.shelf != shelf)
            || state.market != country
            || !match (&owner, &state.owner) {
                (Some(a), Some(b)) => a.same(b),
                (None, None) => true,
                _ => false,
            }
        {
            if self.detail.as_ref().is_some_and(|t| t.source == SOURCE) {
                self.detail = None;
            }
            *state = Directory {
                owner,
                market: country.clone(),
                ..Default::default()
            };
            state.load_world(
                Browse {
                    shelf,
                    topic: 0,
                    offset: 0,
                },
                country.clone(),
            );
        }
        state.world_tick(self.detail.as_ref(), country, &self.preferences, cx);
    }

    pub(crate) fn world_page(&mut self, topic: Option<usize>, offset: u32, cx: &mut Context<Self>) {
        let Some(mut page) = self.requests.world else {
            return;
        };
        if self.world_shelf() != Some(page.shelf) {
            return;
        }
        if let Some(topic) = topic {
            page.topic = topic;
        }
        page.offset = offset;
        self.requests.load_world(page, self.requests.market.clone());
        self.selected = 0;
        self.category.clear();
        self.source.clear();
        self.reset_scroll();
        self.changed(cx);
    }

    pub(crate) fn world_controls(
        &self,
        ink: u32,
        cx: &mut Context<Self>,
    ) -> Option<gpui::Stateful<gpui::Div>> {
        let page = self
            .requests
            .world
            .filter(|p| self.world_shelf() == Some(p.shelf))?;
        let mut bar = div()
            .id("explore-topics")
            .flex()
            .flex_none()
            .gap_2()
            .w_full()
            .min_w_0()
            .overflow_x_scroll()
            .restrict_scroll_to_axis();
        for (i, name) in topics(page.shelf).iter().enumerate() {
            bar = bar.child(
                self.button(name, *name, ink)
                    .when(i == page.topic, |b| {
                        b.bg(rgb(PERIWINKLE)).text_color(rgb(NAVY))
                    })
                    .on_click(cx.listener(move |this, _, _, cx| this.world_page(Some(i), 0, cx))),
            );
        }
        Some(bar)
    }

    pub(crate) fn world_navigation(&self, ink: u32, cx: &mut Context<Self>) -> Option<gpui::Div> {
        let page = self
            .requests
            .world
            .filter(|p| self.world_shelf() == Some(p.shelf))?;
        let mut bar = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap_2()
            .flex_none()
            .w_full();
        if page.offset > 0 {
            bar = bar.child(self.button("explore-prev", "Previous page", ink).on_click(
                cx.listener(move |this, _, _, cx| {
                    this.world_page(None, page.offset.saturating_sub(open::BATCH), cx)
                }),
            ));
        }
        if !self.requests.status.is_empty() {
            bar = bar.child(div().text_sm().child(self.requests.status.clone()));
        } else if self.requests.rows.is_empty() {
            bar = bar.child(div().text_sm().child("No matching titles on this page."));
        }
        if self.requests.status == open::OFFLINE {
            bar = bar.child(self.button("explore-retry", "Retry", ink).on_click(
                cx.listener(move |this, _, _, cx| this.world_page(None, page.offset, cx)),
            ));
        } else if let Some(offset) = self.requests.next_world() {
            bar = bar.child(
                self.button("explore-next", format!("More {}", page.shelf.title()), ink)
                    .on_click(cx.listener(move |this, _, _, cx| this.world_page(None, offset, cx))),
            );
        }
        Some(bar)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_requested_medium_survives_a_mixed_page() {
        let row = |id: u32, desc: &str| json!({"title":"Shared title","pageid":id,"index":id,"description":desc,"pageprops":{"wikibase_item":format!("Q{id}")}});
        let mut body = json!({"query":{"pages":[row(1,"1998 film directed by Some Director"),
             row(2,"2018 television series"),row(1,"1998 film directed by Some Director"),
             row(3,"2012 studio album"),row(4,"2021 song"),row(5,"Comedy podcast"),
             row(6,"Actor and film director")]},"continue":{"gsroffset":open::BATCH}});
        for (shelf, topic, id) in [
            (Shelf::Movies, 0, 1),
            (Shelf::Series, 0, 2),
            (Shelf::Music, 0, 3),
            (Shelf::Music, 1, 4),
            (Shelf::Podcasts, 0, 5),
        ] {
            let page = Browse {
                shelf,
                topic,
                offset: 0,
            };
            let (rows, next) = page.decode(&body).unwrap();
            assert_eq!(rows.len(), 1);
            assert_eq!(rows[0].plan["wikidata"], id);
            assert_eq!(rows[0].action, Action::Browse);
            assert!(rows[0].plan.get("ticket").is_none());
            assert_eq!(next, Some(open::BATCH));
        }
        let page = Browse {
            shelf: Shelf::Movies,
            topic: 0,
            offset: 0,
        };
        body["continue"]["gsroffset"] = json!(987654321);
        assert!(page.decode(&body).unwrap().1.is_none());
        assert!(page.decode(&json!({"error":"limit"})).is_err());
        assert!(
            Browse {
                shelf: Shelf::Home,
                ..page
            }
            .query()
            .is_none()
        );
    }

    #[test]
    fn only_an_unambiguous_typed_catalog_match_may_supply_a_ticket() {
        let movie = CatalogId::TmdbMovie(7);
        let series = CatalogId::TmdbSeries(7);
        let ticket = Uuid::from_u128(42);
        let mut tile = open::title_page(&json!({"title":"Shared title","pageid":1,"description":"2020 film","pageprops":{"wikibase_item":"Q1"}}),None).unwrap();
        assert!(exact_ticket(&[tile.clone()], movie).is_none());
        tile.plan = json!({"ticket":ticket,"identity":movie});
        assert!(exact_ticket(&[tile.clone()], series).is_none());
        assert!(exact_ticket(&[tile.clone()], CatalogId::TmdbMovie(8)).is_none());
        assert!(exact_ticket(&[tile.clone(), tile.clone()], movie).is_none());
        assert_eq!(exact_ticket(&[tile], movie), Some(ticket));
    }

    #[test]
    #[ignore = "Reads six public catalog pages and their continuation from the publishers"]
    fn live_browse() {
        for shelf in [
            Shelf::Movies,
            Shelf::Series,
            Shelf::Music,
            Shelf::Books,
            Shelf::Audiobooks,
            Shelf::Podcasts,
        ] {
            let mut first = BTreeSet::new();
            let mut page = Browse {
                shelf,
                topic: 0,
                offset: 0,
            };
            for n in 0..2 {
                let job = instance::run(page.fetch(None));
                let started = std::time::Instant::now();
                let (rows, more) = loop {
                    if let Some(result) = job.poll() {
                        break result.unwrap();
                    }
                    assert!(started.elapsed().as_secs() < 25);
                    std::thread::sleep(std::time::Duration::from_millis(20));
                };
                eprintln!("{shelf:?} page {} has {} titles", n + 1, rows.len());
                assert!(!rows.is_empty() && rows.len() <= open::BATCH as usize);
                assert!(
                    rows.iter().all(|t| shelf.accepts_title(t)
                        && matches!(t.action, Action::Browse | Action::Open))
                );
                assert!(rows.iter().any(|t| !first.contains(&t.id)));
                first.extend(rows.into_iter().map(|t| t.id));
                if n == 0 {
                    page.offset = more.unwrap();
                }
            }
        }
    }
}
