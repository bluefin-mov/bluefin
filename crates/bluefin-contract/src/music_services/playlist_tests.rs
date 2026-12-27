use super::*;
use serde_json::{Value, json};
use uuid::Uuid;

fn parse(text: &str) -> Vec<ImportResult> {
    read_playlist_export(text, "Mix").unwrap()
}

#[test]
fn spotify_archive_and_web_api_preserve_lists_and_only_project_song_metadata() {
    let lists = parse(
        r#"{"playlists":[
        {"name":"Morning","owner":"omit","items":[
            {"track":{"trackName":"One","artistName":"A","trackUri":"omit"}},
            {"episode":{}},{"track":null},
            {"track":{"trackName":"One","artistName":"A","trackUri":"omit"}}]},
        {"name":"Evening","tracks":{"items":[{"track":{"name":"Two","artists":[{"name":"B"},{"name":"C"}],
             "external_ids":{"isrc":"gb-abc-12-34567"},"duration_ms":185514,"album":{"name":"Night"},
             "explicit":false,"uri":"omit","id":"omit"}}]}}
    ]}"#,
    );
    assert_eq!(lists.len(), 2);
    assert_eq!(lists[0].name, "Morning");
    assert_eq!(lists[0].skipped, 2);
    assert_eq!(lists[0].tracks.len(), 2);
    assert_eq!(lists[0].tracks[1].id, "import-3");
    let song = &lists[1].tracks[0];
    assert_eq!(song.artists, ["B", "C"]);
    assert_eq!(song.album.as_deref(), Some("Night"));
    assert_eq!(song.duration_ms, Some(185514));
    assert_eq!(song.explicit, Some(false));
    assert_eq!(song.isrc.as_deref(), Some("GBABC1234567"));
    for list in lists {
        let text = serde_json::to_string(&list).unwrap();
        assert!(!text.contains("omit"));
        assert_eq!(
            import_playlist(&ImportRequest {
                format: ImportFormat::Json,
                text
            })
            .unwrap(),
            list
        );
    }
}

#[test]
fn music_kit_tidal_deezer_qobuz_youtube_music_and_generic_json_shapes() {
    for input in [
        r#"{"data":[{"attributes":{"name":"List"},"relationships":{"tracks":{"data":[{"type":"songs","attributes":{"name":"A","artistName":"B","durationInMillis":185000,"contentRating":"clean"}}]}}}]}"#,
        r#"{"items":[{"item":{"title":"A","artists":[{"name":"B"}],"duration":185,"explicit":false}}]}"#,
        r#"{"tracks":{"data":[{"title":"A","artist":{"name":"B"},"duration":185,"explicit_lyrics":false}]}}"#,
        r#"{"tracks":{"items":[{"title":"A","performer":{"name":"B"},"duration":185}]}}"#,
        r#"{"tracks":[{"videoId":"omit","title":"A","artists":[{"name":"B"}],"duration":"3:05","isExplicit":false}]}"#,
        r#"[{"title":"A","artists":["B"],"durationMs":185000}]"#,
        r#"[{"track":"A","artist":"B","durationSeconds":185}]"#,
        r#"{"tracks":[{"title":"A","publisher_metadata":{"artist":"B"},"duration":185000}]}"#,
    ] {
        let lists = parse(input);
        let track = &lists[0].tracks[0];
        assert_eq!(track.title, "A");
        assert_eq!(track.artists, ["B"]);
        assert_eq!(track.duration_ms, Some(185000));
    }
}

#[test]
fn table_exports_retain_quoted_unicode_versions_repeats_and_source_order() {
    let lists = parse(
        "\u{feff}Playlist,Track Name,Artist Name(s),Album Name,Duration (ms),Explicit,ISRC,Address\r\n\
        X,\"Sun, \"\"Moon\"\"\",A;B,Night,123000,true,gb-abc-12-34567,omit\r\n\
        Y,Blue,Björk,,,,,omit\r\nX,missing,,,,,,omit\r\n\
        X,\"Sun, \"\"Moon\"\"\",A;B,Night,123000,true,gb-abc-12-34567,omit\r\n",
    );
    assert_eq!(lists.len(), 2);
    assert_eq!(lists[0].name, "X");
    assert_eq!(lists[0].tracks.len(), 2);
    assert_eq!(lists[0].skipped, 1);
    let song = &lists[0].tracks[1];
    assert_eq!(song.title, "Sun, \"Moon\"");
    assert_eq!(song.artists, ["A", "B"]);
    assert_eq!(song.album.as_deref(), Some("Night"));
    assert_eq!(song.duration_ms, Some(123000));
    assert_eq!(song.explicit, Some(true));
    assert_eq!(song.isrc.as_deref(), Some("GBABC1234567"));
    assert_eq!(lists[1].tracks[0].artists, ["Björk"]);
    assert!(!serde_json::to_string(&lists).unwrap().contains("omit"));
    assert_eq!(
        parse("Track,Artist\nBlue,Artist")[0].tracks[0].title,
        "Blue"
    );
    assert_eq!(
        parse("Track,Name,Artist\n1,Blue,Artist")[0].tracks[0].title,
        "Blue"
    );
    let lists = parse("Track title;Artist;Version;Time\n\"東京; 夜\";Artist;Live;3:42");
    assert_eq!(lists[0].tracks[0].version.as_deref(), Some("Live"));
    assert_eq!(lists[0].tracks[0].duration_ms, Some(222000));
    let lists = parse("\u{feff}Name\tArtist\tLocation\rBlue\tBjörk\tfile:///omit\r");
    assert_eq!(lists[0].tracks[0].title, "Blue");
}

