use super::*;
use serde_json::json;

const ART: &str =
    "https://is1-ssl.mzstatic.com/image/thumb/Podcasts211/v4/id/art.jpg/600x600bb.jpg";

fn prefs() -> Availability {
    Availability {
        enabled: true,
        country: "unselected".into(),
        ..Default::default()
    }
}

fn show(id: u64) -> Value {
    json!({"kind":"podcast", "trackId":id, "collectionId":id, "collectionName":"Ocean stories",
        "artistName":"The Aquarium", "primaryGenreName":"Science", "trackCount":44, "artworkUrl600":ART,
        "feedUrl":"https://example.invalid/feed", "previewUrl":"https://example.invalid/sample",
        "trackViewUrl":"https://example.invalid/redirect", "episodeUrl":"https://example.invalid/file"})
}

fn response(entries: Vec<Value>) -> Value {
    json!({"resultCount":entries.len(), "results":entries})
}

impl Directory {
    pub(crate) fn browser_podcast_fixture() -> Self {
        let p = Availability {
            country: "CA".into(),
            ..prefs()
        };
        Self {
            search: Search::new(Shelf::Search, Shelf::Search, "Ocean", &p),
            // Exercise the standalone browser's Apple mapping on the native test harness.
            rows: vec![apple::tile(Shelf::Podcasts, &p.country, &show(42), true).unwrap()],
            ..Default::default()
        }
    }
}

#[test]
fn eligibility_and_query_changes_never_start_requests() {
    let mut p = prefs();
    let all = |prefs: &Availability| Search::new(Shelf::Search, Shelf::Search, "Oceans", prefs);
    let mut directory = Directory::default();
    directory.reconcile(all(&p), &p);
    assert!(directory.pending.is_empty() && directory.search.is_none());
    let search = all(&p).unwrap();
    assert_eq!(search.pages().len(), 5);
    for name in ["Apple Books", "Apple Podcasts", "Internet Archive"] {
        assert!(search.label().contains(name));
    }
    assert_eq!(search.storefront(), "US");
    assert_eq!(search.country, "unselected");
    directory.search = Some(search);
    directory.pending.push((
        Page::Apple(Shelf::Podcasts, 30),
        instance::run(std::future::pending()),
    ));
    directory.accept(
        Page::Apple(Shelf::Podcasts, 30),
        Ok(response(vec![show(1)])),
        &p,
    );
    assert!(directory.allows_preview(ART));
    directory.reconcile(Search::new(Shelf::Search, Shelf::Search, "Changed", &p), &p);
    assert!(
        directory.pending.is_empty() && directory.rows.is_empty() && !directory.allows_preview(ART)
    );
    for shelf in [Shelf::Movies, Shelf::Music, Shelf::Settings] {
        assert!(Search::new(Shelf::Search, shelf, "Example", &p).is_none());
    }
    for q in ["", "  ", "a\nb", &"a".repeat(121)] {
        assert!(Search::new(Shelf::Books, Shelf::Books, q, &p).is_none());
    }
    p.sources.insert(editions::ARCHIVE.into(), false);
    p.sources.insert(podcasts::SOURCE.into(), false);
    assert_eq!(all(&p).unwrap().pages().len(), 2);
    assert_eq!(all(&p).unwrap().label(), "Search Apple Books");
    assert!(Search::new(Shelf::Search, Shelf::Podcasts, "Ocean", &p).is_none());
    p.enabled = false;
    assert!(all(&p).is_none());
}

#[test]
fn pauses_preserve_rows_and_defer_incomplete_pages_until_the_next_action() {
    let p = prefs();
    let key = || Search::new(Shelf::Search, Shelf::Search, "Ocean", &p);
    let mut d = Directory {
        search: key(),
        ..Default::default()
    };
    d.accept(
        Page::Apple(Shelf::Podcasts, 30),
        Ok(response(vec![show(5)])),
        &p,
    );
    d.pending.push((
        Page::Apple(Shelf::Books, 30),
        instance::run(std::future::pending()),
    ));
    d.accept(
        Page::Archive(Shelf::Books, None),
        Err("provider unavailable".into()),
        &p,
    );
    let search = key().unwrap();
    assert_eq!(d.label(&search), None);
    d.pause();
    d.reconcile(key(), &p);
    assert_eq!(d.rows.len(), 1);
    assert!(d.pending.is_empty());
    assert_eq!(d.label(&search), Some("More online results"));
    assert_eq!(d.next.len(), 1);
    assert_eq!(d.failed.len(), 1);
    d.reconcile(None, &p);
    assert!(d.rows.is_empty() && d.next.is_empty() && d.failed.is_empty());
}

