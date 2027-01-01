//! Exercise the actual GPUI focus path, key listener and render tree. Keep the
//! catalog fixed so walking the menus doesn't start publisher or server jobs.
use super::*;
use gpui::{HeadlessAppContext, Keystroke, PlatformInput, WindowHandle};

struct Audit {
    app: HeadlessAppContext,
    window: WindowHandle<Bluefin>,
    layout: Layout,
}

impl Audit {
    fn new(width: f32, height: f32, tv: bool) -> Self {
        let mut app = HeadlessAppContext::new(gpui_platform::bench_text_system());
        let window = app
            .open_window(size(px(width), px(height)), |w, cx| {
                cx.new(|cx| {
                    let mut ui = Bluefin::new(w, cx);
                    ui.preferences = Availability {
                        enabled: true,
                        live: true,
                        country: "US".into(),
                        top_bar: tv,
                        ..Default::default()
                    };
                    ui.items = catalog::load(&ui.preferences);
                    ui.order = catalog::ordered(&[]);
                    ui.television = tv;
                    ui.settings = Default::default();
                    ui.error.clear();
                    ui.data_pending = false;
                    ui
                })
            })
            .unwrap();
        let mut audit = Self {
            app,
            window,
            layout: Layout::new(&catalog::TABS, width, height, tv),
        };
        audit.draw();
        audit
    }

    fn draw(&mut self) {
        self.app
            .update_window(self.window.into(), |_, w, cx| w.draw(cx).clear(cx))
            .unwrap();
        self.read(|ui| assert_eq!(ui.data_passes, 0));
    }

    fn read<R>(&mut self, f: impl FnOnce(&Bluefin) -> R) -> R {
        self.window
            .update(&mut self.app, |ui, w, _| {
                assert!(ui.focus.is_focused(w), "lost GPUI focus on {:?}", ui.shelf);
                f(ui)
            })
            .unwrap()
    }

    fn press(&mut self, key: &str) {
        self.app
            .update_window(self.window.into(), |view, w, cx| {
                w.dispatch_event(
                    PlatformInput::KeyDown(KeyDownEvent {
                        keystroke: Keystroke::parse(key).unwrap(),
                        is_held: false,
                        prefer_character_input: false,
                    }),
                    cx,
                );
                // GPUI can redraw as soon as the window update finishes.
                view.downcast::<Bluefin>()
                    .unwrap()
                    .update(cx, |ui, _| ui.data_pending = false);
            })
            .unwrap();
        self.draw();
    }

    fn page(&mut self, shelf: Shelf) {
        self.read(|ui| {
            assert_eq!(ui.shelf, shelf);
            assert!(!ui.in_menu && ui.menu_slot.is_none(), "{shelf:?}");
            assert!(ui.detail.is_none() && ui.parent.is_none() && ui.rail_focus.is_none());
            assert_eq!(ui.searching, shelf == Shelf::Search);
            assert_eq!(ui.selected, 0);
        });
    }

    fn focus(&mut self, entry: Entry) {
        let (shelf, slot) = self.read(|ui| {
            assert!(ui.in_menu, "expected menu from {:?}", ui.shelf);
            (ui.shelf, ui.menu_slot)
        });
        let mut i = slot.unwrap_or_else(|| self.layout.current(shelf));
        let target = self
            .layout
            .entries
            .iter()
            .position(|e| *e == entry)
            .unwrap();
        while i != target {
            self.press(if self.layout.side { "down" } else { "right" });
            i = (i + 1) % self.layout.entries.len();
            self.read(|ui| {
                assert!(ui.in_menu);
                assert_eq!(ui.menu_slot, Some(i));
                assert_eq!(ui.shelf, shelf, "moving focus activated {entry:?} early");
            });
        }
    }

    fn more(&mut self, shelf: Shelf) {
        self.focus(Entry::Page(Shelf::More));
        self.press("enter");
        self.page(Shelf::More);
        let index = catalog::TABS.iter().position(|s| *s == shelf).unwrap();
        for i in 1..=index {
            self.press("down");
            self.read(|ui| {
                assert_eq!(ui.selected, i, "More → {shelf:?}");
                assert!(ui.more_keyboard_focus && !ui.in_menu);
            });
        }
        self.press("enter");
        self.page(shelf);
    }

