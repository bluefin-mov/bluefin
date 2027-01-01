use super::*;

fn prefs() -> Availability {
    Availability {
        enabled: true,
        ..Default::default()
    }
}

fn episode(show: &Show, file: &str) -> Value {
    json!({
        "kind": "podcast-episode", "collectionId": show.id, "trackId": 1000806738654_u64,
        "trackName": "Exploring the cosmos", "trackTimeMillis": 153_000,
        "releaseDate": "2026-12-10T08:00:00Z",
        "episodeContentType": if matches!(show.format, Format::Mp3) { "audio" } else { "video" },
        "episodeUrl": format!("{}{file}", show.directory),
        "artworkUrl600": "https://example.org/image.jpg", "trackViewUrl": "https://example.org/"
    })
}

#[test]
fn directory_is_local_grouped_and_separate_from_other_shelves() {
    let mut lib = Library::default();
    lib.update(Shelf::Podcasts, "", None, &prefs());
    assert!(lib.pending.is_none() && lib.status.is_empty());
    assert_eq!(lib.rows.len(), SHOWS.len());
    let refs = lib.rows.iter().collect::<Vec<_>>();
    let groups = catalog::shelves(&refs, Shelf::Podcasts);
    assert!(groups.len() >= 5 && groups.iter().all(|(_, titles)| titles.len() >= 4));
    let mut ids = HashSet::new();
    for tile in &lib.rows {
        assert!(ids.insert(&tile.id));
        assert_eq!(tile.shelf, Shelf::Podcasts);
        assert_eq!(tile.action, Action::Browse);
        assert!(!catalog::matches(tile, Shelf::Music, ""));
        assert!(tile.plan.is_null());
        assert!(tile.source_url.is_empty());
        let art = tile.preview.as_deref().unwrap();
        assert!(!art.contains("mzstatic.com"));
        assert!(lib.allows_preview(art));
        assert!(!lib.allows_preview(&format!("{art}?url=x")));
    }
    for term in ["OXFORD brain", "Japanese", "video", "news"] {
        lib.update(Shelf::Podcasts, term, None, &prefs());
        assert!(!lib.rows.is_empty() && lib.rows.len() < SHOWS.len());
        assert!(lib.pending.is_none());
    }
    lib.update(
        Shelf::Podcasts,
        "https://example.org/private?q=1",
        None,
        &prefs(),
    );
    assert!(lib.rows.is_empty() && lib.pending.is_none() && !lib.status.is_empty());
    for shelf in [
        Shelf::Music,
        Shelf::Home,
        Shelf::Search,
        Shelf::Movies,
        Shelf::YouTube,
    ] {
        lib.update(shelf, "", None, &prefs());
        assert!(lib.rows.is_empty() && lib.status.is_empty());
    }
}

#[test]
fn media_matches_the_selected_show_and_the_public_decoder_contract() {
    for (show, file, kind) in [
        (&SHOWS[0], "eso2615a.m4v", "movie"),
        (&SHOWS[1], "2026-10-19-dpag-cortexcast-s3ep4.mp3", "audio"),
        (&SHOWS[9], "museums-session13-720p.mp4", "movie"),
        (
            &SHOWS[3],
            "2025/03/14/07a09a08-2439-460a-092f-08dd5c8b1668_hq.mp3",
            "audio",
        ),
    ] {
        let entry = episode(show, file);
        let row = show.selected().episode(&entry).unwrap().tile;
        assert_eq!(row.action, Action::Play);
        assert_eq!(row.shelf, Shelf::Podcasts);
        assert_eq!(row.parent, Some(show.key()));
        assert_eq!(row.plan["item"]["kind"], kind);
        assert_eq!(row.plan["streamUrl"], entry["episodeUrl"]);
        assert!(row.subtitle.ends_with("Dec 10, 2026 · 3 min"));
        assert_eq!(row.preview.as_deref(), Some(show.art));
        assert!(row.source_url.is_empty());
        assert!(!catalog::matches(&row, Shelf::Music, ""));
        #[cfg(not(target_family = "wasm"))]
        assert!(bluefin_universal::public_playback::Source::library(&row.plan).is_ok());
    }
}

