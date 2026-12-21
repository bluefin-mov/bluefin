//! A public Wikidata item can link to several catalogs. Query only its ID,
//! independently of the credits lookup. A link alone never proves availability.
use super::*;
use bluefin_catalog::MediaKind;
use url::Url;

pub(super) type Lookup = (Vec<Link>, Option<CatalogId>);

fn token(id: &str, min: usize, max: usize) -> bool {
    (min..=max).contains(&id.len())
        && id
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_'))
}

pub(super) fn start(
    item: u64,
    category: &str,
    country: Option<CountryCode>,
) -> Option<instance::Job<Lookup>> {
    let properties = match category {
        "Movies" => {
            "wdt:P4947 wdt:P9586 wdt:P6398 wdt:P1874 wdt:P1258 wdt:P6466 wdt:P7760 wdt:P6562 wdt:P7334 wdt:P8055 wdt:P14440 wdt:P7299 wdt:P13902"
        }
        "TV Shows" => {
            "wdt:P4983 wdt:P9751 wdt:P1874 wdt:P1258 wdt:P6467 wdt:P7761 wdt:P8055 wdt:P14440 wdt:P13902"
        }
        "Artists" => "wdt:P1902 wdt:P2850 wdt:P434 wdt:P2722 wdt:P4576",
        "Albums" => "wdt:P2205 wdt:P2281 wdt:P436 wdt:P2723 wdt:P4577",
        "Songs" => "wdt:P2207 wdt:P10110 wdt:P4404 wdt:P2724 wdt:P4578",
        "Podcasts" => "wdt:P11740 wdt:P5988",
        _ => return None,
    };
    let category = category.to_owned();
    Some(instance::run(async move {
        let mut url = Url::parse(open::QUERY).unwrap();
        // A title can have dozens of different storefront editions. Drop just
        // the ambiguous property before applying the bounded response limit.
        let query = format!(
            "SELECT ?item ?property (SAMPLE(?raw) AS ?id) WHERE {{ VALUES ?item {{ wd:Q{item} }} VALUES ?property {{ {properties} }} ?item ?property ?raw . }} GROUP BY ?item ?property HAVING(COUNT(DISTINCT ?raw) = 1) LIMIT 24"
        );
        url.query_pairs_mut()
            .extend_pairs([("format", "json"), ("query", &query)]);
        let body = open::read(url).await?;
        Ok(resolve(&body, item, &category, country.as_ref()))
    }))
}