#[test]
fn extended_m3u_pls_and_text_use_labels_only() {
    let lists = parse(
        "#EXTM3U\n#PLAYLIST:Morning\n#EXTINF:150,A - First\nfile:///omit\n#EXTINF:-1,B - Second\nhttps://invalid.example/omit\n/unlabeled\n#EXTINF:150,A - First\nomit\n",
    );
    assert_eq!(lists[0].name, "Morning");
    assert_eq!(lists[0].skipped, 1);
    assert_eq!(lists[0].tracks[0].duration_ms, Some(150000));
    assert_eq!(lists[0].tracks[1].duration_ms, None);
    assert_eq!(lists[0].tracks[2].title, "First");
    assert!(!serde_json::to_string(&lists).unwrap().contains("omit"));
    let pls = parse(
        "[playlist]\nTitle3=C - Last\nFile1=file:///omit\nTitle1=A - First\nLength1=100\nNumberOfEntries=3",
    );
    assert_eq!(pls[0].tracks[0].title, "First");
    assert_eq!(pls[0].tracks[1].title, "Last");
    assert_eq!(pls[0].skipped, 1);
    assert_eq!(parse("Artist - Hello\nOther - Bye")[0].tracks.len(), 2);
}

#[test]
fn missing_malformed_and_private_metadata_are_never_sent_to_matching() {
    for text in [
        "{",
        "Name,Artist\n\"unclosed,Art",
        "Name,Address\nOne,Two",
        "Name,Artist,Track Name\nA,B,C",
        "Video ID,Playlist Video Creation Timestamp\nid,now",
        "Title,Artist\n file:///omit,Artist",
        "Title,Artist\n  spotify:track:omit,A",
        "Artist,Title\nArtist, /omit",
        "Title,Artist,ISRC\nA,B,invalid",
        r#"{"playlists":[{"items":[{"track":{"name":"No artist"}}]}]}"#,
        r#"[{"title":"A","artist":"B","isrc":123}]"#,
        r#"[{"title":"A","artist":"B","isrc":"USAAA1200001","external_ids":{"isrc":"USAAA1200002"}}]"#,
        r#"[{"title":"A","artist":"B","version":true}]"#,
        "#EXTM3U\nhttps://invalid.example/omit",
        "[playlist]\nFile1=file:///omit",
        "[playlist]\nTitle1=A - B\nTitle1=A - C",
    ] {
        assert!(read_playlist_export(text, "Mix").is_err(), "{text}");
    }
}

