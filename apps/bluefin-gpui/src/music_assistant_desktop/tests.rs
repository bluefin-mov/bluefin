use super::*;
use bluefin_contract::music_services::{ImportFormat, ImportRequest, import_playlist};
use std::{
    io::{BufRead, BufReader, Read, Write},
    net::TcpListener,
    thread,
    time::Instant,
};

const TOKEN: &str = "synthetic-test-value";

fn runtime() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
}

fn example_song() -> Value {
    json!({"uri":"library://track/42","item_id":"42","media_type":"track","name":"Fixture",
        "provider":"library","duration":203.5,"artists":[{"name":"Ångström"}],"album":{"name":"Original"},
        "provider_mappings":[{"url":"https://example.invalid/private","private_data":"private-field"}],
        "external_ids":[["isrc","USAAA0100001"],["other","private-field"]],
        "metadata":{"explicit":false,"description":"private-field"}})
}

fn schema() -> Value {
    let mut rows = vec![];
    for command in [
        Players, Favorites, Search, Playlists, Entries, Queue, Items, Media, Up, Down, Jump,
        MoveNext, Remove, Like, Unlike,
    ]
    .into_iter()
    .chain(Command::CONTROLS.map(|(op, _)| op))
    {
        let (name, args) = command.spec();
        rows.push(json!({"command":name,"parameters":args.iter().map(|arg|json!({"name":arg,"required":false})).collect::<Vec<_>>()}));
    }
    Value::Array(rows)
}

#[test]
fn address_token_and_fixed_routes() {
    for raw in [
        "http://localhost/",
        "https:///host",
        "https://@host",
        "https://u:p@host",
        "https://host?a=1",
        "https://host#fragment",
        "https://host/p/../api",
        "https://host/%2fother",
        "https://host:0",
        "https://host\\other",
        "https://ho\nst",
    ] {
        assert!(endpoint(raw).is_err());
    }
    let url = endpoint("https://music.example.org:8443/ma").unwrap();
    assert_eq!(
        url.join("auth/me").unwrap().as_str(),
        "https://music.example.org:8443/ma/auth/me"
    );
    assert!(valid_token(TOKEN));
    assert!(!valid_token("bad\r\nvalue"));
    assert!(!valid_token(&"a".repeat(4097)));
    assert!(includes_secret(&json!({"tracks":[{"name":TOKEN}]}), TOKEN));
    assert_eq!(Mode::Play.option(), "play");
    assert_eq!(Mode::Next.option(), "next");
    assert_eq!(Mode::Add.option(), "add");
}

#[test]
fn malformed_or_ambiguous_schema_cannot_enable_a_command() {
    let mut rows = schema();
    let ok = capabilities(&rows).unwrap();
    for op in [
        Tracks, Search, Favorites, Entries, Jump, Media, Unlike, Pause, Up,
    ] {
        assert!(ok.contains(&op));
    }
    rows[2]["parameters"][3]["name"] = json!("providers");
    rows[4]["parameters"]
        .as_array_mut()
        .unwrap()
        .push(json!({"name":"user_id","required":true}));
    let duplicate = rows[7].clone();
    rows.as_array_mut().unwrap().push(duplicate);
    let reduced = capabilities(&rows).unwrap();
    for op in [Search, Entries, Media] {
        assert!(!reduced.contains(&op));
    }
    rows[0]["parameters"][1]["name"] = json!("return_unavailable");
    assert!(capabilities(&rows).is_err());
    assert!(capabilities(&Value::Array(vec![Value::Null; 2049])).is_err());
}

#[test]
fn selection_excludes_cross_provider_uris_broad_private_and_hidden_players() {
    let mut track = example_song();
    assert_eq!(song(&track).unwrap().id, 42);
    for raw in [
        "https://example.org/track/42",
        "file://track/42",
        "library://track/https://host",
        "library://track/-1",
        "library://track/43",
        "library://track/42?x",
        "library://playlist/42",
    ] {
        track["uri"] = json!(raw);
        assert!(song(&track).is_err());
    }
    for id in [
        "*",
        "ALL",
        "a,b",
        "room*",
        "../",
        "https://example.org",
        "room\n",
    ] {
        assert!(parse_players(&json!([{"available":true,"player_id":id}])).is_err());
    }
    let player = json!({"player_id":"room","name":"Room","available":true,"volume_level":23});
    let list = parse_players(
        &json!([player,{"available":true,"private":true},{"available":true,"hide_in_ui":true},
        {"available":true,"enabled":false},{"available":false}]),
    )
    .unwrap();
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].volume, Some(23));
    assert!(parse_players(&json!([player, player])).is_err());
    assert!(parse_players(&Value::Array(vec![Value::Null; 201])).is_err());
}