#[cfg(test)]
fn links(body: &Value, item: u64, category: &str, country: Option<&CountryCode>) -> Vec<Link> {
    resolve(body, item, category, country).0
}
fn resolve(body: &Value, item: u64, category: &str, country: Option<&CountryCode>) -> Lookup {
    let Some(rows) = body["results"]["bindings"]
        .as_array()
        .filter(|r| r.len() < 24)
    else {
        return Default::default();
    };
    let subject = format!("http://www.wikidata.org/entity/Q{item}");
    let lookup = |prop: &str| {
        let predicate = format!("http://www.wikidata.org/prop/direct/{prop}");
        let mut found = rows.iter().filter(|row| {
            row["item"]["value"] == subject
                && row["property"]["value"] == predicate
                && row["id"]["type"] == "literal"
        });
        let id = found.next()?["id"]["value"].as_str()?;
        // Several editions may legitimately share an item. Never pick one by order.
        found.next().is_none().then_some(id)
    };
    let identity = match category {
        "Movies" => lookup("P4947")
            .filter(|v| numeric(v))
            .and_then(|v| catalog::library_id("Movie", "tmdb", v)),
        "TV Shows" => lookup("P4983")
            .filter(|v| numeric(v))
            .and_then(|v| catalog::library_id("Series", "tmdb", v)),
        "Artists" => lookup("P434").and_then(|v| catalog::library_id("artist", "musicbrainz", v)),
        "Albums" => {
            lookup("P436").and_then(|v| catalog::library_id("releaseGroup", "musicbrainz", v))
        }
        "Songs" => lookup("P4404").and_then(|v| catalog::library_id("recording", "musicbrainz", v)),
        _ => None,
    };
    let storefront = country.map_or_else(String::new, |c| format!("/{}", c.lower()));
    let mut output = vec![];
    match category {
        "Movies" | "TV Shows" => {
            let movie = category == "Movies";
            let (tmdb, apple, format) = if movie {
                ("P4947", "P9586", "movie")
            } else {
                ("P4983", "P9751", "show")
            };
            if let Some(id) = lookup(tmdb).filter(|id| numeric(id) && id.len() <= 12) {
                #[cfg(all(target_family = "wasm", feature = "static-site"))]
                output.extend(availability::request_site(if movie { "movie" } else { "tv" }, id.parse().unwrap()));
                output.push(availability::watch_page(
                    if movie { "movie" } else { "tv" },
                    id.parse().unwrap(),
                    country,
                ));
            }
            // An external identifier proves which listing to open. It says
            // nothing about a subscription, current rights or local pricing.
            let section = if movie { "m/" } else { "tv/" };
            if let Some(slug) = lookup("P1258")
                .and_then(|s| s.strip_prefix(section))
                .filter(|s| token(s, 1, 128))
            {
                output.push(Link::listing(
                    "Rotten Tomatoes",
                    "Where to watch",
                    format!("https://www.rottentomatoes.com/{section}{slug}"),
                ));
            }
            if let Some(id) = lookup("P13902")
                .and_then(|s| s.strip_prefix("entity-"))
                .and_then(|s| Uuid::parse_str(s).ok())
                .filter(|id| !id.is_nil())
            {
                output.push(Link::listing(
                    "Disney+",
                    "Check availability",
                    format!("https://www.disneyplus.com/browse/entity-{id}"),
                ));
            }
            let (hulu, tubi, path) = if movie {
                ("P6466", "P7760", "movie")
            } else {
                ("P6467", "P7761", "series")
            };
            if let Some(id) = lookup(tubi).filter(|s| numeric(s)) {
                let path = if movie { "movies" } else { "series" };
                output.push(Link::listing(
                    "Tubi",
                    "Check availability",
                    format!("https://tubitv.com/{path}/{id}"),
                ));
            }
            if let Some(id) = lookup(hulu)
                .and_then(|s| Uuid::parse_str(s).ok())
                .filter(|id| !id.is_nil())
            {
                output.push(Link::listing(
                    "Hulu",
                    "Check availability",
                    format!("https://www.hulu.com/{path}/{id}"),
                ));
            }
            if let Some(id) = lookup("P14440").filter(|s| token(s, 10, 32)) {
                output.push(Link::listing(
                    "Prime Video",
                    "Check availability",
                    format!("https://www.primevideo.com/detail/{id}"),
                ));
            } else if let Some(id) = lookup("P8055").filter(|s| {
                s.len() == 10
                    && s.bytes()
                        .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit())
            }) {
                output.push(Link::listing(
                    "Prime Video",
                    "US listing",
                    format!("https://www.amazon.com/gp/video/detail/{id}"),
                ));
            }
            if movie {
                if let Some(id) = lookup("P7334").filter(|s| numeric(s)) {
                    output.push(Link::listing(
                        "Fandango at Home",
                        "Check prices",
                        format!("https://athome.fandango.com/content/browse/details/wd/{id}"),
                    ));
                }
                if let Some(id) = lookup("P6562").filter(|s| token(s, 8, 48)) {
                    output.push(Link::listing(
                        "Google Play",
                        "Check prices",
                        format!("https://play.google.com/store/movies/details?id={id}"),
                    ));
                }
                if let Some(id) = lookup("P7299").filter(|s| numeric(s)) {
                    output.push(Link::listing(
                        "MUBI",
                        "Title page",
                        format!("https://mubi.com/films/{id}"),
                    ));
                }
            }
            if let Some(id) = lookup(apple).filter(|id| {
                id.strip_prefix("umc.cmc.").is_some_and(|key| {
                    (22..=25).contains(&key.len())
                        && key
                            .bytes()
                            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
                })
            }) {
                output.push(Link::listing(
                    "Apple TV",
                    "Title page",
                    format!("https://tv.apple.com{storefront}/{format}/{id}"),
                ));
            }
            if movie && let Some(id) = lookup("P6398").filter(|id| numeric(id)) {
                let store = store(country);
                let url = format!("https://itunes.apple.com/{}/movie/id{id}", store.lower());
                if !output.iter().any(|l| l.name == "Apple TV") {
                    output.push(Link::listing(
                        "Apple TV",
                        &format!("{store} store page"),
                        url.clone(),
                    ));
                }
                output.push(Link {
                    kind: Kind::Prices(id.parse().unwrap(), MediaKind::Movie),
                    ..Link::listing("Check prices", &format!("Apple TV · {store}"), url)
                });
            }
            if let Some(id) = lookup("P1874").filter(|id| numeric(id)) {
                output.push(Link::listing(
                    "Netflix",
                    "Check availability",
                    format!("https://www.netflix.com/title/{id}"),
                ));
            }
        }
        "Podcasts" => {
            if let Some(id) = lookup("P11740").filter(|s| numeric(s)) {
                output.push(Link::listing(
                    "Podcast Index",
                    "Show & feeds",
                    format!("https://podcastindex.org/podcast/{id}"),
                ));
            }
            if let Some(id) = lookup("P5988").filter(|s| numeric(s)) {
                output.push(Link::listing(
                    "Deezer",
                    "Show page",
                    format!("https://www.deezer.com/show/{id}"),
                ));
            }
        }
        "Artists" | "Albums" | "Songs" => {
            let (spotify, apple, entity) = match category {
                "Artists" => ("P1902", "P2850", "artist"),
                "Albums" => ("P2205", "P2281", "album"),
                _ => ("P2207", "P10110", "track"),
            };
            let (deezer, tidal) = match category {
                "Artists" => ("P2722", "P4576"),
                "Albums" => ("P2723", "P4577"),
                _ => ("P2724", "P4578"),
            };
            if let Some(id) = lookup(deezer).filter(|s| numeric(s)) {
                output.push(Link::listing(
                    "Deezer",
                    "Check availability",
                    format!("https://www.deezer.com/{entity}/{id}"),
                ));
            }
            if let Some(id) = lookup(tidal).filter(|s| numeric(s)) {
                output.push(Link::listing(
                    "TIDAL",
                    "Check availability",
                    format!("https://tidal.com/browse/{entity}/{id}"),
                ));
            }
            if let Some(id) = lookup(spotify).filter(|id| spotify_id(id)) {
                output.push(Link::listing(
                    "Spotify",
                    "Check availability",
                    format!("https://open.spotify.com/{entity}/{id}"),
                ));
            }
            if let Some(id) = lookup(apple).filter(|id| numeric(id)) {
                let entity = if entity == "track" { "song" } else { entity };
                let url = format!("https://music.apple.com{storefront}/{entity}/{id}");
                output.push(Link::listing("Apple Music", "Store page", url.clone()));
                if entity != "artist" {
                    let media = if entity == "song" {
                        MediaKind::Recording
                    } else {
                        MediaKind::Release
                    };
                    output.push(Link {
                        kind: Kind::Prices(id.parse().unwrap(), media),
                        ..Link::listing("Check price", &format!("iTunes · {}", store(country)), url)
                    });
                }
            }
        }
        _ => {}
    }
    (output, identity)
}

