use super::*;
use gpui::{
    HeadlessAppContext, PlatformInput, TouchEvent, TouchId, TouchPhase, WindowHandle, point,
};

struct Phone {
    app: HeadlessAppContext,
    window: WindowHandle<Bluefin>,
    touch: u64,
}
impl Phone {
    fn new() -> Self {
        Self::at(390., 844.)
    }
    // Tests for the bundled player and its info button require the
    // playable Movies row on screen, as when public catalogs are off.
    fn local() -> Self {
        let mut p = Self::new();
        p.window
            .update(&mut p.app, |r, _, cx| {
                for source in ["wikimedia", public_search::apple::BOOKS] {
                    r.preferences.sources.insert(source.into(), false);
                }
                r.changed(cx);
            })
            .unwrap();
        p.draw();
        p
    }
    fn at(width: f32, height: f32) -> Self {
        let mut app = HeadlessAppContext::new(gpui_platform::bench_text_system());
        let window = app
            .open_window(size(px(width), px(height)), |w, cx| {
                cx.new(|cx| {
                    let mut root = Bluefin::new(w, cx);
                    root.preferences = Availability {
                        enabled: true,
                        live: true,
                        country: "US".into(),
                        ..Default::default()
                    };
                    root.items = catalog::load(&root.preferences);
                    root.order = catalog::ordered(&[]);
                    root.error.clear();
                    root
                })
            })
            .unwrap();
        let mut phone = Self {
            app,
            window,
            touch: 0,
        };
        phone.draw();
        phone
    }
    fn draw(&mut self) {
        self.app
            .update_window(self.window.into(), |_, w, cx| w.draw(cx).clear(cx))
            .unwrap();
    }
    fn input(&mut self, phase: TouchPhase, x: f32, y: f32) {
        self.dispatch_touch(phase, x, y);
        self.draw();
    }
    fn dispatch_touch(&mut self, phase: TouchPhase, x: f32, y: f32) {
        if phase == TouchPhase::Started {
            self.touch += 1;
        }
        self.app
            .update_window(self.window.into(), |_, w, cx| {
                w.dispatch_event(
                    PlatformInput::Touch(TouchEvent {
                        id: TouchId(self.touch),
                        phase,
                        position: point(px(x), px(y)),
                        predicted_position: None,
                        force: None,
                    }),
                    cx,
                );
            })
            .unwrap();
    }
    fn tap(&mut self, x: f32, y: f32) {
        self.input(TouchPhase::Started, x, y);
        self.input(TouchPhase::Ended, x, y);
    }
    fn read<R>(&mut self, f: impl FnOnce(&Bluefin) -> R) -> R {
        self.window.update(&mut self.app, |r, _, _| f(r)).unwrap()
    }
    fn offsets(&mut self) -> (f32, f32) {
        self.read(|r| {
            (
                r.rails
                    .handle(
                        if r.home.discoveries.iter().any(|t| {
                            t.shelf == Shelf::Movies && home::Home::allowed(t, &r.preferences)
                        }) {
                            "Explore movies"
                        } else {
                            "Movies"
                        },
                    )
                    .offset()
                    .x
                    .into(),
                r.scroll.offset().y.into(),
            )
        })
    }
}

#[test]
fn phone_swipes_have_one_owner_and_navigation_accepts_the_first_tap() {
    let mut p = Phone::new();
    let generation = p.read(|r| r.data_passes);
    let rect = p.read(|r| r.rails.handle("Explore movies").bounds());
    let y = f32::from(rect.origin.y) + 38.;
    assert!((100.0..760.).contains(&y), "movies at {rect:?}");
    p.input(TouchPhase::Started, 260., y);
    p.input(TouchPhase::Moved, 259., y - 80.);
    assert_eq!(p.offsets(), (0., -80.));
    p.input(TouchPhase::Ended, 259., y - 80.);
    p.input(TouchPhase::Started, 260., y - 80.);
    p.input(TouchPhase::Moved, 190., y - 79.);
    assert_eq!(p.offsets(), (-70., -80.));
    p.input(TouchPhase::Ended, 190., y - 79.);
    assert_eq!(p.read(|r| r.data_passes), generation);
    p.tap(342., 802.);
    assert_eq!(p.read(|r| r.shelf), Shelf::More);
    p.tap(55., 802.);
    assert_eq!(p.read(|r| r.shelf), Shelf::Home);
    assert_eq!(p.offsets(), (0., 0.));
    p.tap(127., 802.);
    assert_eq!(p.read(|r| r.shelf), Shelf::Movies);
}

#[test]
fn search_only_books_never_become_features_or_home_recommendations() {
    let mut phone = Phone::new();
    phone
        .window
        .update(&mut phone.app, |ui, _, _| {
            let book = public_search::apple::tile(
                Shelf::Books,
                "US",
                &serde_json::json!({"kind":"ebook","trackId":17,"trackName":"Example",
                               "artistName":"A Writer","genreIds":["9031","10043"]}),
            )
            .unwrap();
            ui.home.selection = Some(surface::Target::from(&book));
            ui.home.discoveries.insert(0, book.clone());
            ui.public_search.rows.push(book.clone());
            let rows = ui.results();
            assert!(rows.iter().all(|t| t.id != book.id));
            assert!(ui.feature(&rows).is_none_or(|t| t.id != book.id));
            ui.shelf = Shelf::Books;
            assert!(ui.results().iter().all(|t| t.id != book.id));
            ui.query = book.title.clone();
            assert!(ui.results().iter().any(|t| t.id == book.id));
        })
        .unwrap();
}

#[test]
fn home_shows_all_explore_shelves_before_network_and_keeps_them_stable() {
    let mut phone = Phone::new();
    phone
        .window
        .update(&mut phone.app, |ui, _, _| {
            ui.feature_index = 16383;
            let expected = [
                ("Explore movies", Shelf::Movies),
                ("Explore TV shows", Shelf::Series),
                ("Explore music", Shelf::Music),
                ("Explore books", Shelf::Books),
                ("Explore audiobooks", Shelf::Audiobooks),
                ("Explore podcasts", Shelf::Podcasts),
            ];
            let covers = |ui: &Bluefin| {
                let rows = ui.results();
                let groups = ui.grouped(&rows);
                for (i, (name, shelf)) in expected.iter().enumerate() {
                    assert_eq!(groups[i].0, *name);
                    assert!(groups[i].1.len() >= 6);
                    assert!(
                        groups[i]
                            .1
                            .iter()
                            .all(|t| t.shelf == *shelf && t.preview.is_some())
                    );
                }
                groups[0].1.iter().map(|t| t.id.clone()).collect::<Vec<_>>()
            };
            let first = covers(ui);
            let mut addition = ui
                .home
                .discoveries
                .iter()
                .find(|t| t.shelf == Shelf::Movies)
                .unwrap()
                .clone();
            addition.id = "another-public-movie".into();
            ui.home.discoveries.push(addition);
            let updated = covers(ui);
            assert_eq!(&updated[..first.len()], first);
            assert_eq!(updated.len(), first.len() + 1);
            for turn in 1..=8 {
                if turn % 4 == 0 {
                    continue;
                }
                ui.feature_index = turn;
                let hero = ui.feature(&ui.results()).unwrap();
                assert!(matches!(
                    hero.source.as_str(),
                    requests::SOURCE | public_search::apple::BOOKS
                ));
            }
        })
        .unwrap();
}

#[test]
fn home_recycles_distant_shelves_without_changing_scroll_or_shortcut_targets() {
    let mut p = Phone::new();
    p.draw();
    let (scroll, shortcuts, movies) = p.read(|r| {
        (
            r.scroll.clone(),
            r.home.shortcuts.clone(),
            r.rails.handle("Explore movies"),
        )
    });
    let page = scroll.max_offset().y;
    let header = scroll.bounds_for_item(0).unwrap().size.height;
    let width = shortcuts.max_offset().x;
    let generation = p.read(|r| r.data_passes);
    assert!(page > header && width > px(0.));
    shortcuts.set_offset(point(-width, px(0.)));
    movies.set_offset(point(px(-64.), px(0.)));
    for y in [px(0.), -page, -page, -header, px(0.)] {
        scroll.set_offset(point(px(0.), y));
        p.draw();
        assert_eq!(scroll.max_offset().y, page);
        assert_eq!(scroll.bounds_for_item(0).unwrap().size.height, header);
        assert_eq!(movies.offset().x, px(-64.));
        assert_eq!(shortcuts.max_offset().x, width);
        assert_eq!(shortcuts.offset().x, -width);
    }
    assert_eq!(p.read(|r| r.data_passes), generation);
    let last = shortcuts.bounds();
    p.tap(f32::from(last.right()) - 30., f32::from(last.center().y));
    assert_eq!(p.read(|r| r.shelf), Shelf::Collections);
}