#[test]
fn reject_untrusted_media_links_cross_show_rows_and_oversized_pages() {
    let show = &SHOWS[0];
    let entry = episode(show, "eso2615a.m4v");
    for file in [
        "../file.m4v",
        "x%2fy.m4v",
        "x.m4v?key=1",
        "x.m4v#part",
        "x.mp3",
        "x.m3u8",
        ".m4v",
        "x\\file.m4v",
    ] {
        assert!(show.selected().episode(&episode(show, file)).is_none());
    }
    for (field, value) in [
        (
            "episodeUrl",
            json!("https://cdn.eso.org.example.org/videos/hd_and_apple/one.m4v"),
        ),
        ("episodeUrl", json!("https://127.0.0.1/test.m4v")),
        ("episodeUrl", json!("file:///tmp/example.m4v")),
        (
            "episodeUrl",
            json!("https://user:pass@cdn.eso.org/videos/hd_and_apple/one.m4v"),
        ),
        ("collectionId", json!(SHOWS[1].id)),
        ("episodeContentType", json!("audio")),
        ("trackName", json!("line\nother")),
        ("trackId", json!(0)),
    ] {
        let mut bad = entry.clone();
        bad[field] = value;
        assert!(show.selected().episode(&bad).is_none(), "{field}");
    }
    let head = json!({"kind":"podcast","collectionId":show.id});
    let mut data = json!({"results":[head, entry, entry]});
    assert_eq!(show.selected().episodes(&data).unwrap().len(), 1);
    assert!(SHOWS[1].selected().episodes(&data).is_err());
    data["results"]
        .as_array_mut()
        .unwrap()
        .resize(LIMIT + 2, entry);
    assert!(show.selected().episodes(&data).is_err());
    assert!(
        SHOWS[3]
            .selected()
            .episode(&episode(&SHOWS[3], "2026/02/31/no.mp3"))
            .is_none()
    );
}

#[test]
fn parent_permissions_and_back_cancel_pending_episodes() {
    let mut p = prefs();
    let show = &SHOWS[0];
    let parent = show.tile();
    let entry = show.selected().episode(&episode(show, "one.m4v")).unwrap();
    let row = entry.tile.clone();
    let mut lib = Library {
        show: Some(show.selected()),
        episodes: vec![entry],
        ..Default::default()
    };
    lib.update(Shelf::Podcasts, "cosmos", Some(&parent), &p);
    assert_eq!(lib.rows.len(), 1);
    p.hidden.push(format!("{SOURCE}|{}", row.id));
    lib.update(Shelf::Podcasts, "", Some(&parent), &p);
    assert!(lib.rows.is_empty());
    lib.pending = Some(instance::run(std::future::pending()));
    lib.update(Shelf::Podcasts, "space", None, &p);
    assert!(lib.pending.is_none() && lib.rows.iter().any(|t| t.id == show.key()));
    p.hidden.push(format!("{SOURCE}|{}", parent.id));
    lib.update(Shelf::Podcasts, "", None, &p);
    assert!(!lib.allows_preview(show.art));
    assert!(!p.permits(&row));
    p.enabled = false;
    lib.update(Shelf::Podcasts, "", None, &p);
    assert!(lib.rows.is_empty() && lib.status.contains("Sources"));
}