// Without a selected country, offer an explicitly labelled US store lookup,
// never an inferred user region or any change to content-country permissions.
fn store(country: Option<&CountryCode>) -> CountryCode {
    country
        .cloned()
        .unwrap_or_else(|| CountryCode::parse("US").unwrap())
}

pub(super) async fn prices(
    id: u64,
    media: MediaKind,
    country: Option<CountryCode>,
) -> Result<Vec<Link>, String> {
    let region = store(country.as_ref());
    let body = podcasts::directory::store_item(id, &region).await?;
    if media == MediaKind::Movie {
        Ok(movie_prices(&body, id, &region))
    } else {
        Ok(music_price(&body, id, media, &region).into_iter().collect())
    }
}

fn music_price(body: &Value, id: u64, media: MediaKind, region: &CountryCode) -> Option<Link> {
    use bluefin_catalog::{
        AccessType, CatalogId, CatalogIdentity, LookupRequest,
        musicbrainz::project_itunes_music_lookup,
    };
    let entity = match media {
        MediaKind::Release => "album",
        MediaKind::Recording => "song",
        _ => return None,
    };
    let request = LookupRequest {
        identity: CatalogIdentity {
            kind: media,
            ids: vec![CatalogId {
                source: "itunes".into(),
                id: id.to_string(),
            }],
        },
        country: Some(region.clone()),
    };
    let now = chrono::Utc::now().timestamp() as u64;
    let result = project_itunes_music_lookup(&request, &[id.to_string()], body, now);
    let [offer] = result.offers.as_slice() else {
        return None;
    };
    let price = offer.price.as_ref()?;
    let amount = price.amount.as_ref()?.parse::<f64>().ok()?;
    if offer.access_type != AccessType::Buy || !(0.01..1_000_000.).contains(&amount) {
        return None;
    }
    Some(Link {
        kind: Kind::Offer,
        expires: now + 300,
        ..Link::listing(
            &format!("iTunes · {region}"),
            &format!("Buy {} {amount:.2}", price.currency.as_ref()?),
            format!("https://music.apple.com/{}/{entity}/{id}", region.lower()),
        )
    })
}