#[test]
fn selection_drag_previews_and_commits_once_without_reordering() {
    let mut p = Phone::new();
    p.window
        .update(&mut p.app, |r, _, _| r.preferences.glass = true)
        .unwrap();
    p.draw();
    let initial = p.read(|r| r.order.clone());
    // Dispatch the initial movement before drawing. A slow headless render
    // between these samples can turn a quick scrub into a 350 ms long press.
    p.dispatch_touch(TouchPhase::Started, 54., 802.);
    p.input(TouchPhase::Moved, 131., 802.);
    assert_eq!(p.read(|r| r.shelf), Shelf::Home);
    p.input(TouchPhase::Cancelled, 131., 802.);
    assert_eq!(p.read(|r| r.shelf), Shelf::Home);
    p.dispatch_touch(TouchPhase::Started, 54., 802.);
    p.input(TouchPhase::Moved, 131., 802.);
    p.input(TouchPhase::Ended, 131., 802.);
    assert_eq!(p.read(|r| r.shelf), Shelf::Movies);
    assert_eq!(p.read(|r| r.order.clone()), initial);
}

#[test]
fn floating_menu_takes_the_first_tap_during_a_vertical_fling() {
    let mut p = Phone::at(390., 720.);
    // Deliver the fling and the next contact in one update, as on WebKit.
    // A slow software draw between samples can miss the velocity window.
    p.app
        .update_window(p.window.into(), |_, w, cx| {
            let mut touch = |id, phase, x, y| {
                w.dispatch_event(
                    PlatformInput::Touch(TouchEvent {
                        id: TouchId(id),
                        phase,
                        position: point(px(x), px(y)),
                        predicted_position: None,
                        force: None,
                    }),
                    cx,
                );
            };
            touch(1, TouchPhase::Started, 234., 566.);
            for y in [476., 388.] {
                std::thread::sleep(std::time::Duration::from_millis(12));
                touch(1, TouchPhase::Moved, 234., y);
            }
            touch(1, TouchPhase::Ended, 234., 388.);
            touch(2, TouchPhase::Started, 344., 678.);
            touch(2, TouchPhase::Ended, 344., 678.);
        })
        .unwrap();
    assert_eq!(p.read(|r| r.shelf), Shelf::More);
}

#[test]
fn cancelling_a_touch_never_opens_a_card() {
    let mut p = Phone::new();
    let y = p.read(|r| f32::from(r.rails.handle("Explore movies").bounds().origin.y) + 45.);
    p.input(TouchPhase::Started, 92., y);
    p.input(TouchPhase::Cancelled, 92., y);
    assert!(p.read(|r| r.player.is_none() && r.detail.is_none()));
}

#[test]
fn late_art_does_not_move_a_card_or_reset_its_scroll_position() {
    let mut p = Phone::local();
    let bounds = p.read(|r| r.rails.handle("Movies").bounds());
    let y = f32::from(bounds.origin.y) + 42.;
    p.input(TouchPhase::Started, 210., y);
    p.input(TouchPhase::Moved, 136., y);
    p.input(TouchPhase::Ended, 136., y);
    let before = p.offsets();
    assert!(before.0 < 0.);
    for (from, to) in [
        ("sample-bunny", "waiting-for-art"),
        ("waiting-for-art", "sample-bunny"),
    ] {
        p.window
            .update(&mut p.app, |r, _, cx| {
                let tile = r.items.iter_mut().find(|tile| tile.id == from).unwrap();
                tile.id = to.to_string();
                r.changed(cx);
            })
            .unwrap();
        p.draw();
        assert_eq!(p.read(|r| r.rails.handle("Movies").bounds()), bounds);
        assert_eq!(p.offsets(), before);
    }
}

#[test]
fn only_visible_cards_and_neighbors_are_built_for_large_rails() {
    let mut p = Phone::new();
    let range = p.read(|r| surface::visible_range(&r.rails.handle("Movies"), 10_000, 202.));
    assert_eq!(range, 0..5);
}

#[test]
fn info_target_opens_details_without_starting_playback() {
    let mut p = Phone::local();
    let bounds = p.read(|r| r.rails.handle("Movies").bounds());
    p.tap(
        f32::from(bounds.origin.x) + 120.,
        f32::from(bounds.origin.y + bounds.size.height) - 22.,
    );
    assert!(p.read(|r| r.detail.is_some() && r.player.is_none()));
}

#[test]
fn remote_moves_across_rows_without_replacing_the_page() {
    let mut p = Phone::new();
    let key = dispatch;
    key(&mut p, "down");
    let id = |p: &mut Phone| p.read(|r| r.rail_focus.as_ref().unwrap().element_id());
    let first = id(&mut p);
    key(&mut p, "right");
    let next = id(&mut p);
    assert_ne!(first, next);
    key(&mut p, "i");
    assert!(p.read(|r| {
        r.rail_focus
            .as_ref()
            .unwrap()
            .matches(r.detail.as_ref().unwrap())
    }));
    key(&mut p, "escape");
    key(&mut p, "down");
    assert_ne!(next, id(&mut p));
    key(&mut p, "up");
    key(&mut p, "up");
    assert!(p.read(|r| r.in_menu && !r.all_titles && r.rail_focus.is_none()));
    assert_eq!(p.offsets().1, 0.);
}

#[test]
fn select_activates_the_primary_action_on_details() {
    let mut p = Phone::new();
    p.window
        .update(&mut p.app, |root, w, cx| {
            let mut series = root.items[0].clone();
            series.source = crate::instance::LIBRARY.into();
            series.action = Action::Browse;
            root.detail = Some(series.clone());
            root.key(
                &KeyDownEvent {
                    keystroke: gpui::Keystroke::parse("enter").unwrap(),
                    is_held: false,
                    prefer_character_input: false,
                },
                w,
                cx,
            );
            assert!(root.detail.is_none());
            assert_eq!(root.parent.as_ref().map(|t| &t.id), Some(&series.id));
        })
        .unwrap();
}

fn dispatch(p: &mut Phone, key: &str) {
    p.window
        .update(&mut p.app, |root, w, cx| {
            root.key(
                &KeyDownEvent {
                    keystroke: gpui::Keystroke::parse(key).unwrap(),
                    is_held: false,
                    prefer_character_input: false,
                },
                w,
                cx,
            );
        })
        .unwrap();
    p.draw();
}
#[test]
fn tv_returns_to_hero_and_menu_from_distant_columns_and_restores_choice() {
    let mut p = Phone::at(1280., 720.);
    p.window
        .update(&mut p.app, |r, _, cx| {
            r.television = true;
            r.home.discoveries.clear(); // This fixture constructs its own 18-title row.
            r.preferences.top_bar = true;
            r.in_menu = true;
            let movie = r
                .items
                .iter()
                .find(|t| t.shelf == Shelf::Movies)
                .unwrap()
                .clone();
            let mut items: Vec<_> = (0..18)
                .map(|n| {
                    let mut t = movie.clone();
                    t.id = format!("movie-{n}");
                    t.title = format!("Film {n}");
                    t
                })
                .collect();
            items.extend(r.items.iter().filter(|t| t.shelf != Shelf::Movies).cloned());
            r.items = items;
            r.browse(Shelf::Home);
            r.changed(cx);
        })
        .unwrap();
    p.draw();
    dispatch(&mut p, "down");
    assert!(p.read(|r| !r.in_menu && r.rail_focus.is_none()));
    dispatch(&mut p, "right");
    dispatch(&mut p, "enter");
    assert!(p.read(|r| r.detail.is_some()));
    dispatch(&mut p, "escape");
    dispatch(&mut p, "down");
    for _ in 0..11 {
        dispatch(&mut p, "right");
    }
    let id = |p: &mut Phone| p.read(|r| r.rail_focus.as_ref().unwrap().element_id());
    let selected = id(&mut p);
    assert!(p.offsets().0 < 0.);
    dispatch(&mut p, "down");
    assert_ne!(selected, id(&mut p));
    dispatch(&mut p, "up");
    assert_eq!(selected, id(&mut p));
    dispatch(&mut p, "up");
    assert!(p.read(|r| !r.in_menu && r.rail_focus.is_none()));
    dispatch(&mut p, "up");
    assert!(p.read(|r| r.in_menu));
    dispatch(&mut p, "down");
    dispatch(&mut p, "down");
    assert_eq!(selected, id(&mut p));
    dispatch(&mut p, "i");
    assert!(p.read(|r| {
        r.rail_focus
            .as_ref()
            .unwrap()
            .matches(r.detail.as_ref().unwrap())
    }));
    dispatch(&mut p, "escape");
    assert_eq!(selected, id(&mut p));
}