#[test]
fn apple_entities_are_distinct_and_only_static_browsers_expand_the_reviewed_directory() {
    let term = "L'été & author=Ocean?limit=1";
    let q = apple::url(Shelf::Audiobooks, term, "CA", 30).unwrap();
    assert_eq!(q.host_str(), Some("itunes.apple.com"));
    assert_eq!(q.query_pairs().count(), 5);
    assert!(q.query_pairs().any(|(k, v)| k == "term" && v == term));
    let entries = response(vec![
        json!({"kind":"ebook", "artistName":"A Writer", "trackName":"A Book", "trackId":42,
          "description":"<b>Fiction</b> &amp; history", "previewUrl":"https://example.invalid/sample"}),
        json!({"wrapperType":"audiobook", "artistName":"A Writer", "collectionName":"A Book",
          "collectionId":42, "collectionViewUrl":"https://example.invalid/store"}),
        show(42),
        show(295471183),
        show(0),
        json!({"kind":"podcast-episode","collectionId":42}),
    ]);
    for (scope, path) in [(Shelf::Books, "book"), (Shelf::Audiobooks, "audiobook")] {
        let (rows, _) = apple::page(scope, "CA", 30, &entries).unwrap();
        assert_eq!(rows.len(), 1);
        let tile = &rows[0];
        assert_eq!(
            tile.source_url,
            format!("https://books.apple.com/ca/{path}/id42")
        );
        assert_eq!(tile.action, Action::Open);
        assert_eq!(tile.subtitle, "A Writer");
        assert!(tile.plan.is_null());
        if scope == Shelf::Books {
            assert!(tile.description.contains("Fiction & history"));
        }
    }
    let (shows, _) = apple::page(Shelf::Podcasts, "CA", 30, &entries).unwrap();
    assert_eq!(shows.len(), 2);
    assert!(shows[0].plan.is_null() && shows[0].description.contains("44 episodes"));
    assert_eq!(
        shows[0].source_url,
        "https://podcasts.apple.com/ca/podcast/id42"
    );
    let action = if cfg!(all(target_family = "wasm", feature = "static-site")) {
        Action::Browse
    } else {
        Action::Open
    };
    assert_eq!(shows[0].action, action);
    assert_eq!(shows[1].title, "ESOcast HD");
    assert_eq!(shows[1].action, Action::Browse);
    assert_ne!(shows[1].preview.as_deref(), Some(ART));
    assert!(
        apple::page(
            Shelf::Books,
            "CA",
            30,
            &json!({"resultCount":1,"results":[]})
        )
        .is_err()
    );
}

#[test]
fn only_canonical_store_thumbnails_are_eligible() {
    for bad in [
        ART.replace("https:", "http:"),
        ART.replace("/id/", "/../"),
        ART.replace("/id/", "/%2e%2e/"),
        ART.replace(".com/", ".com.evil/"),
        ART.replace(".com/", ".com:443/"),
        ART.replace("is1-", "user@is1-"),
        format!("{ART}?key=x"),
        ART.replace(".jpg", ".svg"),
    ] {
        let mut item = show(42);
        item["artworkUrl600"] = bad.into();
        let (rows, _) = apple::page(Shelf::Podcasts, "US", 30, &response(vec![item])).unwrap();
        assert!(rows[0].preview.is_none());
    }
}

#[test]
fn expanded_results_merge_by_identity_and_expire_on_country_changes() {
    let mut p = prefs();
    p.hidden.push("podcasts|show-2".into());
    let make = |p: &Availability| Search::new(Shelf::Podcasts, Shelf::Podcasts, "Ocean", p);
    let mut d = Directory {
        search: make(&p),
        ..Default::default()
    };
    d.accept(
        Page::Apple(Shelf::Podcasts, 30),
        Ok(response((1..=30).map(show).collect())),
        &p,
    );
    assert_eq!(d.rows.len(), 29);
    assert!(matches!(
        d.next.as_slice(),
        [Page::Apple(Shelf::Podcasts, 60)]
    ));
    let page = d.next.pop().unwrap();
    d.accept(page, Ok(response((1..=59).map(show).collect())), &p);
    assert_eq!(d.rows.len(), 58);
    assert!(d.rows.iter().all(|row| row.id != "show-2"));
    p.country = "CA".into();
    d.reconcile(make(&p), &p);
    assert!(d.rows.is_empty() && d.next.is_empty());
}