fn movie_prices(body: &Value, id: u64, region: &CountryCode) -> Vec<Link> {
    let row = &body["results"][0];
    let Some(currency) = row["currency"]
        .as_str()
        .filter(|s| s.len() == 3 && s.bytes().all(|b| b.is_ascii_uppercase()))
    else {
        return vec![];
    };
    let Some(url) = row["trackViewUrl"]
        .as_str()
        .and_then(|url| Url::parse(url).ok())
    else {
        return vec![];
    };
    let parts: Vec<_> = url.path().trim_matches('/').split('/').collect();
    if body["resultCount"] != 1
        || body["results"]
            .as_array()
            .is_none_or(|rows| rows.len() != 1)
        || row["kind"] != "feature-movie"
        || row["trackId"] != id
        || url.scheme() != "https"
        || url.host_str() != Some("itunes.apple.com")
        || !url.username().is_empty()
        || url.password().is_some()
        || url.port().is_some()
        || !matches!(parts.as_slice(), [market,"movie",..,key] if *market==region.lower() && *key==format!("id{id}"))
    {
        return vec![];
    }
    let mut offers = vec![];
    for (verb, field) in [("Rent", "trackRentalPrice"), ("Buy", "trackPrice")] {
        let Some(price) = row[field]
            .as_f64()
            .filter(|p| p.is_finite() && *p > 0. && *p < 1_000_000.)
        else {
            continue;
        };
        offers.push(Link {
            kind: Kind::Offer,
            expires: chrono::Utc::now().timestamp() as u64 + 300,
            ..Link::listing(
                &format!("Apple TV · {region}"),
                &format!("{verb} {currency} {price:.2}"),
                format!("https://itunes.apple.com/{}/movie/id{id}", region.lower()),
            )
        });
    }
    offers
}

#[cfg(test)]
mod tests {
    use super::*;

    fn claim(property: &str, value: &str) -> Value {
        json!({
            "item":{"value":"http://www.wikidata.org/entity/Q83495"},
            "property":{"value":format!("http://www.wikidata.org/prop/direct/{property}")},
            "id":{"type":"literal","value":value}
        })
    }

