use super::*;
use bluefin_contract::youtube::{
    PublicAvailability, PublicEligibility, PublicSourceItem, PublicVideo,
};
use serde_json::json;

fn prefs() -> Availability {
    Availability {
        enabled: true,
        ..Default::default()
    }
}

fn uploaded() -> Value {
    json!({"topic":"Science & space", "id":"sdqmf-ZuWJ4", "title":"Solar eclipse", "channel":"NASA",
        "streamUrl":"https://untrusted.invalid/download", "thumbnail":"https://untrusted.invalid/art"})
}

fn library() -> Library {
    Library {
        refresh_at: u64::MAX,
        uploads: videos(&json!([uploaded()]), true).unwrap(),
        ..Default::default()
    }
}

fn show(lib: &mut Library, shelf: Shelf, query: &str, session: Option<&Session>) {
    let prefs = prefs();
    lib.update(
        Scope::new(shelf, query, &prefs, session, false),
        &prefs,
        session,
    );
}

#[test]
fn guest_feed_has_typed_metadata_and_only_fixed_artwork() {
    let mut lib = library();
    show(&mut lib, Shelf::YouTube, "", None);
    let upload = &lib.rows[0];
    assert_eq!(upload.action, Action::Play);
    assert_eq!(
        upload.source_url,
        "https://www.youtube.com/watch?v=sdqmf-ZuWJ4"
    );
    assert!(upload.plan.is_null());
    assert!(lib.allows_preview("https://i.ytimg.com/vi/sdqmf-ZuWJ4/mqdefault.jpg"));
    assert!(!lib.allows_preview("https://untrusted.invalid/art"));
    assert!(!lib.allows_preview("https://i.ytimg.com/vi/abcdefghijk/mqdefault.jpg"));
    assert!(
        lib.rows
            .iter()
            .any(|t| t.source_url == "https://www.youtube.com/feed/subscriptions")
    );
    assert!(
        lib.rows
            .iter()
            .any(|t| t.source_url == "https://www.youtube.com/paid_memberships")
    );
    assert!(lib.refreshing.is_none() && lib.results.job.is_none());
}

#[test]
fn ordinary_search_is_local_until_requested_and_global_search_stays_local() {
    let mut lib = library();
    show(&mut lib, Shelf::YouTube, "nasa ecliPse", None);
    assert_eq!(
        lib.rows.iter().filter(|t| t.action == Action::Play).count(),
        1
    );
    assert!(
        lib.rows
            .iter()
            .any(|t| t.source_url.ends_with("?search_query=nasa%20ecliPse"))
    );
    assert!(!lib.rows.iter().any(|t| t.id == "load"));
    assert!(lib.results.job.is_none());
    show(&mut lib, Shelf::Search, "space", None);
    assert_eq!(lib.rows.len(), 1);
    show(&mut lib, Shelf::Search, "abcdefghijk", None);
    assert!(lib.rows.is_empty());
    show(&mut lib, Shelf::Search, "", None);
    assert!(lib.rows.is_empty());
    assert_eq!(
        search_url("C++ & Rust"),
        "https://www.youtube.com/results?search_query=C%2B%2B%20%26%20Rust"
    );
}

#[test]
fn explicit_links_rebuild_identity_without_provider_share_markers() {
    let mut lib = library();
    show(
        &mut lib,
        Shelf::YouTube,
        "https://youtu.be/sdqmf-ZuWJ4?si=ignored&t=1m2s",
        None,
    );
    assert_eq!(lib.rows.len(), 1);
    assert_eq!(
        lib.rows[0].source_url,
        "https://www.youtube.com/watch?v=sdqmf-ZuWJ4&t=62s"
    );
    for link in [
        "https://youtu.be/sdqmf-ZuWJ4?token=sensitive",
        "https://example.net/secret",
        "https://www.youtube.com/watch?v=sdqmf-ZuWJ4&v=abcdefghijk",
    ] {
        show(&mut lib, Shelf::YouTube, link, None);
        assert!(lib.rows.is_empty());
    }
    show(&mut lib, Shelf::YouTube, "@café", None);
    assert!(
        lib.rows
            .iter()
            .any(|t| t.source_url == "https://www.youtube.com/@caf%C3%A9")
    );
}

#[test]
fn validate_ids_page_bounds_and_cursors_before_display() {
    let mut bad = uploaded();
    bad["id"] = json!("../bad/path");
    assert!(videos(&json!([bad]), true).is_none());
    assert!(videos(&json!(vec![uploaded(); 241]), true).is_none());
    assert!(search_page(&json!({"items":vec![uploaded(); 21]})).is_none());
    assert!(search_page(&json!({"items":[uploaded()],"next":"x&secret=bad"})).is_none());
    let page = search_page(&json!({"items":[uploaded(),uploaded()],"next":"P0_-=="})).unwrap();
    assert_eq!(page.next.as_deref(), Some("P0_-=="));
    assert_eq!(page.rows.len(), 1);
}