    fn leave(&mut self, shelf: Shelf) {
        if shelf == Shelf::Search {
            self.press("escape");
            self.read(|ui| assert!(!ui.searching && !ui.in_menu));
        }
        self.press("escape");
        self.read(|ui| {
            assert_eq!(ui.shelf, shelf);
            assert!(
                ui.in_menu && ui.menu_slot.is_none(),
                "return from {shelf:?}"
            );
        });
    }
}

fn sweep(mut audit: Audit, expected: &[Entry]) {
    assert_eq!(audit.layout.entries, expected);
    audit.page(Shelf::Home);
    audit.leave(Shelf::Home);
    let (previous, next) = if audit.layout.side {
        ("up", "down")
    } else {
        ("left", "right")
    };
    audit.press(previous);
    audit.read(|ui| assert_eq!(ui.menu_slot, Some(expected.len() - 1)));
    audit.press(next);
    audit.read(|ui| assert_eq!(ui.menu_slot, Some(0)));
    for &entry in expected {
        audit.focus(entry);
        audit.press("enter");
        match entry {
            Entry::Page(shelf) => {
                audit.page(shelf);
                audit.leave(shelf);
            }
            Entry::Connect => {
                audit.read(|ui| {
                    assert_eq!(ui.shelf, Shelf::Settings);
                    assert_eq!(ui.settings.title(), "bluefin Connect");
                    assert!(!ui.in_menu);
                });
                audit.press("escape");
                audit.page(Shelf::Settings);
                audit.read(|ui| assert_eq!(ui.settings.title(), "Settings"));
                audit.leave(Shelf::Settings);
            }
        }
    }
    for shelf in catalog::TABS {
        audit.more(shelf);
        audit.leave(shelf);
    }
}

#[test]
fn bottom_bar_and_every_more_destination() {
    use Entry::Page;
    use Shelf::*;
    sweep(
        Audit::new(390., 844., false),
        &[
            Page(Home),
            Page(Movies),
            Page(Series),
            Page(Guide),
            Page(More),
        ],
    );
}

#[test]
fn sidebar_and_every_more_destination() {
    use Entry::Page;
    use Shelf::*;
    sweep(
        Audit::new(1180., 760., false),
        &[
            Page(Home),
            Page(Movies),
            Page(Series),
            Page(Guide),
            Page(Music),
            Page(Sports),
            Page(Games),
            Page(Books),
            Page(Audiobooks),
            Page(Collections),
            Page(More),
        ],
    );
}

#[test]
fn top_bar_and_every_more_destination() {
    use Entry::Page;
    use Shelf::*;
    sweep(
        Audit::new(1280., 720., true),
        &[
            Page(Home),
            Page(Movies),
            Page(Series),
            Page(Guide),
            Page(Music),
            Page(Sports),
            Page(More),
            Page(Search),
            Entry::Connect,
        ],
    );
}

#[test]
fn live_guide_toolbar_explore_and_return() {
    let mut a = Audit::new(390., 844., false);
    a.leave(Shelf::Home);
    a.focus(Entry::Page(Shelf::Guide));
    a.press("up");
    a.page(Shelf::Guide);
    a.press("up");
    a.read(|ui| assert!(ui.guide.focused("now")));
    for _ in 0..3 {
        a.press("right");
    }
    a.press("enter");
    a.page(Shelf::Live);
    a.press("escape");
    a.page(Shelf::Guide);
    a.press("s");
    a.read(|ui| assert!(ui.searching));
    a.press("escape");
    a.leave(Shelf::Guide);
}

#[test]
fn search_facets_select_and_return_to_menu() {
    use search::Scope::*;
    let mut a = Audit::new(1280., 720., true);
    a.press("/");
    a.page(Shelf::Search);
    a.press("down");
    for (i, scope) in [
        All,
        Media(Shelf::Movies),
        Media(Shelf::Series),
        Media(Shelf::Music),
        People,
        Library,
        Artists,
        Albums,
        Songs,
        Media(Shelf::Live),
        Media(Shelf::Sports),
        Media(Shelf::Books),
        Media(Shelf::Audiobooks),
        Media(Shelf::Podcasts),
        Media(Shelf::YouTube),
        Media(Shelf::Collections),
        Year,
        Genre,
        Studio,
    ]
    .into_iter()
    .enumerate()
    {
        a.press("up");
        if i > 0 {
            a.press("right");
        }
        a.read(|ui| assert_eq!(ui.finder.cursor, Some(i)));
        a.press("enter");
        a.read(|ui| {
            assert_eq!(ui.finder.scope, scope);
            assert!(ui.finder.cursor.is_none());
        });
        if a.read(|ui| ui.searching) {
            a.press("escape");
        }
    }
    a.press("up");
    a.press("left");
    a.read(|ui| assert_eq!(ui.finder.cursor, Some(search::FACETS.len() - 2)));
    a.press("up");
    a.read(|ui| assert!(ui.in_menu && ui.finder.cursor.is_none()));
}