#[test]
fn episode_search_is_reversible_local_and_ordered_by_publication() {
    let show = &SHOWS[0];
    let parent = show.tile();
    let mut prefs = prefs();
    let older = episode(show, "one.m4v");
    let mut newer = episode(show, "two.m4v");
    newer["trackId"] = json!(2);
    newer["trackName"] = json!("Origins");
    newer["description"] = json!("Seeing galaxies");
    newer["releaseDate"] = json!("2026-12-10T07:30:00-02:00");
    let mut undated = episode(show, "three.m4v");
    undated["trackId"] = json!(3);
    undated["releaseDate"] = Value::Null;
    let data = json!({"results":[{"kind":"podcast","collectionId":show.id},undated,older,newer]});
    let mut lib = Library {
        show: Some(show.selected()),
        episodes: show.selected().episodes(&data).unwrap(),
        ..Default::default()
    };
    lib.update(Shelf::Podcasts, "GALAXIES origins", Some(&parent), &prefs);
    assert_eq!(lib.rows.len(), 1);
    assert_eq!(lib.rows[0].title, "Origins");
    lib.update(
        Shelf::Podcasts,
        "https://example.org/",
        Some(&parent),
        &prefs,
    );
    assert!(lib.rows.is_empty() && lib.status.contains("No matching"));
    assert!(lib.pending.is_none() && lib.allows_preview(show.art));
    lib.update(Shelf::Podcasts, "", Some(&parent), &prefs);
    assert_eq!(lib.rows.len(), 3);
    assert!(lib.status.is_empty());
    assert_eq!(lib.rows[0].title, "Origins");
    assert!(lib.episodes.last().unwrap().published.is_none());
    prefs.hidden.push(lib.rows[0].id.clone());
    lib.update(Shelf::Podcasts, "origins", Some(&parent), &prefs);
    assert!(lib.rows.is_empty());
    lib.update(Shelf::Podcasts, "", Some(&parent), &prefs);
    assert_eq!(lib.rows.len(), 2);
    assert!(lib.pending.is_none());
    lib.update(Shelf::Podcasts, "", Some(&SHOWS[1].tile()), &prefs);
    assert!(lib.rows.is_empty() && lib.episodes.is_empty() && !lib.allows_preview(show.art));
}

#[cfg(feature = "render-tests")]
fn key(key: &str) -> gpui::KeyDownEvent {
    gpui::KeyDownEvent {
        keystroke: gpui::Keystroke::parse(key).unwrap(),
        is_held: false,
        prefer_character_input: false,
    }
}

#[cfg(feature = "render-tests")]
#[test]
fn follows_keep_topic_membership_and_remote_controls_follow_the_page() {
    use gpui::{AppContext, px, size};
    let show = &SHOWS[1];
    let mut app = gpui::HeadlessAppContext::new(gpui_platform::bench_text_system());
    let window = app
        .open_window(size(px(1280.), px(720.)), |w, cx| {
            cx.new(|cx| Bluefin::new(w, cx))
        })
        .unwrap();
    window
        .update(&mut app, |ui, w, cx| {
            ui.preferences = prefs();
            ui.preferences.podcast_follows.insert(show.key());
            ui.browse(Shelf::Podcasts);
            ui.synchronize(cx);
            let groups = ui.grouped(&ui.results());
            assert_eq!(ui.feature(&ui.results()).unwrap().id, show.key());
            assert_eq!(groups[0].0, "Following");
            assert_eq!(groups[0].1[0].id, show.key());
            assert_eq!(groups.iter().map(|g| g.1.len()).sum::<usize>(), SHOWS.len());
            ui.category = show.topic.into();
            let groups = ui.grouped(&ui.results());
            assert_eq!(groups.len(), 1);
            assert!(groups[0].1.iter().any(|t| t.id == show.key()));
            ui.parent = Some(show.tile());
            ui.podcasts = Library {
                show: Some(show.selected()),
                episodes: vec![
                    show.selected()
                        .episode(&episode(show, "track.mp3"))
                        .unwrap(),
                ],
                ..Default::default()
            };
            ui.query = "no such episode".into();
            ui.changed(cx);
            ui.synchronize(cx);
            assert!(ui.results().is_empty());
            ui.key(&key("up"), w, cx);
            assert!(ui.podcasts.control == Some(Control::Clear));
            ui.key(&key("enter"), w, cx);
            ui.synchronize(cx);
            assert!(ui.query.is_empty() && ui.results().len() == 1);
            ui.key(&key("up"), w, cx);
            assert!(ui.podcasts.control == Some(Control::Latest));
            ui.key(&key("right"), w, cx);
            assert!(ui.podcasts.control == Some(Control::Follow));
            ui.key(&key("down"), w, cx);
            assert!(!ui.podcasts.controls_focused() && ui.selected == 0);
            ui.key(&key("up"), w, cx);
            ui.key(&key("up"), w, cx);
            assert!(ui.in_menu && !ui.podcasts.controls_focused());
        })
        .unwrap();
}