#[test]
fn current_item_is_independent_from_the_bounded_queue_page() {
    let items = Value::Array(
        (0..67)
            .map(|i| json!({"queue_item_id":format!("entry-{i}"),"name":format!("Item {i}")}))
            .collect(),
    );
    let now = queue(
        &json!({"state":"playing","current_item":items[63]}),
        &items,
        Some(30),
    )
    .unwrap();
    assert_eq!(now.current, "Item 63");
    assert_eq!(now.items.len(), 50);
    assert!(!now.items.iter().any(|entry| entry.current));
    assert!(queue(&json!({}), &json!([items[0], items[0]]), None).is_err());
    let now = queue(
        &json!({"state":"paused","current_item":items[3]}),
        &items,
        None,
    )
    .unwrap();
    assert!(now.items[3].current);
}

#[test]
fn metadata_only_keeps_order_repeats_and_accounts_for_skipped_items() {
    let song = example_song();
    let mut other = song.clone();
    other["name"] = json!("Second");
    let data = json!([song,{"media_type":"radio"},other,
        {"media_type":"track","name":"file:///private","artists":[{"name":"Artist"}]},song]);
    let text = project(
        "Small selection",
        data.as_array().unwrap().iter().map(metadata).collect(),
    )
    .unwrap();
    for word in [
        "provider",
        "library://",
        "private-field",
        "https://",
        "file:",
    ] {
        assert!(!text.contains(word));
    }
    let imported = import_playlist(&ImportRequest {
        format: ImportFormat::Json,
        text,
    })
    .unwrap();
    assert_eq!(imported.name, "Small selection");
    assert_eq!(imported.tracks.len(), 3);
    assert_eq!(imported.skipped, 2);
    assert_eq!(imported.tracks[0].title, imported.tracks[2].title);
    assert_ne!(imported.tracks[0].id, imported.tracks[2].id);
    assert_eq!(imported.tracks[1].title, "Second");
    assert_eq!(imported.tracks[0].artists, ["Ångström"]);
    assert_eq!(imported.tracks[0].isrc.as_deref(), Some("USAAA0100001"));
    assert_eq!(imported.tracks[0].duration_ms, Some(203500));
    assert!(project("Empty", vec![]).is_err());
    assert!(project("Too long", vec![None; 201]).is_err());
}

fn info() -> Value {
    json!({"server_id":"original","name":"Test server"})
}
fn me() -> Value {
    json!({"user_id":"listener","enabled":true,"username":"Test account"})
}

// A disposable loopback transport below the production HTTPS gate. Verify
// actual wire headers and command bodies without a user's server or speaker.
fn fixture(replies: Vec<Value>) -> (Server, thread::JoinHandle<Vec<Value>>) {
    let socket = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = Url::parse(&format!("http://{}/ma/", socket.local_addr().unwrap())).unwrap();
    socket.set_nonblocking(true).unwrap();
    let worker = thread::spawn(move || {
        let mut commands = vec![];
        for reply in replies {
            let deadline = Instant::now() + Duration::from_secs(8);
            let mut stream = loop {
                match socket.accept() {
                    Ok((stream, _)) => break stream,
                    Err(error)
                        if error.kind() == std::io::ErrorKind::WouldBlock
                            && Instant::now() < deadline =>
                    {
                        thread::sleep(Duration::from_millis(2))
                    }
                    _ => panic!("Missing fixture request"),
                }
            };
            stream
                .set_read_timeout(Some(Duration::from_secs(3)))
                .unwrap();
            let mut reader = BufReader::new(&stream);
            let mut lines = Vec::new();
            loop {
                let mut line = String::new();
                assert_ne!(reader.read_line(&mut line).unwrap(), 0);
                if line == "\r\n" {
                    break;
                }
                lines.push(line.trim().to_ascii_lowercase());
            }
            let path = lines[0].split_whitespace().nth(1).unwrap();
            if path.starts_with("/ma/items?") {
                assert!(path.contains("searchterm=fixture"));
                assert!(!path.contains("private-field"));
                assert!(lines.iter().any(|h| h.contains("synthetic-owner")));
                assert!(!lines.iter().any(|h| h.contains(TOKEN)));
            } else {
                assert!(matches!(
                    path,
                    "/ma/info" | "/ma/auth/me" | "/ma/api-docs/commands.json" | "/ma/api"
                ));
                assert_eq!(
                    lines
                        .iter()
                        .any(|h| h == &format!("authorization: bearer {TOKEN}")),
                    path != "/ma/info"
                );
                assert!(!lines.iter().any(|h| h.contains("synthetic-owner")));
            }
            if path == "/ma/api" {
                assert!(lines[0].starts_with("post "));
                let len: usize = lines
                    .iter()
                    .find_map(|s| s.strip_prefix("content-length: "))
                    .unwrap()
                    .parse()
                    .unwrap();
                let mut body = vec![0; len];
                reader.read_exact(&mut body).unwrap();
                let message: Value = serde_json::from_slice(&body).unwrap();
                assert!(message["args"].get("user_id").is_none());
                assert!(message["args"].get("user").is_none());
                assert!(message["args"].get("kwargs").is_none());
                assert!(!message.to_string().contains(TOKEN));
                commands.push(message);
            } else {
                assert!(lines[0].starts_with("get "));
            }
            let body = reply.to_string();
            write!(
                stream,
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            )
            .unwrap();
        }
        commands
    });
    let server = Server {
        base,
        id: "original".into(),
        name: "Test server".into(),
        client: Client::builder()
            .no_proxy()
            .redirect(redirect::Policy::none())
            .retry(retry::never())
            .build()
            .unwrap(),
    };
    (server, worker)
}

