use super::*;

macro_rules! fixture {
    ($name:literal) => {
        include_bytes!(concat!(
            "../../../../crates/bluefin-catalog/src/sports/discovery/fixtures/",
            $name,
            ".json"
        ))
    };
}
const NCAAW: &str = "espn:basketball:womens-college-basketball";
const CFB: &str = "espn:football:college-football";
const NOW: u64 = 1_795_000_000;
fn day() -> NaiveDate {
    "2026-11-29".parse().unwrap()
}
fn read(input: &Value, raw: &[u8]) -> Value {
    let v = bluefin_catalog::sports::complete(input, raw, NOW).unwrap();
    assert!(matches_selection(input, &v), "{input}");
    v
}
fn load(s: &mut Sports, raw: &[u8]) {
    let input = s.page.input(false);
    let v = read(&input, raw);
    s.load = false;
    s.receive(false, Ok(v));
    assert!(!s.failed);
}
fn selected(id: &str, raw: &[u8]) -> Sports {
    let mut s = Sports {
        day: Some(day()),
        active: true,
        ..Default::default()
    };
    s.start(Ok(Some(vec![id.into()])));
    load(&mut s, raw);
    let event_id = text(&s.page.base["events"][0], "id");
    s.push(event(&s.page.request, event_id));
    load(&mut s, raw);
    s
}
fn summary(id: &str, raw: &[u8], snapshot: &[u8]) -> Sports {
    let mut s = selected(id, raw);
    assert_eq!(s.page.operation(), CONTEST);
    let base = read(&s.page.input(false), raw);
    assert!(s.page.accept(base, false));
    assert_eq!(
        s.page.base["contest"]["detailCapabilities"]["summary"],
        true
    );
    // The reduced fixtures omit the endpoint slug and final status, as in
    // bluefin-catalog's parser tests. All scores and plays are from the capture.
    let mut data: Value = serde_json::from_slice(snapshot).unwrap();
    data["header"]["league"] =
        json!({"slug":CompetitionKey::parse(id).unwrap().slug,"name":s.label(id)});
    data["header"]["competitions"][0]["status"] = json!({"type":{"state":"post","completed":true}});
    let detail = read(&s.page.input(true), &serde_json::to_vec(&data).unwrap());
    s.receive(true, Ok(detail));
    assert!(!s.failed);
    s.load = false;
    s
}