#[test]
fn disabled_franchise_directory_offers_library_setup() {
    for (width, height, tv) in [(390., 844., false), (1280., 720., true)] {
        for shelf in [Shelf::Collections] {
            let mut a = Audit::new(width, height, tv);
            a.leave(Shelf::Home);
            a.window
                .update(&mut a.app, |ui, _, _| {
                    ui.preferences.sources.insert("wikimedia".into(), false);
                })
                .unwrap();
            a.more(shelf);
            a.read(|ui| assert!(ui.needs_library() && ui.results().is_empty()));
            a.press("enter");
            a.page(Shelf::Sources);
            a.leave(Shelf::Sources);
            a.more(shelf);
            a.press("down");
            a.press("down");
            a.press("enter");
            a.read(|ui| assert_eq!(ui.settings.title(), "Sources"));
            a.press("escape");
            a.leave(Shelf::Settings);
            a.more(shelf);
            a.press("down");
            a.press("enter");
            a.read(|ui| assert_eq!(ui.settings.title(), "bluefin Connect"));
        }
    }
}

#[test]
fn settings_subpages_edit_cancel_and_public_source_rows() {
    let mut a = Audit::new(1180., 760., false);
    a.leave(Shelf::Home);
    a.more(Shelf::Settings);
    a.press("enter");
    a.read(|ui| assert_eq!(ui.settings.title(), "bluefin Connect"));
    // Skip both recipient choices and the invitation action to enter a received code.
    for _ in 0..3 {
        a.press("down");
    }
    a.press("enter");
    a.read(|ui| assert!(ui.searching && ui.settings.entering_code() && ui.settings.secret()));
    a.press("escape");
    a.read(|ui| assert!(!ui.searching && !ui.settings.entering_code()));
    a.press("escape");
    a.page(Shelf::Settings);
    a.press("down");
    a.press("enter");
    a.read(|ui| assert_eq!(ui.settings.title(), "Sources"));
    // Guest desktop, with no local owner or active session. Never submit a
    // sign-in form or trigger a PIN, a pairing action or a saved preference.
    a.press("up");
    for (index, title) in [(3, "Search & requests"), (4, "Plex"), (5, "Manual sign-in")] {
        for _ in 0..index {
            a.press("down");
        }
        a.press("enter");
        a.read(|ui| assert_eq!(ui.settings.title(), title));
        if title == "Manual sign-in" {
            a.press("enter");
            a.read(|ui| assert!(ui.searching && !ui.settings.secret()));
            a.press("escape");
            a.read(|ui| assert!(!ui.searching));
        }
        a.press("left");
        a.read(|ui| {
            assert_eq!(ui.settings.title(), "Sources");
            assert_eq!(ui.selected, 0);
        });
    }
    a.press("down");
    a.press("down");
    a.press("space");
    a.page(Shelf::Sources);
    let last = Bluefin::FIRST_TOGGLE + markets::choices("US").len() + 5;
    for i in 1..=last {
        a.press("down");
        a.read(|ui| assert_eq!(ui.selected, i));
    }
    a.press("down");
    a.read(|ui| assert_eq!(ui.selected, last));
    a.press("left");
    a.read(|ui| {
        assert_eq!(ui.shelf, Shelf::Settings);
        assert_eq!(ui.settings.title(), "Sources");
        assert_eq!(ui.selected, 2, "Return focus to Public libraries");
        assert!(!ui.in_menu);
    });
    a.press("enter");
    a.page(Shelf::Sources);
    a.press("escape");
    a.read(|ui| assert_eq!(ui.settings.title(), "Sources"));
    a.press("enter");
    a.page(Shelf::Sources);
    for _ in 0..last { a.press("down"); }
    a.press("enter");
    a.page(Shelf::Games);
    a.read(|ui| assert!(!ui.games.active()));
}