#[test]
fn movies_and_shows_share_primary_details_and_all_titles_navigation() {
    for shelf in [Shelf::Movies, Shelf::Series] {
        let mut p = Phone::at(1280., 720.);
        p.window
            .update(&mut p.app, |ui, _, cx| {
                ui.television = true;
                ui.in_menu = false;
                ui.browse(shelf);
                ui.changed(cx);
            })
            .unwrap();
        p.draw();
        p.read(|ui| {
            let results = ui.results();
            let rows = ui.grouped(&results);
            let featured = ui.feature(&results).unwrap();
            if shelf == Shelf::Movies {
                assert!(ui.items.iter().any(|t| t.category == "Film extras"));
                for t in &results {
                    let name = t.title.to_lowercase();
                    assert!(
                        !name.contains("making of")
                            && !name.contains("teaser")
                            && !name.contains("showcase"),
                        "{}",
                        t.title
                    );
                }
            }
            assert_eq!(cinema::primary(featured), Action::Play, "{shelf:?}");
            assert_eq!(featured.shelf, shelf);
            assert_eq!(rows[0].0, shelf.title());
            for tile in &rows[0].1 {
                assert_eq!(tile.shelf, shelf);
                assert!(surface::poster_title(tile), "{}", tile.category);
            }
            assert!(surface::is_book(&rows[0].1));
        });
        dispatch(&mut p, "right");
        dispatch(&mut p, "enter");
        assert!(p.read(|ui| ui.detail.as_ref().is_some_and(|t| t.shelf == shelf)));
        if shelf == Shelf::Series {
            dispatch(&mut p, "right");
            dispatch(&mut p, "enter");
            assert!(p.read(|ui| ui.parent.is_some()
                && ui.detail.is_none()
                && ui.results().len() > 1
                && ui.results().iter().all(|t| t.category == "Episode")));
        }
        dispatch(&mut p, "escape");
        assert!(p.read(|ui| ui.parent.is_none() && ui.detail.is_none() && ui.shelf == shelf));
        for key in ["right", "right", "enter"] {
            dispatch(&mut p, key);
        }
        assert!(p.read(|ui| ui.all_titles && ui.results().iter().all(|t| t.shelf == shelf)));
        dispatch(&mut p, "escape");
        assert!(p.read(|ui| !ui.all_titles && ui.shelf == shelf && !ui.in_menu));
    }
}

#[test]
fn cinema_filters_mixed_provider_results_and_preserves_episode_order() {
    let mut p = Phone::at(390., 844.);
    p.window
        .update(&mut p.app, |ui, _, _| {
            let movie = ui
                .items
                .iter()
                .find(|t| t.shelf == Shelf::Movies)
                .unwrap()
                .clone();
            let show = ui.items.iter().find(|t| series::direct(t)).unwrap().clone();
            let mut trailer = movie.clone();
            trailer.id = "extra".into();
            trailer.category = "Trailer".into();
            for shelf in [Shelf::Movies, Shelf::Series] {
                ui.browse(shelf);
                ui.attached.rows = vec![trailer.clone(), movie.clone(), show.clone()];
                let rows = ui.results();
                assert!(!rows.is_empty());
                assert!(rows.iter().all(|t| t.shelf == shelf
                    && t.id != "extra"
                    && t.category != "Episodes"
                    && t.category != "Episode"));
            }
            ui.attached.rows.clear();
            ui.sort = Sort::Title;
            ui.browse_children(show.clone());
            let rows = ui.results();
            let selected = || series::playback(&show, &ui.items).unwrap().id.clone();
            assert_eq!(selected(), rows[0].id);
            let key = progress::Key::new(rows[1]);
            key.save(42, 100);
            assert_eq!(selected(), rows[1].id);
            key.save(100, 100);
            assert_eq!(selected(), rows[2].id);
            key.save(0, 100);
            assert!(series::playback(&movie, &ui.items).is_none());
        })
        .unwrap();
}

#[test]
fn television_all_titles_has_a_round_trip_to_the_poster_shelf() {
    let mut p = Phone::at(1280., 720.);
    p.window
        .update(&mut p.app, |r, _, cx| {
            r.television = true;
            r.in_menu = false;
            r.browse(Shelf::Movies);
            r.changed(cx);
        })
        .unwrap();
    p.draw();
    assert!(p.read(|r| {
        let groups = r.grouped(&r.results());
        let films = &groups[0].1;
        surface::is_book(films)
            && films.len() >= 3
            && films.iter().all(|t| {
                r.poster(t)
                    .is_some_and(|img| img.size(0).width.0 < img.size(0).height.0)
            })
    }));
    for key in ["right", "right", "enter"] {
        dispatch(&mut p, key);
    }
    assert!(p.read(|r| r.all_titles && r.detail.is_none()));
    dispatch(&mut p, "escape");
    assert!(p.read(|r| !r.in_menu && !r.all_titles && r.feature_choice == 0));
    dispatch(&mut p, "down");
    assert!(p.read(|r| r.rail_focus.is_some()));
}

#[test]
fn remote_scopes_keep_filters_and_results_reachable() {
    use crate::search::Scope;
    let mut p = Phone::at(1280., 720.);
    p.window
        .update(&mut p.app, |ui, _, cx| {
            ui.television = true;
            ui.browse(Shelf::Search);
            ui.in_menu = false;
            ui.query = "bunny".into();
            ui.searching = false;
            ui.changed(cx);
        })
        .unwrap();
    p.draw();
    dispatch(&mut p, "up");
    dispatch(&mut p, "right");
    dispatch(&mut p, "enter");
    p.read(|ui| {
        assert_eq!(ui.finder.scope, Scope::Media(Shelf::Movies));
        let rows = ui.results();
        assert!(!rows.is_empty());
        assert!(rows.iter().all(|t| t.shelf == Shelf::Movies));
        assert!(ui.public_search_label().is_none());
    });
    dispatch(&mut p, "up");
    dispatch(&mut p, "left");
    dispatch(&mut p, "enter");
    dispatch(&mut p, "up");
    dispatch(&mut p, "down");
    p.read(|ui| assert!(ui.finder.cursor.is_some()));
    dispatch(&mut p, "down");
    p.read(|ui| assert!(ui.finder.cursor.is_none()));
    dispatch(&mut p, "up");
    dispatch(&mut p, "up");
    p.read(|ui| assert!(ui.in_menu));
}

#[test]
fn music_shuffle_does_not_trap_remote_or_override_explicit_selection() {
    let mut p = Phone::at(1280., 720.);
    p.window
        .update(&mut p.app, |r, _, cx| {
            r.television = true;
            r.preferences.top_bar = true;
            r.in_menu = true;
            r.browse(Shelf::Music);
            r.switch_music(None, cx); // This fixture is a public track in Discover.
            r.in_menu = true;
            let mut track = r.items.first().unwrap().clone();
            track.shelf = Shelf::Music;
            track.title = "Last Christmas".into();
            track.category = "Tracks".into();
            track.plan = serde_json::json!({"item":{"kind":"audio"}});
            track.action = Action::Play;
            r.items = vec![track];
            r.preferences.skip_holidays = true;
            r.changed(cx);
        })
        .unwrap();
    p.draw();
    dispatch(&mut p, "down");
    assert_eq!(p.read(|r| r.shuffle.focus), Some(0));
    dispatch(&mut p, "right");
    assert_eq!(p.read(|r| r.shuffle.focus), Some(1));
    dispatch(&mut p, "left");
    dispatch(&mut p, "enter");
    assert!(p.read(|r| r.player.is_none() && r.error.contains("No songs left")));
    dispatch(&mut p, "down");
    assert!(p.read(|r| !r.in_menu
        && r.shuffle.focus.is_none()
        && r.results()[0].action == Action::Play));
    dispatch(&mut p, "up");
    dispatch(&mut p, "up");
    assert!(p.read(|r| r.in_menu && r.shuffle.focus.is_none()));
}

fn library_phone(count: usize, all: bool) -> Phone {
    let mut p = Phone::local();
    p.window
        .update(&mut p.app, |root, _, cx| {
            let sample = root
                .items
                .iter()
                .find(|t| t.id == "sample-bunny")
                .unwrap()
                .clone();
            root.items.clear();
            root.podcasts.rows.clear();
            root.library.rows = (0..count)
                .map(|i| {
                    let mut tile = sample.clone();
                    tile.id = format!("sample-{i}");
                    tile.source = instance::LIBRARY.into();
                    tile.source_title = format!("Collection {}", i / 10);
                    tile.title = format!("Example movie {i}");
                    tile
                })
                .collect();
            root.reset_scroll();
            root.all_titles = all;
            cx.notify();
        })
        .unwrap();
    p
}

#[test]
fn a_shelf_grip_behind_the_home_tab_cannot_capture_its_tap() {
    let mut p = library_phone(150, false);
    p.window
        .update(&mut p.app, |ui, _, cx| {
            // Keep the synthetic collections separate from the single
            // bundled Films row and avoid polling a real library.
            for tile in &mut ui.library.rows {
                tile.category = "Movie".into();
            }
            ui.shelf = Shelf::Movies;
            ui.reset_scroll();
            cx.notify();
        })
        .unwrap();
    p.draw();
    p.draw();
    let (scroll, row) = p.read(|ui| {
        let groups = ui.display_groups(&ui.results());
        let row = groups
            .iter()
            .map(|(name, _)| ui.rails.handle(name))
            .find(|r| r.bounds().origin.y > px(860.))
            .expect("a shelf below the fold");
        (ui.scroll.clone(), row)
    });
    // The grab handle is centered 23 points above the 11 point gap.
    scroll.set_offset(point(px(0.), px(836.) - row.bounds().origin.y));
    p.draw();
    p.draw();
    assert!((row.bounds().origin.y - px(836.)).abs() < px(2.));
    p.tap(44., 802.);
    assert_eq!(p.read(|ui| ui.shelf), Shelf::Home);
}

