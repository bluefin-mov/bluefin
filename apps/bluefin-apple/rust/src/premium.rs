use super::*;
pub(super) const FIELDS: &str = "PrimaryImageAspectRatio,Overview,Genres,DateCreated,ProviderIds,MediaStreams,Chapters,MediaSources,AlbumNormalizationGain";
fn optional(
    v: &Value,
    q: &mut Vec<(&'static str, String)>,
    names: &[(&str, &'static str)],
) -> Result<()> {
    for (input, output) in names {
        if v.get(input).is_some_and(|x| !x.is_null()) {
            q.push((output, text(v, input)?.into()));
        }
    }
    Ok(())
}
fn boolean(
    v: &Value,
    q: &mut Vec<(&'static str, String)>,
    input: &str,
    output: &'static str,
) -> Result<()> {
    if let Some(x) = v.get(input).filter(|x| !x.is_null()) {
        q.push((
            output,
            x.as_bool()
                .ok_or_else(|| err("Invalid boolean filter"))?
                .to_string(),
        ));
    }
    Ok(())
}
pub(super) fn ids(v: &Value, key: &str, empty: bool) -> Result<Vec<String>> {
    let a = v[key].as_array().ok_or_else(|| format!("Invalid {key}"))?;
    if a.len() > 200 || (!empty && a.is_empty()) {
        return Err(err("Invalid identifier count"));
    }
    a.iter()
        .map(|x| {
            let s = x.as_str().ok_or_else(|| err("Invalid identifier"))?;
            if s.is_empty()
                || s.len() > 128
                || !s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
            {
                return Err(err("Invalid identifier"));
            }
            Ok(s.into())
        })
        .collect()
}
// Explicit metadata projection excludes server paths, stream URLs and secret query strings.
pub(super) fn project(v: &Value) -> Value {
    let mut out = json!({});
    for k in [
        "Id",
        "Name",
        "Type",
        "MediaType",
        "Overview",
        "RunTimeTicks",
        "IndexNumber",
        "ParentIndexNumber",
        "ParentId",
        "SeriesId",
        "SeriesName",
        "SeasonId",
        "IsFolder",
        "CollectionType",
        "Number",
        "EpisodeTitle",
        "NormalizationGain",
        "AlbumNormalizationGain",
        "Album",
        "AlbumId",
        "Artists",
        "ArtistItems",
        "AlbumArtists",
        "AlbumArtist",
        "ArtistCount",
        "AlbumCount",
        "SongCount",
        "ChildCount",
        "RecursiveItemCount",
        "ProductionYear",
        "PremiereDate",
        "DateCreated",
        "Status",
        "Genres",
        "ImageTags",
        "BackdropImageTags",
        "ParentBackdropItemId",
        "ParentBackdropImageTags",
        "ParentPrimaryImageItemId",
        "ParentPrimaryImageTag",
        "SeriesPrimaryImageTag",
        "AlbumPrimaryImageTag",
        "ParentThumbItemId",
        "ParentThumbImageTag",
        "PrimaryImageAspectRatio",
        "UserData",
        "PlaylistItemId",
        "HasLyrics",
        "ChannelId",
        "ChannelName",
        "ChannelNumber",
        "StartDate",
        "TimerId",
        "EndDate",
        "IsLive",
        "IsNews",
        "IsSports",
        "IsSeries",
        "IsMovie",
    ] {
        if let Some(x) = v.get(k) {
            out[k] = x.clone();
        }
    }
    if v.get("ProviderIds").is_some() {
        out["ProviderIds"] = catalog_library::provider_ids(&v["ProviderIds"]);
    }
    for (key, fields) in [
        (
            "People",
            &["Id", "Name", "Role", "Type", "PrimaryImageTag"][..],
        ),
        ("Chapters", &["Name", "StartPositionTicks", "ImageTag"][..]),
        (
            "MediaStreams",
            &[
                "Type",
                "Index",
                "Codec",
                "Language",
                "DisplayTitle",
                "Title",
                "Channels",
                "SampleRate",
                "BitDepth",
                "BitRate",
                "Profile",
                "VideoRange",
                "VideoRangeType",
                "Width",
                "Height",
                "DvProfile",
                "DvBlSignalCompatibilityId",
                "IsDefault",
                "IsForced",
                "IsExternal",
            ][..],
        ),
    ] {
        if let Some(a) = v[key].as_array() {
            out[key] = Value::Array(
                a.iter()
                    .take(256)
                    .map(|s| {
                        let mut x = json!({});
                        for k in fields {
                            if let Some(v) = s.get(k) {
                                x[*k] = v.clone();
                            }
                        }
                        x
                    })
                    .collect(),
            );
        }
    }
    if let Some(links) = v["ExternalUrls"].as_array() {
        out["ExternalUrls"] = Value::Array(
            links
                .iter()
                .filter_map(|link| {
                    let raw = link["Url"].as_str()?;
                    if raw.len() > 2048 {
                        return None;
                    }
                    let url = Url::parse(raw).ok()?;
                    if url.scheme() != "https"
                        || !url.username().is_empty()
                        || url.password().is_some()
                        || url.port().is_some()
                        || url.fragment().is_some()
                    {
                        return None;
                    }
                    let host = url.host_str()?;
                    let p: Vec<_> = url.path_segments()?.collect();
                    let valid = match host {
                        "music.apple.com" => {
                            p.len() == 4
                                && p[0].len() == 2
                                && ["album", "song", "artist", "playlist"].contains(&p[1])
                                && !p[3].is_empty()
                                && p[3]
                                    .bytes()
                                    .all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'-')
                                && url.query_pairs().all(|(key, value)| {
                                    key == "i"
                                        && !value.is_empty()
                                        && value.bytes().all(|b| b.is_ascii_digit())
                                })
                        }
                        "open.spotify.com" => {
                            url.query().is_none()
                                && p.len() == 2
                                && ["track", "album", "artist", "playlist", "episode", "show"]
                                    .contains(&p[0])
                                && p[1].len() == 22
                                && p[1].bytes().all(|b| b.is_ascii_alphanumeric())
                        }
                        "tv.apple.com" => {
                            url.query().is_none()
                                && p.len() == 4
                                && p[0].len() == 2
                                && ["movie", "show", "episode", "season"].contains(&p[1])
                                && p[3].starts_with("umc.")
                                && p[3].bytes().all(|b| b.is_ascii_alphanumeric() || b == b'.')
                        }
                        _ => false,
                    };
                    valid.then(|| json!({"Url":raw}))
                })
                .take(8)
                .collect(),
        );
    }
    if v["CurrentProgram"].is_object() {
        let mut p = v["CurrentProgram"].clone();
        p.as_object_mut().unwrap().remove("CurrentProgram");
        out["CurrentProgram"] = project(&p);
    }
    out
}
fn page(v: Value) -> Result<Value> {
    let a = v["Items"]
        .as_array()
        .ok_or_else(|| err("Invalid items response"))?;
    let total = v["TotalRecordCount"]
        .as_u64()
        .ok_or_else(|| err("Invalid item count"))?;
    if a.len() > 200 {
        return Err(err("Server page exceeds limit"));
    }
    Ok(json!({"Items":a.iter().map(project).collect::<Vec<_>>(),"TotalRecordCount":total}))
}
fn can_manage_dvr(api: &Api<'_>, user: &str) -> bool {
    api.get(&["Users", user], vec![]).is_ok_and(|account| {
        account["Id"].as_str().is_some_and(|id| {
            id.replace('-', "")
                .eq_ignore_ascii_case(&user.replace('-', ""))
        }) && account["Policy"]["EnableLiveTvManagement"] == true
    })
}

pub(super) fn call(api: &Api<'_>, op: &str) -> Result<Value> {
    let v = api.v;
    let user = text(v, "userId")?;
    let mut q = vec![("userId", user.into())];
    match op {
        "dvrRecordings" => {
            q.push((
                "startIndex",
                count(v, "startIndex", 0, 1_000_000)?.to_string(),
            ));
            q.push(("limit", "80".into()));
            q.push(("fields", "DateCreated,ChannelInfo".into()));
            q.push(("enableUserData", "true".into()));
            let mut result = page(api.get(&["LiveTv", "Recordings"], q)?)?;
            result["canManage"] = json!(can_manage_dvr(api, user));
            Ok(result)
        }
        "dvrTimers" => {
            let timers = api.get(&["LiveTv", "Timers"], vec![])?;
            let rows = timers["Items"]
                .as_array()
                .ok_or_else(|| err("Invalid schedule"))?;
            Ok(json!({"Items":rows.iter().map(project).collect::<Vec<_>>()}))
        }
        "deleteRecording" | "cancelRecording" => {
            let id = text(v, "itemId")?;
            let key = uuid::Uuid::parse_str(id).map_err(|_| err("Invalid DVR selection"))?;
            if key.is_nil() || !can_manage_dvr(api, user) {
                return Err(err("Recording management unavailable"));
            }
            let resource = if op == "deleteRecording" {
                "Recordings"
            } else {
                "Timers"
            };
            api.request(
                Method::DELETE,
                &["LiveTv", resource, &key.simple().to_string()],
                vec![],
                None,
                true,
            )?;
            Ok(json!({"removed":true}))
        }
        "recordProgram" => {
            let id = text(v, "programId")?;
            let channel = text(v, "channelId")?;
            let canonical = |s: &str| s.replace('-', "").to_ascii_lowercase();
            // Use the connected DVR's schedule and padding. A stale or missing
            // programme must never create a blank or arbitrary manual timer.
            let mut timer = api.get(
                &["LiveTv", "Timers", "Defaults"],
                vec![("programId", id.into())],
            )?;
            if timer["ProgramId"].as_str().map(canonical) != Some(canonical(id))
                || timer["ChannelId"].as_str().map(canonical) != Some(canonical(channel))
                || !timer["StartDate"].is_string()
                || !timer["EndDate"].is_string()
                || timer["StartDate"] == timer["EndDate"]
            {
                return Err(err(
                    "The schedule changed. Refresh the guide before recording.",
                ));
            }
            let object = timer
                .as_object_mut()
                .ok_or_else(|| err("Invalid DVR response"))?;
            object.remove("Id");
            object.remove("SeriesTimerId");
            object.insert("Type".into(), json!("Timer"));
            api.post(&["LiveTv", "Timers"], timer)?;
            Ok(json!({"scheduled": true}))
        }
        "musicItems" | "liveChannels" | "livePrograms" => {
            q.extend([
                (
                    "startIndex",
                    count(v, "startIndex", 0, 1000000)?.to_string(),
                ),
                ("limit", count(v, "limit", 50, 200)?.to_string()),
                (
                    "fields",
                    if op == "livePrograms" && v["isSports"] == true {
                        "ChannelInfo,Overview,Genres".into()
                    } else {
                        FIELDS.into()
                    },
                ),
                ("enableUserData", "true".into()),
            ]);
            boolean(v, &mut q, "isFavorite", "isFavorite")?;
            let result = if op == "musicItems" {
                let kind = v["kind"].as_str().unwrap_or("songs");
                if kind == "playlistItems" {
                    api.get(&["Playlists", text(v, "playlistId")?, "Items"], q)?
                } else {
                    let sort = v["sortBy"].as_str().unwrap_or("SortName");
                    if ![
                        "SortName",
                        "DateCreated",
                        "PremiereDate",
                        "ProductionYear",
                        "Album",
                        "AlbumArtist",
                        "Artist",
                        "IndexNumber",
                        "ParentIndexNumber",
                        "ParentIndexNumber,IndexNumber",
                        "Random",
                    ]
                    .contains(&sort)
                    {
                        return Err(err("Invalid music sort"));
                    }
                    let order = v["sortOrder"].as_str().unwrap_or("Ascending");
                    if !["Ascending", "Descending"].contains(&order) {
                        return Err(err("Invalid sort order"));
                    }
                    q.extend([
                        ("sortBy", sort.into()),
                        ("sortOrder", order.into()),
                        ("recursive", "true".into()),
                    ]);
                    optional(
                        v,
                        &mut q,
                        &[
                            ("searchTerm", "searchTerm"),
                            ("nameStartsWithOrGreater", "nameStartsWithOrGreater"),
                            ("parentId", "parentId"),
                            ("artistId", "artistIds"),
                            ("albumArtistId", "albumArtistIds"),
                            ("genres", "genres"),
                            ("years", "years"),
                        ],
                    )?;
                    if v["albumId"].is_string() {
                        q.retain(|(k, _)| *k != "parentId");
                        q.push(("parentId", text(v, "albumId")?.into()));
                    }
                    match kind {
                        "artists" => api.get(&["Artists"], q)?,
                        "albumArtists" => api.get(&["Artists", "AlbumArtists"], q)?,
                        "songs" | "albums" | "playlists" => {
                            q.push((
                                "includeItemTypes",
                                match kind {
                                    "albums" => "MusicAlbum",
                                    "playlists" => "Playlist",
                                    _ => "Audio",
                                }
                                .into(),
                            ));
                            match api.get(&["Users", user, "Items"], q.clone()) {
                                Err(error)
                                    if matches!(
                                        error.as_str(),
                                        "Server returned HTTP 404"
                                            | "The server refused this request (HTTP 404)."
                                    ) =>
                                {
                                    // This authenticated alias carries the same viewer and typed filters.
                                    api.get(&["Items"], q)?
                                }
                                result => result?,
                            }
                        }
                        _ => return Err(err("Invalid music kind")),
                    }
                }
            } else if op == "liveChannels" {
                optional(v, &mut q, &[("searchTerm", "searchTerm")])?;
                q.push(("addCurrentProgram", "true".into()));
                if v.get("type").is_some() {
                    let t = text(v, "type")?;
                    if !["TV", "Radio"].contains(&t) {
                        return Err(err("Invalid channel type"));
                    }
                    q.push(("type", t.into()));
                }
                api.get(&["LiveTv", "Channels"], q)?
            } else {
                if v.get("channelIds").is_some_and(|value| !value.is_null()) {
                    q.push(("channelIds", ids(v, "channelIds", false)?.join(",")));
                }
                q.extend([
                    ("sortBy", "StartDate".into()),
                    ("sortOrder", "Ascending".into()),
                ]);
                optional(
                    v,
                    &mut q,
                    &[
                        ("searchTerm", "searchTerm"),
                        ("minStartDate", "minStartDate"),
                        ("maxStartDate", "maxStartDate"),
                        ("minEndDate", "minEndDate"),
                        ("maxEndDate", "maxEndDate"),
                    ],
                )?;
                boolean(v, &mut q, "isAiring", "isAiring")?;
                boolean(v, &mut q, "isSports", "isSports")?;
                api.get(&["LiveTv", "Programs"], q)?
            };
            let mut listings = page(result)?;
            if op == "livePrograms" && v["isSports"] == true {
                let allowed = can_manage_dvr(api, user);
                listings["canRecord"] = json!(allowed);
            }
            Ok(listings)
        }
        "lyrics" => {
            let r = api.get(&["Audio", text(v, "itemId")?, "Lyrics"], vec![])?;
            if !r["Metadata"].is_object() || !r["Lyrics"].is_array() {
                return Err(err("Invalid lyrics response"));
            }
            Ok(json!({"Metadata":r["Metadata"],"Lyrics":r["Lyrics"]}))
        }
        "createPlaylist" => {
            let items = if v.get("itemIds").is_some() {
                ids(v, "itemIds", true)?
            } else {
                vec![]
            };
            let r = api.post(
                &["Playlists"],
                json!({"Name":text(v,"name")?,"Ids":items,"MediaType":"Audio","IsPublic":false}),
            )?;
            Ok(json!({"Id":text(&r,"Id")?}))
        }
        "addPlaylistItems" | "removePlaylistItems" | "renamePlaylist" | "deletePlaylist" => {
            let id = text(v, "playlistId")?;
            match op {
                "addPlaylistItems" => {
                    q.clear();
                    q.push(("ids", ids(v, "itemIds", false)?.join(",")));
                    if v.get("position").is_some() {
                        q.push((
                            "position",
                            count(v, "position", 0, i32::MAX as u64)?.to_string(),
                        ));
                    }
                    api.request(Method::POST, &["Playlists", id, "Items"], q, None, true)?;
                }
                "removePlaylistItems" => {
                    api.request(
                        Method::DELETE,
                        &["Playlists", id, "Items"],
                        vec![("entryIds", ids(v, "entryIds", false)?.join(","))],
                        None,
                        true,
                    )?;
                }
                "renamePlaylist" => {
                    api.post(&["Playlists", id], json!({"Name":text(v,"name")?}))?;
                }
                _ => {
                    let item = api.get(&["Users", user, "Items", id], vec![])?;
                    if item["Type"] != "Playlist" {
                        return Err(err("Refusing to delete a non-playlist item"));
                    }
                    api.request(Method::DELETE, &["Items", id], vec![], None, true)?;
                }
            }
            Ok(json!({"updated":true}))
        }
        _ => Err(err("Unknown premium operation")),
    }
}

#[cfg(test)]
mod integration_regressions {
    use super::*;
    #[test]
    fn sports_guide_returns_dvr_rights_only_for_the_selected_viewer() {
        use std::{
            io::{Read, Write},
            net::TcpListener,
            thread,
        };
        for (account, allowed) in [("viewer", true), ("different", false)] {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let server = format!("http://{}", listener.local_addr().unwrap());
            let worker = thread::spawn(move || {
                let mut paths = Vec::new();
                for value in [
                    json!({"TotalRecordCount":1,"Items":[{"Id":"game","EpisodeTitle":"Red at Blue","ChannelName":"Sport","IsSports":true}]}),
                    json!({"Id":account,"Policy":{"EnableLiveTvManagement":true}}),
                ] {
                    let (mut conn, _) = listener.accept().unwrap();
                    let mut request = [0u8; 8192];
                    let n = conn.read(&mut request).unwrap();
                    paths.push(
                        String::from_utf8_lossy(&request[..n])
                            .lines()
                            .next()
                            .unwrap()
                            .to_owned(),
                    );
                    let body = value.to_string();
                    write!(
                        conn,
                        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                        body.len(),
                        body
                    )
                    .unwrap();
                }
                paths
            });
            let request = json!({"operation":"livePrograms","server":server,"allowLocalHttp":true,"token":"sample","userId":"viewer","isSports":true});
            let result = call(&Api::new(&request).unwrap(), "livePrograms").unwrap();
            assert_eq!(result["canRecord"], allowed);
            assert_eq!(result["Items"][0]["EpisodeTitle"], "Red at Blue");
            let paths = worker.join().unwrap();
            assert!(paths[0].contains("isSports=true") && paths[0].contains("userId=viewer"));
            assert!(paths[1].starts_with("GET /Users/viewer "));
        }
    }

    #[test]
    fn dvr_changes_require_matching_viewer_policy_and_distinct_timer_and_recording_routes() {
        use std::{
            io::{Read, Write},
            net::TcpListener,
            thread,
        };
        let id = uuid::Uuid::from_u128(42).simple().to_string();
        for (op, resource) in [
            ("deleteRecording", "Recordings"),
            ("cancelRecording", "Timers"),
        ] {
            for allowed in [false, true] {
                let listener = TcpListener::bind("127.0.0.1:0").unwrap();
                let server = format!("http://{}", listener.local_addr().unwrap());
                let worker = thread::spawn(move || {
                    let mut paths = vec![];
                    for _ in 0..if allowed { 2 } else { 1 } {
                        let (mut conn, _) = listener.accept().unwrap();
                        let mut request = [0u8; 8192];
                        let n = conn.read(&mut request).unwrap();
                        paths.push(
                            String::from_utf8_lossy(&request[..n])
                                .lines()
                                .next()
                                .unwrap()
                                .to_owned(),
                        );
                        let body =
                            json!({"Id":"viewer","Policy":{"EnableLiveTvManagement":allowed}})
                                .to_string();
                        write!(
                            conn,
                            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                            body.len(),
                            body
                        )
                        .unwrap();
                    }
                    paths
                });
                let request = json!({"operation":op,"server":server,"allowLocalHttp":true,"token":"sample","userId":"viewer","itemId":id});
                let result = call(&Api::new(&request).unwrap(), op);
                assert_eq!(result.is_ok(), allowed);
                let paths = worker.join().unwrap();
                assert!(paths[0].starts_with("GET /Users/viewer "));
                if allowed {
                    assert!(paths[1].starts_with(&format!("DELETE /LiveTv/{resource}/{id} ")));
                }
            }
        }
    }

    #[test]
    fn preserves_native_gain_and_exact_public_provider_links() {
        let value = project(&json!({
            "Id":"item", "Type":"Audio", "SeriesId":"series", "NormalizationGain":-4.5,
            "AlbumNormalizationGain":-2.0,
            "ExternalUrls":[
                {"Url":"https://music.apple.com/us/album/example/123?i=456"},
                {"Url":"https://private.example/media?token=secret"},
                {"Url":"https://open.spotify.com/track/0123456789ABCDEFGHIJKL?token=secret"}
            ]
        }));
        assert_eq!(value["NormalizationGain"], -4.5);
        assert_eq!(value["AlbumNormalizationGain"], -2.0);
        assert_eq!(value["SeriesId"], "series");
        assert_eq!(
            value["ExternalUrls"],
            json!([{"Url":"https://music.apple.com/us/album/example/123?i=456"}])
        );
        assert!(!value.to_string().contains("secret"));
    }
}