#[test]
fn archive_merges_following_pages_and_rechecks_grants_and_country() {
    let p = prefs();
    let mut d = Directory {
        search: Search::new(Shelf::Books, Shelf::Books, "Ocean", &p),
        ..Default::default()
    };
    let input = editions::request(&p, Shelf::Books, "", None).unwrap();
    let request = free::Request::parse(&input).unwrap();
    let work = |id: usize, license: &str| {
        json!({"identifier":format!("work-{id}"),"mediatype":"texts",
        "title":"Ocean", "creator":"A Writer", "licenseurl":format!("https://creativecommons.org/{license}/1.0/")})
    };
    let docs: Vec<_> = (0..free::PAGE_SIZE)
        .map(|id| work(id, "publicdomain/mark"))
        .collect();
    let body = free::remote_response(&request, &json!({"response":{"docs":docs}})).unwrap();
    d.accept(Page::Archive(Shelf::Books, None), Ok(body), &p);
    assert!(d.rows.is_empty());
    let next = d.next.pop().unwrap();
    assert!(matches!(&next,Page::Archive(_,Some(s)) if s == "remote:20"));
    let body = free::remote_response(
        &request,
        &json!({"response":{"docs":[work(22,"publicdomain/zero"),
        work(22,"publicdomain/zero"),work(23,"unknown")]}}),
    )
    .unwrap();
    d.accept(next, Ok(body), &p);
    assert_eq!(d.rows.len(), 2);
    assert_eq!(d.rows[0].action, Action::Read);
    assert_eq!(
        p.book_request(&d.rows[0]).unwrap()["parentItemId"],
        "archive-work-22"
    );
    assert_eq!(d.rows[1].action, Action::Open);
}

// The strings here are deliberately fixed. This test does not read library
// content, service sessions, system search history or saved user queries.
#[cfg(not(target_family = "wasm"))]
#[test]
#[ignore = "performs anonymous publisher searches and cover requests"]
fn live_catalog_windows_and_artwork() {
    use std::time::{Duration, Instant};
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let p = Availability {
        country: "US".into(),
        ..prefs()
    };
    for (shelf, term) in [
        (Shelf::Books, "Jane Austen"),
        (Shelf::Audiobooks, "Jane Austen"),
        (Shelf::Podcasts, "history"),
    ] {
        let key = || Search::new(Shelf::Search, shelf, term, &p);
        let mut d = Directory::default();
        let mut count = 0;
        for _ in 0..2 {
            d.start(key().unwrap(), &p);
            let start = Instant::now();
            while !d.pending.is_empty() {
                d.reconcile(key(), &p);
                assert!(start.elapsed() < Duration::from_secs(20));
                std::thread::sleep(Duration::from_millis(25));
            }
            let archive = d
                .rows
                .iter()
                .filter(|t| t.source == editions::ARCHIVE)
                .count();
            let apple = d.rows.len() - archive;
            eprintln!("{shelf:?} · Apple {apple} · Internet Archive {archive}");
            assert!(apple > count, "{}", d.status);
            assert!(d.failed.is_empty(), "{}", d.status);
            if shelf != Shelf::Podcasts {
                assert!(archive > 0);
            }
            count = apple;
        }
        let art = d.rows.iter().find_map(|row| row.preview.as_ref()).unwrap();
        assert!(d.allows_preview(art));
        let bytes = rt.block_on(async {
            bluefin_universal::protocol::client()
                .get(art)
                .send()
                .await
                .unwrap()
                .error_for_status()
                .unwrap()
                .bytes()
                .await
                .unwrap()
        });
        assert!(instance::thumbnail(bytes.to_vec()).unwrap().width() > 32);
    }
}

