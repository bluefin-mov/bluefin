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
        assert!(
            tile.source_url
                .starts_with("https://podcasts.apple.com/us/podcast/")
        );
        let art = tile.preview.as_deref().unwrap();
        assert!(art.starts_with("https://is1-ssl.mzstatic.com/image/thumb/Podcasts"));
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
        let row = show.episode(&entry).unwrap();
        assert_eq!(row.action, Action::Play);
        assert_eq!(row.shelf, Shelf::Podcasts);
        assert_eq!(row.parent, Some(show.key()));
        assert_eq!(row.plan["item"]["kind"], kind);
        assert_eq!(row.plan["streamUrl"], entry["episodeUrl"]);
        assert!(row.subtitle.ends_with("Dec 10, 2026 · 3 min"));
        assert_eq!(row.preview.as_deref(), Some(show.art));
        assert_eq!(
            row.source_url,
            format!("{}?i=1000806738654", show.listing())
        );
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
        assert!(show.episode(&episode(show, file)).is_none());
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
        assert!(show.episode(&bad).is_none(), "{field}");
    }
    let head = json!({"kind":"podcast","collectionId":show.id});
    let mut data = json!({"results":[head, entry, entry]});
    assert_eq!(show.episodes(&data).unwrap().len(), 1);
    assert!(SHOWS[1].episodes(&data).is_err());
    data["results"]
        .as_array_mut()
        .unwrap()
        .resize(LIMIT + 2, entry);
    assert!(show.episodes(&data).is_err());
    assert!(
        SHOWS[3]
            .episode(&episode(&SHOWS[3], "2026/02/31/no.mp3"))
            .is_none()
    );
}

#[test]
fn parent_permissions_and_back_cancel_pending_episodes() {
    let mut p = prefs();
    let show = &SHOWS[0];
    let parent = show.tile();
    let row = show.episode(&episode(show, "one.m4v")).unwrap();
    let mut lib = Library {
        rows: vec![row.clone()],
        ..Default::default()
    };
    lib.update(Shelf::Podcasts, "space", Some(&parent), &p);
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

#[cfg(not(target_family = "wasm"))]
#[test]
#[ignore = "live publisher connectivity and BLUEFIN_TEST_NULL_AUDIO"]
fn decode_live_audio_and_video() {
    use std::time::{Duration, Instant};
    assert!(std::env::var_os("BLUEFIN_TEST_NULL_AUDIO").is_some());
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    for show in [&SHOWS[1], &SHOWS[0]] {
        let rows = rt.block_on(directory::load(show)).unwrap();
        let row = &rows[0];
        let player = host::Player::new(row).unwrap();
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
            if state.position > 0.3
                && (matches!(show.format, Format::Mp3) || player.frame().is_some())
            {
                eprintln!(
                    "{} · {} episodes · {:.2} s decoded",
                    show.title,
                    rows.len(),
                    state.position
                );
                break;
            }
            std::thread::sleep(Duration::from_millis(80));
        }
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
        for step in ["shows", "episodes"] {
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
                .update(&mut app, |ui, _, cx| {
                    let rows = ui.results();
                    assert!(!rows.is_empty(), "{}", ui.podcasts.status);
                    assert!(ui.artwork(rows[0]).is_some());
                    if step == "shows" {
                        assert_eq!(rows.len(), SHOWS.len());
                        ui.category = SHOWS[0].topic.into();
                        ui.play(usize::from(!tv), cx);
                        assert!(ui.podcasts.pending.is_some(), "{}", ui.error);
                        ui.changed(cx);
                    } else {
                        assert!(
                            rows.iter()
                                .all(|row| row.action == Action::Play && row.parent.is_some()),
                            "{}",
                            ui.podcasts.status
                        );
                        ui.up_folder();
                        ui.changed(cx);
                        ui.synchronize(cx);
                        assert!(
                            ui.results()
                                .iter()
                                .all(|t| t.parent.is_none() && t.category == SHOWS[0].topic)
                        );
                    }
                })
                .unwrap();
        }
        handle
            .update(&mut app, |_, w, _| w.remove_window())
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