#[test]
fn real_discovery_rows_and_names_use_the_selected_competition() {
    let mut s = Sports::default();
    s.start(Ok(Some(Vec::new())));
    load(&mut s, fixture!("sports-index"));
    assert_eq!(list(&s.page.base, "items").len(), 17);
    s.push(directory(Some("soccer")));
    load(&mut s, fixture!("soccer-directory"));
    assert!(!s.resolve.is_empty());
    assert!(s.page.page(1));
    assert!(
        bluefin_catalog::sports::prepare(&s.page.input(false)).unwrap()["url"]
            .as_str()
            .unwrap()
            .ends_with("page=2")
    );
    assert!(s.page.page(-1));
    let id = "espn:soccer:esp.1";
    let v = read(
        &json!({"operation":INFO,"competitionId":id}),
        fixture!("laliga-metadata"),
    );
    assert_eq!(v["competition"]["name"], "Spanish LALIGA");
    assert!(!matches_selection(
        &json!({"operation":INFO,"competitionId":"espn:soccer:eng.1"}),
        &v
    ));
    assert!(s.back());
    assert_eq!(s.page.base["kind"], "sports");
}
#[test]
fn league_favorites_survive_restart_and_failed_writes_are_atomic() {
    let mut s = Sports::default();
    s.start(Ok(Some(vec![
        "nba".into(),
        "espn:basketball:nba".into(),
        "../bad".into(),
        CFB.into(),
    ])));
    let mut disk = Vec::new();
    assert_eq!(s.favorites.len(), 2);
    s.save(&Command::Move(CFB.into(), -1), |v| {
        disk = v.to_owned();
        Ok(())
    });
    s.save(&Command::Favorite(NCAAW.into()), |v| {
        disk = v.to_owned();
        Ok(())
    });
    let mut restored = Sports::default();
    #[cfg(not(target_family = "wasm"))]
    {
        use bluefin_universal::public_preferences::Preferences;
        let prefs = Preferences {
            gpui_sports_order: Some(disk.clone()),
            ..Default::default()
        };
        let bytes = serde_json::to_vec(&prefs).unwrap();
        restored.start(Ok(Preferences::from_bytes(&bytes)
            .unwrap()
            .gpui_sports_order));
    }
    #[cfg(target_family = "wasm")]
    restored.start(Ok(Some(disk.clone())));
    assert_eq!(restored.page.request["competitionId"], CFB);
    assert_eq!(restored.favorites, s.favorites);
    restored.save(&Command::Favorite(CFB.into()), |_| Err("Full".into()));
    assert_eq!(restored.favorites, disk);
    assert_eq!(restored.notice, "Full");
    for key in disk {
        restored.save(&Command::Favorite(key), |_| Ok(()));
    }
    assert!(order(Some(restored.favorites)).is_empty());
    assert!(order(None).contains(&NCAAW.into()));
}
#[test]
fn game_details_keep_the_selected_teams_crests() {
    let mut s = summary(
        CFB,
        fixture!("college-football"),
        fixture!("college-football-summary"),
    );
    let mut incoming = s.page.summary.clone();
    let crest = "https://a.espncdn.com/i/teamlogos/ncaa/500/12.png";
    let other = "https://a.espncdn.com/i/teamlogos/ncaa/500/14.png";
    s.page.base["contest"]["participants"][0]["logo"] = json!(crest);
    incoming["contest"]["participants"][0]["logo"] = Value::Null;
    incoming["contest"]["participants"][1]["logo"] = json!(other);
    assert!(s.page.accept(incoming.clone(), true));
    assert!(s.allows_preview(crest) && s.allows_preview(other));
    s.page.base["identity"]["eventId"] = json!("other");
    assert!(s.page.accept(incoming, true));
    assert!(!s.allows_preview(crest));
    assert!(s.allows_preview(other));
}