#[test]
fn identity_changes_stop_before_library_or_playback() {
    runtime().block_on(async {
        for replies in [
            vec![json!({"server_id":"other"})],
            vec![info(), json!({"enabled":false})],
        ] {
            let (server, worker) = fixture(replies);
            assert!(matches!(
                server.connect(Zeroizing::new(TOKEN.into())).await,
                Err(SIGN_IN)
            ));
            assert!(worker.join().unwrap().is_empty());
        }
        let (server, worker) = fixture(vec![
            info(),
            me(),
            schema(),
            info(),
            json!({"user_id":"other","username":"Other","enabled":true}),
        ]);
        let account = server.connect(Zeroizing::new(TOKEN.into())).await.unwrap();
        assert!(matches!(
            account
                .import(Playlist {
                    id: 1,
                    name: "Test".into()
                })
                .await,
            Err(SIGN_IN)
        ));
        assert!(worker.join().unwrap().is_empty());
    })
}

#[test]
fn authenticated_selection_and_mutation_are_bound_to_the_player_and_library() {
    runtime().block_on(async {
        let players=json!([{"available":true,"player_id":"room","name":"Room","volume_level":24}]);
        let active=json!({"queue_id":"room","state":"playing","current_item":{"queue_item_id":"abc","name":"Fixture"}});
        let track=example_song();
        let (server,worker)=fixture(vec![info(),me(),schema(),players.clone(),json!({"tracks":[track]}),
            info(),me(),players.clone(),active.clone(),Value::Null,players.clone(),active.clone(),json!([active["current_item"]]),
            json!([{"item_id":"12","provider":"library","media_type":"playlist","name":"List"}]),
            info(),me(),json!([track]),json!([track]),json!([]),json!([track,track]),json!([]),
            info(),me(),players.clone(),active.clone(),json!({"unexpected":true}),
            info(),me(),players,json!({"queue_id":"other-room"})]);
        let account=server.connect(Zeroizing::new(TOKEN.into())).await.unwrap();
        let player=account.players().await.unwrap().remove(0);
        let page=account.songs(0,"Fixture",false).await.unwrap();
        assert!(!page.more);
        let now=account.change(&player,Change::Track(page.rows[0].clone(),Mode::Next)).await.unwrap();
        assert!(now.items[0].current);
        let list=account.playlists(0).await.unwrap().rows.remove(0);
        assert!(account.import(list).await.unwrap().contains("Fixture"));
        assert!(matches!(account.change(&player,Change::Control(Pause)).await,Err(UNCERTAIN)));
        assert!(account.change(&player,Change::Control(Stop)).await.is_err());
        let cmds=worker.join().unwrap();
        let args=|name:&str|cmds.iter().find(|cmd|cmd["command"]==name).unwrap()["args"].clone();
        assert_eq!(args("music/search"),json!({"search_query":"Fixture","media_types":["track"],"limit":25,"library_only":true}));
        assert_eq!(args("player_queues/play_media"),json!({"queue_id":"room","media":"library://track/42","option":"next"}));
        assert_eq!(args("music/playlists/playlist_tracks"),json!({"item_id":"12","provider_instance_id_or_domain":"library","limit":50,"offset":0}));
        assert_eq!(cmds.iter().filter(|cmd|cmd["command"]=="player_queues/pause").count(),1);
        assert!(!cmds.iter().any(|cmd|cmd["command"]=="player_queues/stop"));
    })
}