#[test]
fn long_jumps_preserve_extents_and_first_tap_matches_the_new_view() {
    for all in [true, false] {
        let mut p = library_phone(150, all);
        p.draw();
        p.draw();
        let total = p.read(|r| r.scroll.max_offset().y);
        assert!(total > px(1500.));
        let first = p.read(|r| r.rails.handle("Collection 0"));
        if !all {
            first.set_offset(point(px(-96.), px(0.)));
        }
        for y in [-total, px(0.), -total] {
            p.window
                .update(&mut p.app, |r, _, cx| {
                    r.scroll.set_offset(point(px(0.), y));
                    cx.notify();
                })
                .unwrap();
            p.draw();
            assert_eq!(p.read(|r| r.scroll.max_offset().y), total);
            if !all {
                assert_eq!(first.offset().x, px(-96.));
            }
        }
        let (x, y, expected) = if all {
            let row = p.read(|r| r.rails.title_bounds(&r.scroll, 149).unwrap());
            (100., f32::from(row.center().y - total), "sample-149")
        } else {
            let row = p.read(|r| r.rails.handle("Collection 14").bounds());
            (
                f32::from(row.left()) + 120.,
                f32::from(row.bottom()) - 22.,
                "sample-140",
            )
        };
        assert!((0.0..844.).contains(&y));
        p.tap(x, y);
        assert_eq!(
            p.read(|r| r.detail.as_ref().map(|t| t.id.clone()))
                .as_deref(),
            Some(expected)
        );
    }
}

#[test]
fn virtual_titles_preserve_wrapping_sections_artwork_and_first_tap() {
    let mut p = library_phone(200, true);
    let id = uuid::Uuid::from_u128(123);
    p.window
        .update(&mut p.app, |ui, _, cx| {
            for (i, tile) in ui.library.rows.iter_mut().enumerate() {
                if i % 3 == 0 {
                    tile.title = "A long title that needs another line in portrait".into();
                    tile.subtitle = "A long subtitle that needs a second line too".into();
                } else {
                    tile.subtitle.clear();
                }
                if (100..140).contains(&i) {
                    tile.shelf = Shelf::Series;
                }
            }
            ui.library.rows[108].id = id.to_string();
            ui.changed(cx);
        })
        .unwrap();
    p.draw();
    let scroll = p.read(|ui| ui.scroll.clone());
    let rows: Vec<_> = p.read(|ui| {
        (0..200)
            .map(|i| ui.rails.title_bounds(&scroll, i).unwrap())
            .collect()
    });
    let extent = scroll.max_offset();
    assert!(rows[99].size.height > rows[98].size.height);
    assert!(rows[100].size.height > rows[101].size.height);
    for i in [195, 5, 100, 139, 108] {
        scroll.set_offset(point(px(0.), px(390.) - rows[i].center().y));
        p.draw();
        assert_eq!(scroll.max_offset(), extent);
        assert!(
            scroll.children_count() < 24,
            "hidden rows should share spacers"
        );
        for row in &rows {
            let y = row.center().y + scroll.offset().y;
            if (px(0.)..px(844.)).contains(&y) {
                assert!(
                    (0..scroll.children_count()).any(|i| scroll.bounds_for_item(i) == Some(*row)),
                    "missing or moved row {row:?} at {y:?}"
                );
            }
        }
    }
    let offset = scroll.offset();
    let passes = p.read(|ui| ui.data_passes);
    p.window
        .update(&mut p.app, |ui, _, cx| {
            instance::Library::deliver_test_cover(ui, id, cx);
        })
        .unwrap();
    p.draw();
    assert_eq!(p.read(|ui| ui.data_passes), passes);
    assert!(scroll.children_count() < 24, "a thumbnail rebuilt the entire list");
    assert_eq!(scroll.max_offset(), extent);
    assert_eq!(scroll.offset(), offset);
    assert!((0..scroll.children_count()).any(|i| scroll.bounds_for_item(i) == Some(rows[108])));
    p.tap(100., 390.);
    assert!(p.read(|ui| ui.detail.as_ref().is_some_and(|t| t.id == id.to_string())));
}

#[test]
fn large_title_lists_measure_only_visible_blocks_and_refine_wrapped_rows() {
    let mut p = library_phone(1000, true);
    p.window
        .update(&mut p.app, |ui, _, cx| {
            ui.library.rows[800].title =
                "A long title that needs another line of text in the phone layout".into();
            ui.library.rows[800].subtitle = "A subtitle that takes two lines as well".into();
            ui.library.rows[801].subtitle.clear();
            ui.changed(cx);
        })
        .unwrap();
    p.draw();
    let scroll = p.read(|ui| ui.scroll.clone());
    assert!(scroll.children_count() < 40);
    p.draw();
    let initial = p.read(|ui| ui.rails.title_bounds(&scroll, 800).unwrap());
    assert!(p.read(|ui| ui.rails.measured_title(800).is_none()));
    scroll.set_offset(point(px(0.), px(330.) - initial.center().y));
    p.draw();
    p.draw();
    let row = p.read(|ui| ui.rails.measured_title(800).unwrap());
    let next = p.read(|ui| ui.rails.measured_title(801).unwrap());
    assert!(row.size.height > next.size.height);
    assert!(row.bottom() < next.top());
    assert!((0..scroll.children_count()).any(|i| scroll.bounds_for_item(i) == Some(row)));
    let height = scroll.max_offset();
    scroll.set_offset(point(px(0.), -height.y));
    p.draw();
    p.draw();
    let last = p.read(|ui| ui.rails.measured_title(999).unwrap());
    assert!((0..scroll.children_count()).any(|i| scroll.bounds_for_item(i) == Some(last)));
    assert!(last.top() + scroll.offset().y <= scroll.bounds().bottom());
    assert!(scroll.children_count() < 40);
    assert!(p.read(|ui| ui.rails.reveal_title(&scroll, 800)));
    p.draw();
    assert!((0..scroll.children_count()).any(|i| scroll.bounds_for_item(i) == Some(row)));
}

#[test]
fn scrolling_titles_keep_the_measured_text_and_cancelled_tap_target() {
    let mut p = library_phone(80, true);
    p.window
        .update(&mut p.app, |ui, _, cx| {
            cx.set_reduce_motion(true);
            ui.preferences.glass = true;
            ui.in_menu = false;
            ui.selected = 38;
            ui.library.rows[38].title =
                "Over the mountains and across the valley to the sea and back again".into();
            ui.library.rows[38].subtitle =
                "An extended description with enough words to wrap in portrait".into();
            ui.changed(cx);
        })
        .unwrap();
    p.draw();
    let scroll = p.read(|ui| ui.scroll.clone());
    let row = p.read(|ui| ui.rails.title_bounds(&scroll, 38).unwrap());
    let extent = scroll.max_offset();
    let lines = |p: &mut Phone| {
        p.app
            .update_window(p.window.into(), |_, w, _| {
                w.painted_text()
                    .into_iter()
                    .filter(|line| {
                        let y = line.bounds.center().y - scroll.offset().y;
                        y >= row.top() && y <= row.bottom()
                    })
                    .map(|line| (line.text, line.x, line.baseline, line.bounds, line.mask))
                    .collect::<Vec<_>>()
            })
            .unwrap()
    };
    scroll.set_offset(point(px(0.), px(370.) - row.center().y));
    p.draw();
    let first = lines(&mut p);
    assert!(first.len() >= 5, "both captions should wrap: {first:?}");
    assert!(first.iter().any(|line| &*line.0 == "Play"));
    p.draw();
    assert_eq!(lines(&mut p), first);
    let offset = scroll.offset();
    scroll.set_offset(offset - point(px(0.), px(29.)));
    p.draw();
    let moved = lines(&mut p);
    assert_eq!(first.len(), moved.len());
    for (before, after) in first.iter().zip(&moved) {
        assert_eq!(before.0, after.0);
        assert_eq!(before.1, after.1);
        assert_eq!(before.3.top() - px(29.), after.3.top());
    }
    // Force a full layout at the same offset. Compare glyph positions,
    // wrapping and clipping with the preceding scroll frame.
    p.window
        .update(&mut p.app, |ui, _, cx| ui.changed(cx))
        .unwrap();
    p.draw();
    assert_eq!(lines(&mut p), moved);
    assert_eq!(scroll.max_offset(), extent);
    p.draw();
    p.input(TouchPhase::Started, 106., 341.);
    p.input(TouchPhase::Cancelled, 106., 341.);
    assert!(p.read(|ui| ui.detail.is_none() && ui.player.is_none()));
    p.tap(106., 341.);
    assert!(p.read(|ui| ui.detail.as_ref().is_some_and(|t| t.id == "sample-38")));
}

#[test]
fn an_artwork_neighbor_becomes_a_live_action_on_the_first_scroll_frame() {
    let mut p = library_phone(60, true);
    p.window
        .update(&mut p.app, |ui, _, cx| {
            ui.library.rows[30].action = Action::Browse;
            ui.changed(cx);
        })
        .unwrap();
    p.draw();
    let scroll = p.read(|ui| ui.scroll.clone());
    let row = p.read(|ui| ui.rails.title_bounds(&scroll, 30).unwrap());
    // Selecting a window from the unclamped offset would leave the first
    // part of this viewport blank until a second draw.
    scroll.set_offset(point(px(0.), -scroll.max_offset().y - px(1200.)));
    p.draw();
    assert_eq!(scroll.offset().y, -scroll.max_offset().y);
    assert!(
        p.app
            .update_window(p.window.into(), |_, w, _| {
                w.painted_text()
                    .iter()
                    .any(|line| line.text.ends_with("59"))
            })
            .unwrap()
    );
    scroll.set_offset(point(
        px(0.),
        scroll.bounds().bottom() + px(90.) - row.top(),
    ));
    p.draw();
    assert!((0..scroll.children_count()).any(|i| scroll.bounds_for_item(i) == Some(row)));
    scroll.set_offset(point(px(0.), px(440.) - row.center().y));
    p.draw();
    let button = p
        .app
        .update_window(p.window.into(), |_, w, _| {
            w.painted_text()
                .into_iter()
                .find(|line| &*line.text == "Browse")
                .expect("the new row should have a visible action")
                .bounds
                .center()
        })
        .unwrap();
    p.tap(button.x.into(), button.y.into());
    assert!(p.read(|ui| ui.parent.as_ref().is_some_and(|t| t.id == "sample-30")));
    assert!(p.read(|ui| ui.detail.is_none()));
}

