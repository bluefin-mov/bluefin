//! Launch through test-sing.py. This exercises a real library scan, audio
//! decoder, lyrics, vocal leases, seek, pause and GPUI rendering.
use super::*;
use bluefin_universal::{catalog as library_catalog, protocol};
use std::{fs, path::PathBuf, time::Instant};

#[test]
#[ignore = "requires the isolated launcher, generated music and libmpv"]
fn local_round_trip() {
    let root = PathBuf::from(std::env::var_os("QA_SING_ROOT").unwrap());
    let media = root.join("music");
    assert!(media.join("Offshore.wav").is_file());
    let profile = PathBuf::from(std::env::var_os("BLUEFIN_LOCAL_PROFILE").unwrap());
    assert_eq!(profile, root.join("data/Bluefin/Ferrofin"));
    let base = instance::origin().unwrap();
    crate::announce_device();
    let runtime = tokio::runtime::Runtime::new().unwrap();
    std::thread::sleep(Duration::from_millis(200));
    assert!(matches!(
        runtime.block_on(settings::probe(&base)).unwrap(),
        settings::Change::Probe(_, true)
    ));
    let mut app = gpui::HeadlessAppContext::with_platform(
        gpui_platform::bench_text_system(),
        Arc::new(()),
        gpui_platform::current_headless_renderer,
    );
    let window = app
        .open_window(size(px(390.), px(844.)), |w, cx| {
            cx.new(|cx| {
                let mut view = Bluefin::new(w, cx);
                view.data_pending = false;
                view.items = catalog::load(&Availability {
                    enabled: true,
                    country: "US".into(),
                    ..Default::default()
                });
                view
            })
        })
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(25);
    let s = loop {
        if let Some(s) = window
            .update(&mut app, |view, _, cx| {
                view.settings_tick(cx);
                view.library.session.clone()
            })
            .unwrap()
        {
            break s;
        }
        assert!(Instant::now() < deadline, "No local owner");
        std::thread::sleep(Duration::from_millis(50));
    };
    let track = runtime.block_on(async {
        protocol::request(
            &s.base,
            &s.token,
            "POST",
            "Library/VirtualFolders",
            &[
                ("name", "Sing".into()),
                ("collectionType", "music".into()),
                ("paths", media.display().to_string()),
                ("refreshLibrary", "true".into()),
            ],
            None,
        )
        .await
        .unwrap();
        let request = library_catalog::Request::items(s.user, "Audio", None);
        for _ in 0..60 {
            let page = library_catalog::page(&s, &request, 0).await.unwrap();
            if page.items.len() == 4 {
                return page
                    .items
                    .into_iter()
                    .find(|item| item.name == "Offshore")
                    .unwrap();
            }
            tokio::time::sleep(Duration::from_millis(500)).await;
        }
        panic!("Audio scan did not finish");
    });
    window
        .update(&mut app, |view, _, _| {
            let tile = view
                .library
                .retain_match(track.clone(), Shelf::Music)
                .unwrap();
            view.player = Some(view.library.play(&tile).unwrap());
            view.playing = Some(tile);
        })
        .unwrap();
    macro_rules! wait {
        ($condition:expr) => {{
            let deadline = Instant::now() + Duration::from_secs(18);
            loop {
                app.update_window(window.into(), |_, w, cx| w.draw(cx).clear(cx))
                    .unwrap();
                let result = window
                    .update(&mut app, |view, _, _| {
                        let output = view
                            .player
                            .as_ref()
                            .unwrap()
                            .music(view.playing.as_ref().unwrap())
                            .unwrap();
                        if Instant::now() >= deadline {
                            panic!(
                                "Waiting for {} at {} s. {} {}",
                                stringify!($condition),
                                output.status.position,
                                output.status.message,
                                view.sing.notice
                            );
                        }
                        ($condition)(&view.sing, &output)
                    })
                    .unwrap();
                if result {
                    break;
                }
                std::thread::sleep(Duration::from_millis(50));
            }
        }};
    }
    macro_rules! command {
        ($control:expr) => {
            window
                .update(&mut app, |view, _, cx| view.sing_command($control, cx))
                .unwrap()
        };
    }
    wait!(|_: &Panel, out: &Output| out.center && out.status.position > 0.1);
    command!(Control::Play);
    wait!(|_: &Panel, out: &Output| out.status.paused);
    let seek = window
        .update(&mut app, |view, _, _| view.music.seek.track.get().unwrap())
        .unwrap();
    for (phase, fraction) in [
        (TouchPhase::Started, 0.2),
        (TouchPhase::Moved, 0.6),
        (TouchPhase::Ended, 0.4),
    ] {
        app.update_window(window.into(), |_, w, cx| {
            w.dispatch_event(
                PlatformInput::Touch(TouchEvent {
                    id: TouchId(3),
                    phase,
                    position: gpui::point(
                        seek.origin.x + seek.size.width * fraction,
                        seek.center().y,
                    ),
                    predicted_position: None,
                    force: None,
                }),
                cx,
            );
            w.draw(cx).clear(cx);
        })
        .unwrap();
    }
    wait!(|_: &Panel, out: &Output| out.status.paused && (out.status.position - 12.).abs() < 0.2);
    let session = window
        .update(&mut app, |view, w, cx| {
            let session = view
                .music_output()
                .unwrap()
                .status
                .plan
                .unwrap()
                .play_session
                .clone();
            assert!(view.music_key("escape", w, cx));
            session
        })
        .unwrap();
    // Collapse completes in the render loop when motion is enabled.
    // Exercise that transition before dispatching another navigation event.
    let deadline = Instant::now() + Duration::from_secs(4);
    loop {
        app.update_window(window.into(), |_, w, cx| w.draw(cx).clear(cx))
            .unwrap();
        if window
            .update(&mut app, |view, _, _| view.music.docked())
            .unwrap()
        {
            break;
        }
        assert!(Instant::now() < deadline, "music collapse did not finish");
        std::thread::sleep(Duration::from_millis(16));
    }
    window
        .update(&mut app, |view, w, cx| {
            assert!(view.music.docked() && view.player.is_none());
            view.browse(Shelf::Music);
            view.data_pending = false;
            assert!(!view.music_key("right", w, cx));
        })
        .unwrap();
    app.update_window(window.into(), |_, w, cx| w.draw(cx).clear(cx))
        .unwrap();
    if let Some(dir) = std::env::var_os("QA_MUSIC_CAPTURE_DIR") {
        app.capture_screenshot(window.into())
            .unwrap()
            .save(PathBuf::from(dir).join("music-mini.png"))
            .unwrap();
    }
    window
        .update(&mut app, |view, w, cx| {
            view.music_button(Button::Play, w, cx)
        })
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(4);
    loop {
        let state = window
            .update(&mut app, |view, _, _| view.music_output().unwrap().status)
            .unwrap();
        if !state.paused && state.position > 12.1 {
            break;
        }
        assert!(Instant::now() < deadline, "mini player did not resume");
        std::thread::sleep(Duration::from_millis(30));
    }
    window
        .update(&mut app, |view, w, cx| {
            view.music_button(Button::Play, w, cx);
            view.music_button(Button::Expand, w, cx);
            assert_eq!(
                view.music_output()
                    .unwrap()
                    .status
                    .plan
                    .unwrap()
                    .play_session,
                session
            );
        })
        .unwrap();
    wait!(|_: &Panel, out: &Output| out.status.paused);
    window
        .update(&mut app, |view, w, cx| {
            let before = view
                .music_output()
                .unwrap()
                .status
                .plan
                .unwrap()
                .play_session
                .clone();
            view.music_button(Button::Sing, w, cx);
            assert!(view.music.lyrics);
            assert!(!view.sing.open);
            assert!(view.can_pull_player());
            view.sing_playback(w, false, cx).unwrap();
            assert_eq!(
                view.music_output()
                    .unwrap()
                    .status
                    .plan
                    .unwrap()
                    .play_session,
                before
            );
        })
        .unwrap();
    wait!(|p: &Panel, _: &Output| p.lyrics.timed() && !p.vocals);
    app.update_window(window.into(), |_, w, cx| w.draw(cx).clear(cx))
        .unwrap();
    if let Some(dir) = std::env::var_os("QA_MUSIC_CAPTURE_DIR") {
        app.capture_screenshot(window.into())
            .unwrap()
            .save(PathBuf::from(dir).join("inline-lyrics.png"))
            .unwrap();
    }
    window
        .update(&mut app, |view, w, cx| {
            view.sing.lyrics.select(1);
            assert!(!view.can_pull_player());
            view.sing.lyrics.follow();
            assert!(view.can_pull_player());
            view.music_button(Button::Sing, w, cx);
            assert!(!view.music.lyrics);
            assert!(!view.sing.open);
        })
        .unwrap();
    command!(Control::Sing);
    wait!(|p: &Panel, _: &Output| p.lyrics.timed() && !p.vocals);
    command!(Control::Line(1));
    wait!(|_: &Panel, out: &Output| out.status.paused && (out.status.position - 5.).abs() < 0.2);
    command!(Control::Center(50));
    std::thread::sleep(Duration::from_millis(300));
    wait!(|p: &Panel, out: &Output| p.center == 50 && !out.failed_center);
    command!(Control::Sing);
    let supplied = profile
        .join("metadata/bluefin-karaoke")
        .join(track.id.to_string());
    fs::create_dir_all(supplied.parent().unwrap()).unwrap();
    let manifest = root.join("package/manifest.json");
    fs::write(
        &manifest,
        fs::read_to_string(&manifest)
            .unwrap()
            .replace("ITEM_ID", &track.id.to_string()),
    )
    .unwrap();
    fs::rename(root.join("package"), supplied).unwrap();
    let source = window
        .update(&mut app, |view, _, _| {
            view.player
                .as_ref()
                .unwrap()
                .music(view.playing.as_ref().unwrap())
                .unwrap()
                .status
                .plan
                .unwrap()
                .media_source
                .clone()
        })
        .unwrap();
    runtime
        .block_on(protocol::request(
            &s.base,
            &s.token,
            "GET",
            &format!("Bluefin/Karaoke/{}", track.id.simple()),
            &[("MediaSourceId", source)],
            None,
        ))
        .expect("admit fixture stems");
    command!(Control::Sing);
    wait!(|p: &Panel, _: &Output| p.vocals && p.lyrics.timed());
    // Send actual GPUI touch input through the laid-out slider, including
    // cancellation. The only lease issued should be for the final 25% level.
    use gpui::{PlatformInput, TouchEvent, TouchId, TouchPhase};
    let track = window
        .update(&mut app, |view, _, _| view.sing.slider.track.get().unwrap())
        .unwrap();
    assert!(track.size.width > px(60.));
    for (id, phase, fraction) in [
        (1, TouchPhase::Started, 0.6),
        (1, TouchPhase::Cancelled, 0.6),
        (2, TouchPhase::Started, 0.9),
        (2, TouchPhase::Moved, 0.4),
        (2, TouchPhase::Ended, 0.25),
    ] {
        app.update_window(window.into(), |_, w, cx| {
            w.dispatch_event(
                PlatformInput::Touch(TouchEvent {
                    id: TouchId(id),
                    phase,
                    position: gpui::point(
                        track.origin.x + track.size.width * fraction,
                        track.center().y,
                    ),
                    predicted_position: None,
                    force: None,
                }),
                cx,
            );
            w.draw(cx).clear(cx);
        })
        .unwrap();
    }
    wait!(|_: &Panel, out: &Output| out.mix() == Some(25)
        && out.center
        && out.status.paused
        && (out.status.position - 5.).abs() < 0.2);
    let image = app.capture_screenshot(window.into()).unwrap();
    // Platform test renderers choose their own display scale.
    assert!(image.width() >= 390 && image.width() * 844 == image.height() * 390);
    image.save(root.join("sing.png")).unwrap();
    command!(Control::Line(0));
    wait!(|_: &Panel, out: &Output| out.status.paused && (out.status.position - 1.).abs() < 0.2);
    command!(Control::Sing);
    wait!(|p: &Panel, out: &Output| !p.open
        && out.mix().is_none()
        && out.center
        && out.status.paused
        && (out.status.position - 1.).abs() < 0.2);
    command!(Control::Play);
    wait!(|_: &Panel, out: &Output| !out.status.paused && out.status.position > 1.5);
    window
        .update(&mut app, |view, w, _| {
            view.stop(w);
            view.browse(Shelf::Music);
            view.music_lane = crate::music_library::Lane::Songs;
            view.items.clear();
            view.in_menu = false;
            view.data_pending = false;
        })
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(15);
    loop {
        let ready = window
            .update(&mut app, |view, _, _| {
                view.library
                    .update(Shelf::Music, &view.music_lane.term(""), None, None);
                view.library
                    .rows
                    .iter()
                    .filter(|t| t.category == "Audio")
                    .count()
                    == 4
            })
            .unwrap();
        if ready {
            break;
        }
        assert!(Instant::now() < deadline, "Music shelf did not load");
        std::thread::sleep(Duration::from_millis(30));
    }
    window
        .update(&mut app, |view, _, cx| {
            // Keep the two short songs and the Christmas song in the displayed selection.
            view.library
                .rows
                .retain(|t| t.category == "Audio" && t.title != "Offshore");
            assert_eq!(view.results().len(), 3);
            assert!(view.shuffle_key("up", cx));
            assert!(view.shuffle_key("right", cx));
            assert!(view.shuffle_key("enter", cx));
            assert!(host::preferences().unwrap().skip_holidays);
            assert!(view.shuffle_key("left", cx));
            assert!(view.shuffle_key("enter", cx));
        })
        .unwrap();
    let mut heard = Vec::new();
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        app.update_window(window.into(), |_, w, cx| w.draw(cx).clear(cx))
            .unwrap();
        let done = window
            .update(&mut app, |view, w, cx| {
                let output = view.music_output().expect("queue stopped unexpectedly");
                if output.status.position > 0.1
                    && let Some(plan) = &output.status.plan
                {
                    let title = &plan.item.name;
                    assert_ne!(title, "Christmas");
                    if heard.last() != Some(title) {
                        heard.push(title.clone());
                        if heard.len() == 1 {
                            assert!(view.music.shuffled);
                            view.music_button(Button::Collapse, w, cx);
                            view.browse(Shelf::Movies);
                            view.library.rows.clear();
                            view.library.objects.clear();
                        } else {
                            assert!(view.music.docked());
                        }
                    }
                }
                output.status.natural_completion
            })
            .unwrap();
        if done && heard.len() == 2 {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "Shuffle did not complete: {heard:?}"
        );
        std::thread::sleep(Duration::from_millis(35));
    }
    heard.sort();
    assert_eq!(heard, ["Lagoon", "River"]);
    window
        .update(&mut app, |view, w, _| {
            view.stop(w);
            w.remove_window();
        })
        .unwrap();
    app.run_until_parked();
}