#[cfg(feature = "render-tests")]
#[test]
fn desktop_panel_masks_paste_fences_relogin_and_drops_old_callbacks() {
    use super::super::{Bluefin, Event, Reply, Shelf, Tab};
    use bluefin_universal::protocol::Session;
    use gpui::{AppContext, ClipboardItem, HeadlessAppContext, KeyDownEvent, Keystroke, px, size};
    use std::sync::Arc;
    let output = std::env::var_os("BLUEFIN_RENDER_DIR").map(std::path::PathBuf::from);
    let mut app = if output.is_some() {
        HeadlessAppContext::with_platform(
            gpui_platform::bench_text_system(),
            Arc::new(()),
            gpui_platform::current_headless_renderer,
        )
    } else {
        HeadlessAppContext::new(gpui_platform::bench_text_system())
    };
    for narrow in [false, true] {
        app.update(|cx| cx.set_reduce_motion(narrow));
        let window = app
            .open_window(
                size(px(if narrow { 410. } else { 1000. }), px(680.)),
                |w, cx| {
                    cx.new(|cx| {
                        let mut root = Bluefin::new(w, cx);
                        root.data_pending = false;
                        root.shelf = Shelf::Music;
                        root.library.session = Some(Session {
                            base: Url::parse("https://bluefin.example/").unwrap(),
                            token: "synthetic-owner".into(),
                            user: uuid::Uuid::from_u128(1),
                        });
                        root.query = "existing library search".into();
                        root.open_music_assistant(w, cx);
                        root
                    })
                },
            )
            .unwrap();
        let draw = |app: &mut HeadlessAppContext, stage: &str| {
            app.run_until_parked();
            app.update_window(window.into(), |_, w, cx| w.draw(cx).clear(cx))
                .unwrap();
            if let Some(dir) = &output {
                let kind = if narrow { "narrow" } else { "wide" };
                app.capture_screenshot(window.into())
                    .unwrap()
                    .save(dir.join(format!("ma-{kind}-{stage}.png")))
                    .unwrap();
            }
        };
        draw(&mut app, "address");
        window
            .update(&mut app, |root, _, cx| {
                let panel = root.ma_current().unwrap();
                panel.server = Some(Server {
                    base: endpoint("https://music.example/").unwrap(),
                    client: http().unwrap(),
                    id: "original".into(),
                    name: "Test server".into(),
                });
                let rev = panel.revision;
                cx.write_to_clipboard(ClipboardItem::new_string(TOKEN.into()));
                root.ma_event(rev, Event::Paste, cx);
                assert_eq!(root.query, "existing library search");
                let panel = root.ma_current().unwrap();
                assert!(!panel.token.is_empty());
                assert!(!panel.editing());
                assert!(panel.input.read(cx).value.is_empty());
            })
            .unwrap();
        draw(&mut app, "token");
        window
            .update(&mut app, |root, _, cx| {
                let panel = root.ma_current().unwrap();
                panel.account = Some(Arc::new(Account {
                    server: panel.server.clone().unwrap(),
                    token: std::mem::take(&mut panel.token),
                    user_id: "listener".into(),
                    user: "Test account".into(),
                    supported: capabilities(&schema()).unwrap(),
                }));
                panel.now = Some(
                    queue(
                        &json!({"state":"playing", "current_item":{"queue_item_id":"a","name":"One"}}),
                        &json!([{"queue_item_id":"a","name":"One"}]),
                        Some(50),
                    )
                    .unwrap(),
                );
                panel.player = Some(Player {
                    id: "room".into(),
                    name: "Room".into(),
                    volume: Some(50),
                });
                panel.tab = Tab::Songs;
                panel.songs = Some(Page {
                    offset: 0,
                    more: false,
                    rows: vec![song(&example_song()).unwrap()],
                });
                assert!(panel.editing());
                panel.handle(Event::Paste, cx);
                assert!(panel.input.read(cx).value.is_empty());
                panel.status.clear();
                cx.notify();
            })
            .unwrap();
        draw(&mut app, "songs");
        window
            .update(&mut app, |root, w, cx| {
                let panel = root.ma_current().unwrap();
                let old = panel.revision;
                panel.start("Test", cx, async { Ok(Reply::Import("stale".into())) });
                root.library.session.as_mut().unwrap().token = "new-session".into();
                assert!(root.music_assistant_surface(w, cx).is_none());
                assert!(!root.music_import.busy());
                root.open_music_assistant(w, cx);
                root.ma_event(old, Event::Close, cx);
                assert!(root.ma_current().is_some());
                root.ma_key(
                    &KeyDownEvent {
                        keystroke: Keystroke::parse("escape").unwrap(),
                        is_held: false,
                        prefer_character_input: false,
                    },
                    w,
                    cx,
                );
                assert!(root.ma_current().is_none());
                root.open_music_assistant(w, cx);
                root.shelf = Shelf::Sources;
                assert!(root.ma_current().is_none());
            })
            .unwrap();
    }
}