    #[test]
    fn title_lookup_is_type_and_id_bound_and_does_not_assert_region_or_rights() {
        let body = json!({"results":{"bindings":[
            claim("P4947","603"), claim("P1874","20557937"), claim("P6398","271469518"),
            claim("P9586","umc.cmc.af8k9kcq9r1s1qmmdxpq4itn"),
            claim("P4983","77"), claim("P9751","umc.cmc.bad/path")
        ]}});
        let gb = CountryCode::parse("GB").unwrap();
        let film = links(&body, 83495, "Movies", Some(&gb));
        assert_eq!(film.len(), 4);
        assert_eq!(
            film[0].url,
            "https://www.themoviedb.org/movie/603/watch?locale=GB"
        );
        assert_eq!(
            film[1].url,
            "https://tv.apple.com/gb/movie/umc.cmc.af8k9kcq9r1s1qmmdxpq4itn"
        );
        assert_eq!(film[2].kind, Kind::Prices(271469518, MediaKind::Movie));
        assert!(film[2].action.ends_with("GB"));
        assert_eq!(film[3].url, "https://www.netflix.com/title/20557937");
        assert!(film.iter().all(|link| link.kind != Kind::Offer));
        let show = links(&body, 83495, "TV Shows", None);
        assert_eq!(show.len(), 2);
        assert_eq!(show[0].url, "https://www.themoviedb.org/tv/77/watch");
        assert!(links(&body, 83496, "Movies", None).is_empty());
        assert!(links(&body, 83495, "People", None).is_empty());
        let invalid = json!({"results":{"bindings":[claim("P4947","603"),claim("P4947","604"),
            claim("P1874","/login"),claim("P6398","?id=3"),claim("P9586","umc.cmc.abc#tracker")]}});
        assert!(links(&invalid, 83495, "Movies", None).is_empty());
    }

    #[test]
    fn only_prices_for_the_requested_movie_and_storefront_are_offers() {
        let mut data = json!({"resultCount":1,"results":[{"kind":"feature-movie","trackId":42,
            "currency":"GBP","trackViewUrl":"https://itunes.apple.com/gb/movie/test/id42?at=tracking",
            "trackRentalPrice":3.49,"trackPrice":7.99}]});
        let gb = CountryCode::parse("GB").unwrap();
        let offers = movie_prices(&data, 42, &gb);
        assert_eq!(offers.len(), 2);
        assert_eq!(offers[0].action, "Rent GBP 3.49");
        assert_eq!(offers[1].action, "Buy GBP 7.99");
        assert!(offers.iter().all(|o| o.kind == Kind::Offer && o.url=="https://itunes.apple.com/gb/movie/id42"));
        assert!(movie_prices(&data, 43, &gb).is_empty());
        assert!(movie_prices(&data, 42, &store(None)).is_empty());
        for bad in [
            "https://itunes.apple.com/us/movie/test/id42",
            "https://itunes.apple.com/gb/movie/test/id41",
            "https://itunes.apple.com.invalid/gb/movie/id42",
            "https://itunes.apple.com/gb/album/test/id42",
            "https://username@itunes.apple.com/gb/movie/id42",
        ] {
            data["results"][0]["trackViewUrl"] = json!(bad);
            assert!(movie_prices(&data, 42, &gb).is_empty());
        }
        data["results"][0]["trackViewUrl"] = json!("https://itunes.apple.com/gb/movie/test/id42");
        data["results"][0]["trackPrice"] = json!(-1);
        data["results"][0]["trackRentalPrice"] = Value::Null;
        assert!(movie_prices(&data, 42, &gb).is_empty());
    }

    #[test]
    fn tracks_cannot_use_album_or_artist_links() {
        let body = json!({"results":{"bindings":[claim("P2207","4jCfaVz7SkHjUGTAdIzOZK"),
            claim("P10110","42"),claim("P2281","123"),claim("P1902","not-an-id")]}});
        let track = links(&body, 83495, "Songs", None);
        assert_eq!(
            track[0].url,
            "https://open.spotify.com/track/4jCfaVz7SkHjUGTAdIzOZK"
        );
        assert_eq!(track[1].url, "https://music.apple.com/song/42");
        assert!(links(&body, 83495, "Artists", None).is_empty());
    }

    #[test]
    fn purchase_amount_requires_an_exact_track_and_storefront() {
        let row = json!({"resultCount":1,"results":[{"kind":"song","wrapperType":"track",
            "trackId":981,"trackViewUrl":"https://music.apple.com/gb/album/47?i=981&uo=4",
            "trackPrice":0.99,"currency":"GBP"}]});
        let region = CountryCode::parse("GB").unwrap();
        let offer = music_price(&row, 981, MediaKind::Recording, &region).unwrap();
        assert_eq!(offer.action, "Buy GBP 0.99");
        assert_eq!(offer.url, "https://music.apple.com/gb/song/981");
        assert!(music_price(&row, 47, MediaKind::Recording, &region).is_none());
        assert!(music_price(&row, 981, MediaKind::Release, &region).is_none());
        assert!(music_price(&row, 981, MediaKind::Recording, &store(None)).is_none());
    }

