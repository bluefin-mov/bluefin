use super::*;

#[test]
fn chapters_require_the_same_work_rights_and_exact_permitted_plan() {
    let mut prefs = Availability {
        enabled: true,
        country: "US".into(),
        ..Default::default()
    };
    let metadata = json!({"identifier":"reading","mediatype":"audio","title":"Reading","creator":"Narrator",
        "licenseurl":"https://creativecommons.org/publicdomain/mark/1.0/"});
    let browse = editions::request(&prefs, Shelf::Audiobooks, "", None).unwrap();
    let body = free::remote_response(
        &free::Request::parse(&browse).unwrap(),
        &json!({"response":{"docs":[metadata]}}),
    )
    .unwrap();
    let (works, _) = editions::convert(&prefs, Shelf::Audiobooks, None, &body).unwrap();
    let work = &works[0];
    assert_eq!(work.action, Action::Chapters);
    let files = json!({"metadata":metadata,"server":"ia800123.us.archive.org","dir":"/0/items/reading",
        "files":[{"name":"a.mp3","title":"First part"},{"name":"private.mp3","private":true},{"name":"cover.jpg"}]});
    let request = input(&prefs, work, &Load::Page(0)).unwrap();
    assert_eq!(request["parentItemId"], work.id);
    let mut body = free::remote_response(&free::Request::parse(&request).unwrap(), &files).unwrap();
    let chapters = page(work, 0, &body, &prefs).unwrap();
    assert_eq!(chapters.len(), 1);
    let chapter = &chapters[0];
    assert_eq!(chapter.action, Action::Play);
    let play = Load::Play(Box::new(chapter.clone()));
    let request = input(&prefs, work, &play).unwrap();
    assert_eq!(request["itemId"], chapter.id);
    let plan = free::remote_response(&free::Request::parse(&request).unwrap(), &files).unwrap();
    let playable = resolve(chapter.clone(), plan.clone()).unwrap();
    assert_eq!(
        playable.plan["streamUrl"],
        "https://ia800123.us.archive.org/0/items/reading/a.mp3"
    );
    #[cfg(not(target_family = "wasm"))]
    assert!(bluefin_universal::public_playback::Source::library(&playable.plan).is_ok());
    for url in [
        "https://example.org/0/items/reading/a.mp3",
        "https://ia800123.us.archive.org/0/items/other/a.mp3",
        "https://ia800123.us.archive.org/0/items/reading/a.mp3?token=x",
        "https://ia800123.us.archive.org/0/items/reading/..%2fa.mp3",
    ] {
        let mut changed = plan.clone();
        changed["streamUrl"] = url.into();
        assert!(resolve(chapter.clone(), changed).is_err());
    }
    let mut changed = plan;
    changed["item"]["license"]["url"] = "https://example.org".into();
    assert!(resolve(chapter.clone(), changed).is_err());
    body["items"][0]["license"]["url"] = "https://example.org/".into();
    assert!(page(work, 0, &body, &prefs).unwrap().is_empty());
    prefs.hidden.push(chapter.id.clone());
    assert!(input(&prefs, work, &play).is_err());
    prefs.hidden.clear();
    prefs.country = "unselected".into();
    assert!(input(&prefs, work, &Load::Page(0)).is_err());
}

#[cfg(not(target_family = "wasm"))]
#[test]
#[ignore = "checks live public editions with the publisher and requires BLUEFIN_TEST_NULL_AUDIO"]
fn live_archive_recording_and_reader() {
    use bluefin_catalog::{
        free_libraries_http::FreeLibraryClient, public_resources_http::PublicResourceClient,
    };
    use std::time::{Duration, Instant};
    assert!(std::env::var_os("BLUEFIN_TEST_NULL_AUDIO").is_some());
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let client = FreeLibraryClient::new().unwrap();
    let prefs = Availability {
        enabled: true,
        country: "US".into(),
        ..Default::default()
    };
    let dispatch = |value: &Value| {
        rt.block_on(client.dispatch(value)).unwrap_or_else(|e| {
            panic!(
                "{} for {} failed: {e}",
                value["operation"],
                value["archiveShelf"]
                    .as_str()
                    .or_else(|| value["parentItemId"].as_str())
                    .unwrap_or("selected chapter")
            )
        })
    };
    let query = |shelf| {
        let mut request = editions::request(&prefs, shelf, "", None).unwrap();
        request["query"] = "Pride and Prejudice".into();
        editions::convert(&prefs, shelf, None, &dispatch(&request))
            .unwrap()
            .0
    };
    let book = query(Shelf::Books)
        .into_iter()
        .find(|t| t.action == Action::Read)
        .unwrap();
    let body = dispatch(&prefs.book_request(&book).unwrap());
    let file = editions::transcript(&book, &body).unwrap();
    let response = rt
        .block_on(PublicResourceClient::new().read(&prefs.book_request(&file).unwrap()))
        .unwrap();
    let text = prefs.book_text(&file, &response).unwrap();
    assert!(text.len() > 1000);
    eprintln!("{} verified {} text bytes", book.id, text.len());
    let work = query(Shelf::Audiobooks)
        .into_iter()
        .find(|t| t.action == Action::Chapters)
        .unwrap();
    let body = dispatch(&input(&prefs, &work, &Load::Page(0)).unwrap());
    let mut chapters = page(&work, 0, &body, &prefs).unwrap();
    if let Some(next) = chapters.pop_if(|tile| tile.action == Action::Browse) {
        let offset = next.plan["offset"].as_u64().unwrap() as usize;
        let body = dispatch(&input(&prefs, &work, &Load::Page(offset)).unwrap());
        let more = page(&work, offset, &body, &prefs).unwrap();
        assert!(more.iter().any(
            |tile| tile.action == Action::Play && !chapters.iter().any(|old| old.id == tile.id)
        ));
        chapters.extend(more);
    }
    let first = chapters[0].clone();
    let plan = dispatch(&input(&prefs, &work, &Load::Play(Box::new(first.clone()))).unwrap());
    let tile = resolve(first, plan).unwrap();
    let player = host::Player::new(&tile).unwrap();
    let start = Instant::now();
    while player.0.snapshot().position < 1.0 {
        let state = player.0.snapshot();
        assert!(
            !state.finished && start.elapsed() < Duration::from_secs(30),
            "{}",
            state.message
        );
        std::thread::sleep(Duration::from_millis(100));
    }
    eprintln!(
        "{} · {} chapters · decoded {}",
        work.id,
        chapters.iter().filter(|t| t.action == Action::Play).count(),
        tile.title
    );
}