// Optional qualification against a disposable server bound to loopback.
// This test never uses a user-supplied endpoint, credential or command.
#[test]
#[ignore = "requires isolated loopback Music Assistant HTTPS fixture and test CA"]
fn verified_loopback_https() {
    let port = std::env::var("BLUEFIN_MA_FIXTURE_PORT")
        .unwrap()
        .parse::<u16>()
        .unwrap();
    runtime().block_on(async {
        let base = format!("https://127.0.0.1:{port}/");
        for path in ["redirect", "oversized", "malformed"] {
            assert!(Server::probe(format!("{base}{path}")).await.is_err());
        }
        let server = Server::probe(format!("{base}ma")).await.unwrap();
        let account = server.connect(Zeroizing::new(TOKEN.into())).await.unwrap();
        let player = account.players().await.unwrap().remove(0);
        let song = account.songs(0, "", false).await.unwrap().rows.remove(0);
        let _ = account.songs(0, "Fixture", false).await.unwrap();
        let _ = account.songs(0, "", true).await.unwrap();
        account.favorite(&song).await.unwrap();
        let mut now = account.now(&player).await.unwrap();
        for mode in [Mode::Play, Mode::Next, Mode::Add] {
            now = account
                .change(&player, Change::Track(song.clone(), mode))
                .await
                .unwrap();
        }
        for op in [Pause, Resume, Previous, Next, Stop, Down, Up] {
            now = account.change(&player, Change::Control(op)).await.unwrap();
        }
        for op in [Jump, MoveNext, Remove] {
            now = account
                .change(&player, Change::Item(now.items[0].clone(), op))
                .await
                .unwrap();
        }
        let list = account.playlists(0).await.unwrap().rows.remove(0);
        let raw = account.import(list).await.unwrap();
        let parsed: Value = serde_json::from_str(&raw).unwrap();
        assert_eq!(parsed["tracks"].as_array().unwrap().len(), 3);
        assert_eq!(parsed["tracks"][1]["title"], "Middle");
    });
}

#[cfg(feature = "render-tests")]
#[test]
fn selecting_a_playlist_hands_off_to_bluefin_preview_in_the_same_account() {
    use super::super::{Bluefin, Event, Shelf, Tab};
    use bluefin_universal::protocol::Session;
    use gpui::{AppContext, HeadlessAppContext, px, size};
    let mut app = HeadlessAppContext::new(gpui_platform::bench_text_system());
    let window = app
        .open_window(size(px(760.), px(640.)), |w, cx| {
            cx.new(|cx| {
                let mut root = Bluefin::new(w, cx);
                root.data_pending = false;
                root
            })
        })
        .unwrap();
    let (source, ma) = fixture(vec![
        info(),
        me(),
        json!([example_song()]),
        json!([]),
        json!([example_song()]),
        json!([]),
    ]);
    let match_row = json!({"Type":"Audio","Id":"00000000-0000-0000-0000-000000000003",
        "Name":"Fixture","Artists":["Ångström"],"Album":"Original","RunTimeTicks":2035000000u64});
    let (library, destination) = fixture(vec![json!({"Items":[match_row],"TotalRecordCount":1})]);
    window
        .update(&mut app, |root, w, cx| {
            root.shelf = Shelf::Sources;
            root.library.session = Some(Session {
                base: library.base,
                token: "synthetic-owner".into(),
                user: uuid::Uuid::from_u128(1),
            });
            root.open_music_assistant(w, cx);
            let p = root.ma_current().unwrap();
            p.server = Some(source.clone());
            p.account = Some(std::sync::Arc::new(Account {
                server: source,
                user: "Test account".into(),
                user_id: "listener".into(),
                token: Zeroizing::new(TOKEN.into()),
                supported: capabilities(&schema()).unwrap(),
            }));
            p.tab = Tab::Playlists;
            p.lists = Some(Page {
                rows: vec![Playlist {
                    id: 12,
                    name: "Selected list".into(),
                }],
                offset: 0,
                more: false,
            });
            let revision = p.revision;
            root.ma_event(revision, Event::Import(0), cx);
        })
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(8);
    loop {
        let finished = window
            .update(&mut app, |root, w, cx| {
                root.music_assistant_surface(w, cx);
                root.data_pending = false;
                root.poll_music_import();
                if root.music_assistant.0.is_some() || root.music_import.busy() {
                    return false;
                }
                assert_eq!(root.shelf, Shelf::Music);
                assert!(
                    root.music_import
                        .notice
                        .contains("Selected list · 1 matched")
                );
                true
            })
            .unwrap();
        if finished {
            break;
        }
        assert!(Instant::now() < deadline, "No Bluefin playlist preview");
        thread::sleep(Duration::from_millis(4));
    }
    assert_eq!(ma.join().unwrap().len(), 4);
    assert!(destination.join().unwrap().is_empty());
}