#[test]
fn college_summaries_use_selected_pair_and_keep_plays_on_failure() {
    for (key, raw, detail, minimum) in [
        (
            CFB,
            fixture!("college-football").as_slice(),
            fixture!("college-football-summary").as_slice(),
            100,
        ),
        (
            NCAAW,
            fixture!("womens-basketball").as_slice(),
            fixture!("womens-basketball-summary").as_slice(),
            400,
        ),
    ] {
        let mut s = summary(key, raw, detail);
        let v = s.page.displayed().clone();
        let c = &v["contest"];
        let plays = list(c, "plays");
        assert!(plays.len() >= minimum);
        assert_eq!(plays.last().unwrap(), &c["latestPlay"]);
        assert!(!list(c, "stats").is_empty());
        assert!(c["participants"][0]["score"].is_string());
        let input = s.page.input(true);
        let mut other = input.clone();
        other["participantIds"].as_array_mut().unwrap().reverse();
        assert!(!matches_selection(&other, &v));
        let mut stale = v.clone();
        stale["fetchedAt"] = json!("2000-10-10T10:10:10Z");
        assert!(!s.page.accept(stale, true));
        s.receive(true, Err("Offline".into()));
        assert!(s.failed);
        assert_eq!(s.page.displayed(), &v);
        assert!(s.back());
        assert_eq!(s.page.operation(), BOARD);
        assert_eq!(s.page.request["competitionId"], key);
    }
}
#[test]
fn leaderboards_sessions_and_doubles_are_not_forced_into_a_team_pair() {
    let mut race = selected("espn:racing:f1", fixture!("racing"));
    assert_eq!(race.page.base["total"], 5);
    let id = text(&race.page.base["contests"][0], "id").to_string();
    race.open_contest(&id, false);
    assert!(race.page.request.get("participantIds").is_none());
    load(&mut race, fixture!("racing"));
    assert_eq!(list(&race.page.base["contest"], "participants").len(), 20);
    assert!(race.page.page(1));
    load(&mut race, fixture!("racing"));
    assert_eq!(list(&race.page.base["contest"], "participants").len(), 2);
    assert!(race.back());
    assert_eq!(race.page.operation(), EVENT);
    let mut tennis = selected("espn:tennis:atp", fixture!("tennis"));
    assert_eq!(tennis.page.base["total"], 30);
    let id = text(&tennis.page.base["contests"][0], "id").to_string();
    tennis.open_contest(&id, false);
    assert_eq!(tennis.page.request["participantIds"][0], "2725-2434");
    load(&mut tennis, fixture!("tennis"));
    let p = &tennis.page.base["contest"]["participants"][0];
    assert_eq!(p["kind"], "roster");
    assert_eq!(p["segments"][2]["tiebreak"], "4");
    let mut golf = selected("espn:golf:pga", fixture!("golf"));
    let mut all = std::collections::HashSet::new();
    loop {
        load(&mut golf, fixture!("golf"));
        for p in list(&golf.page.base["contest"], "participants") {
            assert!(all.insert(text(p, "id").to_owned()));
        }
        if !golf.page.page(1) {
            break;
        }
    }
    assert_eq!(
        all.len(),
        golf.page.base["contest"]["participantCount"]
            .as_u64()
            .unwrap() as usize
    );
    assert!(all.len() > 100);
}
#[test]
fn fresh_scores_stay_distinct_from_unreported_and_unsupported_data() {
    let mut s = Sports {
        active: true,
        day: Some(day()),
        ..Default::default()
    };
    for (id, raw, availability) in [
        ("espn:rugby:2009", fixture!("rugby").as_slice(), "ready"),
        (
            "espn:australian-football:afl",
            fixture!("afl").as_slice(),
            "ready",
        ),
        ("espn:mma:ufc", fixture!("mma").as_slice(), "ready"),
        ("espn:mma:ufc", fixture!("empty-mma").as_slice(), "empty"),
        (
            "espn:volleyball:womens-college-volleyball",
            fixture!("unsupported-volleyball").as_slice(),
            "unsupported",
        ),
    ] {
        s.select(id);
        load(&mut s, raw);
        assert_eq!(s.page.base["availability"], availability);
    }
    s.select(NCAAW);
    load(&mut s, fixture!("womens-basketball"));
    let logo = text(&s.page.base["events"][0]["participants"][0], "logo").to_owned();
    assert!(s.allows_preview(&logo), "{logo}");
    for invalid in [
        logo.replace("espncdn.com", "example.org"),
        format!("{logo}?url=x"),
        logo.replace("ncaa", ".."),
        logo.replace("500", "600"),
    ] {
        assert!(!s.allows_preview(&invalid));
    }
    let old = s.page.base.clone();
    s.select(CFB);
    s.receive(false, Ok(old));
    assert!(s.failed && s.page.base.is_null() && !s.allows_preview(&logo));
    let live = json!({"contest":{"status":{"state":"in"}}});
    assert_eq!(refresh_interval(&live, false), Some(15));
    assert_eq!(refresh_interval(&live, true), Some(45));
    assert_eq!(
        refresh_interval(&json!({"contest":{"status":{"state":"post"}}}), false),
        None
    );
}