#[test]
fn title_keys_reveal_the_logical_selection_after_a_touch_jump() {
    let mut p = library_phone(160, true);
    p.window
        .update(&mut p.app, |ui, _, cx| {
            ui.in_menu = false;
            ui.selected = 120;
            cx.notify();
        })
        .unwrap();
    p.draw();
    let scroll = p.read(|ui| ui.scroll.clone());
    let rows: Vec<_> = p.read(|ui| {
        (0..160)
            .map(|i| ui.rails.title_bounds(&scroll, i).unwrap())
            .collect()
    });
    let passes = p.read(|ui| ui.data_passes);
    for (offset, key, index) in [(px(0.), "down", 121), (-scroll.max_offset().y, "up", 120)] {
        scroll.set_offset(point(px(0.), offset));
        p.draw();
        dispatch(&mut p, key);
        assert_eq!(p.read(|ui| ui.selected), index);
        assert_eq!(p.read(|ui| ui.data_passes), passes);
        assert!(scroll.children_count() < 24);
        let row = rows[index];
        assert!((0..scroll.children_count()).any(|i| scroll.bounds_for_item(i) == Some(row)));
        assert!(row.top() + scroll.offset().y >= scroll.bounds().top());
        assert!(row.bottom() + scroll.offset().y <= scroll.bounds().bottom());
    }
    dispatch(&mut p, "i");
    assert!(p.read(|ui| ui.detail.as_ref().is_some_and(|t| t.id == "sample-120")));
}

#[test]
#[ignore = "local before/after timing, run with --ignored --nocapture"]
fn measure_large_library_scroll() {
    let mut p = library_phone(1000, true);
    for all in [true, false] {
        p.window
            .update(&mut p.app, |root, _, cx| {
                root.reset_scroll();
                root.all_titles = all;
                cx.notify();
            })
            .unwrap();
        p.draw();
        p.draw();
        let total = p.read(|r| r.scroll.max_offset().y);
        assert!(total > px(10000.));
        let mut elapsed = vec![];
        for i in 1..=32 {
            p.window
                .update(&mut p.app, |r, _, cx| {
                    r.scroll.set_offset(point(px(0.), px(-40. * i as f32)));
                    cx.notify();
                })
                .unwrap();
            let start = std::time::Instant::now();
            p.draw();
            elapsed.push(start.elapsed().as_micros());
            assert_eq!(p.read(|r| r.scroll.max_offset().y), total);
        }
        elapsed.sort_unstable();
        println!(
            "1000 titles, all_titles={all}, median {} us, p90 {} us",
            elapsed[16], elapsed[28]
        );
    }

    // Compare two notification paths on the same headless renderer. Include
    // layout and paint, excluding the cost of downloading and decoding art.
    let mut p = library_phone(200, true);
    p.window.update(&mut p.app, |ui, _, cx| {
        for (i, row) in ui.library.rows.iter_mut().enumerate() {
            row.id = uuid::Uuid::from_u128((i + 1) as u128).to_string();
        }
        ui.changed(cx);
    }).unwrap();
    p.draw();
    p.draw();
    let scroll = p.read(|ui| ui.scroll.clone());
    let extent = scroll.max_offset();
    let mut times = [vec![], vec![]];
    for round in 0..10 {
        for pass in 0..2 {
            let full = (round + pass) % 2 == 0;
            p.window.update(&mut p.app, |ui, _, cx| {
                instance::Library::deliver_test_cover(ui, uuid::Uuid::from_u128(1 + round % 5), cx);
                if full {
                    ui.changed(cx);
                }
            }).unwrap();
            let start = std::time::Instant::now();
            p.draw();
            times[usize::from(full)].push(start.elapsed().as_micros());
            assert_eq!(scroll.max_offset(), extent);
            if !full {
                assert!(scroll.children_count() < 24);
            }
            p.draw(); // warm the measured bounds again before the next trial
        }
    }
    for (label, mut samples) in ["pixels only", "data invalidation"].into_iter().zip(times) {
        samples.sort_unstable();
        println!("200 titles, cover arrival, {label}, median {} us", (samples[4] + samples[5]) / 2);
    }
    drop(p);
    measure_incremental_cover_scroll();
}

#[test]
fn warmed_home_tracks_history_and_feature_changes_without_source_updates() {
    let mut p = library_phone(120, false);
    p.draw();
    let passes = p.read(|ui| ui.data_passes);
    let keys = p.read(|ui| [30, 70].map(|i| progress::Key::new(&ui.library.rows[i])));
    keys[0].save(15, 90);
    keys[1].save(25, 90);
    p.draw();
    let check = |p: &mut Phone, hero: &str, other: &str| {
        p.read(|ui| {
            let rows = ui.draw_results();
            assert_eq!(ui.feature(&rows).unwrap().id, hero);
            let groups = ui.draw_groups(&rows);
            assert_eq!(groups[0].0, "Continue Watching");
            assert_eq!(groups[0].1.len(), 1);
            assert_eq!(groups[0].1[0].id, other);
        });
    };
    check(&mut p, "sample-70", "sample-30");
    p.window
        .update(&mut p.app, |ui, _, cx| {
            ui.rotate_feature(true);
            cx.notify();
        })
        .unwrap();
    p.draw();
    check(&mut p, "sample-30", "sample-70");
    for key in keys {
        key.save(0, 90);
    }
    p.draw();
    p.read(|ui| {
        assert_eq!(ui.data_passes, passes);
        assert_eq!(ui.draw_groups(&ui.draw_results())[0].0, "Collection 0");
    });
}

#[test]
fn cached_titles_keep_live_art_and_refresh_same_length_source_replacements() {
    let mut p = library_phone(320, true);
    let id = uuid::Uuid::from_u128(1);
    p.window
        .update(&mut p.app, |ui, _, cx| {
            ui.shelf = Shelf::Movies;
            ui.sort = Sort::Title;
            for row in &mut ui.library.rows {
                row.category = "Films".into();
            }
            ui.library.rows[0].id = id.to_string();
            let mut other = ui.library.rows[0].clone();
            other.source = instance::DEVICE.into();
            other.category = "Movie".into();
            ui.on_device.rows.push(other);
            cx.set_reduce_motion(true);
            ui.changed(cx);
        })
        .unwrap();
    p.draw();
    let builds = p.read(|ui| ui.rails.order_builds.get());
    p.window
        .update(&mut p.app, |ui, _, cx| {
            instance::Library::deliver_test_cover(ui, id, cx);
        })
        .unwrap();
    p.draw();
    p.read(|ui| {
        let rows = ui.draw_results();
        assert_eq!(rows.len(), 321);
        assert_eq!(rows[0].source, instance::DEVICE);
        assert_eq!(rows[1].source, instance::LIBRARY);
        assert!(ui.artwork(rows[1]).is_some());
        assert_eq!(ui.rails.order_builds.get(), builds);
    });
    p.window
        .update(&mut p.app, |ui, _, cx| {
            ui.on_device.rows[0].title = "Updated movie".into();
            ui.on_device.rows[0].category = "Films".into();
            ui.changed(cx);
        })
        .unwrap();
    p.draw();
    p.read(|ui| {
        let rows = ui.draw_results();
        assert_eq!(rows.last().unwrap().title, "Updated movie");
        assert_eq!(rows[0].source, instance::LIBRARY);
        assert_eq!(ui.draw_filters().0, ["Films"]);
        assert_eq!(ui.rails.order_builds.get(), builds + 1);
    });
}

