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

fn book(id: u64) -> Value {
    json!({"kind":"ebook","trackId":id,"trackName":"Ocean stories","artistName":"The Aquarium","primaryGenreName":"Science","artworkUrl600":ART})
}

#[test]
fn eligibility_and_query_changes_never_start_requests() {
    let mut p = prefs();
    let all = |prefs: &Availability| Search::new(Shelf::Search, Shelf::Search, "Oceans", prefs);
    let mut directory = Directory::default();
    directory.reconcile(all(&p), &p);
    assert!(directory.pending.is_empty() && directory.search.is_none());
    let search = all(&p).unwrap();
    assert_eq!(search.pages().len(), 4);
    for name in ["Apple Books", "Internet Archive"] {
        assert!(search.label().contains(name));
    }
    assert_eq!(search.storefront(), "US");
    assert_eq!(search.country, "unselected");
    directory.search = Some(search);
    directory.pending.push((
        Page::Apple(Shelf::Books, 30),
        instance::run(std::future::pending()),
    ));
    directory.accept(
        Page::Apple(Shelf::Books, 30),
        Ok(response(vec![book(1)])),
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
        Page::Apple(Shelf::Books, 30),
        Ok(response(vec![book(5)])),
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
fn book_discovery_uses_metadata_and_keeps_ordinary_romance() {
    for (key, value) in [
        ("primaryGenreId", json!(10043)),
        ("primaryGenreName", json!("EROTICA")),
        ("genres", json!(["Drama", "Erotic Romance"])),
        ("collectionExplicitness", json!("explicit")),
        ("trackExplicitness", json!("explicit")),
        ("trackName", json!("An Erotic Novel")),
        (
            "description",
            json!("A collection of <i>erotic fiction</i>."),
        ),
    ] {
        let mut entry = book(8);
        entry[key] = value;
        let tile = apple::tile(Shelf::Books, "US", &entry).unwrap();
        assert!(!editions::recommendable(&tile), "{key}");
    }
    let mut audio = json!({"wrapperType":"audiobook","collectionId":9,"collectionName":"A Romance",
        "artistName":"An Author","primaryGenreName":"Romance","collectionExplicitness":"cleaned"});
    let tile = |row: &Value| apple::tile(Shelf::Audiobooks, "US", row).unwrap();
    assert!(editions::recommendable(&tile(&audio)));
    audio["collectionExplicitness"] = json!("explicit");
    assert!(!editions::recommendable(&tile(&audio)));
}

#[test]
fn storefront_only_accepts_book_entities() {
    let term = "L'été & author=Ocean?limit=1";
    let q = apple::url(Shelf::Audiobooks, term, "CA", 30).unwrap();
    assert_eq!(q.host_str(), Some("itunes.apple.com"));
    assert_eq!(q.query_pairs().count(), 6);
    assert!(q.query_pairs().any(|(k, v)| k == "explicit" && v == "No"));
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
    assert!(shows.is_empty());
    assert!(apple::url(Shelf::Podcasts, "Ocean", "US", 30).is_err());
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
        let mut item = book(42);
        item["artworkUrl600"] = bad.into();
        let (rows, _) = apple::page(Shelf::Books, "US", 30, &response(vec![item])).unwrap();
        assert!(rows[0].preview.is_none());
    }
}

#[test]
fn expanded_results_merge_by_identity_and_expire_on_country_changes() {
    let mut p = prefs();
    p.hidden.push("apple-books|ebook-2".into());
    let make = |p: &Availability| Search::new(Shelf::Books, Shelf::Books, "Ocean", p);
    let mut d = Directory {
        search: make(&p),
        ..Default::default()
    };
    d.accept(
        Page::Apple(Shelf::Books, 30),
        Ok(response((1..=30).map(book).collect())),
        &p,
    );
    assert_eq!(d.rows.len(), 29);
    assert!(matches!(d.next.as_slice(), [Page::Apple(Shelf::Books, 60)]));
    let page = d.next.pop().unwrap();
    d.accept(page, Ok(response((1..=59).map(book).collect())), &p);
    assert_eq!(d.rows.len(), 58);
    assert!(d.rows.iter().all(|row| row.id != "ebook-2"));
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
        assert!(
            instance::decode_artwork(bytes.to_vec(), instance::THUMBNAIL)
                .unwrap()
                .width()
                > 32
        );
    }
}
