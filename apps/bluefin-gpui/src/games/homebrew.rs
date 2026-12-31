//! Curated links to author pages. These are never game manifests, sync targets,
//! or launch URLs supplied by a library. The user chooses a local file separately.
use super::*;

#[derive(Debug, PartialEq, Eq)]
pub(super) struct Listing {
    pub title: &'static str,
    pub system: System,
    pub summary: &'static str,
    pub instructions: &'static str,
    pub page: &'static str,
    pub action: &'static str,
}

pub(super) const PICKS: &[Listing] = &[
    Listing {
        title: "Spacegulls",
        system: System::Nes,
        summary: "Fly through a platform adventure for one or two players.",
        instructions: "Morphcat Games offers the NES ROM on itch.io with an optional payment. Choose Download Now and save the .nes file. Return here and choose Add game files.",
        page: "https://morphcatgames.itch.io/spacegulls",
        action: "Open itch.io",
    },
    Listing {
        title: "Tobu Tobu Girl",
        system: System::GameBoy,
        summary: "Bounce and dash up the sky to rescue a runaway cat.",
        instructions: "Tangram Games offers the Game Boy package on itch.io with an optional payment. Extract the .gb file first. Return here and choose Add game files.",
        page: "https://tangramgames.itch.io/tobutobugirl",
        action: "Open itch.io",
    },
    Listing {
        title: "Space Tonbow GG",
        system: System::Cart(cartridge::Kind::GameGear),
        summary: "Pilot a mechanical dragonfly and chase a high score.",
        instructions: "Steelfinger Studios offers the Game Gear ROM on itch.io with an optional payment. Choose Download Now and save the .gg file. Return here and choose Add game files.",
        page: "https://steelfinger-studios.itch.io/space-tonbow-gg",
        action: "Open itch.io",
    },
    Listing {
        title: "CHIP-8 Archive",
        system: System::Chip,
        summary: "Browse community games released under CC0.",
        instructions: "Pick a game under chip8 and choose Download Rom. Return here and add the .ch8 file with Add game files. XO-CHIP games need a different player.",
        page: "https://johnearnest.github.io/chip8Archive/?sort=platform",
        action: "Open archive",
    },
];

pub(super) fn available() -> bool {
    // Packaged mobile and TV clients have their own restricted link handlers.
    !cfg!(target_family = "wasm") || cfg!(feature = "static-site") || shelf::browser_desktop()
}

impl Listing {
    pub(super) fn open(&self, g: &mut Games, _cx: &mut Context<Bluefin>) {
        #[cfg(target_family = "wasm")]
        if !web_sys::window().is_some_and(|w| {
            w.open_with_url_and_target_and_features(self.page, "_blank", "noopener,noreferrer")
                .is_ok()
        }) {
            g.notice = "Couldn’t open the download page. Check your browser settings.".into();
            return;
        }
        #[cfg(not(target_family = "wasm"))]
        _cx.open_url(self.page);
        g.notice = format!(
            "Choose Add game files when you have the file for {}.",
            self.title
        );
    }
}

#[cfg(all(test, feature = "render-tests", not(target_family = "wasm")))]
mod tests {
    use super::*;

    fn library() -> (gpui::TestAppContext, gpui::WindowHandle<Bluefin>) {
        let mut app = gpui::TestAppContext::build_with_text_system(
            gpui::TestDispatcher::new(0),
            None,
            gpui_platform::bench_text_system(),
        );
        let window = app.open_window(size(px(320.), px(568.)), |w, cx| {
            cx.set_reduce_motion(true);
            let mut root = Bluefin::new(w, cx);
            root.open_game_library(cx);
            root
        });
        (app, window)
    }