#[cfg(feature = "render-tests")]
#[test]
fn universal_search_keeps_online_results_separate_and_exposes_details() {
    use gpui::{AppContext, HeadlessAppContext, px, size};
    let mut app = HeadlessAppContext::new(gpui_platform::bench_text_system());
    let window = app
        .open_window(size(px(390.), px(844.)), |w, cx| {
            cx.new(|cx| Bluefin::new(w, cx))
        })
        .unwrap();
    window
        .update(&mut app, |ui, _, cx| {
            ui.preferences = prefs();
            ui.browse(Shelf::Search);
            ui.query = "Underwater".into();
            ui.public_search_tick(cx);
            assert!(ui.public_search_label().unwrap().contains("Apple Podcasts"));
            assert!(ui.public_search.pending.is_empty());
            let search = ui.public_query(&ui.preferences).unwrap();
            assert_eq!(search.scope, Shelf::Search);
            ui.public_search.search = Some(search);
            ui.public_search.accept(
                Page::Apple(Shelf::Podcasts, 30),
                Ok(response(vec![show(42)])),
                &ui.preferences,
            );
            ui.public_search_tick(cx);
            let selected = ui
                .results()
                .into_iter()
                .find(|row| row.id == "show-42")
                .unwrap();
            let target = crate::surface::Target::from(selected);
            ui.select_target(&target, true, cx);
            let detail = ui.detail.as_ref().unwrap();
            assert_eq!(detail.title, "Ocean stories");
            assert!(detail.description.contains("Science"));
            assert!(ui.player.is_none());
            ui.close_detail();
            ui.finder.scope = crate::search::Scope::Media(Shelf::Books);
            ui.public_search_tick(cx);
            assert!(!ui.results().iter().any(|row| row.id == "show-42"));
            assert!(ui.public_search.pending.is_empty());
            for shelf in [Shelf::Books, Shelf::Audiobooks, Shelf::Podcasts] {
                ui.browse(shelf);
                ui.query = "A title".into();
                ui.public_search_tick(cx);
                assert!(ui.public_search_label().is_some());
                assert!(ui.public_search.pending.is_empty());
            }
        })
        .unwrap();
}

#[cfg(all(feature = "render-tests", target_os = "linux"))]
#[test]
#[ignore = "requires an isolated default profile and live public podcast catalog"]
fn live_show_opens_from_search_and_back_restores_results() {
    use gpui::{AppContext, HeadlessAppContext, px, size};
    use std::time::{Duration, Instant};
    let mut app = HeadlessAppContext::new(gpui_platform::bench_text_system());
    let window = app
        .open_window(size(px(1280.), px(720.)), |w, cx| {
            cx.new(|cx| Bluefin::new(w, cx))
        })
        .unwrap();
    window
        .update(&mut app, |ui, _, cx| {
            ui.browse(Shelf::Search);
            ui.finder.scope = crate::search::Scope::Media(Shelf::Podcasts);
            ui.query = "ESOcast HD".into();
            assert_eq!(ui.public_search_label(), Some("Search Apple Podcasts"));
            ui.start_public_search(cx);
            let start = Instant::now();
            while !ui.public_search.pending.is_empty() {
                ui.public_search_tick(cx);
                assert!(start.elapsed() < Duration::from_secs(12));
                std::thread::sleep(Duration::from_millis(20));
            }
            let count = ui.results().len();
            let show = ui
                .results()
                .into_iter()
                .find(|t| t.id == "show-295471183")
                .unwrap()
                .clone();
            ui.activate(show, cx);
            assert_eq!(ui.shelf, Shelf::Podcasts);
            assert!(ui.query.is_empty());
            while ui.podcasts.rows.is_empty() {
                ui.podcasts_tick(cx);
                assert!(
                    start.elapsed() < Duration::from_secs(24),
                    "{}",
                    ui.podcasts.status
                );
                std::thread::sleep(Duration::from_millis(20));
            }
            assert!(
                ui.results().iter().any(|row| row.action == Action::Play),
                "{}",
                ui.podcasts.status
            );
            ui.up_folder();
            ui.public_search_tick(cx);
            assert_eq!(ui.shelf, Shelf::Search);
            assert_eq!(ui.query, "ESOcast HD");
            assert_eq!(ui.results().len(), count);
            assert!(ui.public_search.pending.is_empty());
        })
        .unwrap();
}