/// Include the complete warmed view, including ranking, groups, category
/// controls, layout and paint. No network, GPU presentation or vsync.
#[test]
#[ignore = "local performance comparison"]
fn measure_library_page_draws() {
    let mut p = library_phone(10_000, false);
    p.window
        .update(&mut p.app, |ui, _, cx| {
            for (i, tile) in ui.library.rows.iter_mut().enumerate() {
                tile.source_title = format!("Collection {}", i / 1000);
            }
            for tile in ui.library.rows.iter().step_by(77).take(128) {
                progress::Key::new(tile).save(15, 90);
            }
            ui.changed(cx);
        })
        .unwrap();
    for (name, shelf, sort) in [
        ("Home", Shelf::Home, Sort::Featured),
        ("Movies A-Z", Shelf::Movies, Sort::Title),
    ] {
        p.window
            .update(&mut p.app, |ui, _, cx| {
                ui.shelf = shelf;
                ui.sort = sort;
                ui.all_titles = shelf == Shelf::Movies;
                ui.reset_scroll();
                ui.changed(cx);
            })
            .unwrap();
        p.draw();
        p.draw();
        let scroll = p.read(|ui| ui.scroll.clone());
        let extent = scroll.max_offset();
        assert!(extent.y > px(1280.));
        let mut samples = vec![];
        for frame in 1..=64 {
            let y = px(-20. * frame as f32);
            scroll.set_offset(point(px(0.), y));
            let start = std::time::Instant::now();
            p.draw();
            samples.push(start.elapsed().as_micros());
            assert_eq!(scroll.offset().y, y);
            assert_eq!(scroll.max_offset(), extent);
        }
        samples.sort_unstable();
        println!(
            "10000 titles, {name}, 128 positions, median {} us, p95 {} us, max {} us",
            (samples[31] + samples[32]) / 2, samples[60], samples[63],
        );
    }
    p.read(|ui| {
        for tile in ui.library.rows.iter().step_by(77).take(128) {
            progress::Key::new(tile).save(0, 90);
        }
    });
}

// Measure the UI work from delivery of a decoded thumbnail through painting
// a scrolling list. Keep cold layout separate and report the entire tail.
// This headless test cannot measure a physical display or network fetch.
fn measure_incremental_cover_scroll() {
    use std::time::Instant;
    let setup = Instant::now();
    let mut p = library_phone(10_000, true);
    p.window
        .update(&mut p.app, |ui, _, cx| {
            for (index, row) in ui.library.rows.iter_mut().enumerate() {
                row.id = uuid::Uuid::from_u128(index as u128 + 1).to_string();
            }
            ui.changed(cx);
        })
        .unwrap();
    p.draw();
    let cold_us = setup.elapsed().as_micros();
    p.draw();
    let scroll = p.read(|r| r.scroll.clone());
    let extent = scroll.max_offset();
    assert!(extent.y > px(100_000.));
    let mut samples = Vec::with_capacity(64);
    for frame in 0..64 {
        let index = 2 + frame % 3;
        let id = uuid::Uuid::from_u128(index as u128 + 1);
        let y = (16 - (frame as i32 % 32 - 16).abs()) as f32 * 8.;
        let start = Instant::now();
        p.window
            .update(&mut p.app, |ui, _, cx| {
                ui.scroll.set_offset(point(px(0.), px(-y)));
                instance::Library::deliver_test_cover(ui, id, cx);
                cx.notify();
            })
            .unwrap();
        p.draw();
        samples.push(start.elapsed().as_micros());
        assert_eq!(scroll.offset().y, px(-y));
        assert_eq!(scroll.max_offset(), extent);
        assert!(scroll.children_count() < 24);
        assert!(p.read(|ui| ui.library.image(&ui.library.rows[index]).is_some()));
    }
    samples.sort_unstable();
    println!(
        "10000 titles, incremental cover scroll, fixture_to_first_draw_us={cold_us} frames={} median_us={} p95_us={} max_us={}",
        samples.len(),
        (samples[31] + samples[32]) / 2,
        samples[60],
        samples[63],
    );
}

#[test]
fn home_rotation_includes_the_official_release_without_a_catalog_row() {
    let mut phone = Phone::new();
    phone
        .window
        .update(&mut phone.app, |ui, _, cx| {
            ui.feature_index = 0;
            ui.rotate_feature(false);
            let tile = ui.feature(&ui.results()).unwrap();
            assert!(youtube::is_release(tile));
            assert_eq!(
                tile.source_url,
                "https://www.youtube.com/watch?v=LDU_Txk06tM"
            );
            assert!(tile.preview.is_none());
            assert!(!ui.results().into_iter().any(youtube::is_release));
            let target = surface::Target::from(tile);
            ui.select_target(&target, true, cx);
            assert!(ui.detail.as_ref().is_some_and(youtube::is_release));
            ui.changed(cx);
        })
        .unwrap();
    phone.draw();
    phone
        .window
        .update(&mut phone.app, |ui, _, _| {
            assert!(ui.release_art.get().is_some_and(Option::is_some));
            ui.close_detail();
            ui.rotate_feature(true);
            assert_eq!(ui.feature(&ui.results()).unwrap().id, "sample-bunny");
            ui.preferences.sources.insert("youtube".into(), false);
            ui.rotate_feature(false);
            assert!(!youtube::is_release(ui.feature(&ui.results()).unwrap()));
            assert!(ui.home_release().is_none());
        })
        .unwrap();
}

#[test]
fn first_tap_after_a_sheet_claims_an_existing_touch_still_works() {
    let mut phone = Phone::local();
    let bounds = phone.read(|ui| ui.rails.handle("Movies").bounds());
    let x = f32::from(bounds.origin.x) + 120.;
    let y = f32::from(bounds.origin.y + bounds.size.height) - 22.;
    phone.tap(x, y);
    assert!(phone.read(|ui| ui.detail.is_some()));
    phone.input(TouchPhase::Started, 193., 325.);
    phone.input(TouchPhase::Moved, 195., 466.);
    phone.input(TouchPhase::Ended, 196., 477.);
    assert!(phone.read(|ui| ui.detail.is_none()));
    phone.tap(x, y);
    assert!(phone.read(|ui| ui.detail.is_some()));
}

#[test]
fn home_resumes_across_media_and_skips_missing_or_finished_titles() {
    let mut p = Phone::new();
    p.window
        .update(&mut p.app, |ui, _, _| {
            let pick = |shelf, action| {
                ui.items
                    .iter()
                    .find(|t| t.shelf == shelf && t.action == action)
                    .unwrap()
                    .clone()
            };
            let film = pick(Shelf::Movies, Action::Play);
            let book = pick(Shelf::Books, Action::Read);
            let song = pick(Shelf::Music, Action::Play);
            let chapter = pick(Shelf::Audiobooks, Action::Play);
            for (tile, label) in [
                (&film, "Continue Watching"),
                (&book, "Continue Reading"),
                (&song, "Continue Listening"),
                (&chapter, "Continue Listening"),
            ] {
                progress::Key::new(tile).save(31, 100);
                let rows = ui.results();
                let hero = ui.feature(&rows).unwrap();
                assert_eq!(hero.id, tile.id);
                assert_eq!(home::label(hero), label);
                assert!(home::continuing(hero));
                assert_eq!(material::progress(hero), Some(0.31));
                assert!(
                    !ui.grouped(&rows)
                        .iter()
                        .flat_map(|(_, r)| r)
                        .any(|t| t.id == hero.id && t.source == hero.source)
                );
            }
            progress::Key::new(&chapter).save(0, 100);
            progress::Key::new(&song).save(100, 100);
            assert_eq!(ui.feature(&ui.results()).unwrap().id, book.id);
            ui.items.retain(|t| t.source != book.source);
            assert_eq!(ui.feature(&ui.results()).unwrap().id, film.id);
            for t in [&book, &film] {
                progress::Key::new(t).save(0, 100);
            }
        })
        .unwrap();
}

#[test]
fn home_advances_episodes_without_restarting_finished_shows() {
    let mut p = Phone::new();
    p.read(|ui| {
        let show = ui.items.iter().find(|t| series::direct(t)).unwrap();
        let episodes: Vec<_> = ui
            .items
            .iter()
            .filter(|t| t.parent.as_ref() == Some(&show.id))
            .collect();
        let key = progress::Key::new(episodes[0]);
        key.save(13, 80);
        assert_eq!(ui.feature(&ui.results()).unwrap().id, episodes[0].id);
        key.save(80, 80);
        let rows = ui.results();
        let next = ui.feature(&rows).unwrap();
        assert_eq!(next.id, episodes[1].id);
        assert!(home::continuing(next));
        assert!(material::progress(next).is_none());
        let last = progress::Key::new(episodes.last().unwrap());
        last.save(80, 80);
        assert!(!ui.results().iter().any(|t| home::continuing(t)));
        last.save(0, 80);
        key.save(0, 80);
    });
}

#[test]
fn home_prioritizes_playable_library_and_rotates_without_losing_access_to_discovery() {
    let mut p = Phone::new();
    p.window
        .update(&mut p.app, |ui, _, _| {
            let mut film = ui
                .items
                .iter()
                .find(|t| t.id == "sample-bunny")
                .unwrap()
                .clone();
            film.source = instance::LIBRARY.into();
            film.source_title = "Your library".into();
            film.id = "first".into();
            let mut folder = film.clone();
            folder.id = "folder".into();
            folder.action = Action::Browse;
            let mut song = film.clone();
            song.id = "second".into();
            song.shelf = Shelf::Music;
            song.category = "Audio".into();
            ui.library.rows = vec![folder, film, song];
            for index in 0..16 {
                ui.feature_index = index;
                let rows = ui.results();
                let t = ui.feature(&rows).unwrap();
                assert_eq!(t.id, if index % 2 == 0 { "first" } else { "second" });
                assert_eq!(rows[1].source, instance::LIBRARY);
                assert!(rows.iter().any(|t| t.action == Action::Open));
                let groups = ui.grouped(&rows);
                assert!(groups[0].0.starts_with("My "));
                assert!(
                    groups
                        .iter()
                        .all(|(_, row)| row.iter().all(|t| t.shelf == row[0].shelf))
                );
            }
            ui.library.rows[1].plan["progress"] = serde_json::json!(420);
            let t = ui.feature(&ui.results()).unwrap();
            assert_eq!(t.id, "first");
            assert!(home::continuing(t));
            ui.library.rows.clear();
            ui.feature_index = 0;
            let groups = ui.grouped(&ui.results());
            for title in [
                "Movies",
                "Music",
                "TV Shows",
                "Books",
                "Audiobooks",
                "Podcasts",
            ] {
                assert!(groups.iter().any(|(name, _)| name == title), "{title}");
            }
            let mut seen = Vec::new();
            for index in 0..24 {
                ui.feature_index = index;
                let t = ui.feature(&ui.results()).unwrap();
                if !seen.contains(&t.shelf) {
                    seen.push(t.shelf);
                }
                if t.action == Action::Open {
                    assert!(!t.source_url.is_empty());
                }
            }
            assert!(seen.len() >= 6);
        })
        .unwrap();
}