#[cfg(feature = "render-tests")]
fn open_board(w: &mut Window, cx: &mut Context<Bluefin>, mode: &str, television: bool) -> Bluefin {
    let mut root = Bluefin::new(w, cx);
    root.television = television;
    root.appearance = Some(if television {
        WindowAppearance::Dark
    } else {
        WindowAppearance::Light
    });
    root.browse(Shelf::Sports);
    root.data_pending = false;
    root.error.clear();
    root.sports = summary(
        NCAAW,
        fixture!("womens-basketball"),
        fixture!("womens-basketball-summary"),
    );
    if mode != "plays" {
        assert!(root.sports.back());
        root.sports.load = false;
        root.sports.favorites = order(None);
        root.sports.page.focus.1 = root
            .sports
            .favorites
            .iter()
            .position(|id| id == NCAAW)
            .unwrap();
        root.sports
            .page
            .tabs
            .scroll_to_item(root.sports.page.focus.1);
    }
    if mode == "more" || mode == "edit" {
        root.sports.push(directory(None));
        load(&mut root.sports, fixture!("sports-index"));
        root.sports.page.editing = mode == "edit";
    }
    root
}

#[test]
#[cfg(feature = "render-tests")]
fn contest_actions_follow_the_connected_guide_and_recording_policy() {
    let mut app = gpui::HeadlessAppContext::new(gpui_platform::bench_text_system());
    let handle = app
        .open_window(size(px(390.), px(840.)), |w, cx| {
            cx.new(|cx| open_board(w, cx, "plays", false))
        })
        .unwrap();
    handle
        .update(&mut app, |root, _, cx| {
            let now = chrono::Utc::now();
            let start = now + chrono::Duration::hours(1);
            let end = start + chrono::Duration::hours(2);
            root.sports.page.summary = Value::Null;
            let game = &mut root.sports.page.base["contest"];
            game["date"] = json!(start.to_rfc3339());
            game["status"]["state"] = json!("pre");
            game["participants"][0]["name"] = json!("Blue Lake");
            game["participants"][1]["name"] = json!("Red City");
            assert_eq!(root.sports_start(),Some(start));
            let key = uuid::Uuid::from_u128(52);
            let action = Command::Broadcast(instance::LIBRARY.into(), key.to_string());
            let _ = root.sports_page(390., None, SILVER, cx);
            assert!(!root.sports.commands.iter().flatten().any(|c| c == &action));
            let item = bluefin_universal::protocol::Item {
                id: key,
                kind: "Program".into(),
                name: "Basketball".into(),
                channel_id: Some(uuid::Uuid::from_u128(53)),
                episode_title: Some("Blue Lake at Red City".into()),
                is_sports: Some(true),
                start_date: Some(start.to_rfc3339()),
                end_date: Some(end.to_rfc3339()),
                ..Default::default()
            };
            let t = root.library.retain_match(item, Shelf::Sports).unwrap();
            root.library.rows.push(t.clone());
            assert!(!root.recording_allowed(&t));
            root.library.recording = Some(true);
            assert!(root.recording_allowed(&t));
            let _ = root.sports_page(390., None, SILVER, cx);
            assert!(root.sports.commands.iter().flatten().any(|c| c == &action));
            root.sports_action(action.clone(), cx);
            assert_eq!(root.detail.as_ref().unwrap().id, t.id);
            root.close_detail();
            root.library = Default::default();
            let _ = root.sports_page(390., None, SILVER, cx);
            assert!(!root.sports.commands.iter().flatten().any(|c| c == &action));
            let projection = json!({"kind":"Program","key":key.to_string(),"title":t.title,
                "subtitle":"Local station","start":start.to_rfc3339(),"end":end.to_rfc3339(),"canRecord":"true"});
            root.attached.connected = true;
            root.attached.schedule.add_program(&projection);
            root.attached.rows.push(attached::decode(&projection,&None).unwrap());
            root.category = "Unrelated browse filter".into();
            let _ = root.sports_page(390.,None,SILVER,cx);
            let has = |cmd:Command| root.sports.commands.iter().flatten().any(|c| c==&cmd);
            assert!(has(Command::Broadcast(attached::SOURCE.into(),key.to_string())));
            assert!(root.recording_allowed(&root.attached.rows[0]));
            root.attached.rows[0].plan["signalState"] = json!("pending");
            let _ = root.sports_page(390., None, SILVER, cx);
            assert!(!root.sports.commands.iter().flatten().any(|command|
                matches!(command, Command::Broadcast(..))));
            // A stale command must not bypass the unavailable state.
            root.sports_action(Command::Broadcast(attached::SOURCE.into(), key.to_string()), cx);
            assert!(root.detail.is_none());
            root.attached.rows[0].plan["signalState"] = json!("available");
            let _ = root.sports_page(390., None, SILVER, cx);
            assert!(root.sports.commands.iter().flatten().any(|command|
                command == &Command::Broadcast(attached::SOURCE.into(), key.to_string())));
            root.sports.page.base["contest"]["status"]["state"] = json!("post");
            assert!(root.sports_start().is_none());
            let _ = root.sports_page(390.,None,SILVER,cx);
            assert!(!root.sports.commands.iter().flatten().any(|c| matches!(c,Command::Broadcast(..))));
            root.data_pending = false;
        })
        .unwrap();
}

