//! Account-scoped canonical relationships. No title joins or copied playback authority.
use super::*;
use bluefin_contract::public_catalog::{
    CatalogId, CatalogMovieCollectionId, CatalogMovieCollectionPage,
    CatalogMovieCollectionReference, CatalogRecord,
};

fn identifier<'a>(value: &'a Value, field: &str) -> Result<&'a str> {
    let value = text(value, field)?;
    if value.len() > 128
        || !value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-')
    {
        return Err(err("Invalid relationship identifier"));
    }
    Ok(value)
}

fn item(api: &Api<'_>, id: &str) -> Result<Option<Value>> {
    match api.get(
        &["Users", text(api.v, "userId")?, "Items", id],
        vec![("Fields", premium::FIELDS.into())],
    ) {
        Ok(value) => {
            if !same_id(value["Id"].as_str().unwrap_or_default(), id) {
                return Err(err("The library returned a different item"));
            }
            Ok(Some(value))
        }
        // Only a documented absent item may trigger an ancestor fallback.
        Err(error) if error == "Server returned HTTP 404" => Ok(None),
        Err(error) => Err(error),
    }
}

fn same_id(left: &str, right: &str) -> bool {
    left == right
        || match (uuid::Uuid::parse_str(left), uuid::Uuid::parse_str(right)) {
            (Ok(left), Ok(right)) => left == right,
            _ => false,
        }
}

fn provider(value: &Value, namespace: &str) -> Option<String> {
    catalog_library::provider_ids(&value["ProviderIds"])[namespace]
        .as_str()
        .map(str::to_owned)
}

fn paged(value: Value, expected: &str, start: u64, limit: u64) -> Result<Value> {
    let rows = value["Items"]
        .as_array()
        .ok_or_else(|| err("Invalid relationship page"))?;
    let total = value["TotalRecordCount"]
        .as_u64()
        .filter(|total| *total <= 1_000_000)
        .ok_or_else(|| err("Invalid relationship count"))?;
    if limit == 0
        || rows.len() as u64 > limit
        || rows
            .iter()
            .any(|row| row["Type"].as_str() != Some(expected))
        || (rows.is_empty() && start < total)
        || (!rows.is_empty() && start.saturating_add(rows.len() as u64) > total)
    {
        return Err(err("Invalid relationship page"));
    }
    Ok(
        json!({"Items":rows.iter().map(premium::project).collect::<Vec<_>>(),"TotalRecordCount":total}),
    )
}

fn paging(value: &Value) -> Result<(u64, u64)> {
    let start = count(value, "startIndex", 0, 1_000_000)?;
    let limit = count(value, "limit", 60, 200)?;
    if limit == 0 {
        return Err(err("Invalid relationship page size"));
    }
    Ok((start, limit))
}