#[test]
fn home_podcast_progress_follows_release_order_and_permissions() {
    let mut p = Phone::new();
    p.window
        .update(&mut p.app, |ui, _, _| {
            let show = ui.podcasts.rows[0].clone();
            let mut current = show.clone();
            current.parent = Some(show.id.clone());
            current.id = "episode-first".into();
            current.action = Action::Play;
            current.plan = serde_json::json!({"item":{"kind":"audio"}});
            let mut next = current.clone();
            next.id = "episode-next".into();
            ui.home.remember(&show);
            ui.home.remember(&next);
            ui.home.remember(&current);
            let key = progress::Key::new(&current);
            key.save(10, 90);
            let head = ui.feature(&ui.results()).unwrap();
            assert_eq!(head.id, current.id);
            assert_eq!(home::label(head), "Continue Listening");
            key.save(90, 90);
            assert_eq!(ui.feature(&ui.results()).unwrap().id, next.id);
            ui.preferences.hidden.push(next.id.clone());
            assert!(!ui.results().iter().any(|t| home::continuing(t)));
            key.save(0, 90);
        })
        .unwrap();
}

#[test]
fn guide_category_swipes_never_seek_the_timeline() {
    for expanded in [false, true] {
        let mut phone = Phone::new();
        phone
            .window
            .update(&mut phone.app, |ui, _, cx| {
                ui.preferences.directory = true;
                ui.preferences.glass = true;
                ui.browse(Shelf::Guide);
                ui.guide.expanded = expanded;
                ui.changed(cx);
            })
            .unwrap();
        phone.draw();
        let rail = phone.read(|ui| ui.guide.genres.clone());
        let y = f32::from(rail.bounds().center().y);
        let end = rail.max_offset().x;
        assert!(end > px(100.), "rail missing at {y}");
        let mut drag = |from, to, row, phase| {
            phone.input(TouchPhase::Started, from, row);
            phone.input(TouchPhase::Moved, to, row);
            phone.input(phase, to, row);
            phone.read(|ui| ui.guide.cursor)
        };
        assert_eq!(drag(275., 175., y, TouchPhase::Ended), None);
        assert_eq!(rail.offset().x, px(-100.));
        rail.set_offset(point(-end, px(0.)));
        assert_eq!(drag(275., 175., y, TouchPhase::Cancelled), None);
        assert_eq!(rail.offset().x, -end);
        assert!(drag(275., 175., y + 150., TouchPhase::Ended).is_some());
        assert_eq!(rail.offset().x, -end);
        let future = drag(130., 250., y, TouchPhase::Ended);
        assert!(future.is_some());
        assert_eq!(rail.offset().x, -end + px(120.));
        assert_eq!(drag(260., 179., y, TouchPhase::Ended), future);
    }
}

#[test]
fn collections_open_a_franchise_and_return_to_its_rail() {
    let mut p = Phone::new();
    p.window
        .update(&mut p.app, |ui, _, _| ui.browse(Shelf::Collections))
        .unwrap();
    p.draw();
    p.read(|r| {
        let rows = r.results();
        assert!(!r.needs_library() && !r.my_library());
        assert!(rows.len() >= 18);
        assert_eq!(r.grouped(&rows)[0].1[0].title, "Star Wars");
    });
    p.tap(99., 247.);
    p.read(|r| {
        assert!(r.in_franchise() && r.detail.is_none());
        assert_eq!(r.parent.as_ref().unwrap().title, "Star Wars");
        let groups = r.display_groups(&r.results());
        let names = groups.iter().map(|g| g.0.as_str()).collect::<Vec<_>>();
        assert_eq!(
            names,
            ["Movies", "TV shows", "Books", "Audiobooks", "Podcasts"]
        );
    });
    p.tap(49., 91.);
    p.read(|r| {
        assert!(r.parent.is_none());
        assert_eq!(r.grouped(&r.results())[0].1[0].title, "Star Wars");
    });
    p.tap(274., 91.);
    p.read(|r| {
        assert!(r.my_library());
        assert!(r.results().iter().all(|tile| r.library_member(tile)));
    });
}

/// Time actual Home selection and grouping with a full playback history.
/// Run alone with --ignored --nocapture, keeping the same optimization level.
#[test]
#[ignore = "local performance comparison"]
fn home_library_runtime() {
    use std::{hint::black_box, time::Instant};
    let mut p = Phone::new();
    p.window
        .update(&mut p.app, |ui, _, _| {
            let mut film = ui
                .items
                .iter()
                .find(|t| t.id == "sample-bunny")
                .unwrap()
                .clone();
            film.source = instance::LIBRARY.into();
            film.source_title = "Your library".into();
            ui.library.rows = (0..10_000)
                .map(|i| {
                    let mut t = film.clone();
                    t.id = format!("movie-{i}");
                    t
                })
                .collect();
            for t in ui.library.rows.iter().step_by(77).take(128) {
                progress::Key::new(t).save(15, 90);
            }
            let mut samples = Vec::new();
            for _ in 0..21 {
                let start = Instant::now();
                let rows = black_box(ui.results());
                let groups = black_box(ui.display_groups(&rows));
                samples.push(start.elapsed());
                assert_eq!(rows[0].id, "movie-9779");
                assert_eq!(groups[0].0, "Continue Watching");
                assert_eq!(groups[0].1.len(), 127);
                assert_eq!(groups[1].1.len(), 9872);
            }
            samples.sort_unstable();
            eprintln!(
                "Home selection + groups, 10k titles, 128 positions, median {:?}, p90 {:?}",
                samples[10], samples[18]
            );
            for t in ui.library.rows.iter().step_by(77).take(128) {
                progress::Key::new(t).save(0, 90);
            }
        })
        .unwrap();
}

#[test]
fn games_take_input_restore_progress_and_release_focus() {
    let mut p = Phone::new();
    p.window
        .update(&mut p.app, |r, _, _| r.browse(Shelf::Games))
        .unwrap();
    p.draw();
    p.tap(133., 221.);
    assert_eq!(p.read(|r| r.games.turns()), Some(0));
    p.tap(152., 390.);
    assert_eq!(p.read(|r| r.games.turns()), Some(1));
    dispatch(&mut p, "right");
    dispatch(&mut p, "enter");
    assert_eq!(p.read(|r| r.games.turns()), Some(2));
    dispatch(&mut p, "escape");
    dispatch(&mut p, "escape");
    assert!(!p.read(|r| r.games.active()));
    dispatch(&mut p, "enter");
    assert_eq!(p.read(|r| r.games.turns()), Some(2));
    dispatch(&mut p, "escape");
    dispatch(&mut p, "down");
    dispatch(&mut p, "enter");
    assert_eq!(p.read(|r| r.games.turns()), Some(0));
    dispatch(&mut p, "escape");
    dispatch(&mut p, "escape");
    dispatch(&mut p, "left");
    assert!(p.read(|r| r.in_menu));
}
#[test]
fn games_tv_remote_opens_full_library_without_media_search() {
    let mut p = Phone::at(1280., 720.);
    p.window
        .update(&mut p.app, |r, _, _| {
            r.television = true;
            r.browse(Shelf::Search);
            assert!(!search::FACETS.iter().any(|(_, label)| *label == "Games"));
            r.query = "Lightwell".into();
            assert!(!r.results().iter().any(|g| g.shelf == Shelf::Games));
            r.browse(Shelf::Games);
            r.in_menu = false;
        })
        .unwrap();
    for i in 0..p.read(|r| r.games.rows.len()) {
        assert_eq!(p.read(|r| r.selected), i);
        dispatch(&mut p, "enter");
        assert!(p.read(|r| r.games.active()));
        for key in ["right", "enter", "escape", "escape"] {
            dispatch(&mut p, key)
        }
        assert!(!p.read(|r| r.games.active()));
        dispatch(&mut p, "down");
    }
}