// Run against anonymized guide/search responses and the corresponding scoreboards.
#[test]
#[cfg(feature = "render-tests")]
#[ignore = "requires a private guide and scoreboard replay directory"]
fn connected_guide_replay() {
    use bluefin_universal::protocol;
    use std::collections::BTreeSet;
    let dir = std::path::PathBuf::from(std::env::var_os("BLUEFIN_SPORTS_REPLAY").unwrap());
    let data: Value =
        serde_json::from_slice(&std::fs::read(dir.join("sports-replay.json")).unwrap()).unwrap();
    let mut app = gpui::HeadlessAppContext::new(gpui_platform::bench_text_system());
    let handle = app
        .open_window(size(px(1280.), px(720.)), |w, cx| {
            cx.new(|cx| open_board(w, cx, "board", false))
        })
        .unwrap();
    let mut checked = 0;
    let mut shown = 0;
    let mut searches = 0;
    for case in data.as_array().unwrap() {
        let guide = protocol::items(case["guide"].clone()).unwrap();
        handle
            .update(&mut app, |root, _, cx| {
                for game in list(case, "games") {
                    let expected: BTreeSet<_> = list(game, "ids")
                        .iter()
                        .map(|id| {
                            uuid::Uuid::parse_str(id.as_str().unwrap())
                                .unwrap()
                                .to_string()
                        })
                        .collect();
                    for name in ["home", "away"] {
                        let term = text(game, name);
                        for (index, response) in case["searches"][term]
                            .as_array()
                            .unwrap()
                            .iter()
                            .enumerate()
                        {
                            root.browse(Shelf::Search);
                            root.query = term.into();
                            root.finder.scope = if index == 0 {
                                search::Scope::All
                            } else {
                                search::Scope::Media(Shelf::Sports)
                            };
                            root.library = Default::default();
                            for item in protocol::items(response.clone()).unwrap() {
                                let t = root.library.retain_match(item, Shelf::Search).unwrap();
                                root.library.rows.push(t);
                            }
                            let result: BTreeSet<_> =
                                root.results().iter().map(|t| t.id.clone()).collect();
                            assert!(
                                expected.is_subset(&result),
                                "missing search results for {name}"
                            );
                            searches += 1;
                        }
                    }
                    root.browse(Shelf::Sports);
                    root.library = Default::default();
                    root.library.recording = case["dvr"].as_bool();
                    for item in guide.iter().cloned() {
                        let t = root.library.retain_match(item, Shelf::Sports).unwrap();
                        root.library.rows.push(t);
                    }
                    let d = text(game, "day");
                    let raw = std::fs::read(dir.join(format!("{d}.json"))).unwrap();
                    let id = text(game, "id");
                    let competition = case["competition"].as_str().unwrap_or("espn:football:nfl");
                    let mut sports = Sports {
                        day: Some(d.parse().unwrap()),
                        active: true,
                        ..Default::default()
                    };
                    sports.start(Ok(Some(vec![competition.into()])));
                    load(&mut sports, &raw);
                    root.sports = sports;
                    let _ = root.sports_page(1280., None, SILVER, cx);
                    let command = Command::Event(id.into());
                    assert!(
                        root.sports.commands.iter().flatten().any(|c| c == &command),
                        "missing event {id}"
                    );
                    root.sports_action(command, cx);
                    load(&mut root.sports, &raw);
                    assert_eq!(root.sports.page.operation(), CONTEST);
                    load(&mut root.sports, &raw);
                    for width in [390., 1280.] {
                        let _ = root.sports_page(width, None, SILVER, cx);
                        let buttons: BTreeSet<_> = root
                            .sports
                            .commands
                            .iter()
                            .flatten()
                            .filter_map(|c| match c {
                                Command::Broadcast(source, id) if source == instance::LIBRARY => {
                                    Some(id.clone())
                                }
                                _ => None,
                            })
                            .collect();
                        assert_eq!(buttons, expected, "guide mismatch {id} at {width}");
                        if competition == "espn:football:nfl" {
                            let providers: Vec<_> = root
                                .sports
                                .commands
                                .iter()
                                .flatten()
                                .filter_map(|cmd| match cmd {
                                    Command::Provider(link) => Some(link),
                                    _ => None,
                                })
                                .collect();
                            assert!(
                                providers
                                    .iter()
                                    .any(|l| l.url == "https://www.nfl.com/ways-to-watch")
                            );
                            let offers = list(&root.sports.page.base["coverage"], "offers");
                            if let Some(url) = offers.iter().find_map(|offer| {
                                bluefin_catalog::sports::provider_event_page(
                                    "nfl",
                                    id,
                                    text(offer, "broadcaster"),
                                    offer["reportedCountry"].as_str(),
                                )
                            }) {
                                // A provider home page alone no longer suffices for a mapped game.
                                assert!(providers.iter().any(|l| {
                                    l.action == "Open game on Prime Video" && l.url == url
                                }), "missing direct provider page for {id} at {width}");
                            } else if !offers.is_empty() {
                                assert!(providers.iter().any(|l| l.action == "Open provider"));
                            }
                        }
                        checked += 1;
                        shown += buttons.len();
                    }
                    for id in expected {
                        let tile = root.results().into_iter().find(|t| t.id == id).unwrap();
                        assert!(root.airing_now(tile) || root.future_show(tile));
                        assert_eq!(root.recording_allowed(tile), case["dvr"] == true);
                        if root.future_show(tile) {
                            root.sports_action(
                                Command::Broadcast(instance::LIBRARY.into(), id.clone()),
                                cx,
                            );
                            assert_eq!(root.detail.as_ref().map(|d| &d.id), Some(&id));
                            root.close_detail();
                        }
                    }
                }
                root.data_pending = false;
            })
            .unwrap();
    }
    assert!(checked > 0 && searches > 0);
    eprintln!("Verified {searches} searches, {checked} game views, {shown} source buttons");
}