    #[test]
    #[ignore = "contacts Wikidata and Apple for a public title"]
    fn live_storefront_lookup() {
        let us = store(None);
        let job = start(83495, "Movies", Some(us.clone())).unwrap();
        let now = std::time::Instant::now();
        let (listings, _) = loop {
            if let Some(links) = job.poll() {
                break links.unwrap();
            }
            assert!(now.elapsed().as_secs() < 20);
            std::thread::sleep(std::time::Duration::from_millis(30));
        };
        assert!(
            listings
                .iter()
                .any(|l| l.url == "https://www.themoviedb.org/movie/603/watch?locale=US")
        );
        let id = listings
            .iter()
            .find_map(|l| match l.kind {
                Kind::Prices(n, MediaKind::Movie) => Some(n),
                _ => None,
            })
            .unwrap();
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let result = runtime
            .block_on(prices(id, MediaKind::Movie, Some(us.clone())))
            .unwrap();
        assert!(result.iter().any(|l| l.action.starts_with("Rent USD")));
        assert!(result.iter().any(|l| l.action.starts_with("Buy USD")));
        for (id, media) in [
            (1801539087, MediaKind::Release),
            (1801539088, MediaKind::Recording),
        ] {
            let results = runtime
                .block_on(prices(id, media, Some(us.clone())))
                .unwrap();
            assert!(results.iter().any(|l| l.action.starts_with("Buy USD")));
        }
    }
}

#[test]
fn only_typed_provider_ids_make_destination_urls() {
    let row = |p: &str, v: &str| {
        json!({
        "item":{"value":"http://www.wikidata.org/entity/Q2"},
        "property":{"value":format!("http://www.wikidata.org/prop/direct/{p}")},
        "id":{"type":"literal","value":v}})
    };
    let values = json!({"results":{"bindings":[row("P4947","42"), row("P7760","55"),row("P7761","88"),row("P1258","m/a-film"),row("P6466","00000000-0000-4000-8000-000000000001"),row("P8055","B008602KQI"),row("P6562","id?query=1"),row("P7334","7/redirect"),row("P7299","13"),row("P7299","14")]}});
    let (movies, id) = resolve(&values, 2, "Movies", None);
    assert_eq!(id, Some(CatalogId::TmdbMovie(42)));
    assert_eq!(
        movies.iter().map(|l| l.name.as_str()).collect::<Vec<_>>(),
        [
            "TMDB · JustWatch",
            "Rotten Tomatoes",
            "Tubi",
            "Hulu",
            "Prime Video"
        ]
    );
    assert!(movies.iter().all(|l| l.kind == Kind::Listing));
    let (tv, id) = resolve(&values, 2, "TV Shows", None);
    assert!(id.is_none());
    assert!(tv.iter().any(|l| l.url == "https://tubitv.com/series/88"));
    assert!(
        !tv.iter()
            .any(|l| l.name == "Hulu" || l.name == "Rotten Tomatoes")
    );
}

#[cfg(not(target_family = "wasm"))]
#[test]
#[ignore = "Reads two region-specific public watch pages"]
fn live_watch_pages() {
    for (id, market) in [
        (CatalogId::TmdbMovie(603), "US"),
        (CatalogId::TmdbSeries(1396), "GB"),
    ] {
        let job = instance::run(catalog::watch(id, CountryCode::parse(market).unwrap()));
        let start = std::time::Instant::now();
        let links = loop {
            if let Some(reply) = job.poll() {
                break reply.unwrap();
            }
            assert!(start.elapsed().as_secs() < 25);
            std::thread::sleep(std::time::Duration::from_millis(25));
        };
        eprintln!(
            "{} offers in {market}: {:?}",
            links.len(),
            links.iter().take(4).map(|l| l.label()).collect::<Vec<_>>()
        );
        assert!(links.iter().any(|l| l.kind == Kind::Offer));
    }
}