    #[test]
    fn browsing_and_back_never_open_a_link_and_confirmation_returns_to_the_picker() {
        let (mut app, window) = library();
        let key = |app: &mut gpui::TestAppContext, key| {
            window
                .update(app, |root, _, cx| root.game_key(key, cx))
                .unwrap();
            app.update_window(window.into(), |_, w, cx| w.draw(cx).clear(cx))
                .unwrap();
        };
        window
            .update(&mut app, |root, _, cx| {
                let rows = root.games.shelf();
                assert_eq!(rows[0], Row::Files);
                root.launch_game(rows.iter().position(|r| *r == Row::Discover).unwrap(), cx);
                assert_eq!(root.games.group.tab(), Group::Library);
                assert_eq!(root.games.group.next(), Group::Pc);
            })
            .unwrap();
        for pick in PICKS {
            key(&mut app, "down");
            window
                .update(&mut app, |root, _, _| {
                    assert_eq!(
                        root.games.shelf()[root.selected],
                        Row::Route(shelf::Route::Homebrew(pick))
                    );
                    let bounds = root.scroll.bounds_for_item(root.selected + 1).unwrap();
                    assert!(
                        bounds.bottom() + root.scroll.offset().y
                            <= px(569. - player_layout::NAV_CLEARANCE)
                    );
                })
                .unwrap();
            key(&mut app, "enter");
            key(&mut app, "escape");
            assert_eq!(app.opened_url(), None);
        }
        key(&mut app, "enter");
        key(&mut app, "enter");
        assert_eq!(
            app.opened_url().as_deref(),
            Some(PICKS.last().unwrap().page)
        );
        assert!(!app.did_prompt_for_paths());
        window
            .update(&mut app, |root, _, _| {
                assert_eq!(root.games.shelf()[root.selected], Row::Files);
                assert!(root.games.personal.is_empty() && !root.games.active());
            })
            .unwrap();
        key(&mut app, "left");
        window
            .update(&mut app, |root, _, _| {
                assert_eq!(root.games.group, Group::Library)
            })
            .unwrap();
    }

    #[test]
    fn cancel_retry_import_and_reselect_a_game_across_pages() {
        let (mut app, window) = library();
        let dir = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("Example.ch8");
        std::fs::write(&path, [0x12, 0]).unwrap();
        let pick = |app: &mut gpui::TestAppContext, row: Row| {
            window
                .update(app, |root, _, cx| {
                    let index = root.games.shelf().iter().position(|r| *r == row).unwrap();
                    root.launch_game(index, cx);
                })
                .unwrap();
        };
        for row in [Row::Files, Row::Folder] {
            pick(&mut app, row);
            app.simulate_path_prompt_response(|options| {
                assert_eq!(options.files, row == Row::Files);
                assert_eq!(options.directories, row == Row::Folder);
                None
            });
            app.run_until_parked();
            window
                .update(&mut app, |root, _, _| {
                    assert!(root.games.access.idle());
                    assert!(root.games.personal.is_empty());
                })
                .unwrap();
        }
        // An older selection returning after a retry must neither add the
        // old game nor release the pending dialog's ticket.
        pick(&mut app, Row::Files);
        pick(&mut app, Row::Files);
        app.simulate_path_prompt_response(|_| Some(vec![path.clone()]));
        app.run_until_parked();
        window
            .update(&mut app, |root, _, _| {
                assert!(!root.games.access.idle());
                assert!(root.games.personal.is_empty());
            })
            .unwrap();
        app.simulate_path_prompt_response(|_| None);
        app.run_until_parked();
        window
            .update(&mut app, |root, _, cx| {
                assert!(root.games.access.idle());
                for i in 0..shelf::PAGE {
                    root.games
                        .add(format!("Title {i}"), Personal::Chip(vec![0x60, i as u8]));
                }
                root.game_group(Group::Homebrew, cx);
            })
            .unwrap();
        pick(&mut app, Row::Files);
        app.simulate_path_prompt_response(|_| Some(vec![path.clone(), dir.join("missing.ch8")]));
        app.run_until_parked();
        app.update_window(window.into(), |_, w, cx| w.draw(cx).clear(cx))
            .unwrap();
        window
            .update(&mut app, |root, _, _| {
                assert_eq!(root.games.group, Group::Library);
                assert_eq!(root.games.offset, shelf::PAGE);
                assert_eq!(
                    root.games.shelf()[root.selected],
                    Row::Game(BUILTINS + shelf::PAGE)
                );
                assert!(
                    root.games.notice.contains("Added 1")
                        && root.games.notice.contains("Skipped 1")
                );
                assert!(!root.games.active());
                let bounds = root.scroll.bounds_for_item(root.selected + 1).unwrap();
                assert!(
                    bounds.bottom() + root.scroll.offset().y
                        <= px(569. - player_layout::NAV_CLEARANCE)
                );
            })
            .unwrap();
        pick(&mut app, Row::Folder);
        app.simulate_path_prompt_response(|_| Some(vec![dir.clone()]));
        app.run_until_parked();
        window
            .update(&mut app, |root, _, cx| {
                assert_eq!(root.games.library.candidate.as_ref(), Some(&dir));
                assert_eq!(root.games.personal.len(), shelf::PAGE + 1);
                assert!(root.games.notice.contains("1 already in My games"));
                assert_eq!(
                    root.games.shelf()[root.selected],
                    Row::Game(BUILTINS + shelf::PAGE)
                );
                root.game_key("enter", cx);
                assert!(matches!(root.games.play, Some(Play::Chip(_))));
            })
            .unwrap();
        std::fs::remove_dir_all(dir).unwrap();
    }
}
