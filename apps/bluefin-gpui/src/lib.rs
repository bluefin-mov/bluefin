//! Shared GPUI surface. Only the media sink and preference store are host-specific.
mod catalog;
#[cfg(target_family = "wasm")]
#[path = "browser.rs"]
mod host;
#[cfg(not(target_family = "wasm"))]
#[path = "desktop.rs"]
mod host;
mod texture;
use catalog::{Shelf, TABS, Tile};
use gpui::{
    App, Bounds, Context, FocusHandle, FontWeight, KeyDownEvent, ObjectFit, RenderImage,
    ScrollHandle, StyledImage, Window, WindowAppearance, WindowBounds, WindowOptions, div, img,
    linear_color_stop, linear_gradient, prelude::*, px, rgb, rgba, size,
};
use std::sync::Arc;

const NAVY: u32 = 0x071828;
const SILVER: u32 = 0xa2acb0;
const PERIWINKLE: u32 = 0x8088a5;
fn image_for(mut buffer: image::RgbaImage) -> Arc<RenderImage> {
    for pixel in buffer.pixels_mut() {
        pixel.0.swap(0, 2);
    }
    Arc::new(RenderImage::new([image::Frame::new(buffer)]))
}
fn decode(bytes: &[u8]) -> Arc<RenderImage> {
    image_for(
        image::load_from_memory(bytes)
            .expect("bundled image")
            .to_rgba8(),
    )
}

// Use the same 24-point path data as the Android navigation bar.
fn nav_icon(shelf: Shelf) -> gpui::Svg {
    macro_rules! path {
        ($name:literal) => {
            include_str!(concat!(
                "../../bluefin-android/app/src/main/res/drawable/bluefin_nav_",
                $name,
                ".xml"
            ))
        };
    }
    let vector = match shelf {
        Shelf::Home => path!("home"),
        Shelf::Movies => path!("movies"),
        Shelf::Live => path!("live"),
        Shelf::Music => path!("music"),
        Shelf::Search => path!("search"),
    };
    let d = vector
        .split_once("android:pathData=\"")
        .unwrap()
        .1
        .split('"')
        .next()
        .unwrap();
    let svg = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path fill="none" stroke="black" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" d="{d}"/></svg>"#
    );
    gpui::svg().data(svg.as_bytes())
}