pub(super) fn call(api: &Api<'_>, operation: &str) -> Result<Value> {
    let value = api.v;
    let user = text(value, "userId")?;
    match operation {
        "seriesRelationship" => {
            let id = identifier(value, "itemId")?;
            let Some(current) = item(api, id)? else {
                return Ok(json!({"Series":null}));
            };
            if current["Type"] == "Series" {
                return Ok(json!({"Series":premium::project(&current)}));
            }
            if !matches!(current["Type"].as_str(), Some("Episode" | "Season")) {
                return Ok(json!({"Series":null}));
            }
            let ancestors = api.get(&["Items", id, "Ancestors"], vec![("UserId", user.into())])?;
            let ancestors = ancestors
                .as_array()
                .filter(|rows| rows.len() <= 128)
                .ok_or_else(|| err("Invalid series ancestry"))?;
            // The authoritative ancestor wins if a saved SeriesId has gone stale.
            let canonical = ancestors
                .iter()
                .find(|row| row["Type"] == "Series")
                .and_then(|row| row["Id"].as_str())
                .or_else(|| current["SeriesId"].as_str().filter(|id| !id.is_empty()));
            let series = match canonical {
                Some(id) => item(api, id)?.filter(|row| row["Type"] == "Series"),
                None => None,
            };
            Ok(json!({"Series":series.as_ref().map(premium::project)}))
        }
        "seriesSeasons" => {
            let id = identifier(value, "seriesId")?;
            let (start, limit) = paging(value)?;
            // The canonical seasons endpoint returns the complete ordered list.
            // Slice only after receiving it; it does not implement server paging.
            let response = api.get(
                &["Shows", id, "Seasons"],
                vec![("UserId", user.into()), ("Fields", premium::FIELDS.into())],
            )?;
            let rows = response["Items"]
                .as_array()
                .filter(|rows| rows.len() <= 4096)
                .ok_or_else(|| err("Invalid series seasons"))?;
            if response["TotalRecordCount"].as_u64() != Some(rows.len() as u64) {
                return Err(err("The library did not return every season"));
            }
            paged(
                json!({"Items":rows.iter().skip(start as usize).take(limit as usize).collect::<Vec<_>>(),
                "TotalRecordCount":rows.len()}),
                "Season",
                start,
                limit,
            )
        }
        "seriesEpisodes" | "itemCollections" => {
            let (start, limit) = paging(value)?;
            let mut query = vec![
                ("UserId", user.into()),
                ("Fields", premium::FIELDS.into()),
                ("StartIndex", start.to_string()),
                ("Limit", limit.to_string()),
            ];
            let (path, expected) = if operation == "seriesEpisodes" {
                // A single series-wide window crosses season boundaries and
                // stays bounded even for long-running shows.
                if value["playerPage"] == true {
                    query[1].1 = "Overview,PrimaryImageAspectRatio".into();
                    if value.get("adjacentTo").is_some() {
                        if start != 0
                            || limit != 3
                            || !value["seasonId"].is_null()
                            || !value["startItemId"].is_null()
                        {
                            return Err(err("Invalid adjacent episode window"));
                        }
                        query.push(("AdjacentTo", identifier(value, "adjacentTo")?.into()));
                    } else if value.get("startItemId").is_some() {
                        query.push(("StartItemId", identifier(value, "startItemId")?.into()));
                    }
                }
                if value.get("seasonId").is_some_and(|id| !id.is_null()) {
                    query.push(("SeasonId", identifier(value, "seasonId")?.into()));
                }
                (
                    vec!["Shows", identifier(value, "seriesId")?, "Episodes"],
                    "Episode",
                )
            } else {
                (
                    vec!["Items", identifier(value, "itemId")?, "Collections"],
                    "BoxSet",
                )
            };
            paged(api.get(&path, query)?, expected, start, limit)
        }
        "collectionMovies" | "movieFranchiseLibrary" => {
            let (start, limit) = paging(value)?;
            let mut query = vec![
                ("Fields", premium::FIELDS.into()),
                ("StartIndex", start.to_string()),
                ("Limit", limit.to_string()),
                ("IncludeItemTypes", "Movie".into()),
                ("Recursive", "true".into()),
                ("CollapseBoxSetItems", "false".into()),
                ("SortBy", "PremiereDate,SortName".into()),
                ("SortOrder", "Ascending".into()),
            ];
            let franchise = if operation == "movieFranchiseLibrary" {
                let id = collection_id(value)?;
                query.push(("AnyProviderIdEquals", format!("TmdbCollection.{id}")));
                Some(id.to_string())
            } else {
                query.push(("ParentId", identifier(value, "collectionId")?.into()));
                None
            };
            let excluded = value
                .get("excludeItemId")
                .filter(|id| !id.is_null())
                .map(|_| identifier(value, "excludeItemId"))
                .transpose()?;
            if let Some(id) = excluded {
                query.push(("ExcludeItemIds", id.into()));
            }
            let response = api.get(&["Users", user, "Items"], query)?;
            if let Some(rows) = response["Items"].as_array() {
                if rows.iter().any(|row| {
                    excluded.is_some_and(|id| same_id(row["Id"].as_str().unwrap_or_default(), id))
                        || franchise
                            .as_ref()
                            .is_some_and(|id| provider(row, "TmdbCollection").as_ref() != Some(id))
                }) {
                    return Err(err(
                        "The library did not apply the exact relationship filter",
                    ));
                }
            }
            paged(response, "Movie", start, limit)
        }
        "movieFranchise" => {
            let Some(movie) = item(api, identifier(value, "itemId")?)? else {
                return Ok(json!({"Collection":null}));
            };
            if movie["Type"] != "Movie" {
                return Ok(json!({"Collection":null}));
            }
            if let Some(id) =
                provider(&movie, "TmdbCollection").and_then(|id| id.parse::<u64>().ok())
            {
                return Ok(json!({"Collection":CatalogMovieCollectionReference {
                    id: CatalogMovieCollectionId::TmdbCollection(id), title: "Film series".into()
                }}));
            }
            let Some(id) = provider(&movie, "Tmdb").and_then(|id| id.parse::<u64>().ok()) else {
                return Ok(json!({"Collection":null}));
            };
            let record: CatalogRecord = serde_json::from_value(api.get(
                &["Bluefin", "Catalog", "Details", "movie", &id.to_string()],
                vec![],
            )?)
            .map_err(|_| err("Invalid film-series metadata"))?;
            if record.id != CatalogId::TmdbMovie(id) {
                return Err(err("The catalog returned a different movie"));
            }
            if let Some(reference) = &record.movie_collection {
                validate_reference(reference)?;
            }
            Ok(json!({"Collection":record.movie_collection}))
        }
        "movieFranchiseCatalog" => {
            let id = collection_id(value)?;
            let (start, limit) = paging(value)?;
            let page: CatalogMovieCollectionPage = serde_json::from_value(api.get(
                &["Bluefin", "Catalog", "MovieCollections", &id.to_string()],
                vec![
                    ("startIndex", start.to_string()),
                    ("limit", limit.to_string()),
                ],
            )?)
            .map_err(|_| err("Invalid film-series page"))?;
            validate_reference(&page.collection)?;
            let end = start.saturating_add(page.results.len() as u64);
            if page.collection.id != CatalogMovieCollectionId::TmdbCollection(id)
                || page.total_results > 4096
                || page.results.len() as u64 > limit
                || (page.results.is_empty() && start < u64::from(page.total_results))
                || (!page.results.is_empty() && end > u64::from(page.total_results))
                || page.next_start_index.map(u64::from)
                    != (end < u64::from(page.total_results)).then_some(end)
                || page.results.iter().any(|movie| {
                    !matches!(movie.id, CatalogId::TmdbMovie(1..))
                        || movie.title.is_empty()
                        || movie.title.chars().count() > 256
                        || movie
                            .movie_collection
                            .as_ref()
                            .is_some_and(|reference| reference.id != page.collection.id)
                })
            {
                return Err(err("The catalog returned a different film series"));
            }
            serde_json::to_value(page).map_err(|_| err("Invalid film-series page"))
        }
        _ => Err(err("Unknown media relationship operation")),
    }
}