#[test]
fn home_shortcuts_remain_visible_after_episode_art_loads_on_tv_and_desktop() {
    for (width, height, television) in [
        (1280., 720., true),
        (1920., 1080., true),
        (1280., 720., false),
        (2560., 1080., false),
    ] {
        let mut p = Phone::at(width, height);
        p.window
            .update(&mut p.app, |ui, _, cx| {
                ui.television = television;
                let tile = ui
                    .items
                    .iter()
                    .find(|t| t.id == "sample-bunny")
                    .unwrap()
                    .clone();
                ui.items = vec![tile.clone()];
                ui.home.discoveries.clear();
                ui.browse(Shelf::Home);
                ui.home.selection = Some(surface::Target::from(&tile));
                ui.changed(cx);
            })
            .unwrap();
        let mut initial = None;
        for (w, h) in [(1600, 900), (400, 300), (1920, 800), (400, 500)] {
            p.window
                .update(&mut p.app, |ui, _, cx| {
                    *ui.bunny = image_for(image::RgbaImage::from_pixel(
                        w,
                        h,
                        image::Rgba([40, 80, 120, 255]),
                    ));
                    ui.changed(cx);
                })
                .unwrap();
            p.draw();
            assert_eq!(
                p.read(|ui| ui.feature(&ui.results()).unwrap().id.clone()),
                "sample-bunny"
            );
            let shortcuts = p.read(|ui| ui.home.shortcuts.bounds());
            assert!(
                shortcuts.size.height >= px(42.),
                "{width}x{height} television={television}"
            );
            assert!(
                shortcuts.top() > px(0.) && shortcuts.bottom() <= px(height),
                "Shortcuts left viewport: {shortcuts:?}"
            );
            if let Some(before) = initial {
                assert_eq!(shortcuts, before, "Artwork aspect moved the Home shortcuts");
            } else {
                initial = Some(shortcuts);
            }
        }
        let shortcuts = initial.unwrap();
        // Activate the same painted click target used by the tvOS focus map.
        let movies = p.read(|ui| {
            let online = ui.home.online.available(&ui.preferences);
            shortcuts.left() + px(if online { 154. + 8. + 45. } else { 45. })
        });
        p.tap(movies.into(), shortcuts.center().y.into());
        assert_eq!(p.read(|ui| ui.shelf), Shelf::Movies);
    }
}

#[test]
fn more_keeps_remote_visible_during_navigation_and_on_return() {
    for (width, height, tv) in [(1280., 720., true), (390., 844., false)] {
        let mut p = Phone::at(width, height);
        p.window
            .update(&mut p.app, |root, _, cx| {
                root.television = tv;
                root.browse(Shelf::More);
                root.in_menu = false;
                root.error = "Offline".into();
                root.changed(cx);
            })
            .unwrap();
        p.draw();
        let remote = p.read(|r| r.order.iter().position(|s| *s == Shelf::Remote).unwrap());
        let assert_visible = |p: &mut Phone, index| {
            p.read(|r| {
                assert_eq!(r.shelf, Shelf::More);
                assert_eq!(r.selected, index);
                let viewport = r.scroll.bounds();
                let row = r.scroll.bounds_for_item(index + 1).expect("destination row");
                let offset = r.scroll.offset().y;
                assert!(row.top() + offset >= viewport.top() - px(1.));
                assert!(row.bottom() + offset <= viewport.bottom() + px(1.));
            });
        };
        for i in 1..=remote {
            dispatch(&mut p, "down");
            assert_visible(&mut p, i);
        }
        assert!(p.read(|r| r.scroll.offset().y < px(0.)));
        dispatch(&mut p, "enter");
        assert_eq!(p.read(|r| r.shelf), Shelf::Remote);
        dispatch(&mut p, "enter");
        assert_visible(&mut p, remote);
        for i in (0..remote).rev() {
            dispatch(&mut p, "up");
            assert_visible(&mut p, i);
        }
    }
}

#[test]
fn selected_games_stay_clear_of_floating_phone_tabs() {
    for (width, height) in [(320., 568.), (390., 844.)] {
        let mut p = Phone::at(width, height);
        p.window
            .update(&mut p.app, |r, _, _| {
                r.browse(Shelf::Games);
                r.in_menu = false;
            })
            .unwrap();
        p.draw();
        for _ in 0..8 {
            dispatch(&mut p, "down");
            p.read(|r| {
                let row = r.scroll.bounds_for_item(r.selected + 1).unwrap();
                let bottom = row.bottom() + r.scroll.offset().y;
                assert!(bottom <= px(height - player_layout::NAV_CLEARANCE + 1.),
                        "Selected game ends at {bottom:?} behind the floating tabs");
            });
        }
        assert!(p.read(|r| r.scroll.offset().y < px(0.)));
    }
}

#[test]
fn phone_browse_actions_stay_in_home_position_over_scrolled_pages() {
    let mut p = Phone::at(320., 568.);
    for shelf in catalog::TABS.into_iter().chain([Shelf::More, Shelf::Live]) {
        p.window
            .update(&mut p.app, |ui, _, cx| {
                cx.set_reduce_motion(true);
                ui.preferences.glass = true;
                ui.browse(shelf);
                ui.changed(cx);
            })
            .unwrap();
        p.draw();
        let scroll = p.read(|ui| ui.scroll.clone());
        if !matches!(shelf, Shelf::Sports | Shelf::Guide | Shelf::Live) {
            assert_eq!(scroll.bounds().top(), px(0.), "{shelf:?}");
        }
        scroll.set_offset(point(px(0.), -scroll.max_offset().y));
        p.draw();
        p.input(TouchPhase::Started, 275., 35.);
        p.input(TouchPhase::Cancelled, 275., 35.);
        assert_eq!(p.read(|ui| ui.shelf), shelf);
        p.tap(224., 35.);
        assert_eq!(p.read(|ui| ui.shelf), Shelf::Search, "from {shelf:?}");
        if shelf == Shelf::Search {
            assert!(p.read(|ui| ui.searching && ui.scroll.offset().y == px(0.)));
        }
    }
    p.tap(275., 35.);
    assert!(p.read(|ui| ui.shelf == Shelf::Settings && !ui.settings.overview()));
}

#[test]
fn music_opens_in_library_and_returns_from_categories_and_imports() {
    use music_library::{Page, Lane};
    let mut p = Phone::new();
    p.window
        .update(&mut p.app, |ui, _, cx| {
            ui.browse(Shelf::Music);
            ui.changed(cx);
        })
        .unwrap();
    p.draw();
    assert!(p.read(|ui| ui.my_library() && ui.music_page == Page::Library));
    assert_eq!(p.read(|ui| ui.music_lane), Lane::Albums);
    for (i,lane) in [Lane::Playlists, Lane::Artists, Lane::Albums, Lane::Songs,
        Lane::Favorites, Lane::Recent].into_iter().enumerate() {
        p.tap(123., 92. + i as f32 * 49.);
        assert_eq!(p.read(|ui| ui.music_page), Page::Collection);
        assert_eq!(p.read(|ui| ui.music_lane), lane);
        p.tap(40., 35.);
        assert_eq!(p.read(|ui| ui.music_page), Page::Library);
    }
    p.tap(257.,35.);
    assert_eq!(p.read(|ui| ui.music_page), Page::Transfer);
    dispatch(&mut p, "escape");
    assert_eq!(p.read(|ui| ui.music_page), Page::Library);
    p.tap(122.,801.);
    assert_eq!(p.read(|ui| ui.music_page), Page::Discover);
    p.tap(264.,801.);
    assert!(p.read(|ui| ui.my_library() && ui.music_lane == Lane::Albums));
}

#[test]
fn music_receives_songs_without_albums_after_navigation() {
    let mut p=Phone::new();
    p.window.update(&mut p.app, |ui, _, cx| {
        ui.browse(Shelf::Music);
        assert!(ui.results().is_empty());
        let item = serde_json::from_value(serde_json::json!({
            "Type": "Audio", "Name": "Unfiled", "Id": uuid::Uuid::from_u128(81)
        })).unwrap();
        ui.library.rows = vec![instance::tile(&item, "Music".into(), Shelf::Music, None).unwrap()];
        assert_eq!(ui.results().len(),1);
        assert!(shuffle::song(ui.results()[0]));
        ui.query="Unfiled".into();
        ui.switch_music(Some(music_library::Lane::Artists),cx);
        assert!(ui.results().is_empty() && ui.query.is_empty());
        ui.music_home(cx);
        assert_eq!(ui.results().len(),1);
    }).unwrap();
}

#[test]
fn music_sections_keep_the_integrated_library_and_search_available() {
    let mut p = Phone::at(320., 640.);
    p.window.update(&mut p.app, |ui, _, cx| {
        ui.browse(Shelf::Music);
        assert_eq!(ui.music_section, MusicSection::Library);
        for section in [MusicSection::Home, MusicSection::New, MusicSection::Radio,
            MusicSection::Library, MusicSection::Search] {
            ui.select_music_section(section, cx);
            assert_eq!(ui.music_section, section);
            assert_eq!(ui.shelf, if section == MusicSection::Radio { Shelf::Radio } else { Shelf::Music });
            if matches!(section, MusicSection::Home | MusicSection::Library | MusicSection::Search) {
                assert!(ui.my_library(), "Music sections must retain integrated library ownership");
            }
            assert!(!ui.searching, "Selecting Search must not start text editing");
        }
        ui.query = "Fixture artist".into();
        ui.music_home(cx);
        assert_eq!(ui.music_section, MusicSection::Library);
        assert!(ui.query.is_empty());
        assert!(!ui.apple_music.catalog);
    }).unwrap();
    p.draw();
}