#[cfg(all(feature = "render-tests", target_os = "linux"))]
#[test]
#[ignore = "requires an isolated XDG_CONFIG_HOME set to BLUEFIN_RENDER_DIR/settings"]
fn follow_and_unfollow_persist_across_windows() {
    use gpui::{AppContext, px, size};
    use std::path::PathBuf;
    let folder = PathBuf::from(std::env::var_os("BLUEFIN_RENDER_DIR").unwrap());
    assert_eq!(
        PathBuf::from(std::env::var_os("XDG_CONFIG_HOME").unwrap()),
        folder.join("settings")
    );
    let show = &SHOWS[1];
    let mut app = gpui::HeadlessAppContext::new(gpui_platform::bench_text_system());
    for following in [false, true] {
        let window = app
            .open_window(size(px(1280.), px(720.)), |w, cx| {
                cx.new(|cx| Bluefin::new(w, cx))
            })
            .unwrap();
        window
            .update(&mut app, |ui, w, cx| {
                ui.browse(Shelf::Podcasts);
                ui.synchronize(cx);
                assert_eq!(
                    ui.preferences.podcast_follows.contains(&show.key()),
                    following
                );
                assert_eq!(ui.grouped(&ui.results())[0].0 == "Following", following);
                ui.parent = Some(show.tile());
                ui.podcasts = Library {
                    show: Some(show.selected()),
                    ..Default::default()
                };
                for name in ["up", "right", "enter"] {
                    ui.key(&key(name), w, cx);
                }
                assert!(ui.error.is_empty(), "{}", ui.error);
                assert_eq!(
                    host::preferences()
                        .unwrap()
                        .podcast_follows
                        .contains(&show.key()),
                    !following
                );
                w.remove_window();
            })
            .unwrap();
    }
}

#[cfg(not(target_family = "wasm"))]
#[test]
#[ignore = "live publisher connectivity and BLUEFIN_TEST_NULL_AUDIO"]
fn decode_live_audio_and_video() {
    assert!(std::env::var_os("BLUEFIN_TEST_NULL_AUDIO").is_some());
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    for show in [&SHOWS[1], &SHOWS[0]] {
        let rows = rt.block_on(directory::load(show.selected())).unwrap();
        let row = &rows[0].tile;
        let player = host::Player::new(row).unwrap();
        assert_playback_advances(&player, row);
        if !matches!(show.format, Format::Mp3) {
            assert!(player.frame().is_some());
        }
    }
}

#[cfg(not(target_family = "wasm"))]
fn assert_playback_advances(player: &host::Player, row: &Tile) {
    use std::time::{Duration, Instant};
    let start = Instant::now();
    loop {
        let state = player.0.snapshot();
        assert!(
            !state.finished && start.elapsed() < Duration::from_secs(30),
            "{}  {:.2} s  {}",
            row.title,
            state.position,
            state.message
        );
        // Reading the decoder's frame consumes it. Leave it for the GPUI
        // renderer or the standalone decode assertion below.
        if state.position > 1.0 {
            eprintln!(
                "{} · {} · {} · {:.2} s decoded",
                row.source_title, row.id, row.title, state.position
            );
            break;
        }
        std::thread::sleep(Duration::from_millis(80));
    }
}