#[test]
fn oversized_or_malformed_exports_never_return_partial_success() {
    for text in [
        "x".repeat(MAX_EXPORT_BYTES + 1),
        format!("Name,Artist\n{}", "X,Y\n".repeat(MAX_IMPORT_ITEMS + 1)),
        format!("Name,Artist,{}\nA,B", "ignored,".repeat(128)),
        format!(
            r#"{{"playlists":[{}]}}"#,
            vec![r#"{"tracks":[{"title":"A","artist":"B"}]}"#; MAX_EXPORT_LISTS + 1].join(",")
        ),
        format!("Title,Artist\nA,B\n{}", "A,\0B\n".repeat(10)),
        "Name,Artist\nA,B\n\"oops".to_owned(),
    ] {
        assert!(read_playlist_export(&text, "Mix").is_err());
    }
    assert!(
        import_playlist(&ImportRequest {
            format: ImportFormat::Json,
            text: r#"{"tracks":[{"title":"A","artists":["B"]}],"skipped":5000}"#.into()
        })
        .is_err()
    );
}

fn row(id: u128) -> Value {
    json!({"Type":"Audio","Name":"Song","Artists":["Björk","Guest"],"Id":Uuid::from_u128(id),
           "ProviderIds":{"ISRC":"GB-ABC-12-34567"},"Album":"Blue","RunTimeTicks":1800000000u64,"IsExplicit":true})
}

fn source() -> Track {
    serde_json::from_value(json!({"id":"import-1","title":"Song","artists":["Guest","Björk"],"album":"Blue","isrc":"gbabc1234567","durationMs":180000,"explicit":true})).unwrap()
}

#[test]
fn library_match_rejects_conflicts_even_with_a_matching_isrc() {
    let track = source();
    let original = row(1);
    let key = recording_key(&original).unwrap();
    assert_eq!(
        library_match(&track, &[original]),
        LibraryMatch::Matched(Uuid::from_u128(1))
    );
    for (field, value) in [
        ("Name", json!("Song (Live)")),
        ("Album", json!("Blue (Deluxe)")),
        ("Artists", json!(["Bjork", "Guest"])),
        ("Artists", json!(["Björk", "Guest", "Other"])),
        ("VersionName", json!("Reissue")),
        ("RunTimeTicks", json!(1820010000u64)),
        ("IsExplicit", json!(false)),
        ("Type", json!("MusicAlbum")),
        ("IsMissing", json!(true)),
        ("PlayAccess", json!("None")),
        ("CanPlay", json!(false)),
        ("IsPlaceHolder", json!(true)),
        ("ProviderIds", json!({"ISRC":"GBABC1234568"})),
        ("ProviderIds", json!({"isrc":"bad"})),
        (
            "ProviderIds",
            json!({"isrc":"gbabc1234567","ISRC":"gbabc1234568"}),
        ),
        ("ArtistItems", json!([{"Name":"Other"}])),
    ] {
        let mut candidate = row(2);
        candidate[field] = value;
        assert_ne!(recording_key(&candidate).as_ref(), Some(&key), "{field}");
        assert_eq!(
            library_match(&track, &[candidate]),
            LibraryMatch::Missing,
            "{field}"
        );
    }
}

#[test]
fn exact_recording_beats_metadata_without_guessing_ambiguous_matches() {
    let track = source();
    let mut metadata = row(2);
    metadata["ProviderIds"] = Value::Null;
    metadata["Artists"] = Value::Null;
    metadata["ArtistItems"] = json!([{"Name":"Guest"},{"Name":"Björk"}]);
    assert_eq!(
        library_match(&track, std::slice::from_ref(&metadata)),
        LibraryMatch::Matched(Uuid::from_u128(2))
    );
    for rows in [[metadata.clone(), row(1)], [row(1), metadata.clone()]] {
        assert_eq!(
            library_match(&track, &rows),
            LibraryMatch::Matched(Uuid::from_u128(1))
        );
    }
    assert_eq!(
        library_match(&track, &[metadata.clone(), row(1), row(2)]),
        LibraryMatch::Ambiguous
    );
    assert_eq!(
        library_match(&track, &[metadata.clone(), metadata]),
        LibraryMatch::Ambiguous
    );
    assert_eq!(library_match(&track, &[row(0)]), LibraryMatch::Missing);
    assert_eq!(library_match(&track, &[]), LibraryMatch::Missing);
}

#[test]
fn exact_library_keys_need_a_recording_identity_and_full_metadata_agreement() {
    let mut a = row(1);
    let mut b = row(2);
    b["Name"] = json!(" song ");
    b["Artists"] = json!(["Guest", "BJÖRK"]);
    b["ProviderIds"] = json!({"isrc":"gbabc1234567"});
    assert_eq!(recording_key(&a).unwrap(), recording_key(&b).unwrap());
    for ids in [
        json!({}),
        json!({"MusicBrainzReleaseGroup":Uuid::from_u128(2)}),
        json!({"MusicBrainzRecording":Uuid::nil()}),
        json!({"AppleMusic":"https://invalid.example"}),
    ] {
        a["ProviderIds"] = ids;
        assert!(recording_key(&a).is_none());
    }
    for ids in [
        json!({"MusicBrainzRecording":Uuid::from_u128(2)}),
        json!({"AppleMusic":"12345"}),
    ] {
        a["ProviderIds"] = ids.clone();
        b["ProviderIds"] = ids;
        assert_eq!(recording_key(&a).unwrap(), recording_key(&b).unwrap());
        b["IsExplicit"] = Value::Null;
        assert_ne!(recording_key(&a), recording_key(&b));
        b["IsExplicit"] = json!(true);
    }
}