// Exercise layout without a network, decoder or a signed-in session.
#[test]
fn now_playing_keeps_seek_and_transport_in_view() {
    struct Preview(gpui::Entity<Bluefin>, Tile);
    impl Render for Preview {
        fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            self.0.update(cx, |ui, cx| {
                let mut out = Output::default();
                out.status.duration = 171.;
                out.status.quality.audio_codec = "pcm_s16le".to_owned();
                out.status.quality.audio_bitrate = Some(512_000);
                out.status.position = 53.;
                out.status.paused = true;
                let area = w.viewport_size();
                let lyrics = ui.music.lyrics.then(|| {
                    div()
                        .size_full()
                        .flex()
                        .flex_col()
                        .child(div().text_xl().child("Synthetic timed line"))
                        .child(div().text_xl().child("Another test line"))
                });
                div()
                    .relative()
                    .size_full()
                    .child(ui.music.album_background())
                    .child(ui.music.now_playing(
                        &self.1,
                        &out,
                        area,
                        ui.television,
                        false,
                        None,
                        lyrics,
                        cx,
                    ))
            })
        }
    }
    let capture = std::env::var_os("QA_MUSIC_CAPTURE_DIR").map(PathBuf::from);
    let text = gpui_platform::bench_text_system();
    let mut app = if capture.is_some() {
        gpui::HeadlessAppContext::with_platform(
            text,
            Arc::new(()),
            gpui_platform::current_headless_renderer,
        )
    } else {
        gpui::HeadlessAppContext::new(text)
    };
    for (width, height) in [
        (320., 568.),
        (375., 610.),
        (568., 320.),
        (667., 260.),
        (390., 844.),
        (844., 390.),
        (1180., 760.),
        (1280., 720.),
    ] {
        let window = app
            .open_window(size(px(width), px(height)), |w, cx| {
                let mut tracks = catalog::load(&Availability {
                    enabled: true,
                    country: "US".into(),
                    ..Default::default()
                });
                tracks.retain(shuffle::song);
                let mut tile = tracks[0].clone();
                tile.title = "Offshore".into();
                tile.source_title = "Your library".into();
                let view = cx.new(|cx| {
                    let mut ui = Bluefin::new(w, cx);
                    ui.television = width == 1280.;
                    ui.data_pending = false;
                    ui.music
                        .queue(&tile, &tracks.iter().collect::<Vec<_>>(), &[], 0);
                    ui.music.credits.artist = "The Tides".into();
                    ui.music.glass = width < 700.;
                    if width == 390. || width == 1180. {
                        ui.music.credits.cover = Some(ui.spring.clone());
                    }
                    ui
                });
                cx.new(|_| Preview(view, tile))
            })
            .unwrap();
        app.update_window(window.into(), |_, w, cx| w.draw(cx).clear(cx))
            .unwrap();
        window
            .update(&mut app, |preview, _, cx| {
                let track = preview.0.read(cx).music.seek.track.get().unwrap();
                assert!(
                    track.size.width > px(if height <= 320. { 96. } else { 160. })
                        && track.origin.x >= px(0.)
                        && track.right() <= px(width),
                    "{width}x{height} {track:?}"
                );
                assert!(
                    track.origin.y > px(60.) && track.bottom() <= px(height - 100.),
                    "{width}x{height} {track:?}"
                );
            })
            .unwrap();
        let art_seek = window
            .update(&mut app, |preview, _, cx| {
                let original = preview.0.read(cx).music.seek.track.get().unwrap();
                preview.0.update(cx, |ui, cx| {
                    ui.music.lyrics = true;
                    cx.notify();
                });
                original
            })
            .unwrap();
        app.update_window(window.into(), |_, w, cx| w.draw(cx).clear(cx))
            .unwrap();
        window
            .update(&mut app, |preview, _, cx| {
                assert_eq!(
                    preview.0.read(cx).music.seek.track.get().unwrap(),
                    art_seek,
                    "Lyrics moved the transport on {width}x{height}"
                );
            })
            .unwrap();
        if let Some(dir) = &capture {
            app.capture_screenshot(window.into())
                .unwrap()
                .save(dir.join(format!("now-playing-{width}-lyrics.png")))
                .unwrap();
        }
        window
            .update(&mut app, |preview, _, cx| {
                preview.0.update(cx, |ui, cx| {
                    ui.music.lyrics = false;
                    cx.notify();
                });
            })
            .unwrap();
        app.update_window(window.into(), |_, w, cx| w.draw(cx).clear(cx))
            .unwrap();
        if let Some(dir) = &capture {
            app.capture_screenshot(window.into())
                .unwrap()
                .save(dir.join(format!("now-playing-{width}.png")))
                .unwrap();
            if width == 320. || width == 667. {
                for (panel, button) in [("details", Button::Info), ("queue", Button::Queue)] {
                    window
                        .update(&mut app, |preview, w, cx| {
                            preview
                                .0
                                .update(cx, |ui, cx| ui.music_button(button, w, cx));
                        })
                        .unwrap();
                    app.update_window(window.into(), |_, w, cx| w.draw(cx).clear(cx))
                        .unwrap();
                    app.capture_screenshot(window.into())
                        .unwrap()
                        .save(dir.join(format!("now-playing-{width}-{panel}.png")))
                        .unwrap();
                }
            }
        }
        window
            .update(&mut app, |_, w, _| w.remove_window())
            .unwrap();
    }
}