#[test]
fn directional_entry_and_cancellation_keep_the_selected_card() {
    for (w, h, tv, cross) in [(1180., 760., false, "right"), (1280., 720., true, "down")] {
        let mut a = Audit::new(w, h, tv);
        a.leave(Shelf::Home);
        a.focus(Entry::Page(Shelf::Movies));
        a.press("escape");
        a.page(Shelf::Home);
        a.press("tab");
        a.focus(Entry::Page(Shelf::Movies));
        a.press(cross);
        a.page(Shelf::Movies);
        a.press("down");
        a.press("right");
        let selected = a.read(|ui| ui.rail_focus.as_ref().unwrap().element_id());
        a.press("i");
        a.read(|ui| {
            assert!(
                ui.rail_focus
                    .as_ref()
                    .unwrap()
                    .matches(ui.detail.as_ref().unwrap())
            );
            assert!(ui.player.is_none());
        });
        a.press("back");
        a.read(|ui| {
            assert!(ui.detail.is_none() && !ui.in_menu);
            assert_eq!(ui.rail_focus.as_ref().unwrap().element_id(), selected);
        });
        a.press("up");
        a.page(Shelf::Movies);
        a.press("up");
        a.read(|ui| assert!(ui.in_menu));
    }
}

#[test]
fn search_categories_follow_the_rendered_column_count() {
    // Both reach Podcasts. Width after subtracting navigation is what matters.
    for (width, height, tv, keys) in [
        (390., 844., false, &["down", "down"][..]),
        (844., 390., false, &["down", "right"][..]),
        (1280., 720., true, &["right", "right", "right", "right"][..]),
    ] {
        let mut a = Audit::new(width, height, tv);
        a.press("/");
        a.press("down");
        for key in keys {
            a.press(key);
        }
        a.read(|ui| assert_eq!(ui.selected, 4, "{width}"));
        if tv {
            // Up from any column of the first row must reach the filters.
            a.press("up");
            a.read(|ui| assert!(ui.finder.cursor.is_some()));
            a.press("down");
            a.read(|ui| assert!(ui.finder.cursor.is_none() && ui.selected == 4));
        }
        a.press("enter");
        a.page(Shelf::Podcasts);
    }
}

#[test]
fn search_shortcut_owns_focus_and_preserves_the_current_query() {
    for (w, h) in [(390., 844.), (1280., 800.)] {
        let mut a = Audit::new(w, h, false);
        a.leave(Shelf::Home);
        a.press(if a.layout.side { "down" } else { "right" });
        a.read(|ui| assert!(ui.menu_slot.is_some()));
        a.press("/");
        a.page(Shelf::Search);
        a.window.update(&mut a.app, |ui, _, _| {
            ui.query = "rain".into();
            ui.text_selection = 1..3;
            ui.marked = Some(0..3);
        }).unwrap();
        a.press("ctrl-f");
        a.read(|ui| {
            assert_eq!(ui.query, "rain");
            assert_eq!(ui.marked, Some(0..3));
            assert_eq!(ui.text_selection, 1..3);
        });
        a.press("escape");
        a.read(|ui| assert!(!ui.in_menu && !ui.searching));
    }
}

#[test]
fn sideways_navigation_does_not_reorder_more_outside_edit() {
    let mut a = Audit::new(390., 844., false);
    a.leave(Shelf::Home);
    a.focus(Entry::Page(Shelf::More));
    a.press("enter");
    a.press("down");
    let order = a.read(|ui| ui.order.clone());
    for key in ["left", "right"] {
        a.press(key);
        a.read(|ui| {
            assert_eq!(ui.order, order);
            assert_eq!(ui.selected, 1);
            assert!(ui.more_keyboard_focus);
        });
    }
    a.press("enter");
    a.page(order[1]);
}

#[test]
fn replay_only_restores_current_results_without_activating_them() {
    let mut a = Audit::new(390., 844., false);
    a.window.update(&mut a.app, |ui, _, _| {
        ui.browse(Shelf::Movies);
        let id = ui.results().into_iter().find(|tile| tile.action == Action::Play)
            .expect("movie available in the audit catalog").id.clone();
        ui.restore_browse_target(Some(&id), None);
        assert!(ui.parent.is_none() && ui.player.is_none());
        ui.restore_browse_target(None, Some(&id));
        assert_eq!(ui.detail.as_ref().map(|t| &t.id), Some(&id));
        assert!(ui.player.is_none());
        ui.restore_browse_target(None, Some("no-longer-available"));
        assert!(ui.detail.is_none() && ui.player.is_none());
    }).unwrap();
}