fn collection_id(value: &Value) -> Result<u64> {
    let raw = text(value, "collectionId")?;
    bluefin_contract::library_identity::normalize_provider_id("TmdbCollection", raw)
        .and_then(|(_, id)| id.parse::<u64>().ok())
        .ok_or_else(|| err("Invalid film-series identifier"))
}

fn validate_reference(reference: &CatalogMovieCollectionReference) -> Result<()> {
    let CatalogMovieCollectionId::TmdbCollection(id) = reference.id;
    if id == 0
        || id >= 1_000_000_000_000_000
        || reference.title.trim().is_empty()
        || reference.title.chars().count() > 256
        || reference.title.chars().any(char::is_control)
    {
        return Err(err("Invalid film-series relationship"));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture(replies: Vec<(u16, Value)>) -> (String, std::thread::JoinHandle<Vec<String>>) {
        use std::{
            io::{Read, Write},
            net::TcpListener,
            time::Instant,
        };
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        listener.set_nonblocking(true).unwrap();
        let origin = format!("http://{}", listener.local_addr().unwrap());
        let worker = std::thread::spawn(move || {
            let mut requests = Vec::new();
            for (status, response) in replies {
                let deadline = Instant::now() + Duration::from_secs(5);
                let mut stream = loop {
                    match listener.accept() {
                        Ok((stream, _)) => break stream,
                        Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                            assert!(
                                Instant::now() < deadline,
                                "Relationship request did not arrive"
                            );
                            std::thread::sleep(Duration::from_millis(5));
                        }
                        Err(error) => panic!("Relationship fixture failed: {error}"),
                    }
                };
                stream
                    .set_read_timeout(Some(Duration::from_secs(2)))
                    .unwrap();
                let mut request = Vec::new();
                let mut chunk = [0; 2048];
                while !request.windows(4).any(|bytes| bytes == b"\r\n\r\n") {
                    let count = stream.read(&mut chunk).unwrap();
                    assert!(count > 0 && request.len() + count <= 16_384);
                    request.extend_from_slice(&chunk[..count]);
                }
                let bytes = serde_json::to_vec(&response).unwrap();
                write!(stream, "HTTP/1.1 {status} Result\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", bytes.len()).unwrap();
                stream.write_all(&bytes).unwrap();
                requests.push(String::from_utf8(request).unwrap());
            }
            requests
        });
        (origin, worker)
    }

    #[test]
    fn player_episode_window_is_bounded_and_crosses_seasons() {
        let (server, requests) = fixture(vec![(
            200,
            json!({"Items":[
            {"Id":"prior","Type":"Episode","SeriesId":"series","SeasonId":"one","IndexNumber":215},
            {"Id":"current","Type":"Episode","SeriesId":"series","SeasonId":"two","IndexNumber":1},
            {"Id":"next","Type":"Episode","SeriesId":"series","SeasonId":"two","IndexNumber":2}
        ],"TotalRecordCount":3}),
        )]);
        let mut input = json!({"server":server,"allowLocalHttp":true,"token":"fixture-token","userId":"viewer",
            "seriesId":"series","playerPage":true,"limit":3,"adjacentTo":"current"});
        let result = call(&Api::new(&input).unwrap(), "seriesEpisodes").unwrap();
        assert_eq!(result["Items"][0]["Id"], "prior");
        assert_eq!(result["Items"][1]["SeriesId"], "series");
        assert_eq!(result["Items"][2]["Id"], "next");
        let requests = requests.join().unwrap();
        let request = requests[0].lines().next().unwrap();
        assert!(request.starts_with("GET /Shows/series/Episodes?"));
        assert!(request.contains("AdjacentTo=current") && request.contains("Limit=3"));
        assert!(!request.contains("SeasonId=") && !request.contains("StartItemId="));
        input["seasonId"] = json!("two");
        assert_eq!(
            call(&Api::new(&input).unwrap(), "seriesEpisodes").unwrap_err(),
            "Invalid adjacent episode window"
        );
    }

    #[test]
    fn media_relationship_uses_authoritative_ancestor_when_series_id_is_stale() {
        let (server, requests) = fixture(vec![
            (
                200,
                json!({"Id":"episode","Type":"Episode","SeriesId":"stale","ParentId":"season"}),
            ),
            (
                200,
                json!([{"Id":"season","Type":"Season"},{"Id":"canonical","Type":"Series"}]),
            ),
            (
                200,
                json!({"Id":"canonical","Type":"Series","Name":"Full series"}),
            ),
        ]);
        let input = json!({"server":server,"allowLocalHttp":true,"token":"fixture-token","userId":"viewer","itemId":"episode"});
        let result = call(&Api::new(&input).unwrap(), "seriesRelationship").unwrap();
        assert_eq!(result["Series"]["Id"], "canonical");
        let requests = requests.join().unwrap();
        assert!(requests[1].starts_with("GET /Items/episode/Ancestors?"));
        assert!(requests[2].starts_with("GET /Users/viewer/Items/canonical?"));
        assert!(requests.iter().all(|request| !request.contains("/stale")));
        assert!(requests.iter().all(|request| request
            .to_ascii_lowercase()
            .contains("authorization: mediabrowser ")));
    }

    #[test]
    fn media_relationship_orphan_has_no_made_up_series_and_auth_failure_is_not_fallback() {
        let (server, requests) = fixture(vec![
            (
                200,
                json!({"Id":"orphan","Type":"Episode","Name":"Same title as a show","ParentId":"season"}),
            ),
            (200, json!([{"Id":"folder","Type":"Folder"}])),
        ]);
        let input = json!({"server":server,"allowLocalHttp":true,"token":"fixture-token","userId":"viewer","itemId":"orphan"});
        assert!(
            call(&Api::new(&input).unwrap(), "seriesRelationship").unwrap()["Series"].is_null()
        );
        assert_eq!(requests.join().unwrap().len(), 2);
        let (server, requests) = fixture(vec![(403, json!({}))]);
        let input = json!({"server":server,"allowLocalHttp":true,"token":"fixture-token","userId":"viewer","itemId":"orphan"});
        assert_eq!(
            call(&Api::new(&input).unwrap(), "seriesRelationship").unwrap_err(),
            "Server returned HTTP 403"
        );
        assert_eq!(requests.join().unwrap().len(), 1);
    }

    #[test]
    fn media_relationship_seasons_beyond_first_page_retain_server_order_and_specials() {
        let rows: Vec<Value> = (0..=120)
            .map(|index| {
                json!({
                    "Id":format!("season-{index}"),"Type":"Season","IndexNumber":index
                })
            })
            .collect();
        let (server, requests) = fixture(vec![(200, json!({"Items":rows,"TotalRecordCount":121}))]);
        let input = json!({"server":server,"allowLocalHttp":true,"token":"fixture-token","userId":"viewer",
            "seriesId":"series","startIndex":60,"limit":60});
        let result = call(&Api::new(&input).unwrap(), "seriesSeasons").unwrap();
        assert_eq!(result["Items"][0]["Id"], "season-60");
        assert_eq!(result["Items"][59]["Id"], "season-119");
        assert_eq!(result["TotalRecordCount"], 121);
        let requests = requests.join().unwrap();
        assert!(requests[0].starts_with("GET /Shows/series/Seasons?"));
        assert!(!requests[0].contains("StartIndex="));
    }

    #[test]
    fn media_relationship_franchise_filter_never_accepts_same_title_unrelated_films() {
        let (server, requests) = fixture(vec![(
            200,
            json!({"Items":[
            {"Id":"unrelated","Type":"Movie","Name":"Same title","ProviderIds":{"TmdbCollection":"8"}}
        ],"TotalRecordCount":1}),
        )]);
        let input = json!({"server":server,"allowLocalHttp":true,"token":"fixture-token","userId":"viewer",
            "collectionId":"7","excludeItemId":"current"});
        assert_eq!(
            call(&Api::new(&input).unwrap(), "movieFranchiseLibrary").unwrap_err(),
            "The library did not apply the exact relationship filter"
        );
        let requests = requests.join().unwrap();
        assert!(requests[0].contains("AnyProviderIdEquals=TmdbCollection.7"));
        assert!(requests[0].contains("ExcludeItemIds=current"));
    }

    #[test]
    fn media_relationship_projection_keeps_series_and_collection_identity_without_private_paths() {
        let projected = premium::project(&json!({
            "Id":"episode","Type":"Episode","SeriesId":"series","SeriesName":"A show",
            "SeasonId":"season","ParentId":"season","Path":"/private/library/file",
            "ProviderIds":{"TmdbCollection":"7","privateUrl":"https://private/?token=secret"}
        }));
        assert_eq!(projected["SeriesName"], "A show");
        assert_eq!(projected["SeasonId"], "season");
        assert_eq!(projected["ProviderIds"]["TmdbCollection"], "7");
        assert!(!projected.to_string().contains("private"));
        assert!(!projected.to_string().contains("secret"));
    }

    #[test]
    fn media_relationship_pages_preserve_server_order_and_reject_wrong_types_or_truncation() {
        let page = paged(
            json!({"Items":[
            {"Id":"special","Type":"Episode","ParentIndexNumber":0,"IndexNumber":1},
            {"Id":"regular","Type":"Episode","ParentIndexNumber":1,"IndexNumber":1}
        ],"TotalRecordCount":62}),
            "Episode",
            60,
            60,
        )
        .unwrap();
        assert_eq!(page["Items"][0]["Id"], "special");
        assert_eq!(page["TotalRecordCount"], 62);
        assert!(paged(
            json!({"Items":[{"Id":"film","Type":"Movie"}],"TotalRecordCount":1}),
            "Episode",
            0,
            60
        )
        .is_err());
        assert!(paged(
            json!({"Items":[{"Id":"episode","Type":"Episode"}],"TotalRecordCount":0}),
            "Episode",
            0,
            60
        )
        .is_err());
        assert!(collection_id(&json!({"collectionId":"movie/7"})).is_err());
        assert!(collection_id(&json!({"collectionId":"007"})).is_err());
    }
}