#[test]
fn phone_music_pull_keeps_the_same_player_for_tap_and_swipe_to_reopen() {
    use bluefin_universal::service::Service;
    use gpui::{PlatformInput, TouchEvent, TouchId, TouchPhase::*};

    let mut app = gpui::HeadlessAppContext::new(gpui_platform::bench_text_system());
    let window = app
        .open_window(size(px(320.), px(568.)), |w, cx| {
            cx.set_reduce_motion(true);
            cx.new(|cx| {
                let mut ui = Bluefin::new(w, cx);
                ui.data_pending = false;
                ui.shelf = Shelf::Music;
                ui.order = catalog::ordered(&[]);
                let mut tile = catalog::load(&Availability {
                    enabled: true,
                    country: "US".into(),
                    ..Default::default()
                })
                .into_iter()
                .find(shuffle::song)
                .unwrap();
                tile.title = "Offshore".repeat(15);
                tile.category = "Audio".into();
                tile.source = instance::LIBRARY.into();
                tile.id = "disposable-track".into();
                tile.plan = serde_json::json!({});
                let owner = protocol::Session {
                    base: "http://127.0.0.1:1/".parse().unwrap(),
                    token: String::new(),
                    user: Uuid::nil(),
                };
                // No play command or decoder. Keep a distinctive paused clock.
                let service = Service::start(owner.clone(), true, None);
                {
                    let mut status = service.status.lock().unwrap();
                    status.position = 53.;
                    status.duration = 171.;
                    status.paused = true;
                }
                ui.library.session = Some(owner.clone());
                ui.player = Some(instance::Player::Library(service, owner));
                ui.playing = Some(tile);
                ui
            })
        })
        .unwrap();
    let mut draw = |touch| {
        app.update_window(window.into(), |_, w, cx| {
            if let Some((phase, x, y)) = touch {
                w.dispatch_event(
                    PlatformInput::Touch(TouchEvent {
                        id: TouchId(1),
                        phase,
                        position: gpui::point(px(x), px(y)),
                        predicted_position: None,
                        force: None,
                    }),
                    cx,
                );
            }
        })
        .unwrap();
        // Do not synchronize the disposable library over the network.
        window
            .update(&mut app, |ui, _, _| ui.data_pending = false)
            .unwrap();
        app.update_window(window.into(), |_, w, cx| w.draw(cx).clear(cx))
            .unwrap();
        window
            .update(&mut app, |ui, _, _| {
                let state = ui.music_output().expect("lost playback").status;
                assert!(state.paused && state.position == 53.);
                ui.music.docked()
            })
            .unwrap()
    };
    assert!(!draw(None));
    for release in [Cancelled, Ended] {
        assert!(!draw(Some((Started, 145., 150.))));
        assert!(!draw(Some((Moved, 145., 280.))));
        assert_eq!(draw(Some((release, 145., 290.))), release == Ended);
    }
    assert!(draw(Some((Started, 140., 451.))));
    assert!(!draw(Some((Ended, 140., 451.))));
    assert!(!draw(Some((Started, 145., 150.))));
    assert!(!draw(Some((Moved, 145., 280.))));
    assert!(draw(Some((Ended, 145., 290.))));
    assert!(draw(Some((Started, 70., 451.))));
    assert!(draw(Some((Moved, 70., 380.))));
    assert!(draw(Some((Cancelled, 70., 370.))));
    // A fast flick can be delivered without intermediate motion events.
    assert!(draw(Some((Started, 70., 451.))));
    assert!(!draw(Some((Ended, 70., 370.))));
}