struct Bluefin {
    focus: FocusHandle,
    scroll: ScrollHandle,
    items: Vec<Tile>,
    tab: usize,
    query: String,
    selected: usize,
    in_menu: bool,
    television: bool,
    error: String,
    player: Option<host::Player>,
    frame: Option<Arc<RenderImage>>,
    bunny: Arc<RenderImage>,
    sintel: Arc<RenderImage>,
    mark: Arc<RenderImage>,
    light_mark: Arc<RenderImage>,
    selection: Arc<RenderImage>,
    appearance: Option<WindowAppearance>,
}
impl Bluefin {
    fn new(w: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus = cx.focus_handle();
        w.focus(&focus, cx);
        let (items, error) = match host::preferences() {
            Ok(p) => (catalog::load(&p), String::new()),
            Err(e) => (vec![], e),
        };
        Self {
            focus,
            items,
            error,
            tab: 0,
            query: String::new(),
            selected: 0,
            in_menu: false,
            scroll: ScrollHandle::new(),
            #[cfg(not(target_family = "wasm"))]
            television: std::env::args().any(|a| a == "--television"),
            #[cfg(target_family = "wasm")]
            television: false,
            player: None,
            frame: None,
            bunny: decode(include_bytes!("../assets/bunny.webp")),
            sintel: decode(include_bytes!("../assets/sintel.jpg")),
            selection: image_for(texture::selection()),
            appearance: None,
            light_mark: {
                let mut pixels = image::load_from_memory(include_bytes!(
                    "../../bluefin-universal/assets/bluefin-mark.png"
                ))
                .unwrap()
                .to_rgba8();
                for pixel in pixels.pixels_mut() {
                    if pixel[0] > 145 {
                        pixel.0[0..3].copy_from_slice(&NAVY.to_be_bytes()[1..]);
                    }
                }
                image_for(pixels)
            },
            mark: decode(include_bytes!(
                "../../bluefin-universal/assets/bluefin-mark.png"
            )),
        }
    }
    fn browse(&mut self, index: usize) {
        self.tab = index;
        self.selected = 0;
        self.scroll.scroll_to_top_of_item(0);
    }
    fn results(&self) -> Vec<&Tile> {
        self.items
            .iter()
            .filter(|t| catalog::matches(t, TABS[self.tab].0, &self.query))
            .collect()
    }
    fn play(&mut self, index: usize) {
        let Some(tile) = self.results().get(index).copied() else {
            return;
        };
        let result = host::preferences().and_then(|prefs| {
            if prefs.permits(tile) {
                host::Player::new(tile)
            } else {
                Err("This source has been turned off.".into())
            }
        });
        self.selected = index;
        self.error.clear();
        match result {
            Ok(player) => self.player = Some(player),
            Err(error) => self.error = error,
        }
    }
    fn stop(&mut self, w: &mut Window) {
        self.player = None;
        if let Some(frame) = self.frame.take() {
            let _ = w.drop_image(frame);
        }
    }
    fn key(&mut self, e: &KeyDownEvent, w: &mut Window, cx: &mut Context<Self>) {
        let key = e.keystroke.key.as_str();
        let side = w.viewport_size().width > w.viewport_size().height && !self.television;
        if let Some(p) = &self.player {
            match key {
                "escape" | "back" => self.stop(w),
                "space" | "enter" => p.toggle(),
                _ => return,
            }
        } else if self.in_menu {
            let delta = match key {
                "up" if side => -1,
                "down" if side => 1,
                "left" if !side => -1,
                "right" if !side => 1,
                "tab" | "escape" | "enter" | "down" | "right" | "up" => {
                    self.in_menu = false;
                    0
                }
                _ => return,
            };
            if delta != 0 {
                self.browse((self.tab as i32 + delta).rem_euclid(TABS.len() as i32) as usize);
            }
        } else {
            let count = self.results().len();
            match key {
                "tab" | "left" | "escape" => self.in_menu = true,
                "up" if self.selected == 0 => self.in_menu = true,
                "up" => self.selected -= 1,
                "down" if self.selected + 1 < count => self.selected += 1,
                "enter" => self.play(self.selected),
                "backspace" if TABS[self.tab].0 == Shelf::Search => {
                    self.query.pop();
                    self.selected = 0;
                }
                _ if TABS[self.tab].0 == Shelf::Search
                    && !e.keystroke.modifiers.platform
                    && !e.keystroke.modifiers.control =>
                {
                    if let Some(s) = &e.keystroke.key_char {
                        if self.query.len() < 256 {
                            self.query.push_str(s);
                            self.selected = 0;
                        }
                    } else if key == "space" {
                        self.query.push(' ');
                        self.selected = 0;
                    }
                }
                _ => return,
            }
            let has_hero = self
                .results()
                .first()
                .is_some_and(|item| self.artwork(item).is_some());
            self.scroll
                .scroll_to_item(if self.selected == 0 || has_hero {
                    self.selected
                } else {
                    self.selected + 1
                });
        }
        cx.notify();
    }
    fn nav(&self, side: bool, compact: bool, ink: u32, cx: &mut Context<Self>) -> impl IntoElement {
        let tint = |alpha| rgba((ink << 8) | alpha);
        let mut rail = div()
            .id("menu")
            .flex()
            .flex_none()
            .border_1()
            .border_color(tint(65))
            .bg(linear_gradient(
                125.,
                linear_color_stop(tint(48), 0.),
                linear_color_stop(tint(12), 1.),
            ))
            .rounded(px(28.))
            .p(px(6.))
            .gap(px(3.));
        if side {
            rail = rail
                .flex_col()
                .w(px(if compact { 154. } else { 206. }))
                .h_full()
                .overflow_y_scroll()
                .child(
                    div()
                        .flex()
                        .gap_2()
                        .items_center()
                        .pl_3()
                        .py_2()
                        .font_weight(FontWeight::BOLD)
                        .child(
                            img(if ink == NAVY {
                                self.light_mark.clone()
                            } else {
                                self.mark.clone()
                            })
                            .size(px(32.)),
                        )
                        .child("Bluefin"),
                );
        } else {
            rail = rail.flex_row().justify_around().w_full();
        }
        for (i, (shelf, name)) in TABS.iter().copied().enumerate() {
            let selected = self.tab == i;
            rail = rail.child(
                div()
                    .id(("nav", i))
                    .cursor_pointer()
                    .flex()
                    .items_center()
                    .rounded_full()
                    .h(px(if compact && side { 44. } else { 52. }))
                    .px(px(if side {
                        14.
                    } else if compact {
                        5.
                    } else {
                        18.
                    }))
                    .text_size(px(if side {
                        16.
                    } else if compact {
                        12.
                    } else {
                        17.
                    }))
                    .font_weight(FontWeight::SEMIBOLD)
                    .relative()
                    .when(selected, |d| {
                        d.bg(rgb(PERIWINKLE)).text_color(rgb(NAVY)).child(
                            img(self.selection.clone())
                                .absolute()
                                .inset_0()
                                .size_full()
                                .object_fit(ObjectFit::Cover)
                                .rounded_full(),
                        )
                    })
                    .when(selected && self.in_menu, |d| {
                        d.border_2().border_color(rgb(ink))
                    })
                    .when(!selected, |d| d.hover(|d| d.bg(tint(34))))
                    .when(!side && compact, |d| d.flex_col().justify_center().gap_1())
                    .when(side || !compact, |d| d.gap_2())
                    .child(
                        nav_icon(shelf)
                            .size(px(if compact && !side { 17. } else { 21. }))
                            .text_color(rgb(if selected { NAVY } else { ink })),
                    )
                    .child(name)
                    .on_click(cx.listener(move |this, _, w, cx| {
                        w.focus(&this.focus, cx);
                        this.in_menu = false;
                        this.browse(i);
                        cx.notify();
                    })),
            );
        }
        rail
    }
    fn artwork(&self, t: &Tile) -> Option<Arc<RenderImage>> {
        match t.id.as_str() {
            "sample-bunny" => Some(self.bunny.clone()),
            "sintel" => Some(self.sintel.clone()),
            _ => None,
        }
    }
    fn library(
        &self,
        compact: bool,
        portrait: bool,
        ink: u32,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let filtered = self.results();
        let search = TABS[self.tab].0 == Shelf::Search;
        let wash = rgba((ink << 8) | 22);
        let mut list = div()
            .id("shelf")
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .gap_2()
            .px_2();
        let mut header = div().flex().flex_col().flex_none().gap_2().pb_2();
        if search {
            header = header.child(div().bg(wash).rounded_full().px_4().py_3().child(
                if self.query.is_empty() {
                    "Search films, music and channels…".into()
                } else {
                    self.query.clone()
                },
            ));
        }
        if !self.error.is_empty() {
            header = header.child(self.error.clone());
        }
        if let Some(first) = filtered.first() {
            if let Some(art) = self.artwork(first) {
                header = header.child(
                    div()
                        .id("hero")
                        .flex()
                        .when(portrait, |d| d.flex_col_reverse().w_full())
                        .when(!portrait, |d| d.px_3().pt_4())
                        .items_center()
                        .justify_between()
                        .gap_3()
                        .pt_2()
                        .pb_3()
                        .cursor_pointer()
                        .child(
                            div()
                                .flex()
                                .when(portrait, |d| d.w_full().flex_none())
                                .when(!portrait, |d| d.flex_1())
                                .flex_col()
                                .gap_2()
                                .child(
                                    div()
                                        .text_size(px(if portrait {
                                            28.
                                        } else if compact {
                                            34.
                                        } else {
                                            48.
                                        }))
                                        .font_weight(FontWeight::BOLD)
                                        .child(first.title.clone()),
                                )
                                .child(div().text_sm().child(first.subtitle.clone()))
                                .child(
                                    div().flex().child(
                                        div()
                                            .rounded_full()
                                            .bg(rgb(if self.selected == 0 && !self.in_menu {
                                                PERIWINKLE
                                            } else {
                                                ink
                                            }))
                                            .text_color(rgb(
                                                if ink == NAVY
                                                    && (self.selected != 0 || self.in_menu)
                                                {
                                                    SILVER
                                                } else {
                                                    NAVY
                                                },
                                            ))
                                            .px_4()
                                            .py_2()
                                            .child("Play"),
                                    ),
                                ),
                        )
                        .child(
                            div()
                                .relative()
                                .w(gpui::relative(if portrait { 1. } else { 0.56 }))
                                .flex_none()
                                .h(px(if portrait {
                                    190.
                                } else if compact {
                                    198.
                                } else {
                                    296.
                                }))
                                .rounded_xl()
                                .overflow_hidden()
                                .child(
                                    img(art)
                                        .size_full()
                                        .rounded_xl()
                                        .object_fit(ObjectFit::Cover),
                                )
                                .when(!portrait, |d| {
                                    let base = if ink == NAVY { SILVER } else { NAVY };
                                    d.child(div().absolute().inset_0().bg(linear_gradient(
                                        90.,
                                        linear_color_stop(rgb(base), 0.),
                                        linear_color_stop(rgba(base << 8), 0.48),
                                    )))
                                }),
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.play(0);
                            cx.notify();
                        })),
                );
            }
        } else if self.error.is_empty() {
            header = header.child(if search {
                "No matching titles"
            } else {
                "No titles from enabled sources"
            });
        }
        list = list.child(header);
        let mut previous = None;
        for (index, item) in filtered.iter().enumerate() {
            if index == 0 && self.artwork(item).is_some() {
                continue;
            }
            let selected = index == self.selected && !self.in_menu;
            let section = previous != Some(item.shelf);
            previous = Some(item.shelf);
            let mut block = div().flex().flex_col().flex_none().gap_2();
            if section {
                let title = match item.shelf {
                    Shelf::Movies => "Free to watch",
                    Shelf::Music => "Free to listen",
                    _ => "Live TV & Radio",
                };
                block = block.child(
                    div()
                        .pt_2()
                        .font_weight(FontWeight::BOLD)
                        .text_xl()
                        .child(title),
                );
            }
            let mut row = div()
                .id(("title", index))
                .cursor_pointer()
                .flex()
                .items_center()
                .gap_3()
                .rounded_xl()
                .p_3()
                .bg(wash)
                .when(selected, |d| d.bg(rgb(PERIWINKLE)).text_color(rgb(NAVY)))
                .when(!selected, |d| d.hover(|d| d.bg(rgba((ink << 8) | 44))));
            if let Some(art) = self.artwork(item) {
                row = row.child(
                    img(art)
                        .w(px(84.))
                        .h(px(52.))
                        .object_fit(ObjectFit::Cover)
                        .rounded_md(),
                );
            }
            list = list.child(
                block.child(
                    row.child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .gap_1()
                            .child(
                                div()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(item.title.clone()),
                            )
                            .child(div().text_sm().child(item.subtitle.clone())),
                    )
                    .child("Play")
                    .on_click(cx.listener(move |this, _, w, cx| {
                        w.focus(&this.focus, cx);
                        this.in_menu = false;
                        this.play(index);
                        cx.notify();
                    })),
                ),
            );
        }
        list.child(
            div()
                .text_xs()
                .py_3()
                .child("Big Buck Bunny (2008) and Sintel (2010) © Blender Foundation · CC BY 3.0"),
        )
    }
    fn playback(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let player = self.player.as_ref().unwrap();
        let (paused, finished, message) = player.state();
        if let Some(next) = player.frame() {
            if let Some(old) = self.frame.replace(image_for(next)) {
                let _ = w.drop_image(old);
            }
        }
        if !finished && !paused {
            w.request_animation_frame();
        }
        let tile = self.results()[self.selected];
        let mut view = div().flex().flex_col().size_full().gap_2().child(
            div()
                .flex()
                .items_center()
                .gap_3()
                .child(
                    div()
                        .id("back")
                        .cursor_pointer()
                        .rounded_full()
                        .px_4()
                        .py_2()
                        .bg(rgb(PERIWINKLE))
                        .text_color(rgb(NAVY))
                        .child("Back")
                        .on_click(cx.listener(|this, _, w, cx| {
                            this.stop(w);
                            cx.notify();
                        })),
                )
                .child(tile.title.clone()),
        );
        let mut screen = div()
            .flex()
            .flex_1()
            .min_h_0()
            .items_center()
            .justify_center();
        if let Some(frame) = &self.frame {
            screen = screen.child(
                img(frame.clone())
                    .size_full()
                    .object_fit(ObjectFit::Contain),
            );
        }
        view = view
            .child(screen)
            .child(div().text_sm().child(message))
            .child(div().text_xs().child(tile.credit.clone()));
        #[cfg(not(target_family = "wasm"))]
        if !finished {
            view = view.child(
                div()
                    .id("pause")
                    .cursor_pointer()
                    .child(if paused { "Resume" } else { "Pause" })
                    .on_click(cx.listener(|this, _, _, cx| {
                        if let Some(p) = &this.player {
                            p.toggle();
                        }
                        cx.notify();
                    })),
            );
        }

        view
    }
}
impl Render for Bluefin {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let dark = matches!(
            self.appearance.unwrap_or_else(|| w.appearance()),
            WindowAppearance::Dark | WindowAppearance::VibrantDark
        );
        let (canvas, ink) = if dark { (NAVY, SILVER) } else { (SILVER, NAVY) };
        let size = w.viewport_size();
        let side = size.width > size.height && !self.television;
        let compact = size.width < px(940.) || size.height < px(540.);
        let root = div()
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::key))
            .size_full()
            .flex()
            .bg(rgb(canvas))
            .text_color(rgb(ink))
            .gap_3()
            .p(px(if compact { 10. } else { 22. }))
            .when(cfg!(target_family = "wasm"), |d| d.font_family("Ubuntu"));
        if self.player.is_some() {
            return root.child(self.playback(w, cx));
        }
        let menu = self.nav(side, compact, ink, cx).into_any_element();
        let library = self.library(compact, size.width < px(580.), ink, cx);
        if side {
            root.flex_row().child(menu).child(library)
        } else if self.television {
            root.flex_col().child(menu).child(library)
        } else {
            root.flex_col().child(library).child(menu)
        }
    }
}
pub fn run() {
    #[cfg(target_family = "wasm")]
    let app = gpui_platform::single_threaded_web();
    #[cfg(not(target_family = "wasm"))]
    let app = gpui_platform::application();
    app.run(|cx: &mut App| {
        #[cfg(target_family = "wasm")]
        cx.text_system()
            .add_fonts(vec![std::borrow::Cow::Borrowed(
                epaint_default_fonts::UBUNTU_LIGHT,
            )])
            .unwrap();
        let bounds = Bounds::centered(None, size(px(1180.), px(760.)), cx);
        cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                ..Default::default()
            },
            |w, cx| cx.new(|cx| Bluefin::new(w, cx)),
        )
        .expect("Bluefin window");
        cx.activate(true);
    });
}
#[cfg(target_family = "wasm")]
#[wasm_bindgen::prelude::wasm_bindgen(start)]
pub fn start() {
    gpui_platform::web_init();
    run();
}