#[test]
#[cfg(feature = "render-tests")]
fn remote_select_opens_the_focused_game_and_back_restores_the_board() {
    let mut app = gpui::HeadlessAppContext::new(gpui_platform::bench_text_system());
    let handle = app
        .open_window(size(px(1280.), px(720.)), |w, cx| {
            cx.new(|cx| open_board(w, cx, "board", true))
        })
        .unwrap();
    app.update_window(handle.into(), |_, w, cx| w.draw(cx).clear(cx))
        .unwrap();
    handle
        .update(&mut app, |root, _, cx| {
            let s = &root.sports;
            assert_eq!(s.commands[0].last(), Some(&Command::More));
            let first = list(&s.page.base, "events")[0].clone();
            for _ in 0..3 {
                root.sports_key("down", cx);
            }
            let focus = root.sports.page.focus;
            assert_eq!(
                root.sports.commands[focus.0][focus.1],
                Command::Event(text(&first, "id").to_owned())
            );
            root.sports.page.base["events"]
                .as_array_mut()
                .unwrap()
                .reverse();
            let _ = root.sports_page(1280., None, SILVER, cx);
            assert_eq!(root.sports.page.focus.1, 1);
            root.sports.page.base["events"]
                .as_array_mut()
                .unwrap()
                .reverse();
            let _ = root.sports_page(1280., None, SILVER, cx);
            assert_eq!(root.sports.page.focus, focus);
            root.sports_key("right", cx);
            assert_eq!(root.sports.page.focus.1, 1);
            root.sports_key("left", cx);
            root.sports_key("enter", cx);
            assert_eq!(root.sports.page.request["eventId"], first["id"]);
            load(&mut root.sports, fixture!("womens-basketball"));
            assert_eq!(root.sports.page.operation(), CONTEST);
            root.sports_key("escape", cx);
            assert_eq!(root.sports.page.focus, focus);
            assert_eq!(root.sports.page.operation(), BOARD);
            root.data_pending = false;
        })
        .unwrap();
}