fn full_list_schema() -> Value {
    let mut description = schema();
    for i in [1, 3] {
        description[i]["parameters"]
            .as_array_mut()
            .unwrap()
            .push(json!({"name":"kwargs","required":true,"type":"Any"}));
    }
    description[4]["parameters"] = json!([
        {"name":"item_id","required":true},{"name":"provider_instance_id_or_domain","required":true},
        {"name":"force_refresh","required":false},{"name":"allow_dynamic_tracks","required":false}
    ]);
    description
}

#[test]
fn legacy_library_signature_accepts_only_the_known_variadic_parameter() {
    let mut description = full_list_schema();
    let supported = capabilities(&description).unwrap();
    assert!(supported.contains(&FullEntries) && !supported.contains(&Entries));
    assert!(supported.contains(&Playlists) && supported.contains(&Tracks));
    description[4]["parameters"]
        .as_array_mut()
        .unwrap()
        .push(json!({"name":"limit","required":false}));
    let partial = capabilities(&description).unwrap();
    assert!(!partial.contains(&Entries) && !partial.contains(&FullEntries));
    description[1]["parameters"][3]["type"] = json!("string");
    assert!(capabilities(&description).is_err());
}

#[test]
fn full_list_and_paged_imports_refuse_overflow_replayed_pages_and_order_changes() {
    runtime().block_on(async {
        let a = example_song();
        let mut b = a.clone();
        b["name"] = json!("Other");
        let page = Value::Array(vec![a.clone(); 50]);
        let assigned = json!([{"position":1,"media_type":"track"}]);
        for (description, replies, expected) in [
            (
                full_list_schema(),
                vec![Value::Array(vec![a.clone(); 201])],
                LIST_SIZE,
            ),
            (
                schema(),
                vec![page.clone(), page.clone(), page.clone(), page, json!([a])],
                LIST_SIZE,
            ),
            (schema(), vec![assigned.clone(), assigned], CHANGED),
            (
                schema(),
                vec![json!([a, b]), json!([]), json!([b, a]), json!([])],
                CHANGED,
            ),
        ] {
            let (server, worker) =
                fixture([vec![info(), me(), description, info(), me()], replies].concat());
            let account = server.connect(Zeroizing::new(TOKEN.into())).await.unwrap();
            assert_eq!(
                account
                    .import(Playlist {
                        id: 1,
                        name: "List".into()
                    })
                    .await
                    .unwrap_err(),
                expected
            );
            worker.join().unwrap();
        }
        let (server, worker) = fixture(vec![
            info(),
            me(),
            full_list_schema(),
            info(),
            me(),
            json!([a, a]),
        ]);
        let account = server.connect(Zeroizing::new(TOKEN.into())).await.unwrap();
        let text = account
            .import(Playlist {
                id: 1,
                name: "List".into(),
            })
            .await
            .unwrap();
        assert_eq!(
            serde_json::from_str::<Value>(&text).unwrap()["tracks"]
                .as_array()
                .unwrap()
                .len(),
            2
        );
        assert_eq!(
            worker.join().unwrap()[0]["args"],
            json!({"item_id":"1","provider_instance_id_or_domain":"library"})
        );
    });
}
