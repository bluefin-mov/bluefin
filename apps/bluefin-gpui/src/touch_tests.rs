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
        let mut app = HeadlessAppContext::new(gpui_platform::bench_text_system());
        let window = app
            .open_window(size(px(390.), px(844.)), |w, cx| {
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
        self.draw();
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
                r.rails.handle("Movies").offset().x.into(),
                r.scroll.offset().y.into(),
            )
        })
    }
}

#[test]
fn phone_swipes_have_one_owner_and_navigation_accepts_the_first_tap() {
    let mut p = Phone::new();
    let generation = p.read(|r| r.data_passes);
    let rect = p.read(|r| r.rails.handle("Movies").bounds());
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
fn cancelling_a_touch_never_opens_a_card() {
    let mut p = Phone::new();
    let y = p.read(|r| f32::from(r.rails.handle("Movies").bounds().origin.y) + 45.);
    p.input(TouchPhase::Started, 92., y);
    p.input(TouchPhase::Cancelled, 92., y);
    assert!(p.read(|r| r.player.is_none() && r.detail.is_none()));
}

#[test]
fn late_art_does_not_move_a_card_or_reset_its_scroll_position() {
    let mut p = Phone::new();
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
    let mut p = Phone::new();
    let bounds = p.read(|r| r.rails.handle("Movies").bounds());
    p.tap(
        f32::from(bounds.origin.x) + 172.,
        f32::from(bounds.origin.y) + 88.,
    );
    assert!(p.read(|r| r.detail.is_some() && r.player.is_none()));
}

#[test]
fn remote_moves_across_rows_without_replacing_the_page() {
    let mut p = Phone::new();
    let key = |p: &mut Phone, key| {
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
    };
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