#[test]
fn catalog_preserves_playlist_occurrences_but_rejects_expiry_and_substitution() {
    let source = parse_public_source("PLC77007E23FF423C6").unwrap();
    let selected = parse_public_selection("sdqmf-ZuWJ4").unwrap();
    let row = PublicSourceItem {
        title: "Solar eclipse".into(),
        selection: selected.clone(),
        eligibility: PublicEligibility {
            schema_version: 1,
            kind: PublicKind::Video,
            id: selected.id.clone(),
            availability: PublicAvailability::Ready,
            videos: vec![PublicVideo {
                video_id: selected.id.clone(),
                made_for_kids: true,
            }],
            checked_at: Some(100),
            expires_at: Some(300),
        },
    };
    let wire = serde_json::to_value(PublicSourcePage {
        schema_version: 1,
        source: source.clone(),
        availability: PublicBrowseAvailability::Ready,
        items: vec![row.clone(), row],
        next_cursor: None,
    })
    .unwrap();
    let rows = catalog_page(wire.clone(), &source, 200).unwrap().rows;
    assert_eq!(rows.len(), 2);
    assert_ne!(rows[0].id, rows[1].id);
    assert_eq!(rows[0].source_url, rows[1].source_url);
    let mut disabled = prefs();
    disabled.hidden.push("youtube|sdqmf-ZuWJ4".into());
    assert!(rows.iter().all(|t| !permitted(&disabled, t)));
    assert!(catalog_page(wire.clone(), &source, 300).is_err());
    assert!(catalog_page(wire, &parse_public_source("@other").unwrap(), 200).is_err());
}

#[test]
fn changing_viewer_or_term_clears_results_and_drops_pending_search() {
    let mut s = Session {
        base: Url::parse("https://example.org/api/").unwrap(),
        user: uuid::Uuid::new_v4(),
        token: "fixture".into(),
    };
    let mut lib = library();
    show(&mut lib, Shelf::YouTube, "Rust", Some(&s));
    assert!(lib.rows.iter().any(|t| t.id == "load"));
    assert!(lib.results.job.is_none());
    for change_account in [true, false] {
        lib.results.page = Some(Page {
            rows: lib.uploads.clone(),
            next: Some("abc".into()),
        });
        lib.results.cursors.push("A".into());
        lib.results.job = Some((vec![], instance::run(std::future::pending())));
        if change_account {
            s.user = uuid::Uuid::new_v4();
        }
        show(
            &mut lib,
            Shelf::YouTube,
            if change_account { "Rust" } else { "music" },
            Some(&s),
        );
        assert!(
            lib.results.page.is_none()
                && lib.results.job.is_none()
                && lib.results.cursors.is_empty()
        );
        assert!(!lib.rows.iter().any(|t| t.action == Action::Play));
    }
}

#[cfg(not(target_family = "wasm"))]
#[test]
fn account_search_and_public_catalog_use_separate_transport_authority() {
    use std::io::{BufRead, BufReader, Write};
    use std::net::TcpListener;
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = Url::parse(&format!("http://{}/base/", listener.local_addr().unwrap())).unwrap();
    let server = std::thread::spawn(move || {
        for (i, path) in [
            "Bluefin/YouTube/Search?q=C%2B%2B+%26+Rust&cursor=A%3D",
            "Bluefin/Public/YouTube/Catalog/handle/caf%C3%A9",
        ]
        .iter()
        .enumerate()
        {
            let (mut stream, _) = listener.accept().unwrap();
            let lines = BufReader::new(&stream)
                .lines()
                .map(|l| l.unwrap())
                .take_while(|l| !l.is_empty())
                .collect::<Vec<_>>();
            assert_eq!(lines[0], format!("GET /base/{path} HTTP/1.1"));
            let headers = lines[1..].join("\n").to_lowercase();
            assert_eq!(headers.contains("authorization:"), i == 0);
            assert_eq!(headers.contains("fixture-identity"), i == 0);
            assert!(!headers.contains("cookie:"));
            let body = if i == 0 {
                json!({"items":[uploaded()]})
            } else {
                json!({})
            }
            .to_string();
            write!(stream, "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",body.len()).unwrap();
        }
    });
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(async {
            let s = Session {
                base: base.clone(),
                user: uuid::Uuid::new_v4(),
                token: "fixture-identity".into(),
            };
            let page = search(Some(s), "C++ & Rust".into(), Some("A=".into()))
                .await
                .unwrap();
            assert_eq!(page.rows.len(), 1);
            assert!(!page.rows[0].source_url.contains("fixture"));
            let url = catalog_url(&base, &parse_public_source("@café").unwrap(), None).unwrap();
            assert_eq!(public_catalog(url).await.unwrap(), json!({}));
        });
    server.join().unwrap();
}

#[test]
fn home_selection_requires_the_exact_public_upload_and_current_permissions() {
    let mut prefs = prefs();
    let mut selected = featured_release(&prefs).unwrap().clone();
    let parsed = parse_public_selection(&selected.source_url).unwrap();
    assert_eq!(parsed.id, selected.id);
    assert_eq!(parsed.kind, PublicKind::Video);
    assert!(is_release(&selected));
    selected.source_url.push_str("&list=unrelated");
    assert!(!is_release(&selected));
    prefs.hidden.push(format!("youtube|{CRAB_ID}"));
    assert!(featured_release(&prefs).is_none());
    prefs.hidden.clear();
    prefs.enabled = false;
    assert!(featured_release(&prefs).is_none());
}