#[test]
#[cfg(feature = "render-tests")]
#[ignore = "requires a WGPU adapter and BLUEFIN_RENDER_DIR"]
fn capture_sports() {
    let folder = std::path::PathBuf::from(std::env::var_os("BLUEFIN_RENDER_DIR").unwrap());
    let mut app = gpui::HeadlessAppContext::with_platform(
        gpui_platform::bench_text_system(),
        Arc::new(()),
        gpui_platform::current_headless_renderer,
    );
    for (device, w, h, tv) in [("phone", 390., 844., false), ("tv", 1280., 720., true)] {
        for mode in ["board", "plays", "more", "edit"] {
            let handle = app
                .open_window(size(px(w), px(h)), |win, cx| {
                    cx.new(|cx| open_board(win, cx, mode, tv))
                })
                .unwrap();
            app.run_until_parked();
            let image = app.capture_screenshot(handle.into()).unwrap();
            image
                .save(folder.join(format!("sports-{device}-{mode}.png")))
                .unwrap();
            handle
                .update(&mut app, |root, _, _| {
                    let s = &root.sports;
                    assert!(s.commands.len() > 4);
                    if mode == "board" {
                        let f = s.page.tabs.bounds_for_item(s.page.focus.1).unwrap();
                        let rect = s.page.tabs.bounds();
                        let x = f.origin.x + s.page.tabs.offset().x;
                        assert!(
                            x >= rect.left() - px(1.) && x + f.size.width <= rect.right() + px(1.),
                            "{device} {f:?}, viewport {rect:?}, x {x:?}"
                        );
                    }
                })
                .unwrap();
        }
    }
}

#[cfg(feature = "render-tests")]
#[test]
#[ignore = "requires a WGPU adapter"]
fn court_position_matches_the_measured_location_after_layout() {
    struct Court;
    impl gpui::Render for Court {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let c = json!({"status":{"state":"in"},"plays":[{"location":[250,750]}]});
            div()
                .size_full()
                .bg(rgb(NAVY))
                .child(field::render("basketball", &c, false).unwrap())
        }
    }
    let mut app = gpui::HeadlessAppContext::with_platform(
        gpui_platform::bench_text_system(),
        Arc::new(()),
        gpui_platform::current_headless_renderer,
    );
    let handle = app
        .open_window(size(px(480.), px(320.)), |_, cx| cx.new(|_| Court))
        .unwrap();
    let image = app.capture_screenshot(handle.into()).unwrap();
    // The court is 456 by 228 logical pixels, with 12px insets.
    let scale = image.width() as f32 / 480.;
    let sample = |x: f32, y: f32| image.get_pixel((x * scale) as u32, (y * scale) as u32).0;
    let floor = sample(126., 150.);
    let marker = sample(126., 183.);
    assert!(
        marker[0] > floor[0] && marker[1] > floor[1],
        "{marker:?}, floor {floor:?}"
    );
}