#[cfg(feature = "render-tests")]
#[test]
#[ignore = "requires WGPU, publisher connectivity, BLUEFIN_RENDER_DIR and BLUEFIN_RENDER_PUBLISHER"]
fn browse_live_shows_and_episodes() {
    use gpui::{AppContext, WindowAppearance, px, size};
    use std::{
        path::PathBuf,
        sync::Arc,
        time::{Duration, Instant},
    };
    let folder = PathBuf::from(std::env::var_os("BLUEFIN_RENDER_DIR").unwrap());
    assert!(std::env::var_os("BLUEFIN_RENDER_PUBLISHER").is_some());
    let mut app = gpui::HeadlessAppContext::with_platform(
        gpui_platform::bench_text_system(),
        Arc::new(()),
        gpui_platform::current_headless_renderer,
    );
    for (name, width, height, tv) in [("phone", 390., 844., false), ("tv", 1280., 720., true)] {
        let handle = app
            .open_window(size(px(width), px(height)), |window, cx| {
                cx.new(|cx| {
                    let mut ui = Bluefin::new(window, cx);
                    ui.television = tv;
                    ui.appearance = Some(if tv {
                        WindowAppearance::Dark
                    } else {
                        WindowAppearance::Light
                    });
                    ui.preferences = prefs();
                    ui.browse(Shelf::Podcasts);
                    ui
                })
            })
            .unwrap();
        let show = &SHOWS[usize::from(!tv)];
        for step in ["shows", "episodes", "search"] {
            app.run_until_parked();
            let _ = app.capture_screenshot(handle.into()).unwrap();
            let start = Instant::now();
            loop {
                app.run_until_parked();
                let pending = handle
                    .update(&mut app, |ui, _, cx| {
                        ui.synchronize(cx);
                        ui.podcasts.pending.is_some() || ui.previews.loading()
                    })
                    .unwrap();
                if !pending {
                    break;
                }
                assert!(start.elapsed() < Duration::from_secs(25));
                std::thread::sleep(Duration::from_millis(30));
            }
            app.capture_screenshot(handle.into())
                .unwrap()
                .save(folder.join(format!("podcasts-{name}-{step}.png")))
                .unwrap();
            handle
                .update(&mut app, |ui, w, cx| {
                    let rows = ui.results();
                    assert!(!rows.is_empty(), "{}", ui.podcasts.status);
                    assert!(ui.artwork(rows[0]).is_some());
                    if step == "shows" {
                        // Explore can finish while publisher artwork is loading.
                        // Validate the full directory independently of discovery.
                        let mut identities = HashSet::new();
                        let mut directory: Vec<_> = Vec::new();
                        for tile in &rows {
                            assert!(identities.insert((&tile.source, &tile.id)));
                            if tile.source == SOURCE {
                                assert_eq!(tile.action, Action::Browse);
                                directory.push(tile.id.clone());
                            }
                        }
                        let mut expected: Vec<_> = SHOWS.iter().map(Show::key).collect();
                        directory.sort_unstable();
                        expected.sort_unstable();
                        assert_eq!(directory, expected);
                        ui.category = show.topic.into();
                        ui.query = show.title.into();
                        ui.sort = catalog::Sort::Title;
                        ui.changed(cx);
                        ui.synchronize(cx);
                        ui.play(0, cx);
                        assert!(ui.podcasts.pending.is_some(), "{}", ui.error);
                        assert!(ui.query.is_empty() && ui.sort == catalog::Sort::Featured);
                        assert_eq!(ui.text_selection, 0..0);
                    } else if step == "episodes" {
                        assert!(
                            rows.iter()
                                .all(|row| row.action == Action::Play && row.parent.is_some()),
                            "{}",
                            ui.podcasts.status
                        );
                        eprintln!("{} · {} supported episodes", show.title, rows.len());
                        ui.query = rows[0]
                            .title
                            .split_whitespace()
                            .max_by_key(|s| s.len())
                            .unwrap()
                            .into();
                        ui.changed(cx);
                    } else {
                        let latest = rows[0].id.clone();
                        assert!(ui.podcasts.pending.is_none());
                        ui.key(&key("up"), w, cx);
                        ui.key(&key("enter"), w, cx);
                        ui.synchronize(cx);
                        assert!(ui.query.is_empty());
                        #[cfg(not(target_family = "wasm"))]
                        if std::env::var_os("BLUEFIN_TEST_NULL_AUDIO").is_some() {
                            ui.key(&key("up"), w, cx);
                            ui.key(&key("enter"), w, cx);
                            let Some(instance::Player::Public(player)) = &ui.player else {
                                panic!("{}", ui.error)
                            };
                            let playing = ui.playing.as_ref().unwrap();
                            assert_eq!(playing.id, latest);
                            assert_playback_advances(player, playing);
                        }
                    }
                })
                .unwrap();
        }
        if std::env::var_os("BLUEFIN_TEST_NULL_AUDIO").is_some() {
            app.run_until_parked();
            app.capture_screenshot(handle.into())
                .unwrap()
                .save(folder.join(format!("podcasts-{name}-playback.png")))
                .unwrap();
        }
        handle
            .update(&mut app, |ui, w, cx| {
                if ui.player.is_some() {
                    if !matches!(show.format, Format::Mp3) {
                        assert!(ui.frame.is_some(), "GPUI must present the video frame");
                    }
                    ui.key(&key("escape"), w, cx);
                    assert!(ui.player.is_none() && ui.parent.is_some());
                }
                ui.query = "local episode query".into();
                ui.key(&key("escape"), w, cx);
                ui.synchronize(cx);
                assert_eq!(ui.query, show.title);
                assert_eq!(ui.text_selection.end, show.title.encode_utf16().count());
                assert!(ui.sort == catalog::Sort::Title);
                assert_eq!(ui.category, show.topic);
                assert_eq!(ui.results()[0].id, show.key());
                w.remove_window();
            })
            .unwrap();
    }
}

