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
            let mut tile = view.items[0].clone();
            tile.id = track.id.to_string();
            tile.title = track.name.clone();
            tile.source = instance::LIBRARY.to_owned();
            tile.category = "Audio".to_owned();
            tile.shelf = Shelf::Music;
            tile.credit.clear();

            view.library.objects.insert(track.id, track.clone());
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
            view.items.clear();
            view.in_menu = false;
            view.data_pending = false;
        })
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(15);
    loop {
        let ready = window
            .update(&mut app, |view, _, _| {
                view.library.update(Shelf::Music, "", None);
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
            .update(&mut app, |view, _, _| {
                let tile = view.playing.as_ref().expect("queue stopped unexpectedly");
                assert_ne!(tile.title, "Christmas");
                let player = view.player.as_ref().unwrap();
                let output = player.music(tile).unwrap();
                if output.status.position > 0.1 && heard.last() != Some(&tile.title) {
                    heard.push(tile.title.clone());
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