#[cfg(all(test, feature = "render-tests"))]
#[test]
#[ignore = "requires a WGPU adapter and BLUEFIN_RENDER_DIR"]
fn capture_layouts() {
    let folder = std::path::PathBuf::from(std::env::var_os("BLUEFIN_RENDER_DIR").unwrap());
    let mut app = gpui::HeadlessAppContext::with_platform(
        gpui_platform::bench_text_system(),
        Arc::new(()),
        gpui_platform::current_headless_renderer,
    );
    for (name, width, height, tv) in [
        ("desktop", 1180., 760., false),
        ("phone", 390., 844., false),
        ("tv", 1280., 720., true),
        ("landscape", 844., 390., false),
        ("dark", 844., 390., false),
    ] {
        let handle = app
            .open_window(size(px(width), px(height)), |w, cx| {
                cx.new(|cx| {
                    let mut root = Bluefin::new(w, cx);
                    root.television = tv;
                    if name == "dark" {
                        root.appearance = Some(WindowAppearance::Dark);
                    }
                    root.items = catalog::load(&catalog::Availability {
                        movies: true,
                        music: true,
                        live: true,
                        ..Default::default()
                    });
                    root.error.clear();
                    root
                })
            })
            .unwrap();
        app.run_until_parked();
        let image = app.capture_screenshot(handle.into()).unwrap();
        assert_eq!(image.width() * height as u32, image.height() * width as u32);
        assert!(image.pixels().any(|p| p.0 != image.get_pixel(0, 0).0));
        image.save(folder.join(format!("{name}.png"))).unwrap();
    }
}