#[cfg(feature = "render-tests")]
#[test]
fn search_can_leave_a_category_and_the_remote_can_reach_the_result() {
    use gpui::{AppContext, px, size};
    let mut app = gpui::HeadlessAppContext::new(gpui_platform::bench_text_system());
    let handle = app
        .open_window(size(px(1280.), px(720.)), |window, cx| {
            cx.new(|cx| {
                let mut ui = Bluefin::new(window, cx);
                ui.preferences = prefs();
                ui.browse(Shelf::Podcasts);
                ui.television = true;
                ui.category = "News & society".into();
                ui.query = "CortexCast".into();
                ui
            })
        })
        .unwrap();
    handle
        .update(&mut app, |ui, _, cx| {
            ui.synchronize(cx);
            assert!(ui.category.is_empty());
            assert_eq!(ui.results().len(), 1);
            assert!(ui.podcasts.pending.is_none());
            assert!(ui.rail_key("down", false, false, cx));
            assert!(ui.rail_key("info", false, false, cx));
            assert_eq!(ui.detail.as_ref().unwrap().title, "CortexCast");
            ui.browse(Shelf::Music);
            ui.synchronize(cx);
            assert!(ui.results().iter().all(|tile| tile.source != SOURCE));
        })
        .unwrap();
}

#[test]
fn search_matches_publishers_without_a_storefront_or_external_links() {
    let mut lib = Library::default();
    lib.update(Shelf::Search, "Oxford cortexcast", None, &prefs());
    assert_eq!(lib.rows.len(), 1);
    assert_eq!(lib.rows[0].id, SHOWS[1].key());
    assert!(lib.rows[0].source_url.is_empty());
    assert!(lib.pending.is_none());
    assert!(Listing::resolve("show-42", &Default::default()).is_none());
}
