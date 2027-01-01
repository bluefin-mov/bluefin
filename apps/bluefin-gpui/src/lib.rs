//! Shared GPUI surface. Source policy, identities and playback stay in Bluefin's shared core.
#![cfg_attr(target_family = "wasm", forbid(unsafe_code))]
#[cfg(all(target_family = "wasm", feature = "static-site", feature = "web-admin"))]
compile_error!("The static site must never include the server administration editor.");
mod attached;
mod apple_music;
mod availability;
mod backlight;
mod browse;
#[cfg(all(target_family = "wasm", feature = "static-site"))]
mod browser_files;
mod cabinets;
mod catalog;
mod channels;
mod dismiss;
mod editions;
mod games;
mod guide;
#[cfg(all(target_family = "wasm", feature = "static-site"))]
mod history;
mod home;
mod listening;
mod live_probe;
#[cfg(any(test, all(target_family = "wasm", feature = "static-site")))]
mod local_media;
mod mini;
mod music_assistant;
#[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
mod music_assistant_desktop;
mod music_library;
mod music_policy;
mod music_favorites;
mod music_services;
mod player_layout;
mod podcasts;
mod progress;
mod public_search;
mod quality;
#[cfg(target_family = "wasm")]
mod radio_audio;
mod receiver;
mod requests;
mod room;
mod search;
mod search_categories;
mod series;
#[cfg(any(test, all(target_family = "wasm", feature = "static-site")))]
mod starter;
mod shuffle;
mod sing;
#[cfg(target_family = "wasm")]
mod space;
mod sports;
#[cfg(target_family = "wasm")]
mod turntable;
mod video;
mod video_guide;
mod youtube;
use guide::Guide;
mod cinema;
mod data_flow;
#[cfg(target_family = "wasm")]
#[path = "browser.rs"]
mod host;
#[cfg(not(target_family = "wasm"))]
#[path = "desktop.rs"]
mod host;
mod instance;
mod jacket;
mod markets;
mod material;
mod motion;
mod navigation;
#[cfg(any(target_os = "tvos", test))]
mod tv_direction;
#[cfg(all(test, feature = "render-tests"))]
mod navigation_audit;
mod shelves;
mod strip;
mod surface;
use navigation::{Entry, Layout};
#[cfg(not(target_family = "wasm"))]
mod local_owner;
mod pairing;
mod plex_source;
mod previews;
mod search_input;
mod settings;
mod texture;
use catalog::{Action, Availability, Shelf, Sort, Tile};
use gpui::{
    App, Bounds, Context, ElementInputHandler, FocusHandle, FontWeight, KeyDownEvent, ObjectFit,
    RenderImage, ScrollHandle, StyledImage, Window, WindowAppearance, WindowBounds, WindowOptions,
    div, img, linear_color_stop, linear_gradient, prelude::*, px, rgb, rgba, size,
};
use std::{ops::Range, sync::Arc};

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
// Use the same coordinates for layout, focus movement and hit testing. The
// canvas itself can extend under browser chrome, cutouts and the home indicator.
fn visible_area(w: &Window) -> Bounds<gpui::Pixels> {
    #[cfg(target_family = "wasm")]
    {
        if let Some(size)=space::panel_size() {return Bounds::new(Default::default(),size);}
        let frame = w.fully_visible_bounds();
        if frame.size.width > px(0.) && frame.size.height > px(0.) {
            return frame;
        }
    }
    Bounds::new(Default::default(), w.viewport_size())
}
// GPUI tints each SVG as one mask. The two strokes must keep their own
// pigment even when the surrounding text changes with the system appearance.
fn fin(size: f32, ink: u32) -> gpui::Div {
    let ink = if ink == material::PAPER { SILVER } else { ink };
    div()
        .relative()
        .size(px(size))
        .flex_none()
        .child(gpui::svg().data(br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="200 210 610 610"><path d="M225 604C388 534 410 344 620 239C580 399 670 554 790 604C560 554 420 687 225 604Z"/></svg>"#)
            .absolute().inset_0().size_full().text_color(rgb(ink)))
        .child(gpui::svg().data(br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="200 210 610 610"><path d="M235 724C430 789 575 644 790 712M235 784C430 849 575 704 790 772" fill="none" stroke="black" stroke-width="20" stroke-linecap="round"/></svg>"#)
            .absolute().inset_0().size_full().text_color(rgb(PERIWINKLE)))
}
fn connect_icon() -> gpui::Svg {
    gpui::svg().data(br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path d="M3 8V5a2 2 0 0 1 2-2h3m8 0h3a2 2 0 0 1 2 2v3m0 8v3a2 2 0 0 1-2 2h-3m-8 0H5a2 2 0 0 1-2-2v-3M7 7h3v3H7zM14 7h3v3h-3zM7 14h3v3H7zM14 14h.2M17 14v3h-3" fill="none" stroke="black" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"/></svg>"#)
}
fn info_icon() -> gpui::Svg {
    gpui::svg()
                            .data(br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><circle cx="12" cy="12" r="9" fill="none" stroke="black" stroke-width="1.8"/><path d="M12 11v6M12 7v.3" stroke="black" stroke-width="2.2" stroke-linecap="round"/></svg>"#)
}
fn nav_icon(shelf: Shelf) -> gpui::Svg {
    let path = match shelf {
        Shelf::Home => {
            "M3 10.5 10.6 4a2.1 2.1 0 0 1 2.8 0l7.6 6.5M5 9v9.8A2.2 2.2 0 0 0 7.2 21H10v-6.2a.8.8 0 0 1 .8-.8h2.4a.8.8 0 0 1 .8.8V21h2.8a2.2 2.2 0 0 0 2.2-2.2V9"
        }
        Shelf::Movies => {
            "M3.2 9.2 2.4 6a1.6 1.6 0 0 1 1.2-2L18 1.6a1.6 1.6 0 0 1 1.9 1.3l.5 2.8L3.2 9.2h17.6V18a2.8 2.8 0 0 1-2.8 2.8H6A2.8 2.8 0 0 1 3.2 18zM7 3.6l3 4M13 2.5l3 4"
        }
        Shelf::Music => {
            "M9 18V5l11-2v13M9 7l11-2M9 18c0 2-5 4-6 1s6-5 6-1M20 16c0 2-5 4-6 1s6-5 6-1"
        }
        Shelf::Books => "M12 5v16M12 5C8 2 5 3 2 4v15c4-1 6-1 10 2 4-3 6-3 10-2V4c-3-1-6-2-10 1",
        Shelf::Audiobooks => "M3 16v-4a9 9 0 0 1 18 0v4M3 14h4v7H3zM17 14h4v7h-4z",
        Shelf::Podcasts => {
            "M6 17a9 9 0 1 1 12 0M9 14a5 5 0 1 1 6 0M11 15h2v6h-2zM11 10a1 1 0 1 1 2 0a1 1 0 1 1-2 0"
        }
        Shelf::YouTube => "M2 5h20v14H2zM10 9v6l5-3z",
        Shelf::Live => {
            "M11.95 12h.1M8.7 8.6a4.8 4.8 0 0 0 0 6.8M15.3 8.6a4.8 4.8 0 0 1 0 6.8M5.4 5.3a9.4 9.4 0 0 0 0 13.4M18.6 5.3a9.4 9.4 0 0 1 0 13.4"
        }
        Shelf::Guide => {
            "M11.95 12h.1M8.7 8.6a4.8 4.8 0 0 0 0 6.8M15.3 8.6a4.8 4.8 0 0 1 0 6.8M5.4 5.3a9.4 9.4 0 0 0 0 13.4M18.6 5.3a9.4 9.4 0 0 1 0 13.4"
        }
        Shelf::Radio => {
            "M4 8 19 2M4 8h16a2 2 0 0 1 2 2v9a2 2 0 0 1-2 2H4a2 2 0 0 1-2-2v-9a2 2 0 0 1 2-2M11 14.5a3 3 0 1 1-6 0 3 3 0 1 1 6 0M14 12h5M14 15h5M14 18h2"
        }
        Shelf::Search => "M16.2 16.2 21 21M18.2 10.6a7.6 7.6 0 1 1-15.2 0 7.6 7.6 0 1 1 15.2 0",
        Shelf::Sources => "M3 7c0-5 18-5 18 0s-18 5-18 0v10c0 5 18 5 18 0V7M3 12c0 5 18 5 18 0",
        Shelf::Settings => {
            "M10 2h4l.8 2.4 2 .9 2.4-.9 2.1 3.5-1.7 2 .1 2.2 1.8 1.9-1.9 3.6-2.6-.6-1.9 1.4-.6 2.6h-4.9l-.7-2.6L7 17l-2.6.6L2.5 14l1.8-1.9.1-2.2-1.7-2 2.1-3.5 2.4.9 2-.9ZM15.5 11.6a3.5 3.5 0 1 1-7 0 3.5 3.5 0 1 1 7 0"
        }
        Shelf::Series => {
            "M4.8 4h14.4A2.8 2.8 0 0 1 22 6.8v8.4a2.8 2.8 0 0 1-2.8 2.8H4.8A2.8 2.8 0 0 1 2 15.2V6.8A2.8 2.8 0 0 1 4.8 4ZM8 21h8"
        }
        Shelf::Remote => "M3 4h18v13H3zM12 17v4m-4 0h8M8 12l3-3 2 2 3-3",
        Shelf::Games => "M8 6h8q3 0 4 4l2 8q-1 4-5 0l-2-2H9l-2 2q-4 4-5 0l2-8q1-4 4-4zM6 11h4M8 9v4M15 12h.1M18 10h.1",
        Shelf::Sports => "M3 5h18v14H3zM12 5v14M15 12a3 3 0 1 1-6 0 3 3 0 1 1 6 0",
        Shelf::Collections => "M3 8h18v12H3zM5 5h14M8 2h8",
        Shelf::More => {
            "M4.5 12a.75.75 0 1 1 1.5 0 .75.75 0 1 1-1.5 0M11.25 12a.75.75 0 1 1 1.5 0 .75.75 0 1 1-1.5 0M18 12a.75.75 0 1 1 1.5 0 .75.75 0 1 1-1.5 0"
        }
    };
    gpui::svg().data(format!(r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path fill="none" stroke="black" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" d="{path}"/></svg>"#).as_bytes())
}
mod reading;
use reading::Reader;
struct SectionDrag(Shelf);
impl Render for SectionDrag {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .when(cfg!(target_family = "wasm"), |d| d.font_family("Inter"))
            .flex()
            .gap_3()
            .items_center()
            .bg(rgb(PERIWINKLE))
            .text_color(rgb(NAVY))
            .rounded(px(19.))
            .px_4()
            .h(px(50.))
            .font_weight(FontWeight::SEMIBOLD)
            .child(nav_icon(self.0).size(px(22.)).text_color(rgb(NAVY)))
            .child(self.0.title())
    }
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum MusicSection {
    Home, New, Radio,
    #[default]
    Library,
    Search,
}

struct Bluefin {
    games: games::Games,
    #[cfg(target_family = "wasm")]
    dismiss_video: bool,
    #[cfg(target_family = "wasm")]
    library_video: Option<host::LibraryVideo>,
    #[cfg(all(target_family = "wasm", feature = "static-site"))]
    trail: history::Trail,
    presented: bool,
    mini_pull: mini::Contact,
    cabinets: cabinets::Cabinets,
    tuner: receiver::Tuner,
    room: room::Room,
    pull: dismiss::Pull,
    slide: dismiss::Slide,
    extra_checks: u8,
    data_pending: bool,
    #[cfg(test)]
    data_passes: usize,
    focus: FocusHandle,
    scroll: ScrollHandle,
    more_scroll: ScrollHandle,
    rails: surface::Rails,
    shelves: shelves::Layout,
    #[cfg(not(target_family = "wasm"))]
    tuning: Option<instance::Job<Tile>>,
    video_guide: video_guide::Guide,
    #[cfg(not(any(target_family = "wasm", target_os = "tvos")))]
    jump_controls: video::JumpControls,
    downloads: availability::Downloads,
    rail_focus: Option<surface::Target>,
    feature_choice: usize,
    feature_index: usize,
    home: home::Home,
    preferred_column: usize,
    detail_choice: usize,
    detail_scroll: ScrollHandle,
    items: Vec<Tile>,
    preferences: Availability,
    order: Vec<Shelf>,
    strip: strip::Strip,
    transition: motion::Transition,
    editing_menu: bool,
    shelf: Shelf,
    query: String,
    searching: bool,
    #[cfg(target_family = "wasm")]
    keyboard_was_active: bool,
    text_selection: Range<usize>,
    marked: Option<Range<usize>>,
    all_titles: bool,
    category: String,
    source: String,
    sort: Sort,
    parent: Option<Tile>,
    detail: Option<Tile>,
    reader: Option<Reader>,
    guide: Guide,
    editions: [editions::Page; 2],
    previews: previews::Cache,
    selected: usize,
    #[cfg(target_os = "tvos")]
    tv_focus: television::Focus,
    #[cfg(target_os = "tvos")]
    sidebar: navigation::Sidebar,
    in_menu: bool,
    menu_slot: Option<usize>,
    more_keyboard_focus: bool,
    television: bool,
    error: String,
    settings: settings::Settings,
    attached: attached::Library,
    library: instance::Library,
    on_device: instance::Library,
    #[cfg(all(target_family = "wasm", feature = "static-site"))]
    files: browser_files::Files,
    plex: plex_source::Library,
    sports: sports::Sports,
    youtube: youtube::Library,
    podcasts: podcasts::Library,
    market_hint: markets::Hint,
    requests: requests::Directory,
    loading: data_flow::LoadClock,
    finder: search::Finder,
    public_search: public_search::Directory,
    sing: sing::Panel,
    music: sing::Music,
    music_page: music_library::Page,
    music_section: MusicSection,
    music_lane: music_library::Lane,
    music_import: music_library::ImportState,
    apple_music: apple_music::Source,
    #[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
    music_assistant: music_assistant_desktop::State,
    #[cfg(target_family = "wasm")]
    music_assistant: music_assistant::Dialog,
    player: Option<instance::Player>,
    playing: Option<Tile>,
    shuffle: shuffle::Queue,
    frame: Option<Arc<RenderImage>>,
    release_art: std::cell::OnceCell<Option<Arc<RenderImage>>>,
    film_posters: [surface::Poster; 4],
    bunny: std::cell::LazyCell<Arc<RenderImage>>,
    sintel: std::cell::LazyCell<Arc<RenderImage>>,
    spring: std::cell::LazyCell<Arc<RenderImage>>,
    #[cfg(not(all(target_family = "wasm", feature = "static-site")))]
    pride: std::cell::LazyCell<Arc<RenderImage>>,
    #[cfg(not(all(target_family = "wasm", feature = "static-site")))]
    pride_solo: std::cell::LazyCell<Arc<RenderImage>>,
    selection: std::cell::LazyCell<Arc<RenderImage>>,
    materials: [std::sync::OnceLock<Arc<RenderImage>>; 2],
    appearance: Option<WindowAppearance>,
}
impl Bluefin {
    fn new(w: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus = cx.focus_handle();
        w.focus(&focus, cx);
        #[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
        Self::observe_remote_window(w, cx);
        let (preferences, error) = match host::preferences() {
            Ok(p) => (p, String::new()),
            Err(e) => (
                Availability {
                    glass: true,
                    ..Default::default()
                },
                e,
            ),
        };
        #[cfg(all(target_family = "wasm", feature = "static-site"))]
        let feature_index = host::home_turn();
        #[cfg(not(all(target_family = "wasm", feature = "static-site")))]
        let feature_index = if cfg!(test) {
            0
        } else {
            uuid::Uuid::new_v4().as_bytes()[0] as usize
        };
        cinema::marks::start(feature_index);
        let mut root = Self {
            games: Default::default(),
            #[cfg(target_family = "wasm")]
            dismiss_video: false,
            #[cfg(target_family = "wasm")]
            library_video: None,
            #[cfg(all(target_family = "wasm", feature = "static-site"))]
            trail: history::Trail::listen(cx),
            presented: false,
            mini_pull: Default::default(),
            cabinets: Default::default(),
            tuner: Default::default(),
            room: Default::default(),
            pull: Default::default(),
            slide: Default::default(),
            #[cfg(target_family = "wasm")]
            extra_checks: host::saved_checks(),
            #[cfg(not(target_family = "wasm"))]
            extra_checks: 0,
            data_pending: true,
            #[cfg(test)]
            data_passes: 0,
            items: catalog::load(&preferences),
            order: catalog::ordered(&preferences.order),
            strip: Default::default(),
            transition: Default::default(),
            editing_menu: false,
            television: preferences.top_bar,
            preferences,
            focus,
            error,
            shelf: Shelf::Home,
            query: String::new(),
            searching: false,
            #[cfg(target_family = "wasm")]
            keyboard_was_active: false,
            text_selection: 0..0,
            marked: None,
            all_titles: false,
            category: String::new(),
            source: String::new(),
            sort: Sort::Featured,
            parent: None,
            detail: None,
            reader: None,
            editions: Default::default(),
            previews: Default::default(),
            guide: Guide::default(),
            selected: 0,
            #[cfg(target_os = "tvos")]
            tv_focus: Default::default(),
            #[cfg(target_os = "tvos")]
            sidebar: navigation::Sidebar::load(),
            in_menu: false,
            menu_slot: None,
            more_keyboard_focus: false,
            scroll: ScrollHandle::new(),
            more_scroll: ScrollHandle::new(),
            rails: Default::default(),
            shelves: shelves::Layout::load(),
            #[cfg(not(target_family = "wasm"))]
            tuning: None,
            video_guide: Default::default(),
            #[cfg(not(any(target_family = "wasm", target_os = "tvos")))]
            jump_controls: Default::default(),
            downloads: Default::default(),
            rail_focus: None,
            preferred_column: 0,
            feature_choice: 0,
            home: home::Home {
                discoveries: if cfg!(all(target_family = "wasm", feature = "static-site")) {
                    Vec::new()
                } else {
                    requests::first_page()
                },
                ..Default::default()
            },
            feature_index,
            detail_choice: 0,
            detail_scroll: ScrollHandle::new(),
            settings: settings::Settings::startup(),
            attached: Default::default(),
            library: Default::default(),
            on_device: Default::default(),
            #[cfg(all(target_family = "wasm", feature = "static-site"))]
            files: Default::default(),
            plex: Default::default(),
            sports: Default::default(),
            youtube: Default::default(),
            podcasts: Default::default(),
            market_hint: Default::default(),
            requests: Default::default(),
            loading: Default::default(),
            finder: Default::default(),
            public_search: Default::default(),
            sing: Default::default(),
            music: Default::default(),
            music_page: Default::default(),
            music_section: Default::default(),
            music_lane: Default::default(),
            music_import: Default::default(),
            apple_music: Default::default(),
            #[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
            music_assistant: Default::default(),
            #[cfg(target_family = "wasm")]
            music_assistant: Default::default(),
            player: None,
            playing: None,
            shuffle: Default::default(),
            frame: None,
            release_art: Default::default(),
            film_posters: surface::posters(),
            bunny: std::cell::LazyCell::new(|| decode(include_bytes!("../assets/bunny.webp"))),
            sintel: std::cell::LazyCell::new(|| decode(include_bytes!("../assets/sintel.jpg"))),
            spring: std::cell::LazyCell::new(|| decode(include_bytes!("../assets/spring.jpg"))),
            #[cfg(not(all(target_family = "wasm", feature = "static-site")))]
            pride: std::cell::LazyCell::new(|| {
                decode(include_bytes!("../assets/pride-audiobook.jpg"))
            }),
            #[cfg(not(all(target_family = "wasm", feature = "static-site")))]
            pride_solo: std::cell::LazyCell::new(|| {
                decode(include_bytes!("../assets/pride-audiobook-solo.jpg"))
            }),
            selection: std::cell::LazyCell::new(|| decode(texture::ACCENT)),
            materials: Default::default(),
            appearance: None,
        };
        #[cfg(all(target_family = "wasm", feature = "static-site"))]
        Self::observe_grants(cx);
        #[cfg(all(target_family = "wasm", feature = "static-site"))]
        if js_sys::Reflect::get(&js_sys::global(), &"bluefinOpenGames".into())
            .ok()
            .and_then(|v| v.as_bool())
            == Some(true)
        {
            root.browse(Shelf::Games);
        } else if js_sys::Reflect::get(&js_sys::global(), &"bluefinOpenRemote".into())
            .ok()
            .and_then(|v| v.as_bool())
            == Some(true)
        {
            root.browse(Shelf::Remote);
        }
        root.launch_invitation();
        root
    }
    fn reset_scroll(&mut self) {
        self.shuffle.focus = None;
        // GPUI uses the previous viewport when revealing a row. Keep the
        // measured More handle across pages so returning from Remote can
        // reveal its row on the first frame. Ordinary visits start at the top.
        self.scroll = if self.shelf == Shelf::More {
            self.more_scroll.set_offset(Default::default());
            self.more_scroll.scroll_to_item(0);
            self.more_scroll.clone()
        } else {
            ScrollHandle::new()
        };
        self.rails.clear();
        self.shelves.reset();
        self.feature_choice = 0;
        self.preferred_column = 0;
        self.rail_focus = None;
    }
    fn browse(&mut self, shelf: Shelf) {
        self.games.leave();
        self.games.release_controller();
        if shelf == Shelf::Games {
            self.games.enter_library();
        }
        // The native video player can change this preference while GPUI is
        // suspended. Pick up just that choice without resetting the catalog.
        if shelf == Shelf::Settings {
            #[cfg(target_os = "tvos")]
            if let Ok(prefs) = television::load_preferences() {
                self.preferences.rooms = catalog::RoomMode::parse(prefs.gpui_rooms.as_deref());
            }
            #[cfg(target_family = "wasm")]
            { self.preferences.rooms = host::room_mode(); }
        }
        self.home.selection = None;
        self.home.shortcuts = ScrollHandle::new();
        if shelf == Shelf::Home {
            self.feature_index = self.feature_index.wrapping_add(1);
        }
        self.data_pending = true;
        self.previews.leave();
        #[cfg(not(target_family = "wasm"))]
        {
            self.tuning = None;
        }
        self.guide.directory.cancel_tuning();
        if let Some(i) = editions::index(self.shelf) {
            self.editions[i].leave();
        }
        if matches!(self.shelf, Shelf::Settings | Shelf::Remote) {
            self.finish_field(false);
            self.settings.leave();
        }
        self.library.ancestors.clear();
        self.on_device.ancestors.clear();
        if shelf == Shelf::Guide {
            self.guide.cursor = None;
            self.guide.toolbar = None;
            self.guide.star = false;
            self.guide.scroll = ScrollHandle::new();
        }
        self.guide.expanded = false;
        self.guide.genre = None;
        self.guide.edit_checks = None;
        self.finder = Default::default();
        self.public_search = Default::default();
        self.settings.public_from_settings = false;
        self.settings.market_page = None;
        self.shelf = shelf;
        self.more_keyboard_focus = false;
        if shelf == Shelf::Remote {
            self.settings.show_remote(true);
        }
        self.editing_menu = false;
        self.selected = 0;
        self.parent = None;
        self.close_detail();
        self.reader = None;
        // A linked library can finish connecting after navigation. Keep Music
        // on the same page across that transition, even with no album tags.
        self.all_titles = shelf == Shelf::Music;
        self.music_page = music_library::Page::Library;
        self.music_section = MusicSection::Library;
        self.apple_music.catalog = false;
        self.music_lane = music_library::Lane::Albums;
        self.category.clear();
        self.source.clear();
        self.query.clear();
        self.text_selection = 0..0;
        self.marked = None;
        // On a touch screen, opening Search is also how people browse.
        // Enter editing only for a field tap or an explicit typing shortcut.
        self.searching =
            shelf == Shelf::Search && (cfg!(target_os = "tvos") || !search_input::touch_first());
        self.reset_scroll();
    }
    fn up_folder(&mut self) {
        if self.restore_franchises() || self.podcast_back() {
            return;
        }
        self.parent = self.library.ancestors.pop();
        self.on_device.ancestors = self.library.ancestors.clone();
        self.selected = 0;
        self.reset_scroll();
    }
    fn browse_children(&mut self, tile: Tile) {
        self.close_detail();
        self.parent = Some(tile);
        self.selected = progress::continuation(&self.results()).unwrap_or(0);
        self.reset_scroll();
    }

    fn activate(&mut self, tile: Tile, cx: &mut Context<Self>) {
        #[cfg(target_family = "wasm")]
        if tile.source == apple_music::SOURCE {
            self.activate_apple_music(tile, cx);
            return;
        }
        #[cfg(target_family = "wasm")]
        if self.apple_music.has_playback && tile.action == Action::Play {
            self.stop_apple_music();
        }
        #[cfg(all(target_family = "wasm", feature = "static-site"))]
        if tile.source == browser_files::CARD {
            self.close_detail();
            self.library_cards(&tile.id);
            self.changed(cx);
            return;
        }
        if self.attached.starting() {
            return;
        }
        self.error.clear();
        self.searching = false;
        self.guide.directory.cancel_tuning();
        self.home.selection = None;
        if self.home_root() && self.resume_docked(&tile) {
            self.close_detail();
            return;
        }
        // Resolve the primary action at activation time. The most recent
        // position may have changed since the feature card was drawn.
        let tile = series::playback(&tile, &self.items)
            .cloned()
            .unwrap_or(tile);
        #[cfg(all(target_family = "wasm", feature = "static-site"))]
        if tile.source == browser_files::SOURCE && tile.action != Action::Read {
            match host::Player::new(&tile) {
                Ok(player) => {
                    self.player = Some(instance::Player::Public(player));
                    self.playing = Some(tile);
                }
                Err(message) => self.error = message,
            }
            return;
        }
        if tile.source == requests::SOURCE {
            if self.open_franchise(&tile) {
                return;
            }
            self.detail = Some(tile);
            return;
        }
        if self.public_search_activate(&tile, cx) {
            return;
        }
        if tile.source == podcasts::SOURCE {
            self.detail = None;
            self.podcasts_activate(tile, cx);
            return;
        }
        if tile.source == youtube::SOURCE {
            self.detail = None;
            self.youtube_activate(tile, cx);
            return;
        }
        if self.tv_details(&tile) && !self.airing_now(&tile) {
            self.detail = Some(tile);
            return;
        }
        self.close_detail();
        if matches!(
            tile.source.as_str(),
            instance::LIBRARY | instance::DEVICE | plex_source::SOURCE | attached::SOURCE
        ) {
            if tile.action == Action::Browse {
                if let Some(old) = self.parent.replace(tile) {
                    self.library.ancestors.push(old);
                    self.on_device.ancestors = self.library.ancestors.clone();
                }
                self.selected = 0;
                self.reset_scroll();
            } else if tile.source == attached::SOURCE {
                self.attached.play(&tile);
            } else if tile.source == plex_source::SOURCE {
                if self.plex.rows.iter().any(|row| {
                    row.id == tile.id
                        && row.source_url == tile.source_url
                        && !row.source_url.is_empty()
                }) {
                    cx.open_url(&tile.source_url);
                }
            } else {
                let owner = if tile.source == instance::DEVICE {
                    &self.on_device
                } else {
                    &self.library
                };
                match owner.play(&tile) {
                    Ok(player) => {
                        self.player = Some(player);
                        self.playing = Some(tile);
                    }
                    Err(e) => self.error = e,
                }
            }
            return;
        }
        let prefs = match host::preferences() {
            Ok(p) => p,
            Err(e) => {
                self.error = e;
                return;
            }
        };
        if !prefs.permits(&tile) {
            self.error = "This title is unavailable with the current source choices.".into();
            return;
        }
        #[cfg(not(target_family = "wasm"))]
        if tile.shelf == Shelf::Radio {
            self.tuning = Some(instance::run(async move {
                let stream = bluefin_catalog::external_sources::public_url(
                    tile.plan["streamUrl"].as_str().unwrap_or_default(),
                )?;
                bluefin_catalog::external_sources_http::resolve_public(&stream).await?;
                Ok(tile)
            }));
            self.changed(cx);
            return;
        }
        if tile.source == "iptv-org" {
            if let Err(e) = self.guide.directory.tune(&prefs, tile) {
                self.error = e
            }
            return;
        }
        match tile.action {
            Action::Play => match host::Player::new(&tile) {
                Ok(p) => {
                    self.player = Some(instance::Player::Public(p));
                    if tile.shelf == Shelf::Radio {
                        self.restore_radio_volume();
                    }
                    self.playing = Some(tile);
                }
                Err(e) => self.error = e,
            },
            Action::Read => self.open_reader(tile),
            Action::Chapters | Action::Browse => self.browse_children(tile),
            Action::Open => cx.open_url(&tile.source_url),
        }
    }
    fn show_search_detail(&mut self, tile: Tile) {
        if self.open_franchise(&tile) {
            return;
        }
        if self.shelf == Shelf::Search
            && self.parent.is_none()
            && let Some(id) = requests::catalog::identity(&tile)
            && let Some(catalog) = self
                .requests
                .rows
                .iter()
                .find(|t| requests::catalog::identity(t) == Some(id))
        {
            self.detail = Some(catalog.clone());
        } else {
            self.detail = Some(tile);
        }
    }
    fn play(&mut self, index: usize, cx: &mut Context<Self>) {
        if let Some(tile) = self.results().get(index).copied().cloned() {
            self.selected = index;
            self.activate(tile, cx);
        }
    }
    fn stop(&mut self, w: &mut Window) {
        self.video_guide.clear(w);
        #[cfg(not(any(target_family = "wasm", target_os = "tvos")))]
        self.jump_controls.clear();
        self.slide = Default::default();
        self.pull = Default::default();
        #[cfg(target_family = "wasm")]
        {
            self.library_video = None;
            self.cabinets.allow_retry();
            self.room.gallery = None;
            self.room.studio = Default::default();
        }
        self.player = None;
        self.playing = None;
        self.shuffle = Default::default();
        self.sing = Default::default();
        self.music = Default::default();
        self.music_import = Default::default();
        if let Some(frame) = self.frame.take() {
            let _ = w.drop_image(frame);
        }
    }
    fn reload(&mut self) {
        self.public_search = Default::default();
        match host::preferences() {
            Ok(p) => {
                self.editions = Default::default();
                self.previews = Default::default();
                self.items = catalog::load(&p);
                self.preferences = p;
                self.guide = Guide::default();
                self.error.clear();
                self.selected = 0;
            }
            Err(e) => self.error = e,
        }
    }
    // The browser has a library card entry before the public source toggles.
    const FIRST_TOGGLE: usize = 1 + cfg!(all(target_family = "wasm", feature = "static-site")) as usize;

    fn save_sources(&mut self, next: Availability) {
        match host::save_sources(next.enabled, next.live, &next.country, &next.sources) {
            Ok(()) => self.reload(),
            Err(e) => self.error = e,
        }
    }
    fn reorder(&mut self, index: usize, delta: isize) {
        let to = index.saturating_add_signed(delta).min(self.order.len() - 1);
        let mut order = self.order.clone();
        let tab = order.remove(index);
        order.insert(to, tab);
        let names: Vec<_> = order.iter().map(|s| s.title().to_owned()).collect();
        match host::save_order(&names) {
            Ok(()) => {
                self.order = order;
                self.selected = to;
                #[cfg(target_os = "tvos")]
                self.tv_focus.follow_section(to);
                self.error.clear();
            }
            Err(e) => self.error = e,
        }
    }
    fn key(&mut self, e: &KeyDownEvent, w: &mut Window, cx: &mut Context<Self>) {
        let key = e.keystroke.key.as_str();
        #[cfg(not(any(target_family = "wasm", target_os = "tvos")))]
        if self.video_jump_key(e, cx) {
            cx.stop_propagation();
            return;
        }
        #[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
        if self.remote_input(e, w, cx) {
            cx.stop_propagation();
            return;
        }
        // A held remote Select must not activate a newly opened confirmation.
        if e.is_held && matches!(key, "enter" | "space") {
            cx.stop_propagation();
            return;
        }
        if self.games.active() {
            self.game_key(key, cx);
            cx.stop_propagation();
            return;
        }
        let bounds = visible_area(w).size;
        let mut nav = Layout::new(
            &self.order,
            bounds.width.into(),
            bounds.height.into(),
            self.television,
        );
        self.strip.apply(&mut nav, &self.order);
        #[cfg(target_os = "tvos")]
        self.sidebar.apply(&mut nav);
        let side = nav.side;
        if self.guide.edit_checks.is_some() && self.shelf == Shelf::Live {
            if matches!(key, "back" | "escape") {
                self.guide.edit_checks = None;
                cx.notify();
            }
            cx.stop_propagation();
            return;
        }
        if self.music_key(key, w, cx) || self.sing_key(key, cx) {
            cx.stop_propagation();
            return;
        }
        #[cfg(target_family = "wasm")]
        if matches!(key, "escape" | "back")
            && self.player.is_some()
            && !self.browsing_tv()
            && self.expanded_tv()
            && let Some(v) = self.video_element()
        {
            host::television::collapse(&v);
            cx.notify();
            cx.stop_propagation();
            return;
        }
        #[cfg(target_family="wasm")]
        let player=self.player.as_ref().filter(|_| !self.browsing_tv());
        #[cfg(not(target_family="wasm"))]
        let player=self.player.as_ref();
        if let Some(p) = player {
            match key {
                "escape" | "back" => self.stop(w),
                "space" | "enter" => p.toggle(),
                #[cfg(not(target_os = "tvos"))]
                "left" | "right" if self.is_recording() => {
                    self.recording_seek(|at, _| at + if key == "left" { -15. } else { 30. })
                }
                #[cfg(not(any(target_family = "wasm", target_os = "tvos")))]
                "left" | "right" => p.jump(self.jump_controls.seconds(key == "right") as f64 * if key == "left" { -1. } else { 1. }),
                _ => return,
            }
        } else if self
            .detail
            .as_ref()
            .is_some_and(|t| t.source == requests::SOURCE)
        {
            self.request_key(key, cx);
        } else if self.reader.is_some() {
            self.reader_key(key, w, cx);
        } else if self.detail.is_some() && self.availability_key(key, cx) {
            // The focused provider action consumed this key.
        } else if let Some(item) = self.detail.as_ref() {
            let episodes = series::direct(item);
            let source = cinema::source_action(item);
            let last = usize::from(episodes) + usize::from(source);
            match key {
                "escape" | "back" => self.close_detail(),
                "up" if self.detail_scroll.offset().y < px(0.) => {
                    self.detail_scroll.set_offset(Default::default())
                }
                "up" => self.close_detail(),
                "down" => {
                    let mut offset = self.detail_scroll.offset();
                    offset.y -= px(160.);
                    self.detail_scroll.set_offset(offset);
                }
                "right" if self.detail_choice < last => self.detail_choice += 1,
                "left" if self.detail_choice > 0 => self.detail_choice -= 1,
                "left" => self.close_detail(),
                "enter" if episodes && self.detail_choice == 1 => {
                    self.browse_children(item.clone())
                }
                "enter" if source && self.detail_choice == last => cx.open_url(&item.source_url),
                "enter" | "space" => {
                    if self.tv_details(item) && !self.airing_now(item) {
                        self.record_detail();
                    } else {
                        self.activate(item.clone(), cx);
                    }
                }
                _ => return,
            }
        } else if (e.keystroke.modifiers.platform || e.keystroke.modifiers.control) && key == "f"
            || key == "/" && !self.searching
        {
            if self.shelf != Shelf::Search || self.parent.is_some() {
                self.go_to(Entry::Page(Shelf::Search));
            } else {
                // Refocusing a field must not discard an IME composition,
                // filters or the current selection.
                self.in_menu = false;
                self.menu_slot = None;
            }
            self.searching = true;
        } else if self.searching {
            match key {
                "escape" | "back" | "down" | "tab" | "enter" if matches!(self.shelf, Shelf::Settings | Shelf::Remote) => {
                    self.finish_field(!matches!(key, "escape" | "back"));
                    if matches!(key, "tab" | "enter" | "down") {
                        self.settings_key("down");
                    }
                }
                "escape" | "down" | "enter" | "tab" => {
                    if key == "enter" && self.marked.is_none() && self.parent.is_none() {
                        self.submit_search(cx);
                    }
                    self.searching = false;
                    self.marked = None;
                }
                "backspace" => {
                    if self.text_selection.is_empty() && self.text_selection.start > 0 {
                        let end = search_input::byte_offset(&self.query, self.text_selection.start);
                        let ch = self.query[..end].chars().next_back().unwrap();
                        self.text_selection.start -= ch.len_utf16();
                    }
                    gpui::EntityInputHandler::replace_text_in_range(self, None, "", w, cx);
                }
                "a" if e.keystroke.modifiers.platform || e.keystroke.modifiers.control => {
                    self.text_selection = 0..self.query.encode_utf16().count()
                }
                "v" if e.keystroke.modifiers.platform || e.keystroke.modifiers.control => {
                    if let Some(text) = cx.read_from_clipboard().and_then(|c| c.text()) {
                        gpui::EntityInputHandler::replace_text_in_range(self, None, &text, w, cx);
                    }
                }
                "left" | "right" => {
                    let byte = search_input::byte_offset(&self.query, self.text_selection.end);
                    let cursor = if key == "left" {
                        self.text_selection.start.saturating_sub(
                            self.query[..byte]
                                .chars()
                                .next_back()
                                .map_or(0, char::len_utf16),
                        )
                    } else {
                        self.text_selection.end
                            + self.query[byte..].chars().next().map_or(0, char::len_utf16)
                    };
                    self.text_selection = cursor..cursor;
                }
                _ => return,
            }
        } else if self.in_menu {
            let current = self
                .menu_slot
                .unwrap_or_else(|| nav.current(self.shelf))
                .min(nav.entries.len() - 1);
            let delta = match key {
                "up" if nav.top => return,
                "up" if side => -1,
                "down" if side => 1,
                "left" if !side => -1,
                "right" if !side => 1,
                "enter" | "space" => {
                    self.go_to(nav.entries[current]);
                    0
                }
                "tab" | "escape" | "back" | "down" | "right" | "up" => {
                    // Crossing from the rail into a new tab activates only that page.
                    if !cfg!(target_os = "tvos")
                        && self.menu_slot.is_some()
                        && !matches!(nav.entries[current],Entry::Page(shelf) if shelf == self.shelf)
                        && matches!(key, "down" | "right" | "up")
                        && matches!(nav.entries[current], Entry::Page(_))
                    {
                        self.go_to(nav.entries[current]);
                    }
                    self.in_menu = false;
                    self.menu_slot = None;
                    if self.music_view()
                        && self.rail_focus.is_none()
                        && self.selected == 0
                        && self.results().iter().any(|t| shuffle::song(t))
                    {
                        self.shuffle.focus = Some(0);
                        self.scroll.set_offset(Default::default());
                    }
                    0
                }
                _ => return,
            };
            if delta != 0
                && e.keystroke.modifiers.alt
                && !nav.top
                && !cfg!(target_os = "tvos")
                && current + 1 < nav.entries.len()
                && self.strip.scroll(delta as isize, self.order.len())
            {
                self.menu_slot = Some(current);
            } else if delta != 0 {
                let n = nav.entries.len() as i32;
                let next = current as i32 + delta;
                self.menu_slot = Some(if cfg!(target_os = "tvos") {
                    next.clamp(0, n - 1)
                } else {
                    next.rem_euclid(n)
                } as usize);
            }
        } else if self.shelf == Shelf::Games {
            // Stop the same Enter from becoming a second activation via
            // the web text area's default insertLineBreak event.
            self.game_key(key, cx);
            cx.stop_propagation();
            return;
        } else if self.shelf == Shelf::Sports {
            self.sports_key(key, cx);
        } else if matches!(self.shelf, Shelf::Settings | Shelf::Remote) {
            self.settings_key(key);
        } else if self.shelf == Shelf::More {
            match key {
                "escape" | "back" if self.editing_menu => self.editing_menu = false,
                "tab" | "escape" | "back" => self.in_menu = true,
                "up" if self.selected == 0 && !e.keystroke.modifiers.alt => self.in_menu = true,
                "left" | "right" if self.editing_menu || self.television => {
                    self.reorder(self.selected, if key == "left" { -1 } else { 1 });
                }
                "up" if e.keystroke.modifiers.alt => {
                    self.reorder(self.selected, -1);
                }
                "down" if e.keystroke.modifiers.alt => {
                    self.reorder(self.selected, 1);
                }
                "up" => self.selected = self.selected.saturating_sub(1),
                "down" => self.selected = (self.selected + 1).min(self.order.len() - 1),
                "enter" | "space" => {
                    // Consume this press before changing focus. Otherwise the
                    // browser's insertLineBreak activates the new page too.
                    cx.stop_propagation();
                    self.go_to(Entry::Page(self.order[self.selected]));
                    self.changed(cx);
                    return;
                }
                _ => return,
            }
            self.more_keyboard_focus = !self.in_menu;
            self.scroll.scroll_to_item(self.selected + 1);
        } else if self.shelf == Shelf::Sources {
            let sources = markets::choices(&self.preferences.country);
            let first = Self::FIRST_TOGGLE;
            match key {
                "escape" | "back" | "left" if self.settings.public_from_settings => {
                    self.return_to_sources();
                }
                "tab" | "escape" | "back" | "left" => self.in_menu = true,
                "up" if self.selected == 0 => self.in_menu = true,
                "up" => self.selected = self.selected.saturating_sub(1),
                "down" => self.selected = (self.selected + 1).min(first + sources.len() + 5),
                "right" if self.selected == first + 3 => self.next_market(),
                "enter" | "space" => {
                    let mut p = self.preferences.clone();
                    #[cfg(all(target_family = "wasm", feature = "static-site"))]
                    if self.selected == 0 {
                        self.library_cards("");
                        self.changed(cx);
                        return;
                    }
                    if self.selected == first - 1 {
                        self.open_music_assistant(w, cx);
                        self.changed(cx);
                        return;
                    }
                    match self.selected - first {
                        0 => p.enabled = !p.enabled,
                        1 => p.live = !p.live,
                        2 => p.country = "unselected".into(),
                        3 => p.country = "US".into(),
                        index if index == sources.len() + 5 => {
                            self.open_game_library(cx);
                            return;
                        }
                        index if index < sources.len() + 4 => {
                            let id = &sources[index - 4].id;
                            let on = p.sources.get(id).copied().unwrap_or(true);
                            p.sources.insert(id.clone(), !on);
                        }
                        _ => {
                            self.reload();
                            self.changed(cx);
                            return;
                        }
                    }
                    let selected = self.selected;
                    self.save_sources(p);
                    self.selected = selected;
                }
                _ => return,
            }
            self.scroll.scroll_to_item(self.selected);
        } else if self.shelf == Shelf::Guide {
            self.guide_key(key, bounds.width < px(580.), cx);
        } else if self.needs_library() && !self.my_library() && self.results().is_empty() {
            match key {
                "tab" | "left" | "escape" | "back" => self.in_menu = true,
                "up" if self.selected == 0 => self.in_menu = true,
                "up" => self.selected -= 1,
                "down" => self.selected = (self.selected + 1).min(2),
                "enter" | "space" => self.library_choice(self.selected),
                _ => return,
            }
            if key == "down" {
                self.scroll.scroll_to_bottom();
            } else if key == "up" {
                self.scroll.set_offset(Default::default());
            }
        } else {
            if self.shuffle_key(key, cx)
                || self.category_key(
                    key,
                    cinema::Stage::new(bounds.width.into(), bounds.height.into(), &nav),
                )
                || self.finder_key(key, cx)
                || self.podcast_controls_key(key, cx)
            {
                cx.stop_propagation();
                self.changed(cx);
                return;
            }
            if self.rail_key(key, nav.compact, bounds.width < px(580.), cx) {
                cx.stop_propagation();
                if matches!(key, "enter" | "space" | "i" | "info") {
                    self.changed(cx);
                } else {
                    cx.notify();
                }
                return;
            }
            let count = self.results().len();
            let columns = self.music_columns(cinema::Stage::new(bounds.width.into(), bounds.height.into(), &nav));
            match key {
                "right" if columns > 1 && self.selected + 1 < count => self.selected += 1,
                "left" if columns > 1 && self.selected % columns != 0 => self.selected -= 1,
                "up" if columns > 1 && self.selected < columns => self.in_menu = true,
                "up" if columns > 1 => self.selected -= columns,
                "down" if columns > 1 && (self.selected / columns + 1) * columns < count =>
                    self.selected = (self.selected + columns).min(count - 1),
                "down" if columns > 1 && self.has_library_page() => self.next_library_page(cx),
                "down" if columns > 1 => return,
                "escape" | "back" if self.parent.is_some() => {
                    self.up_folder();
                }
                "escape" | "back" if self.shelf == Shelf::Music
                    && self.music_page != music_library::Page::Library => {
                    self.music_home(cx);
                    return;
                }
                "back" | "escape" | "left" if self.all_titles && self.shelf != Shelf::Music => {
                    self.all_titles = false;
                    self.sort = Sort::Featured;
                    self.source.clear();
                    self.category.clear();
                    self.selected = 0;
                    self.reset_scroll();
                }
                "back" | "escape" | "left" if self.shelf == Shelf::Live => {
                    self.browse(Shelf::Guide)
                }
                "tab" | "left" | "escape" => self.in_menu = true,
                "pagedown" if let Some(offset) = self.requests.next_world() => {
                    self.world_page(None, offset, cx)
                }
                "pagedown" if self.has_library_page() => self.next_library_page(cx),
                "down" if self.selected + 1 >= count && self.has_library_page() => {
                    self.next_library_page(cx)
                }
                "pagedown" if editions::index(self.shelf).is_some() && self.parent.is_none() => {
                    if let Some(i) = editions::index(self.shelf)
                        && (self.editions[i].next.is_some() || !self.editions[i].error.is_empty())
                    {
                        self.editions[i].fetch(&self.preferences, self.shelf);
                    }
                }
                "up" if self.selected == 0 => self.in_menu = true,
                "up" => self.selected -= 1,
                "down" if self.selected + 1 < count => self.selected += 1,
                "enter" => self.play(self.selected, cx),
                "i" | "info" => {
                    if let Some(tile) = self.results().get(self.selected).copied().cloned() {
                        self.show_search_detail(tile);
                    }
                }
                _ => return,
            }
            if matches!(key, "up" | "down")
                && !self.data_pending
                && self.rails.reveal_title(&self.scroll, self.selected)
            {
                cx.stop_propagation();
                cx.notify();
                return;
            }
            self.scroll.scroll_to_item(self.selected / columns + 1);
        }
        cx.stop_propagation();
        self.changed(cx);
    }
    fn button(
        &self,
        id: &'static str,
        label: impl Into<gpui::SharedString>,
        ink: u32,
    ) -> gpui::Stateful<gpui::Div> {
        let label = label.into();
        let icon = match id {
            "choose-files" => Some(gpui::svg().data(br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path d="M12 4v16M4 12h16" fill="none" stroke="black" stroke-linecap="round" stroke-width="2.3"/></svg>"#)),
            "search" => Some(nav_icon(Shelf::Search)),
            _ => None,
        };
        let radius = 22.;
        let selected = match id {
            "hero-play" | "detail-activate" => true,
            "discover-mode" => !self.all_titles,
            "all-titles-mode" => self.all_titles,
            _ => self.shelf == Shelf::Guide && self.guide.focused(id),
        };
        div()
            .id(id)
            .when(
                !cfg!(target_os = "tvos")
                    && self.shelf == Shelf::Sources
                    && !self.in_menu
                    && match id {
                        "library-cards" => self.selected == 0,
                        "music-assistant-source" => self.selected == Self::FIRST_TOGGLE - 1,
                        "libraries-enabled" => self.selected == Self::FIRST_TOGGLE,
                        "live-enabled" => self.selected == Self::FIRST_TOGGLE + 1,
                        "country-none" => self.selected == Self::FIRST_TOGGLE + 2,
                        "country-us" => self.selected == Self::FIRST_TOGGLE + 3,
                        "game-sources" => self.selected == Self::FIRST_TOGGLE + markets::choices(&self.preferences.country).len() + 5,
                        "reload" => {
                            self.selected == Self::FIRST_TOGGLE + markets::choices(&self.preferences.country).len() + 4
                        }
                        _ => false,
                    },
                |d| d.border_2().border_color(rgb(PERIWINKLE)),
            )
            .cursor_pointer()
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .min_h(px(44.))
            .min_w(px(44.))
            .rounded(px(radius))
            .px_4()
            .py_2()
            .when(!self.preferences.glass, |d| d.bg(rgba((ink << 8) | 20)))
            .hover(|d| d.bg(rgba(0xffffff1a)))
            .active(|d| d.opacity(0.72))
            .when(
                !self.preferences.glass && self.shelf == Shelf::Guide && self.guide.focused(id),
                |d| d.bg(rgb(PERIWINKLE)).text_color(rgb(NAVY)),
            )
            .text_sm()
            .font_weight(FontWeight::SEMIBOLD)
            .relative()
            .when(selected && !self.preferences.glass, |d| {
                d.child(texture::layer(&self.selection, radius))
            })
            .when(self.preferences.glass, |d| {
                d.child(material::glass(radius, ink, selected))
            })
            .when(label.is_empty(), |d| d.px_0())
            .when(id == "local-setup", |d| d.gap(px(7.)).child(fin(21., ink)))
            .when_some(icon, |d, icon| {
                d.gap(px(7.)).child(icon.size(px(21.)).text_color(rgb(ink)))
            })
            .when(!label.is_empty(), |d| {
                d.child(div().relative().child(label))
            })
            .when(matches!(id, "libraries-enabled" | "live-enabled"), |d| {
                d.justify_between().gap_2().child(material::toggle(
                    if id == "live-enabled" {
                        self.preferences.live
                    } else {
                        self.preferences.enabled
                    },
                    ink,
                ))
            })
    }
    fn nav(
        &mut self,
        nav: &Layout,
        ink: u32,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let tint = |alpha| rgba((ink << 8) | alpha);
        let radius = if nav.side { material::PANEL_RADIUS } else { 34. };
        let mut rail = div()
            .id("menu")
            .relative()
            .flex()
            .flex_none()
            .rounded(px(radius))
            .p(px(6.))
            .gap(px(3.))
            .when(!self.preferences.glass, |d| d.bg(tint(16)))
            .when(self.preferences.glass, |d| {
                d.child(material::navigation(radius, ink))
            });
        if nav.side {
            rail = rail
                .flex_col()
                .w(px(if nav.compact { 172. } else { 210. }))
                .h_full()
                .child(
                    div()
                        .flex()
                        .gap_2()
                        .items_center()
                        .px_3()
                        .py_3()
                        .font_weight(FontWeight::BOLD)
                        .text_size(px(if nav.compact { 21. } else { 26. }))
                        .child(fin(if nav.compact { 32. } else { 40. }, ink))
                        .child("bluefin"),
                );
        } else {
            rail = rail.flex_row().items_center().justify_between().w_full();
        }
        let sliding = !nav.top && !cfg!(target_os = "tvos");
        #[cfg(not(target_os = "tvos"))]
        if sliding {
            if !nav.side {
                rail = rail.child(strip::floating_menu_input());
            }
            rail = rail.child(self.strip_control(nav, ink, w, cx));
        }
        let active = nav.current(self.shelf);
        let focus = self.menu_slot.unwrap_or(active).min(nav.entries.len() - 1);
        for (i, entry) in nav.entries.iter().copied().enumerate() {
            if sliding && entry != Entry::Page(Shelf::More) {
                continue;
            }
            let selected = if self.in_menu {
                i == focus
            } else {
                i == active && (!sliding || self.shelf == Shelf::More)
            };
            // On Apple TV, reserve the solid fill for remote focus. A quieter
            // tint identifies the current section while browsing its content.
            let tv = cfg!(target_os = "tvos");
            let solid = selected
                && if tv {
                    self.in_menu
                } else {
                    !self.preferences.glass
                };
            let color = if solid { NAVY } else { ink };
            let (icon, label) = match entry {
                Entry::Page(shelf) => (
                    nav_icon(shelf)
                        .size(px(if nav.side || nav.top { 22. } else { 23. }))
                        .text_color(rgb(color))
                        .into_any_element(),
                    if sliding && shelf == Shelf::More {
                        if nav.side { "All sections" } else { "" }
                    } else {
                        nav.label(shelf)
                    },
                ),
                Entry::Connect => (fin(24., color).into_any_element(), "Connect"),
            };
            #[cfg(target_os = "tvos")]
            let moving = solid && self.sidebar.moving();
            #[cfg(target_os = "tvos")]
            let label = if moving {
                format!("↕ {label}")
            } else {
                label.to_owned()
            };
            if nav.side
                && if tv {
                    i + 3 == nav.entries.len()
                } else {
                    matches!(entry, Entry::Page(Shelf::More))
                }
            {
                rail = rail.child(div().flex_1().min_h_0());
            }
            rail = rail.child(
                div()
                    .id(("nav", i))
                    .cursor_pointer()
                    .flex()
                    .items_center()
                    .rounded_full()
                    .h(px(if nav.side && nav.compact { 44. } else { 50. }))
                    .min_w_0()
                    .when(nav.side, |d| {
                        d.w_full()
                            .px(px(if nav.compact { 12. } else { 17. }))
                            .gap(px(if nav.compact { 10. } else { 14. }))
                    })
                    .when(nav.top, |d| d.flex_grow(1.).justify_center().gap_2().px_2())
                    .when(!nav.top && !nav.side, |d| {
                        d.w(px(51.))
                            .flex_none()
                            .flex_col()
                            .justify_center()
                            .px(px(1.))
                    })
                    .text_size(px(if nav.top {
                        if nav.compact { 15. } else { 18. }
                    } else if nav.side {
                        if nav.compact { 16. } else { 17. }
                    } else {
                        11.
                    }))
                    .font_weight(FontWeight::SEMIBOLD)
                    .relative()
                    .overflow_hidden()
                    .when(solid, |d| {
                        d.bg(rgb(PERIWINKLE))
                            .text_color(rgb(NAVY))
                            .when(!tv, |d| d.child(texture::layer(&self.selection, 1000.)))
                    })
                    .when(tv && i == active && !solid, |d| {
                        d.bg(rgba((PERIWINKLE << 8) | 42))
                    })
                    .when(!tv && selected && self.preferences.glass, |d| {
                        d.child(material::rim(1000., ink, true))
                    })
                    .when(!tv && selected && self.in_menu, |d| {
                        d.border_2().border_color(rgb(PERIWINKLE))
                    })
                    .when(!selected, |d| d.hover(|d| d.bg(rgba(0xffffff16))))
                    .child(icon)
                    .when(!label.is_empty(), |d| {
                        d.child(div().relative().min_w_0().truncate().child(label))
                    })
                    .on_click(cx.listener(move |this, _, w, cx| {
                        w.focus(&this.focus, cx);
                        this.go_to(entry);
                        this.changed(cx);
                    })),
            );
        }
        rail
    }
    fn poster(&self, t: &Tile) -> Option<Arc<RenderImage>> {
        let index = surface::bundled_film(t)?;
        Some(self.film_posters[index].image())
    }
    fn artwork(&self, t: &Tile) -> Option<Arc<RenderImage>> {
        match (t.source.as_str(), t.parent.as_deref().unwrap_or(&t.id)) {
            (instance::LIBRARY, _) => self.library.image(t),
            (instance::DEVICE, _) => self.on_device.image(t),
            (plex_source::SOURCE, _) => self.plex.images.get(&t.id).cloned(),
            ("internet-archive", _) if t.shelf == Shelf::Series => self.previews.image(t),
            ("internet-archive", id) => self.editions[editions::index(t.shelf)?]
                .images
                .get(id)
                .cloned()
                .or_else(|| self.public_search.cover(id))
                .or_else(|| self.previews.image(t)),
            ("loc", "film-2023602025") => self.poster(t),
            ("blender", "sample-bunny") => Some(self.bunny.clone()),
            ("blender", "sintel") => Some(self.sintel.clone()),
            ("commons", "commons-spring") => Some(self.spring.clone()),
            #[cfg(not(all(target_family = "wasm", feature = "static-site")))]
            ("librivox", "book-253") => Some(self.pride.clone()),
            #[cfg(not(all(target_family = "wasm", feature = "static-site")))]
            ("librivox", "book-254") => Some(self.pride_solo.clone()),
            _ => self.previews.image(t),
        }
    }
    fn search_field(&self, ink: u32, cx: &mut Context<Self>) -> impl IntoElement {
        let entity = cx.entity();
        let focus = self.focus.clone();
        let text = if self.query.is_empty() {
            if self.shelf == Shelf::Guide {
                if self.searching {
                    "| Search channels"
                } else {
                    "Search channels"
                }
                .to_owned()
            } else if self.shelf == Shelf::Search
                && let Some(facet) = self.finder.scope.facet()
            {
                format!("Search my library by {facet}")
            } else if cfg!(target_os = "tvos") {
                "Search by voice or keyboard".to_owned()
            } else if self.shelf == Shelf::Music {
                if self.my_library() {
                    format!("Search {}", self.music_lane.name().to_lowercase())
                } else { "Search music".to_owned() }
            } else if self.shelf == Shelf::Radio {
                "Station, call sign or frequency".to_owned()
            } else if self.shelf == Shelf::YouTube {
                "Search YouTube".to_owned()
            } else if self.shelf == Shelf::Podcasts {
                if self.parent.is_some() {
                    "Search episodes"
                } else {
                    "Search podcasts"
                }
                .to_owned()
            } else if self.searching {
                "| Titles, creators, sources…".to_owned()
            } else {
                "Titles, creators, sources…".to_owned()
            }
        } else if self.searching {
            let offset = search_input::byte_offset(&self.query, self.text_selection.end);
            format!("{}|{}", &self.query[..offset], &self.query[offset..])
        } else {
            self.query.clone()
        };
        let guide = self.shelf == Shelf::Guide;
        let focused = guide && self.guide.focused("search-field");
        let glass = guide && self.preferences.glass;
        div()
            .id("search-field")
            .relative()
            .flex()
            .items_center()
            .gap_2()
            .rounded_full()
            .px_4()
            .py_3()
            .when(glass, |d| {
                d.child(material::glass(1000., ink, self.searching || focused))
            })
            .when(!glass, |d| {
                d.border_1()
                    .border_color(rgba((ink << 8) | if self.searching { 180 } else { 40 }))
                    .bg(rgba((ink << 8) | 12))
                    .when(focused, |d| d.bg(rgb(PERIWINKLE)).text_color(rgb(NAVY)))
            })
            .child(nav_icon(Shelf::Search).size(px(20.)).text_color(rgb(ink)))
            .child(div().flex_1().min_w_0().when(!self.query.is_empty(), |d|d.pr_8()).truncate().child(text))
            .child(
                gpui::canvas(
                    |_, _, _| (),
                    move |bounds, _, w, cx| {
                        // tvOS uses the native field for dictation and the system keyboard.
                        if !cfg!(target_os = "tvos") {
                            w.handle_input(&focus, ElementInputHandler::new(bounds, entity), cx);
                        }
                    },
                )
                .absolute()
                .inset_0()
                .size_full(),
            )
            .when(!self.query.is_empty(),|d|d.child(
                div().id("clear-search").absolute().right(px(5.)).top(px(3.)).size(px(44.))
                .flex().items_center().justify_center().cursor_pointer()
                .child(gpui::svg().data(br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><circle cx="12" cy="12" r="9" stroke="black" fill="none" stroke-width="1.6"/><path d="M9 9L15 15M15 9L9 15" stroke="black" stroke-width="1.8" stroke-linecap="round"/></svg>"#)
                    .size(px(23.)).text_color(rgb(ink)))
                .on_click(cx.listener(|this,_,w,cx|{
                    cx.stop_propagation();
                    this.query.clear();this.marked=None;this.text_selection=0..0;this.selected=0;
                    this.searching=true;this.reset_scroll();w.focus(&this.focus,cx);
                    #[cfg(target_family="wasm")]
                    w.request_virtual_keyboard();
                    this.changed(cx);
                }))))
            .on_click(cx.listener(|this, _, w, cx| {
                this.searching = true;
                w.focus(&this.focus, cx);
                #[cfg(target_family = "wasm")]
                w.request_virtual_keyboard();
                this.changed(cx);
            }))
    }
    fn more(
        &self,
        list: gpui::Stateful<gpui::Div>,
        header: gpui::Div,
        ink: u32,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        let editing = self.editing_menu || self.television && !cfg!(target_os = "tvos");
        // ScrollHandle measures direct children. Keep all introductory content
        // in slot zero so destination i stays at i + 1, even with an error.
        let intro = div()
            .flex()
            .flex_col()
            .flex_none()
            .gap_3()
            .child(header)
            .when(!self.error.is_empty(), |d| d.child(self.error.clone()));
        let mut page = list.gap_2().child(intro.child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .h(px(44.))
                .flex_none()
                .child(div().text_sm().font_weight(FontWeight::SEMIBOLD).child(
                    if cfg!(target_os = "tvos") {
                        if editing {
                            "Select an arrow to move a section"
                        } else {
                            "Choose a section"
                        }
                    } else if self.television {
                        "Use Left and Right to reorder"
                    } else if editing {
                        "Drag or use the arrows"
                    } else {
                        "Hold and drag a tab"
                    },
                ))
                .when(!self.television || cfg!(target_os = "tvos"), |d| {
                    d.child(
                        self.button("edit-menu", if editing { "Done" } else { "Edit" }, ink)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.editing_menu = !this.editing_menu;
                                this.changed(cx);
                            })),
                    )
                }),
        ));
        for (i, shelf) in self.order.iter().copied().enumerate() {
            let selected = self.selected == i && !self.in_menu && (editing || self.more_keyboard_focus);
            let color = if selected { NAVY } else { ink };
            let step = |delta: isize, label: &'static str| {
                div()
                    .id((label, i))
                    .cursor_pointer()
                    .flex()
                    .items_center()
                    .justify_center()
                    .size(px(44.))
                    .rounded_full()
                    .bg(rgba((color << 8) | 20))
                    .hover(|d| d.bg(rgba((color << 8) | 44)))
                    .child(label)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.reorder(i, delta);
                        this.changed(cx);
                    }))
            };
            page = page.child(
                div()
                    .id(("destination", i))
                    .flex()
                    .items_center()
                    .gap_2()
                    .flex_none()
                    .px_3()
                    .py_1()
                    .rounded(px(19.))
                    .bg(rgba((ink << 8) | 15))
                    .when(editing, |d| d.drag_over::<Shelf>(|s,_,_,_| s.bg(rgba((PERIWINKLE<<8)|100)))
                        .on_drop(cx.listener(move |this, from: &Shelf, _, cx| {
                            if this.shelf == Shelf::More && this.editing_menu
                                && let Some(source) = this.order.iter().position(|s| s == from) {
                                this.reorder(source, i as isize - source as isize);
                                this.changed(cx);
                            }
                        })))
                    .when(selected, |d| d.bg(rgb(PERIWINKLE)).text_color(rgb(NAVY)))
                    .child(
                        div()
                            .id(("open-section", i))
                            .flex()
                            .flex_1()
                            .items_center()
                            .gap_3()
                            .min_h(px(46.))
                            .cursor_pointer()
                            .child(nav_icon(shelf).size(px(22.)).text_color(rgb(color)))
                            .child(
                                div()
                                    .flex_1()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(shelf.title()),
                            )
                            .when(editing && !self.television, |d| d.on_drag(shelf, |s,_,_,cx| cx.new(|_| SectionDrag(*s))))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if this.editing_menu {return;}
                                this.go_to(Entry::Page(shelf));
                                this.changed(cx);
                            })),
                    )
                    .when(editing && i > 0, |d| d.child(step(-1, "↑")))
                    .when(editing && i + 1 < self.order.len(), |d| d.child(step(1, "↓")))
                    .when(!editing, |d|d.hover(|s|s.bg(rgba((ink << 8)|29))).child(
                        gpui::svg().data(br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path d="m9 5 7 7-7 7" fill="none" stroke="black" stroke-width="2.2" stroke-linejoin="round" stroke-linecap="round"/></svg>"#)
                            .size(px(18.)).text_color(rgba((ink<<8)|154)))),
            );
        }
        page
    }
    fn sources(&self, ink: u32, cx: &mut Context<Self>) -> impl IntoElement {
        let p = &self.preferences;
        let first = Self::FIRST_TOGGLE;
        let page = div()
            .flex()
            .flex_col()
            .gap_3()
            .child(
                div()
                    .text_sm()
                    .child("Choose what appears in this device’s library and search."),
            );
        #[cfg(all(target_family = "wasm", feature = "static-site"))]
        let page = page.child(
            self.button("library-cards", "Library cards", ink)
                .on_click(cx.listener(|this, _, _, cx| {
                    this.library_cards("");
                    this.changed(cx);
                })),
        );
        let page = page.child(
            self.button("music-assistant-source", "Music Assistant", ink)
                .on_click(cx.listener(|this, _, w, cx| this.open_music_assistant(w, cx))),
        );
        #[cfg(target_family = "wasm")]
        let page = page.child(self.apple_music_controls(ink, cx));
        let free = if first == 1 { "Public libraries" } else { "Free collections" };
        let mut page = page
            .child(
                self.button("libraries-enabled", free, ink)
                    .on_click(cx.listener(|this, _, _, cx| {
                        let mut p = this.preferences.clone();
                        p.enabled = !p.enabled;
                        this.save_sources(p);
                        this.changed(cx);
                    })),
            )
            .child(
                self.button("live-enabled", if p.live { "✓ Free live TV & radio" } else { "Free live TV & radio" }, ink)
                    .on_click(cx.listener(|this, _, _, cx| {
                        let mut p = this.preferences.clone();
                        p.live = !p.live;
                        this.save_sources(p);
                        this.changed(cx);
                    })),
            )
            .child(
                div()
                    .pt_3()
                    .text_xl()
                    .font_weight(FontWeight::BOLD)
                    .child("Content country"),
            )
            .child(
                div()
                    .text_sm()
                    .child("Choose where you use bluefin. Some editions are US only."),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_2()
                    .child(
                        self.button(
                            "country-none",
                            if p.country == "unselected" {
                                "✓ Not selected"
                            } else {
                                "Not selected"
                            },
                            ink,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            let mut p = this.preferences.clone();
                            p.country = "unselected".into();
                            this.save_sources(p);
                            this.changed(cx);
                        })),
                    )
                    .child(
                        self.button(
                            "country-us",
                            if p.country == "US" {
                                "✓ United States"
                            } else {
                                "United States"
                            },
                            ink,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            let mut p = this.preferences.clone();
                            p.country = "US".into();
                            this.save_sources(p);
                            this.changed(cx);
                        })),
                    )
                    .when(p.country != "unselected" && p.country != "US", |d| {
                        d.child(div().px_4().py_2().child(format!("Current: {}", p.country)))
                    }),
            )
            .child(self.market_controls(ink, cx))
            .child(
                div()
                    .pt_3()
                    .text_xl()
                    .font_weight(FontWeight::BOLD)
                    .child("Libraries"),
            );
        for (i, source) in markets::choices(&p.country).into_iter().enumerate() {
            let id = source.id.clone();
            let on = p.sources.get(&source.id).copied().unwrap_or(true);
            page = page.child(
                div()
                    .id(("source-row", i))
                    .when(!cfg!(target_os = "tvos") && self.selected == first + i + 4 && !self.in_menu, |d| {
                        d.border_2().border_color(rgb(PERIWINKLE))
                    })
                    .flex()
                    .flex_col()
                    .gap_1()
                    .rounded(px(18.))
                    .p_3()
                    .bg(rgba((ink << 8) | 14))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(
                                div()
                                    .flex_1()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(source.title),
                            )
                            .child(
                                div()
                                    .id(("source-toggle", i))
                                    .cursor_pointer()
                                    .min_h(px(44.))
                                    .flex()
                                    .items_center()
                                    .child(material::toggle(on, ink))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        let mut p = this.preferences.clone();
                                        p.sources.insert(id.clone(), !on);
                                        this.save_sources(p);
                                        this.changed(cx);
                                    })),
                            ),
                    )
                    .child(
                        div()
                            .text_sm()
                            .text_color(rgb(material::secondary(ink)))
                            .child(source.description),
                    )
                    .when_some(source.reason, |d, reason| {
                        d.child(
                            div()
                                .text_sm()
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(reason),
                        )
                    }),
            );
        }
        page.child(
            self.button("reload", "Refresh source choices", ink)
                .on_click(cx.listener(|this, _, _, cx| {
                    this.reload();
                    this.changed(cx);
                })),
        ).child(
            self.button("game-sources", "Game files and sources", ink)
                .on_click(cx.listener(|this, _, _, cx| this.open_game_library(cx))),
        )
    }
    fn discovery(
        &self,
        tiles: &[&Tile],
        compact: bool,
        portrait: bool,
        ink: u32,
        stage_width: f32,
        viewport: Option<surface::Viewport>,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let mut page = div()
            .flex()
            .flex_col()
            .flex_none()
            .w_full()
            .min_w_0()
            .gap_4()
            .pb_4();
        let groups = self.draw_groups(tiles);
        let editable = self.shelf != Shelf::Home && !self.television;
        let home = self.home_root() && !self.television;
        let deck = editable.then(|| {
            shelves::Deck::new(groups.iter().map(|g| g.0.as_str()), &self.scroll)
        });
        let columns = self.shelf == Shelf::Home
            && !self.television
            && stage_width >= 960.
            && groups.len() >= 2
            && groups[0].1.len() <= 3
            && groups[0]
                .1
                .iter()
                .all(|t| surface::bundled_film(t).is_some())
            && groups[1].1.iter().all(|t| t.shelf == Shelf::Music);
        let single_column = home && !columns && !cfg!(target_os = "tvos");
        let sections = self.rails.home_sections.clone();
        let window = surface::RowWindow::new(
            viewport.filter(|_| single_column),
            &sections.borrow(),
            groups.len(),
            px(40.),
        );
        if single_column && window.range.len() == groups.len() {
            let scroll = self.scroll.clone();
            page = page.on_children_prepainted(move |mut bounds, _, _| {
                // Nested section bounds already include the page translation.
                for row in &mut bounds {
                    row.origin.y -= scroll.offset().y;
                }
                *sections.borrow_mut() = bounds;
            });
        }
        page = page.children(window.before);
        let mut leading = None;
        for (index, (title, rows)) in groups
            .into_iter()
            .enumerate()
            .skip(window.range.start)
            .take(window.range.len())
        {
            let mode = if editable {
                self.shelves.mode(self.shelf, &title)
            } else {
                1
            };
            let topic = self.topic_name(&title);
            let head = deck.as_ref().map(|deck| {
                self.shelf_header(deck, index, title.clone(), ink, cx)
            });
            if mode == 0 {
                page = page.children(head);
                continue;
            }
            let surface::Rail {
                scroll: rail,
                heading,
            } = self.rails.layout(&title);
            let mut row = div()
                .id(format!("artwork-shelf-{title}"))
                .flex()
                .w_full()
                .gap(px(surface::GAP))
                .flex_none()
                .min_w_0()
                .overflow_x_scroll()
                .restrict_scroll_to_axis()
                .track_scroll(&rail);
            let landscape = surface::landscape_row(&rows);
            let book = (surface::is_book(&rows) || rows.is_empty()) && !landscape;
            let media = book && surface::media_shelf(self.shelf);
            let ideal = if columns && index < 2 {
                ((stage_width - 32.) / 6. - surface::GAP * 2. / 3.).floor()
            } else {
                surface::card_width(self.shelf, book, compact, portrait)
            };
            let grid = mode == 3;
            let two = mode == 2;
            let stride = if two { 2 } else { 1 };
            let window_width = f32::from(rail.bounds().size.width);
            let available = if window_width > 0. {
                window_width
            } else {
                (stage_width - 40.).max(1.)
            };
            let across =
                (((available + surface::GAP) / (ideal + surface::GAP)).floor() as usize).max(1);
            let ideal = if grid {
                ((available + surface::GAP) / across as f32 - surface::GAP)
                    .floor()
                    .max(1.)
            } else {
                ideal
            };
            let slots = if grid {
                rows.len().div_ceil(across)
            } else {
                rows.len().div_ceil(stride)
            };
            let distant = !single_column
                && !rows.is_empty()
                && viewport.is_some_and(|page| page.distant(rail.bounds(), true));
            let range = if grid {
                row = row.flex_col();
                let pitch = if self.shelf == Shelf::Books
                    || rows
                        .first()
                        .is_some_and(|t| surface::poster_title(t) && book)
                {
                    1.46
                } else if book {
                    1.
                } else if rows.first().is_some_and(|t| series::direct(t)) {
                    0.75
                } else {
                    9. / 16.
                };
                let height = ideal * pitch + 48.;
                let visible =
                    viewport.map_or(0..slots, |page| page.lines(rail.bounds(), slots, height));
                if visible.start > 0 {
                    row = row.child(surface::vertical_space(visible.start, height));
                }
                if slots > visible.end {
                    row = row.pb(px((slots - visible.end) as f32 * (height + surface::GAP)));
                }
                visible
            } else if distant {
                row = row.h(rail.bounds().size.height);
                0..0
            } else if home && !cfg!(target_os = "tvos") {
                surface::card_range(&rail, slots, ideal, stage_width, 0)
            } else {
                surface::visible_range(&rail, slots, ideal)
            };
            let remaining = slots - range.end;
            let near_end = if grid {
                remaining == 0 && slots > 0 && !distant
            } else {
                !distant && remaining == 0 && rail.offset().x < px(-5.)
            };
            if range.start > 0 && !grid {
                row = row.child(surface::spacer(range.start, ideal));
            }
            let batch = if grid { across } else { stride };
            for slot in range {
                let mut line = (!home).then(|| {
                    div()
                        .flex()
                        .flex_none()
                        .gap(px(surface::GAP))
                        .when(two, |d| d.flex_col())
                });
                for t in &rows[slot * batch..((slot + 1) * batch).min(rows.len())] {
                    let t = *t;
                    let action = surface::Target::from(t);
                    let secondary = action.clone();
                    let details = action.clone();
                    let width = ideal;
                    let print = t.shelf == Shelf::Books || (book && surface::poster_title(t));
                    let artist = t.category == "MusicArtist";
                    let radius = if media && print { 6. } else if media { 12. } else { 17. };
                    let credit = if media { surface::media_credit(t) } else { &t.subtitle };
                    let show_credit = !credit.is_empty() && (!print || media);
                    let height = if landscape && series::direct(t) {
                        width * 0.75
                    } else if print {
                        width * 1.46
                    } else if book {
                        width
                    } else {
                        width * (9. / 16.)
                    };
                    let mut cover = div()
                        .relative()
                        .flex()
                        .flex_col()
                        .justify_between()
                        .w_full()
                        .h(px(height))
                        .rounded(px(radius))
                        .overflow_hidden()
                        .bg(rgb(PERIWINKLE))
                        .text_color(rgb(NAVY));
                    let wide = (!book && surface::poster_title(t) && t.source == attached::SOURCE)
                        .then(|| format!("{}{}", attached::WIDE, t.id));
                    let poster = surface::bundled_film(t)
                        .filter(|_| print || t.source == "loc")
                        .map(|index| &self.film_posters[index]);
                    let artwork = if poster.is_some() {
                        None
                    } else if let Some(key) = wide.as_ref() {
                        cover = cover
                            .when_some(self.previews.visible_url(key.clone(), cx), |d, layer| {
                                d.child(layer)
                            });
                        self.previews.image_url(key).or_else(|| self.artwork(t))
                    } else {
                        self.artwork(t)
                    };
                    if let Some(poster) = poster {
                        cover = cover
                            .bg(rgba((PERIWINKLE << 8) | 28))
                            .child(poster.card(radius));
                    } else if let Some(art) = artwork {
                        cover = cover.bg(rgba((PERIWINKLE << 8) | 28));
                        if artist {
                            cover = cover
                                .rounded_full()
                                .when_some(cinema::marks::cutout_background(&art), |d, color| {
                                    d.bg(rgb(color))
                                })
                                .child(
                                    img(art)
                                        .size_full()
                                        .rounded_full()
                                        .object_fit(ObjectFit::Cover),
                                );
                        } else {
                            cover = cover.child(cinema::fitted(art, width, height, radius));
                        }
                    } else {
                        cover = cover
                            .when(
                                wide.is_none()
                                    || wide.as_ref().is_some_and(|key| self.previews.failed(key)),
                                |d| {
                                    // A publisher jacket that Home cannot fetch must
                                    // not enqueue a deferred update on every paint.
                                    d.when(!home || self.home_preview(t), |d| {
                                        d.when_some(self.previews.visible(t, cx), |d, layer| {
                                            d.child(layer)
                                        })
                                    })
                                },
                            )
                            .child(jacket::jacket(t, width, height));
                    }
                    cover =
                        cover.when_some(material::progress(t), |d, p| d.child(material::bar(p)));
                    let direct = matches!(
                        t.action,
                        Action::Play | Action::Browse | Action::Chapters | Action::Read
                    ) || t.source == "library-card";
                    let control = if direct {
                        div()
                            .id("shelf-info")
                            .size(px(44.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded_full()
                            .child(info_icon().size(px(23.)).text_color(rgb(SILVER)))
                    } else {
                        div()
                            .id("shelf-action")
                            .rounded_full()
                            .px_3()
                            .py_1()
                            .text_sm()
                            .text_color(rgb(SILVER))
                            .child(t.action.label())
                    };
                    // The entire listing opens its in-app detail. Keep
                    // external store actions there, off the cover art.
                    if !direct && !self.television && !(home && t.action == Action::Open)
                        || self.television && self.rail_focus.as_ref().is_some_and(|f| f.matches(t))
                    {
                        cover = cover.child(
                            control
                                .absolute()
                                .bottom(px(if material::progress(t).is_some() {
                                    14.
                                } else {
                                    4.
                                }))
                                .right(px(4.))
                                .bg(rgba((NAVY << 8) | 215))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    cx.stop_propagation();
                                    this.select_target(&secondary, direct, cx);
                                    this.changed(cx);
                                })),
                        );
                    }
                    let focused =
                        !cfg!(target_os = "tvos") && !self.in_menu
                            && self.rail_focus.as_ref().is_some_and(|f| f.matches(t));
                    if focused {
                        cover = cover.child(
                            div()
                                .absolute()
                                .inset_0()
                                .rounded(px(radius))
                                .when(artist, |d| d.rounded_full())
                                .border(px(3.))
                                .border_color(rgb(PERIWINKLE)),
                        );
                    }
                    let card = div()
                        .id(action.element_id())
                        .relative()
                        .when(focused, |d| d.font_weight(FontWeight::BOLD))
                        .hover(|d| d.opacity(0.87))
                        .flex()
                        .flex_col()
                        .flex_none()
                        .w(px(width))
                        .gap(px(4.))
                        .cursor_pointer()
                        .child(cover)
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .w_full()
                                .gap_1()
                                .min_h(px(42.))
                                .child(
                                    div()
                                        .flex()
                                        .flex_col()
                                        .flex_1()
                                        .min_w_0()
                                        .child(
                                            div()
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .when(print && !show_credit, |d| d.line_clamp(2).text_ellipsis())
                                                .when(!print || show_credit, |d| d.truncate())
                                                .text_size(px(if media { 19. } else if compact { 15. } else { 17. }))
                                                .line_height(px(21.))
                                                .child(t.title.clone()),
                                        )
                                        .when(show_credit, |d| {
                                            d.child(
                                                div()
                                                    .truncate()
                                                    .text_size(px(if media { 16. } else { 13. }))
                                                    .when(media, |d| d.line_height(px(21.)))
                                                    .text_color(rgba((ink << 8) | if media { 222 } else { 203 }))
                                                    .child(if t.shelf == Shelf::Live {
                                                        t.category.clone()
                                                    } else {
                                                        credit.to_owned()
                                                    }),
                                            )
                                        }),
                                )
                                .when(
                                    direct && !self.television && t.category != "Franchises",
                                    |d| {
                                        d.child(
                                            div()
                                                .id("card-info")
                                                .w(px(44.))
                                                .h(px(44.))
                                                .flex_none()
                                                .flex()
                                                .items_center()
                                                .justify_center()
                                                .rounded_full()
                                                .hover(|d| d.bg(rgba((ink << 8) | 22)))
                                                .child(
                                                    info_icon().size(px(21.)).text_color(rgb(ink)),
                                                )
                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                    cx.stop_propagation();
                                                    this.select_target(&details, true, cx);
                                                    this.changed(cx);
                                                })),
                                        )
                                    },
                                ),
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.select_target(&action, !direct, cx);
                            this.changed(cx);
                        }));
                    if let Some(line) = line.as_mut() {
                        line.extend([card.into_any_element()]);
                    } else {
                        row = row.child(card);
                    }
                }
                row = row.children(line);
            }
            if remaining > 0 && !grid {
                row = row.child(surface::spacer(remaining, ideal));
            }
            let footer = self.topic_footer(&title, near_end, ink, cx);
            if topic && slots == 0 && !self.topic_failed(&title)
                && !(self.in_franchise() && footer.is_none())
            {
                let h = ideal
                    * if self.shelf.cinema() || self.shelf == Shelf::Books {
                        1.46
                    } else {
                        1.
                    }
                    + 48.;
                let label = if footer.is_some() {
                    "Finding stations…"
                } else {
                    "No results for this category."
                };
                let label = if self.shelf != Shelf::Radio && footer.is_some() {
                    "Finding titles…"
                } else {
                    label
                };
                row = row.child(
                    div()
                        .w_full()
                        .h(px(h * stride as f32))
                        .flex_none()
                        .rounded(px(17.))
                        .bg(rgba((ink << 8) | 12))
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_sm()
                        .child(label),
                );
            }
            if self.in_franchise() && slots == 0 && footer.is_none() {
                row = row.child(div().text_sm().child("No matches in this catalog."));
            }
            let section = div()
                .flex()
                .flex_col()
                .w_full()
                .min_w_0()
                .flex_none()
                .gap(px(11.));
            let section = if let Some(head) = head {
                section.child(head)
            } else if distant && heading.get() > px(0.) && !cfg!(target_os = "tvos") {
                section.child(div().flex_none().h(heading.get()))
            } else {
                let heading_label = div()
                    .flex()
                    .items_center()
                    .gap_4()
                    .text_size(px(if compact { 22. } else { 26. }))
                    .line_height(px(32.))
                    .font_weight(FontWeight::BOLD);
                #[cfg(target_os = "tvos")]
                let section = {
                    let moving = self.shelf_is_moving(&title);
                    section.child(heading_label.child(div().min_w_0().truncate().child(title))
                        .when(moving, |d| d.child(div().text_sm()
                            .child("Up or Down to move · Select to drop · Back to cancel"))))
                };
                #[cfg(not(target_os = "tvos"))]
                let section = section.on_children_prepainted(move |bounds, _, _| {
                    if let Some(title) = bounds.first() {
                        heading.set(title.size.height);
                    }
                }).child(heading_label.child(title));
                section
            };
            let section = section
                .id(format!("category-{index}"))
                .child(row)
                .children(footer);
            if columns && index == 0 {
                leading = Some(section.flex_1());
            } else if let Some(first) = leading.take() {
                page = page.child(
                    div()
                        .flex()
                        .gap(px(32.))
                        .w_full()
                        .flex_none()
                        .child(first)
                        .child(section.flex_1()),
                );
            } else {
                page = page.child(section);
            }
        }
        page.children(window.after)
    }
    fn has_library_page(&self) -> bool {
        self.library.has_more() || self.on_device.has_more() || self.attached.has_more()
    }
    fn next_library_page(&mut self, cx: &mut Context<Self>) {
        self.library.next();
        self.on_device.next();
        self.attached.next();
        self.changed(cx);
    }
    fn browse_tools(&self, label_connect: bool, ink: u32, cx: &mut Context<Self>) -> gpui::Div {
        let mut tools = div()
            .relative()
            .flex_none()
            .flex()
            .items_center()
            .rounded_full()
            .p(px(3.))
            .block_mouse_except_scroll()
            .child(strip::floating_menu_input())
            .when(!self.preferences.glass, |d| {
                d.bg(rgb(if ink == NAVY { material::PAPER } else { NAVY }))
                    .child(material::rim(1000., ink, false))
            })
            .when(self.preferences.glass, |d| {
                d.child(material::navigation(1000., ink))
            });
        let tool = |id| {
            div()
                .id(id)
                .relative()
                .flex()
                .items_center()
                .justify_center()
                .rounded_full()
                .min_w(px(44.))
                .h(px(44.))
                .cursor_pointer()
                .hover(|d| d.bg(rgba((ink << 8) | 34)))
                .active(|d| d.opacity(0.72))
        };
        if self.music_navigation_active() {
            tools = tools
                .child(tool("choose-files")
                    .child(gpui::svg().data(br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path d="M12 4v16M4 12h16" fill="none" stroke="black" stroke-width="2.2" stroke-linecap="round"/></svg>"#)
                        .size(px(23.)).text_color(rgb(ink)))
                    .on_click(cx.listener(|this,_,_,cx| {
                        if this.shelf != Shelf::Music { this.browse(Shelf::Music); }
                        this.transfer_music(cx);
                    })));
        }
        #[cfg(all(target_family = "wasm", feature = "static-site"))]
        if !self.music_navigation_active() {
            tools = tools.child(tool("choose-files")
                .child(gpui::svg().data(br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path d="M12 4v16M4 12h16" stroke="black" stroke-width="2.5" stroke-linecap="round"/></svg>"#)
                    .size(px(23.)).text_color(rgb(ink)))
                .on_click(cx.listener(|this,event: &gpui::ClickEvent,_,cx|{this.add_files_at(event.position());this.changed(cx);})));
        }
        tools = tools
            .child(
                tool("search")
                    .child(nav_icon(Shelf::Search).size(px(23.)).text_color(rgb(ink)))
                    .on_click(cx.listener(|this, _, w, cx| {
                        w.focus(&this.focus, cx);
                        let scope = if this.shelf == Shelf::Sports {
                            Some(Shelf::Sports)
                        } else if this.shelf == Shelf::Home || this.shelf == Shelf::Search {
                            None
                        } else {
                            this.world_shelf()
                        };
                        if this.shelf != Shelf::Search {
                            this.browse(Shelf::Search);
                            if let Some(shelf) = scope {
                                this.finder.scope = search::Scope::Media(shelf);
                            }
                        } else {
                            this.reset_scroll();
                            this.searching = true;
                            #[cfg(target_family = "wasm")]
                            w.request_virtual_keyboard();
                        }
                        this.changed(cx);
                    })),
            )
            .when(cfg!(target_os = "tvos"), |d| {
                d.child(
                    tool("home-settings")
                        .child(nav_icon(Shelf::Settings).size(px(23.)).text_color(rgb(ink)))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.browse(Shelf::Settings);
                            this.changed(cx);
                        })),
                )
            })
            .child(
                div()
                    .w(px(1.))
                    .h(px(22.))
                    .mx(px(4.))
                    .bg(rgba((ink << 8) | 61)),
            )
            .child(
                tool("local-setup")
                    .gap_2()
                    .child(connect_icon().size(px(24.)).text_color(rgb(ink)))
                    .when(label_connect, |d| {
                        d.px_3().child(
                            div()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_size(px(15.))
                                .child("Connect"),
                        )
                    })
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.open_instance();
                        this.changed(cx);
                    })),
            );
        tools
    }

    fn browse_header(&self) -> bool {
        !cfg!(target_os = "tvos") && !self.television && self.detail.is_none()
    }

    fn browse_title(&self) -> &str {
        if let Some(parent) = &self.parent {
            return &parent.title;
        }
        match self.shelf {
            Shelf::Settings | Shelf::Remote => self.settings.title(),
            Shelf::Sources if self.settings.public_from_settings => "Public libraries",
            Shelf::More if !self.television => "All sections",
            Shelf::Live => "Explore",
            Shelf::Music if self.music_page == music_library::Page::Transfer => "Sources",
            Shelf::Music if self.music_section == MusicSection::Home => "Home",
            Shelf::Music if self.music_section == MusicSection::New => "New",
            Shelf::Music if self.music_section == MusicSection::Search => "Search",
            Shelf::Music => match self.music_page {
                music_library::Page::Library => "Library",
                music_library::Page::Collection => self.music_lane.name(),
                music_library::Page::Transfer => "Import Music",
                music_library::Page::Discover => "Discover",
            },
            _ => self.shelf.title(),
        }
    }

    fn home_bar(
        &self,
        stage: cinema::Stage,
        portrait: bool,
        ink: u32,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        // One coherent group, with a separate 44pt hit region for each action.
        let wide = stage.width >= 710.;
        div()
            .flex()
            .relative()
            .items_center()
            .justify_between()
            .min_h(px(50.))
            .when(portrait, |d| {
                d.child(
                    div()
                        .flex()
                        .gap(px(8.))
                        .items_center()
                        .font_weight(FontWeight::BOLD)
                        .text_size(px(23.))
                        .child(fin(33., ink))
                        .child("bluefin"),
                )
            })
            .when(!portrait, |d| {
                d.child(
                    self.button(
                        "home-layout",
                        if self.all_titles {
                            "Discover"
                        } else {
                            "All titles"
                        },
                        ink,
                    )
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.all_titles = !this.all_titles;
                        if !this.all_titles {
                            this.sort = Sort::Featured;
                            this.source.clear();
                            this.category.clear();
                        }
                        this.selected = 0;
                        this.reset_scroll();
                        this.changed(cx);
                    })),
                )
            })
            .when(!portrait && stage.width > 440., |d| {
                d.child(
                    div()
                        .absolute()
                        .left_0()
                        .right_0()
                        .text_center()
                        .text_size(px(if wide { 24. } else { 21. }))
                        .font_weight(FontWeight::BOLD)
                        .child("Home"),
                )
            })
            .when(!self.browse_header(), |d| {
                d.child(self.browse_tools(wide || stage.width >= 346. && portrait, ink, cx))
            })
    }
    fn library_modes(&self, ink: u32, cx: &Context<Self>) -> gpui::Div {
        let mut modes = div()
            .flex()
            .w_full()
            .gap(px(3.))
            .p(px(4.))
            .rounded(px(23.))
            .relative()
            .when(!self.preferences.glass, |d| d.bg(rgba((ink << 8) | 17)))
            .when(self.preferences.glass, |d| {
                d.child(material::navigation(23., ink))
            });
        let labels = if self.shelf.has_library() {
            [(false, "Explore"), (true, "My Library")]
        } else {
            [(false, "Discover"), (true, "All titles")]
        };
        for (all, title) in labels {
            modes = modes.child(
                div()
                    .id(match (self.shelf, all) {
                        (Shelf::Music, true) => "music-library",
                        (Shelf::Music, false) => "music-explore",
                        (_, true) => "all-titles-mode",
                        (_, false) => "discover-mode",
                    })
                    .relative()
                    .flex()
                    .flex_1()
                    .items_center()
                    .justify_center()
                    .h(px(40.))
                    .rounded(px(19.))
                    .cursor_pointer()
                    .text_sm()
                    .font_weight(FontWeight::SEMIBOLD)
                    .when(self.all_titles == all && !self.preferences.glass, |d| {
                        d.bg(rgb(PERIWINKLE))
                            .text_color(rgb(NAVY))
                            .child(texture::layer(&self.selection, 19.))
                    })
                    .when(self.all_titles == all && self.preferences.glass, |d| {
                        d.child(material::rim(19., ink, true))
                    })
                    .when(self.all_titles != all, |d| {
                        d.hover(|d| d.bg(rgba(0xffffff16)))
                    })
                    .child(div().relative().child(title))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if this.shelf == Shelf::Music {
                            this.switch_music(all.then_some(this.music_lane), cx);
                            return;
                        }
                        this.all_titles = all;
                        this.selected = 0;
                        if !all || this.shelf.has_library() {
                            this.sort = Sort::Featured;
                            this.category.clear();
                            this.source.clear();
                        }
                        this.reset_scroll();
                        this.changed(cx);
                    })),
            );
        }
        div().flex().max_w(px(430.)).w_full().child(modes)
    }

    fn library(
        &self,
        stage: cinema::Stage,
        compact: bool,
        portrait: bool,
        top: bool,
        ink: u32,
        scroll_insets: Option<(gpui::Pixels, gpui::Pixels)>,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let mut more_editions = None;
        let wash = rgba((ink << 8) | 16);
        let mut list = div()
            .id(("shelf", self.shelf as usize))
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .overflow_y_scroll()
            .restrict_scroll_to_axis()
            .track_scroll(&self.scroll)
            .when_some(scroll_insets, |d, (start, end)| d.pt(start).pb(end))
            .gap_3()
            .when(!stage.full_screen, |d| d.px(px(stage.bleed.max(8.))));
        let mut header = div().flex().flex_col().flex_none().gap_3().pb_2();
        let title = self.browse_title();
        let home = self.shelf == Shelf::Home && self.parent.is_none();
        let stage = if home && !portrait {
            stage.home(compact, top, scroll_insets.map(|(a, b)| (a.into(), b.into())))
        } else {
            stage
        };
        // Keep the field and first category row above the software keyboard.
        let short_search = self.shelf == Shelf::Search && self.searching && stage.height < 540.;
        if (!top && !short_search)
            || self.parent.is_some()
            || matches!(self.shelf, Shelf::Settings | Shelf::Remote | Shelf::Sources | Shelf::More)
        {
            if home && !top {
                if !self.browse_header() || !portrait {
                    header = header.child(self.home_bar(stage, portrait, ink, cx));
                }
            } else {
                if self.shelf == Shelf::Sources && self.settings.public_from_settings {
                    header = header.child(
                        div().flex().child(
                            self.button("back-to-sources", "‹ Sources", ink)
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.return_to_sources();
                                    this.changed(cx);
                                })),
                        ),
                    );
                }
                let search = !top && !self.browse_header()
                    && !matches!(
                        self.shelf,
                        Shelf::Search
                            | Shelf::YouTube
                            | Shelf::Podcasts
                            | Shelf::Books
                            | Shelf::Audiobooks
                            | Shelf::More
                            | Shelf::Settings
                            | Shelf::Remote
                            | Shelf::Sources
                            | Shelf::Guide
                    );
                let mut title_row = div().flex().items_center().gap_2().min_h(px(44.));
                let mut show_row = !self.browse_header();
                if show_row {
                    title_row = title_row.child(div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_size(px(if compact { 27. } else { 34. }))
                        .line_height(px(if compact { 38. } else { 46. }))
                        .font_weight(FontWeight::BOLD)
                        .child(title.to_owned()));
                }
                #[cfg(target_family = "wasm")]
                if self.shelf == Shelf::More
                    && let Some(document) = web_sys::window().and_then(|w| w.document())
                    && document.fullscreen_enabled()
                {
                    let label = if document.fullscreen_element().is_some() {
                        "Exit full screen"
                    } else {
                        "Full screen"
                    };
                    show_row = true;
                    title_row = title_row.child(
                        self.button("toggle-fullscreen", label, ink)
                            .on_click(cx.listener(|_, _, window, _| window.toggle_fullscreen())),
                    );
                }
                let all_sections = self.shelf == Shelf::Settings && self.settings.overview() && portrait;
                show_row |= all_sections;
                if show_row {
                header = header.child(
                    title_row
                        .when(
                            all_sections,
                            |d| {
                                d.child(
                                    self.button("to-all-sections", "All sections", ink)
                                        .on_click(cx.listener(|ui, _, _, cx| {
                                            ui.browse(Shelf::More);
                                            ui.changed(cx);
                                        })),
                                )
                            },
                        )
                        .when(search, |d| {
                            d.child(self.button("search", "", ink).on_click(cx.listener(
                                |this, _, _, cx| {
                                    let scope = if this.shelf == Shelf::Sports {
                                        Some(Shelf::Sports)
                                    } else {
                                        this.world_shelf()
                                    };
                                    this.browse(Shelf::Search);
                                    if let Some(shelf) = scope {
                                        this.finder.scope = search::Scope::Media(shelf);
                                    }
                                    this.changed(cx);
                                },
                            )))
                        }),
                );
                }
            }
        }
        if matches!(self.shelf, Shelf::Settings | Shelf::Remote | Shelf::Sources) {
            header = header.children(self.page_progress(ink, cx));
        }
        if matches!(self.shelf, Shelf::Settings | Shelf::Remote) {
            if self.settings.overview() {
                header = div()
                    .flex()
                    .justify_center()
                    .flex_none()
                    .w_full()
                    .child(header.w_full().max_w(px(740.)));
            }
            return list.child(header).child(self.settings_view(stage, ink, cx));
        }
        if self.shelf == Shelf::More {
            return self.more(list, header, ink, cx);
        }
        if self.shelf == Shelf::Live
            && self.preferences.directory
            && self.query.is_empty()
            && !self.television
        {
            return div()
                .id("live-explore")
                .when_some(scroll_insets, |d, (start, _)| d.pt(start))
                .flex()
                .flex_col()
                .flex_1()
                .min_h_0()
                .min_w_0()
                .child(self.explore_tv(stage, scroll_insets.map(|(_, end)| end), ink, cx));
        }
        if self.shelf == Shelf::Guide {
            return div()
                .id("guide")
                .when(stage.guide_insets.is_none(), |d| {
                    d.when_some(scroll_insets, |d, (start, _)| d.pt(start))
                })
                .flex()
                .flex_col()
                .flex_1()
                .min_h_0()
                .min_w_0()
                .child(self.guide_view(stage, ink, cx));
        }
        if self.shelf == Shelf::Sources {
            return list
                .child(header)
                .when(!self.error.is_empty(), |d| d.child(self.error.clone()))
                .child(self.sources(ink, cx));
        }
        let filtered = self.draw_results();
        #[cfg(target_family = "wasm")]
        if self.shelf == Shelf::Music && self.parent.as_ref().is_some_and(|p| p.source == apple_music::SOURCE) {
            header = header.child(self.apple_music_controls(ink, cx));
        }
        if self.parent.is_none() && (self.shelf == Shelf::Music ||
            self.shelf == Shelf::Radio && self.music_section == MusicSection::Radio) {
            header = header.child(self.music_library_controls(stage, ink, cx));
        }
        if self.shelf == Shelf::Music && self.parent.is_none() {
            match self.music_page {
                music_library::Page::Transfer => return list.child(header),
                music_library::Page::Library | music_library::Page::Discover
                    if !self.searching && self.query.is_empty() => {
                    if !filtered.is_empty() {
                        header = header.child(div().pt_2().text_size(px(23.)).line_height(px(29.)).font_weight(FontWeight::BOLD)
                            .child(if self.music_section == MusicSection::New { "New in Your Library" } else { "Recently Added" }));
                    }
                }
                _ if self.music_section == MusicSection::Home && !self.television => {}
                _ => header = header.child(self.search_field(ink,cx)),
            }
        }
        if filtered.is_empty()
            && self.needs_library()
            && !self.my_library()
            && (!self.shelf.has_library() || self.shelf == Shelf::Collections)
        {
            return list.child(header).child(self.library_start(stage, ink, cx));
        }
        if !(self.shelf == Shelf::Music && self.parent.is_none() &&
            !(self.television && !self.my_library()) &&
            (self.music_page != music_library::Page::Collection || self.music_section != MusicSection::Library))
            && let Some(controls) = self.shuffle_bar(&filtered, ink, cx) {
            header = header.child(controls);
        }
        if self.shelf == Shelf::Books
            && self.parent.is_none()
            && !self
                .items
                .iter()
                .any(|t| t.shelf == Shelf::Books && t.action == Action::Read)
        {
            let hint = if self.preferences.country != "US" {
                "To read U.S. public domain editions, confirm your region in Sources."
            } else {
                "For more readable editions, enable Project Gutenberg in Sources."
            };
            header = header.child(
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .child(div().flex_1().text_sm().child(hint))
                    .child(
                        self.button("reader-sources", "Sources", ink)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.browse(Shelf::Sources);
                                this.changed(cx);
                            })),
                    ),
            );
        }
        if self.shelf == Shelf::Search && !self.requests.status.is_empty() {
            header = header.child(div().text_sm().child(self.requests.status.clone()));
        }
        if self.shelf == Shelf::Podcasts && !self.my_library() && !self.podcasts.status.is_empty() {
            header = header.child(div().text_sm().child(self.podcasts.status.clone()));
        }
        #[cfg(all(target_family = "wasm", feature = "static-site"))]
        if self.shelf == Shelf::Podcasts && self.parent.is_none() && self.preferences.source_enabled("podcasts")
            && !self.my_library() && !self.query.trim().is_empty()
        {
            let mut directories = div().flex().flex_wrap().gap_2();
            for (id, name, root, param) in [
                ("pod-index", "Podcast Index ↗", "https://podcastindex.org/search", "q"),
                ("pod-apple", "Apple Podcasts ↗", "https://podcasts.apple.com/us/search", "term"),
            ] {
                let mut link = url::Url::parse(root).unwrap();
                link.query_pairs_mut().append_pair(param, self.query.trim());
                directories = directories.child(self.button(id, name, ink)
                    .on_click(cx.listener(move |_, _, _, cx| cx.open_url(link.as_str()))));
            }
            header = header.child(directories);
        }
        if self.shelf == Shelf::YouTube && !self.youtube.status.is_empty() {
            header = header.child(div().text_sm().child(self.youtube.status.clone()));
        }
        if self.shelf == Shelf::Podcasts
            || (matches!(
                self.shelf,
                Shelf::Search | Shelf::YouTube | Shelf::Books | Shelf::Audiobooks | Shelf::Radio
            ) && self.parent.is_none())
        {
            let field = self.search_field(ink, cx);
            header = if short_search && search_input::touch_first() {
                header.child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(div().flex_1().min_w_0().child(field))
                        .child(
                            self.button("end-editing", "Done", ink)
                                .on_click(cx.listener(|ui, _, _, cx| {
                                    ui.searching = false;
                                    ui.marked = None;
                                    ui.changed(cx);
                                })),
                        ),
                )
            } else {
                header.child(field)
            };
            if self.parent.is_none()
                && (self.public_search_shelf().is_some() || self.shelf == Shelf::Search)
            {
                header = header.child(self.finder_bar(ink, cx));
            }
        }
        if self
            .parent
            .as_ref()
            .is_some_and(|t| t.source == editions::ARCHIVE)
            && !self.public_search.status.is_empty()
        {
            header = header.child(div().text_sm().child(self.public_search.status.clone()));
        }
        if self.shelf == Shelf::Live && self.guide.directory.more() {
            header = header.child(
                self.button("more-live", "More public channels", ink)
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.guide.directory.load(&this.preferences);
                        this.changed(cx)
                    })),
            );
        }
        if !self.plex.error.is_empty() {
            header = header.child(div().text_sm().child(format!("Plex · {}", self.plex.error)));
        }
        if !self.on_device.error.is_empty() {
            header = header.child(self.on_device.error.clone());
        }
        if !self.library.error.is_empty() {
            header = header.child(
                div()
                    .flex()
                    .items_center()
                    .flex_wrap()
                    .gap_2()
                    .child(self.library.error.clone())
                    .child(
                        self.button("retry-library", "Retry", ink)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.library.refresh();
                                this.on_device.refresh();
                                this.changed(cx)
                            })),
                    ),
            );
        }
        let more_library = (self.has_library_page() && !self.television).then(|| {
            self.button("next-library", "Load more from your library", ink)
                .on_click(cx.listener(|this, _, _, cx| this.next_library_page(cx)))
        });
        if !self.attached.error.is_empty() {
            header = header.child(
                self.button(
                    "attached-retry",
                    format!("{}  Retry", self.attached.error),
                    ink,
                )
                .on_click(cx.listener(|this, _, _, cx| {
                    this.attached.retry_action();
                    this.changed(cx);
                })),
            );
        }
        if !self.attached.connected
            && self.library.session.is_none()
            && self.plex.server.is_none()
            && self.shelf == Shelf::Sports
        {
            header = header.child(
                div()
                    .flex()
                    .child(self.button("add-library", "bluefin Connect", ink).on_click(
                        cx.listener(|this, _, _, cx| {
                            this.open_instance();
                            this.changed(cx)
                        }),
                    )),
            );
        }
        if !home
            && self.parent.is_none()
            && !matches!(self.shelf, Shelf::Search | Shelf::Radio | Shelf::Music)
            && !(self.television && self.feature(&filtered).is_some())
        {
            header = header.child(self.library_modes(ink, cx));
        }
        if self.shelf == Shelf::Podcasts && self.parent.is_some() {
            header = header.child(self.podcast_controls(ink, cx));
        } else if self.parent.is_some() {
            let mut actions = div().flex().items_center().gap_2().child(
                self.button("back-books", "‹ Back", ink)
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.up_folder();
                        this.changed(cx);
                    })),
            );
            if self.shelf != Shelf::Music && let Some(i) = progress::continuation(&filtered)
                && let Some(next) = filtered
                    .get(i)
                    .filter(|t| t.action == Action::Play)
                    .copied()
                    .cloned()
            {
                let label = if progress::fraction(&next).is_some() {
                    "Resume"
                } else if next.shelf == Shelf::Series {
                    "Next episode"
                } else {
                    "Next chapter"
                };
                actions = actions.child(self.button("continue-child", label, ink).on_click(
                    cx.listener(move |this, _, _, cx| {
                        this.activate(next.clone(), cx);
                        this.changed(cx);
                    }),
                ));
            }
            header = header.child(actions).child(
                div().text_sm().child(
                    self.parent
                        .as_ref()
                        .map(|t| t.subtitle.clone())
                        .unwrap_or_default(),
                ),
            );
        } else if self.shelf != Shelf::Music && (self.all_titles || !self.category.is_empty() || !self.source.is_empty()) {
            let (categories, source_label) = self.draw_filters();
            if categories.len() > 1 && (self.shelf != Shelf::Home || self.all_titles) {
                let mut chips = div().flex().flex_wrap().gap_2();
                for (i, label) in std::iter::once("All")
                    .chain(categories.iter().map(String::as_str))
                    .enumerate()
                {
                    let category = if i == 0 { String::new() } else { label.into() };
                    let active = category == self.category;
                    chips = chips.child(
                        div()
                            .id(("category", i))
                            .cursor_pointer()
                            .rounded_full()
                            .px_3()
                            .py_2()
                            .text_sm()
                            .relative()
                            .when(self.preferences.glass, |d| {
                                d.child(material::rim(1000., ink, active))
                            })
                            .when(!self.preferences.glass, |d| {
                                d.bg(if active {
                                    rgba((PERIWINKLE << 8) | 210)
                                } else {
                                    wash
                                })
                                .when(active, |d| d.text_color(rgb(NAVY)))
                            })
                            .child(label.to_owned())
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.category = category.clone();
                                this.selected = 0;
                                this.reset_scroll();
                                this.changed(cx);
                            })),
                    );
                }
                header = header.child(chips);
            }
            header = header.child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap_2()
                    .child(div().flex_1().text_sm().child(format!(
                        "{} {}",
                        filtered.len(),
                        if filtered.len() == 1 {
                            "title"
                        } else {
                            "titles"
                        }
                    )))
                    .when(
                        !matches!(self.shelf, Shelf::YouTube | Shelf::Podcasts),
                        |bar| {
                            bar.child(self.button("filter-source", source_label, ink).on_click(
                                cx.listener(|this, _, _, cx| {
                                    let mut sources = vec![String::new()];
                                    for item in this.filter_choices().filter(|t| {
                                        t.parent.is_none()
                                            && (this.shelf == Shelf::Home
                                                || this.shelf == Shelf::Search
                                                || t.shelf == this.shelf)
                                    }) {
                                        if !sources.contains(&item.source) {
                                            sources.push(item.source.clone());
                                        }
                                    }
                                    let index =
                                        sources.iter().position(|s| *s == this.source).unwrap_or(0);
                                    this.source = sources[(index + 1) % sources.len()].clone();
                                    this.selected = 0;
                                    this.reset_scroll();
                                    this.changed(cx);
                                }),
                            ))
                        },
                    )
                    .child(
                        self.button("sort", self.sort.label(), ink)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.all_titles = true;
                                this.sort = this.sort.next();
                                this.selected = 0;
                                this.reset_scroll();
                                this.changed(cx);
                            })),
                    ),
            );
        }
        if !self.attached.starting() {
            header = header.children(self.page_progress(ink, cx));
        }
        if !self.error.is_empty() {
            header = header.child(div().rounded_xl().p_3().bg(wash).child(self.error.clone()));
        }
        if self.shelf == Shelf::Live {
            header = header.child(self.button("back-guide", "‹ Live TV guide", ink).on_click(
                cx.listener(|this, _, _, cx| {
                    this.browse(Shelf::Guide);
                    this.changed(cx);
                }),
            ));
        }
        if let Some(i) = editions::index(self.shelf)
            && !self.my_library()
            && self.parent.is_none()
            && self.preferences.source_enabled("internet-archive")
        {
            let page = &self.editions[i];
            if page.loading() {
                header = header.child(div().text_sm().child("Finding titles…"));
            } else if page.next.is_some() || !page.error.is_empty() {
                let mut controls = div().flex().items_center().flex_wrap().gap_2();
                if !page.error.is_empty() {
                    controls = controls.child(div().text_sm().child(page.error.clone()));
                }
                more_editions = Some(
                    controls.child(
                        self.button(
                            "more-editions",
                            if page.error.is_empty() {
                                "Load more"
                            } else {
                                "Retry"
                            },
                            ink,
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.editions[i].fetch(&this.preferences, this.shelf);
                            this.changed(cx);
                        })),
                    ),
                );
            }
        }
        if self.shelf == Shelf::Music && self.parent.is_none() && !self.television {
            if self.music_section == MusicSection::Search && !self.searching && self.query.is_empty() && !self.apple_music.catalog {
                return list.child(header).child(self.music_categories(stage,cx));
            }
            if self.music_section == MusicSection::Home && !filtered.is_empty() {
                return list.child(header).child(self.music_features(&filtered,stage,ink,cx));
            }
        }
        if self.shelf == Shelf::Music && (self.my_library() || self.parent.is_some()) && !filtered.is_empty() {
            return list.child(header).children(self.music_rows(&filtered, stage, ink, cx)).children(more_library);
        }
        let discovery = (!self.all_titles
            && self.shelf != Shelf::Search
            && (self.parent.is_none() || self.in_franchise()))
            || (self.shelf == Shelf::Music && self.parent.is_none() && self.music_lane.collection());
        let viewport = self.rails.viewport(&self.scroll, stage.width, stage.height);
        // The header is a direct scroll child. Its measured height includes
        // the hero, shortcuts and any messages. A data or viewport change
        // invalidates the measurement before the placeholder can be used.
        let skipped_header = viewport
            .filter(|_| {
                (self.home_root() || (self.all_titles && !self.searching))
                    && !self.television
                    && !cfg!(target_os = "tvos")
            })
            .and_then(|page| {
                self.scroll
                    .bounds_for_item(0)
                    .filter(|bounds| page.outside_content(*bounds, false))
            });
        if let Some(bounds) = skipped_header {
            header = div().flex_none().h(bounds.size.height);
        } else {
            if let Some(first) = self.feature(&filtered) {
                header = header.child(self.feature_card(first, stage, false, filtered.len() > 1, cx));
            }
            if self.home_root() {
                header = header.child(self.home_shortcuts(
                    ink,
                    viewport.is_some() && !cfg!(target_os = "tvos"),
                    cx,
                ));
            }
        }
        if self.shelf == Shelf::Radio && self.world_shelf().is_some() {
            header = header.child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_sm()
                            .child("Live simulcasts · Radio Browser"),
                    )
                    .child(
                        self.button("radio-search", "Search stations", ink)
                            .on_click(cx.listener(|ui, _, _, cx| ui.search_radio(cx))),
                    ),
            );
        }
        if self.category_grid() {
            return self.search_shortcuts(list.child(header), stage.width, ink, cx);
        }
        if filtered.is_empty() && self.my_library() {
            if self.library.busy() || self.on_device.busy() || self.attached.loading_page() {
                return list.child(header);
            }
            if self.shelf == Shelf::Music {
                let no_source = !self.attached.connected && self.library.session.is_none()
                    && self.on_device.session.is_none() && self.plex.server.is_none();
                let message = if !self.query.trim().is_empty() {
                    "No matches. Try another search."
                } else if no_source && self.music_page == music_library::Page::Library {
                    "Connect a library to see your music here."
                } else {
                    self.music_lane.empty_message()
                };
                return list.child(header)
                    .child(div().py_2().text_color(rgba((ink << 8) | 190)).child(message))
                    .when(no_source, |d| d.child(
                        self.button("library-sources", "Manage sources", ink)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.transfer_music(cx);
                            })),
                    ));
            }
            let message =
                if !self.source.is_empty() || !self.category.is_empty() || !self.query.is_empty() {
                    "No matches in your library. Try another filter."

                } else if self.shelf == Shelf::Podcasts {
                    "Follow a show in Explore to see it here."
                } else {
                    "Your library is empty. Connect a source to see your titles here."
                };
            header = header
                .child(div().rounded_xl().p_4().bg(wash).child(message))
                .child(
                    self.button("library-sources", "Manage sources", ink)
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.browse(Shelf::Sources);
                            this.changed(cx);
                        })),
                );
        } else if filtered.is_empty() && self.shelf == Shelf::Search && self.parent.is_none() {
            let hint = if self.query.trim().is_empty() {
                self.finder.scope.hint()
            } else if self.open_catalog_label().is_some() || self.public_search_label().is_some() {
                "No local matches. Search online for more results."
            } else if self.requests.busy() || self.library.busy() || self.on_device.busy() {
                "Searching…"
            } else {
                "No matches here. Try a different search or category."
            };
            header = header.child(div().p_3().child(hint));
        } else if filtered.is_empty()
            && self.world_shelf().is_none()
            && !matches!(self.shelf, Shelf::Podcasts | Shelf::YouTube)
            && !editions::index(self.shelf)
                .is_some_and(|i| self.editions[i].loading() || !self.editions[i].error.is_empty())
        {
            let message = if self.shelf == Shelf::Search && !self.query.is_empty() {
                "No matching titles. Try another title, creator or source."
            } else if editions::index(self.shelf)
                .is_some_and(|i| !self.editions[i].topic.is_empty())
            {
                "No matching titles. Try a different subject or load more."
            } else if matches!(self.shelf, Shelf::Books | Shelf::Audiobooks)
                && self.preferences.country != "US"
            {
                "Choose your content country in Sources to browse available books and complete audiobooks."
            } else if !self.category.is_empty() || !self.source.is_empty() {
                "No titles match these filters."
            } else {
                "No titles from enabled sources. Choose the public libraries you want to browse in Sources."
            };
            header = header
                .child(div().rounded_xl().p_4().bg(wash).child(message))
                .child(
                    self.button("empty-sources", "Manage sources", ink)
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.browse(Shelf::Sources);
                            this.changed(cx);
                        })),
                );
        }
        list = list.child(header);
        if discovery && (!filtered.is_empty() || self.world_shelf().is_some()) {
            return list
                .child(
                    div()
                        .flex_none()
                        .w_full()
                        .when(stage.full_screen, |d| d.px_10())
                        .child(self.discovery(
                            &filtered,
                            compact,
                            portrait,
                            ink,
                            stage.width,
                            viewport,
                            cx,
                        )),
                )
                .children(more_library)
                .children(more_editions);
        }
        // Keep the header and pagination controls as ordinary scroll children.
        // Measure complete blocks on a new layout, then lay out only the
        // viewport and its artwork buffer, even after a long jump.
        let window = self.rails.title_window(&self.scroll, viewport, filtered.len());
        list = list.children(window.before);
        let section = |item: &Tile| {
            if item.category == "People" {
                "People"
            } else if item.shelf == Shelf::Live {
                "Channels"
            } else {
                item.shelf.title()
            }
        };
        for index in window.range {
            let item = filtered[index];
            let selected = !cfg!(target_os = "tvos")
                && index == self.selected
                && !self.in_menu
                && !self.searching
                && self.shuffle.focus.is_none()
                && !self.podcasts.controls_focused()
                && self.finder.cursor.is_none();
            let measured = self.rails.measured_title(index);
            // A known height and width let flex layout skip intrinsic probes
            // through the wrapped captions on every ancestor's sizing pass.
            let mut block = div()
                .id(("block", index))
                .flex()
                .flex_col()
                .flex_none()
                .gap_2()
                .when_some(measured, |d, b| d.w(b.size.width).h(b.size.height).min_h_0());
            let heading = (self.shelf == Shelf::Home || self.shelf == Shelf::Search)
                && self.sort == Sort::Featured
                && (index == 0 || section(filtered[index - 1]) != section(item));
            if heading {
                block = block.child(
                    div()
                        .pt_3()
                        .text_xl()
                        .font_weight(FontWeight::BOLD)
                        .child(section(item)),
                );
            }
            let label = if item.source == requests::SOURCE
                || item.source == public_search::apple::BOOKS
            {
                "Details"
            } else if matches!(cinema::primary(item), Action::Play | Action::Read)
                && material::progress(item).is_some()
            {
                "Resume"
            } else if item.action == Action::Open {
                "Open"
            } else {
                cinema::primary(item).label()
            };
            // Keep the full artwork lookahead, including the public preview
            // sentinel. Remotes can focus neighboring controls offscreen.
            let artwork_only = !heading
                && !selected
                && !self.television
                && !cfg!(target_os = "tvos")
                && viewport.zip(measured).is_some_and(|(page, bounds)| {
                    page.outside_content(bounds, false)
                });
            // Only attach a measurement listener in the visible window, never
            // to the full list during the first layout.
            let (row, parts) = if measured.is_some() && !artwork_only {
                self.rails.title_row(index, label)
            } else {
                (div(), None)
            };
            let mut row = row
                .id(("title", index))
                .cursor_pointer()
                .flex()
                .items_center()
                .gap_3()
                .rounded(px(23.))
                .p_3()
                .when_some(measured.filter(|_| !heading), |d, b| {
                    d.w(b.size.width).h(b.size.height).flex_none()
                })
                .bg(wash)
                .when(selected, |d| d.bg(rgb(PERIWINKLE)).text_color(rgb(NAVY)))
                .when(!selected, |d| d.hover(|d| d.bg(rgba((ink << 8) | 28))));
            let episode = item.shelf == Shelf::Podcasts
                && item.parent.is_some()
                && item.action == Action::Play;
            if episode {
                row = row.min_h(px(92.));
            } else if let Some(art) = self.artwork(item) {
                let width = if portrait { 58. } else { 84. };
                let height = if item.source == requests::SOURCE {
                    86.
                } else {
                    54.
                };
                row = row.child(
                    div()
                        .relative()
                        .flex_none()
                        .w(px(width))
                        .h(px(height))
                        .child(cinema::fitted(art, width, height, 6.)),
                );
            } else {
                row = row.child(
                    div()
                        .flex()
                        .items_center()
                        .justify_center()
                        .w(px(if portrait { 58. } else { 84. }))
                        .h(px(if item.source == requests::SOURCE {
                            86.
                        } else {
                            54.
                        }))
                        .relative()
                        .when_some(self.previews.visible(item, cx), |d, layer| d.child(layer))
                        .flex_none()
                        .rounded_lg()
                        .bg(rgba((ink << 8) | 12))
                        .child(
                            nav_icon(item.shelf)
                                .size(px(23.))
                                .text_color(rgb(if selected { NAVY } else { ink })),
                        ),
                );
            }
            if artwork_only {
                list = list.child(block.child(row));
                continue;
            }
            // The show already has its artwork above the list. Reserve a single
            // fixed Play target, then wrap to the remaining measured width.
            let row_title = if episode {
                cinema::synopsis_copy(
                    &item.title,
                    (stage.width - 24. - 12. - 60.).max(32.),
                    16.,
                    2,
                    cx,
                )
            } else {
                item.title.clone()
            };
            let tile = surface::Target::from(item);
            let action_tile = tile.clone();
            row = row
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_1()
                        .min_w_0()
                        .gap_1()
                        .when_some(parts, |d, p| {
                            d.w(p.caption.width).h(p.caption.height).flex_none()
                        })
                        .child(
                            div()
                                .line_clamp(2)
                                .text_ellipsis()
                                .when(episode, |d| d.text_size(px(16.)))
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(row_title),
                        )
                        .when(
                            !item.subtitle.is_empty() || item.shelf == Shelf::Live,
                            |d| {
                                d.child(div().text_sm().line_clamp(2).child(
                                    if item.shelf == Shelf::Live {
                                        item.category.clone()
                                    } else {
                                        item.subtitle.clone()
                                    },
                                ))
                            },
                        )
                        .when(
                            (!portrait || item.action == Action::Open)
                                && item.source_title != item.subtitle,
                            |d| d.child(div().text_xs().child(item.source_title.clone())),
                        ),
                )
                .child(
                    self.button("activate", label, ink)
                        .px_3()
                        .when_some(parts, |d, p| d.w(p.action.width).h(p.action.height))
                        .when(episode, |d| {
                            d.w(px(if material::progress(item).is_some() {
                                88.
                            } else {
                                60.
                            }))
                            .rounded_full()
                            .bg(rgb(if selected { NAVY } else { material::LILAC }))
                            .text_color(rgb(if selected {
                                material::PAPER
                            } else {
                                NAVY
                            }))
                        })
                        .flex_none()
                        .on_click(cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            this.selected = index;
                            this.select_target(&action_tile, false, cx);
                            this.changed(cx);
                        })),
                )
                .on_click(cx.listener(move |this, _, w, cx| {
                    w.focus(&this.focus, cx);
                    this.searching = false;
                    this.selected = index;
                    this.select_target(&tile, true, cx);
                    this.changed(cx);
                }));
            list = list.child(block.child(row));
        }
        list.children(window.after).children(more_library).children(more_editions).child(
            div()
                .py_3()
                .text_xs()
                .child("Publisher credits and source permissions accompany every title."),
        )
    }
    fn request_guide(&mut self) {
        self.guide.programs.clear();
        self.guide.error.clear();
        self.guide.loaded = true;
        // The web station list has no right to use the directory’s EPG.
        if cfg!(all(target_family = "wasm", feature = "static-site")) { return; }
        match host::guide() {
            Ok(p) => self.guide.pending = Some(p),
            Err(e) => self.guide.error = e,
        }
    }
    fn live_channels(&self) -> impl Iterator<Item = &Tile> {
        self.on_device
            .rows
            .iter()
            .chain(&self.library.rows)
            .chain(&self.attached.rows)
            .chain(&self.items)
            .chain(&self.guide.directory.rows)
            .filter(|t| {
                t.shelf == Shelf::Live && matches!(t.category.as_str(), "Television" | "TvChannel")
            })
    }
    fn close_detail(&mut self) {
        self.detail = None;
        self.detail_choice = 0;
        self.detail_scroll = ScrollHandle::new();
    }
    fn direct_playback(&self) -> bool {
        if !self
            .playing
            .as_ref()
            .is_some_and(|t| t.screen_media() || t.shelf == Shelf::Radio)
        {
            return false;
        }
        #[cfg(target_family = "wasm")]
        {
            // Library playback registers the element before its first render.
            self.video_element().as_ref().is_some_and(host::direct)
        }
        #[cfg(not(target_family = "wasm"))]
        {
            !self.preferences.rooms.use_rooms(|| {
                static READY: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
                *READY.get_or_init(|| {
                    std::thread::available_parallelism().map_or(true, |n| n.get() > 2)
                })
            })
        }
    }

    fn playback_surface(&mut self, w: &mut Window, moving: bool, cx: &mut Context<Self>) -> gpui::Div {
        if !self.direct_playback() {
            self.room.refresh_light(cx);
            #[cfg(not(any(target_family = "wasm", target_os = "tvos")))]
            if self.room.advance_power(motion::now()) {
                w.request_animation_frame();
            }
        }
        #[cfg(target_family = "wasm")]
        if let Some(gallery) = &self.room.gallery {
            if gallery.open(self.room.lamp(), self.room.leds, self.room.auto_white) {
                if gallery.ready() {
                    return div().size_full();
                }
            } else {
                self.room.gallery = None;
            }
        }
        if let Some(page) = self.podcast_playback(w, cx) {
            return page;
        }
        if let Some(sing) = self.sing_playback(w, moving, cx) {
            return sing;
        }
        let player = self.player.as_ref().unwrap();
        let (paused, finished, message) = player.state();
        if let Some(next) = player.frame() {
            if let Some(old) = self.frame.replace(image_for(next)) {
                let _ = w.drop_image(old);
            }
        }
        #[cfg(target_family = "wasm")]
        if let instance::Player::Public(p) = player {
            p.observe_video(cx);
        } else {
            if self.library_video.is_none()
                && let Some(tile) = self
                    .playing
                    .as_ref()
                    .filter(|t| t.screen_media() || t.shelf == Shelf::Radio)
            {
                self.library_video = host::LibraryVideo::attach(tile, cx);
            }
            if !finished && !paused {
                self.music.refresh(cx);
            }
        }
        #[cfg(not(target_family = "wasm"))]
        if !finished && !paused {
            w.request_animation_frame();
        }
        if self.direct_playback() {
            return self.video_stage(
                self.playing.as_ref().unwrap(),
                paused,
                finished,
                message,
                cx,
            );
        }
        #[cfg(target_family = "wasm")]
        if !moving && !self.television && self.playing.as_ref().is_some_and(Tile::screen_media) {
            self.open_video_room(cx);
        }
        let tile = self.playing.as_ref().unwrap();
        if tile.shelf == Shelf::Radio {
            let fallback = self.receiver(w, cx);
            #[cfg(target_family = "wasm")]
            if !moving && !finished {
                self.open_radio_room(cx);
            }
            return fallback;
        }
        let mut view = if tile.screen_media() && !self.television {
            let aspect = self.picture_aspect();
            self.room.select_media(tile, aspect);
            #[cfg(target_family = "wasm")]
            if !finished
                && self.tv_only(w)
                && let Some(video) = self.video_element()
            {
                // One decoder, then one complete room. Never flash the 2D
                // cabinet, a guessed aspect or the last seat during entry.
                if video.has_attribute("data-plain-player") {
                    self.room.load_seat(w, cx);
                }
                return self.fixed(video, w, cx);
            }
            self.room.choose_tv_room();
            if self.room.heritage() {
                self.cabinets.load(cabinets::Cabinet::Heritage, cx);
                #[cfg(target_family = "wasm")]
                if self
                    .video_element()
                    .as_ref()
                    .is_some_and(turntable::Model::permitted)
                {
                    self.room.studio.load(cx);
                }
            }
            self.video_room(
                tile,
                paused,
                finished && (tile.shelf == Shelf::Live || !message.is_empty()),
                aspect,
                moving,
                w,
                cx,
            )
        } else {
            self.video_stage(tile, paused, finished, message, cx)
        };
        #[cfg(target_family = "wasm")]
        if self.tv_only(w) {
            return view;
        }
        if let Some(parent) = tile.parent.as_ref() {
            let siblings: Vec<_> = self
                .items
                .iter()
                .filter(|t| t.source == tile.source && t.parent.as_ref() == Some(parent))
                .collect();
            if let Some(index) = siblings.iter().position(|t| t.id == tile.id) {
                let mut chapters = div().flex().flex_wrap().items_center().gap_3().text_color(rgb(material::PLAYER_INK));
                if index > 0 {
                    let previous = siblings[index - 1].clone();
                    chapters = chapters.child(
                        material::player_pill(
                            "previous-chapter",
                            if tile.shelf == Shelf::Series {
                                "‹ Previous episode"
                            } else {
                                "‹ Previous chapter"
                            },
                        )
                        .on_click(cx.listener(move |this, _, w, cx| {
                            this.stop(w);
                            this.activate(previous.clone(), cx);
                            this.changed(cx);
                        })),
                    );
                }
                chapters = chapters.child(div().text_sm().child(format!(
                    "{} {} of {}",
                    if tile.shelf == Shelf::Series {
                        "Episode"
                    } else {
                        "Chapter"
                    },
                    index + 1,
                    siblings.len()
                )));
                if index + 1 < siblings.len() {
                    let next = siblings[index + 1].clone();
                    chapters = chapters.child(
                        material::player_pill(
                            "next-chapter",
                            if tile.shelf == Shelf::Series {
                                "Next episode ›"
                            } else {
                                "Next chapter ›"
                            },
                        )
                        .on_click(cx.listener(move |this, _, w, cx| {
                            this.stop(w);
                            this.activate(next.clone(), cx);
                            this.changed(cx);
                        })),
                    );
                }
                view = view.child(self.video_control_surface(chapters, cx));
            }
        }
        view
    }
}
impl Render for Bluefin {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        #[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
        if let Some(remote) = self.remote_surface(w, cx) {
            return remote;
        }
        if !self.games.active() { self.games.sync_image(w); }
        #[cfg(target_family = "wasm")]
        if std::mem::take(&mut self.dismiss_video) {
            self.stop(w);
            self.data_pending = true;
        }
        #[cfg(all(target_family = "wasm", feature = "static-site"))]
        self.browser_navigation(w, cx);
        #[cfg(target_family="wasm")]
        if let Some(page)=self.tv_page(w,cx){return page;}
        #[cfg(not(test))]
        // The web app starts after an explicit profile choice. Hydrate Home
        // from enabled Explore sources without waiting for a tap or scroll.
        if self.home_root()
            && self.detail.is_none()
            && self.player.is_none()
            && !self.home.online.browsing()
            && self.home.online.available(&self.preferences)
        {
            #[cfg(all(target_family = "wasm", feature = "static-site"))]
            let defer = self.defer_discovery(cx);
            #[cfg(not(all(target_family = "wasm", feature = "static-site")))]
            let defer = false;
            if !defer {
                self.more_home_picks(cx);
            }
        }
        self.synchronize(cx);
        #[cfg(target_family = "wasm")]
        self.check_music_owner();
        #[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
        if let Some(panel) = self.music_assistant_surface(w, cx) {
            return panel;
        }
        self.pairing_tick(w, cx);
        self.track_loading(cx);
        #[cfg(all(target_family = "wasm", feature = "static-site"))]
        self.hand_off_home();
        self.music_tick(w, cx);
        #[cfg(all(target_family = "wasm", feature = "static-site"))]
        host::release_home(
            self.shelf == Shelf::Home && self.player.is_none() && self.playing.is_none()
                && self.detail.is_none() && self.parent.is_none() && self.reader.is_none()
                && !self.editing_menu && !self.searching && !self.all_titles
                && !self.games.active() && !self.music_import.busy() && !self.is_recording(),
        );
        #[cfg(target_family = "wasm")]
        {
            if self.player.is_some() || self.reader.is_some() || self.games.active() {
                attached::native_dock(-1.);
            }
            let editing = self.searching
                && self.reader.is_none()
                && self.player.is_none()
                && self.detail.is_none();
            if std::mem::replace(&mut self.keyboard_was_active, editing) && !editing {
                w.dismiss_virtual_keyboard();
            }
        }
        #[cfg(not(target_os = "tvos"))]
        if self.player.is_some() && !self.presented && !self.television && !motion::reduced(cx) {
            self.slide.open(motion::now());
        }
        self.presented = self.player.is_some();
        #[cfg(not(target_os = "tvos"))]
        if let Some(layer) = self.moving_player(w, cx) {
            return layer;
        }
        let scene = self.scene(w, cx, Layer::Resting);
        #[cfg(target_os = "tvos")]
        let scene = {
            television::rendered(self);
            scene.child(self.focus_overlay(w))
        };
        scene
    }
}

#[derive(PartialEq)]
enum Layer {
    Resting,
    Backdrop,
    Card,
}

impl Bluefin {
    fn page_bleeds(&self, nav: &Layout) -> bool {
        !nav.side
            && !nav.top
            && self.detail.as_ref().map_or_else(
                || matches!(self.shelf, Shelf::Home | Shelf::Movies | Shelf::Series),
                |t| t.source == requests::SOURCE || cinema::is_video(t),
            )
    }

    fn scene(&mut self, w: &mut Window, cx: &mut Context<Self>, layer: Layer) -> gpui::Div {
        let behind = layer == Layer::Backdrop;
        if self.shelf == Shelf::Games && !behind && self.player.is_none() && self.reader.is_none() {
            self.game_frame(w, cx);
            if self.games.active() {
                return self.game_screen(w, cx);
            }
        }
        let playing = self.player.is_some() && !behind;
        #[cfg(target_family="wasm")]
        let playing = playing && !self.browsing_tv();
        let dark = matches!(
            self.appearance.unwrap_or_else(|| w.appearance()),
            WindowAppearance::Dark | WindowAppearance::VibrantDark
        );
        let (canvas, ink) = if dark {
            (NAVY, material::PAPER)
        } else {
            (material::PAPER, NAVY)
        };
        let area = visible_area(w);
        let size = area.size;
        let viewport = w.viewport_size();
        #[cfg(target_family="wasm")]
        let viewport = space::panel_size().unwrap_or(viewport);
        let bottom = viewport.height - area.bottom();
        let mut nav = Layout::new(
            &self.order,
            size.width.into(),
            size.height.into(),
            self.television,
        );
        self.strip.apply(&mut nav, &self.order);
        let music_chrome = self.music_navigation_active();
        if music_chrome {
            nav.side = false;
            nav.top = false;
            nav.compact = size.width < px(790.) || size.height < px(540.);
        }
        #[cfg(target_os = "tvos")]
        self.sidebar.apply(&mut nav);
        let expanded_guide =
            self.shelf == Shelf::Guide && self.guide.expanded && !playing && self.detail.is_none();
        if expanded_guide {
            nav.side = false;
            nav.top = false;
            nav.compact = true;
        }
        let side = nav.side;
        let compact = nav.compact;
        let padding = px(if compact {
            10.
        } else if nav.top {
            32.
        } else {
            22.
        });
        let floating_guide = self.shelf == Shelf::Guide
            && !side
            && !nav.top
            && !self.television
            && (expanded_guide
                || size.width < px(790.)
                || size.height < px(540.)
                || search_input::touch_first());
        let floating = !side
            && !nav.top
            && (self.shelf != Shelf::Guide || floating_guide || self.detail.is_some())
            && !playing
            && self.reader.is_none();
        #[cfg(target_family = "wasm")]
        let padding = if playing
            && !self.television
            && self.playing.as_ref().is_some_and(Tile::screen_media)
            && self.tv_only(w)
        {
            px(0.)
        } else {
            padding
        };
        let root = div()
            .when(!behind, |d| {
                d.track_focus(&self.focus)
                    .on_key_down(cx.listener(Self::key))
            })
            .size_full()
            .overflow_hidden()
            .flex()
            .when(playing && layer != Layer::Card, |d| d.bg(rgb(canvas)))
            .text_color(rgb(ink))
            .gap_3()
            .pl(padding + area.origin.x)
            .pr(padding + viewport.width - area.right())
            .when(!floating, |d| {
                d.pt(padding + area.origin.y).pb(padding + bottom)
            })
            .when(cfg!(target_family = "wasm"), |d| d.font_family("Inter"));
        #[cfg(not(target_os = "tvos"))]
        let root = if layer != Layer::Resting {
            root
        } else if self.dismissible() {
            root.relative().child(dismiss::listener(cx))
        } else {
            self.pull = Default::default();
            root
        };
        if playing {
            let playback = self.playback(w, layer == Layer::Card, cx);
            if self.direct_playback() {
                return root.relative().bg(rgb(0x020609)).child(playback);
            }
            #[cfg(target_family = "wasm")]
            if self.playing.as_ref().is_some_and(Tile::screen_media)
                && !self.television
                && self.tv_only(w)
            {
                return root.relative().bg(rgb(0x020609)).child(playback);
            }
            if !self.television
                && self
                    .playing
                    .as_ref()
                    .is_some_and(|t| t.shelf == Shelf::Radio || t.screen_media())
            {
                return root
                    .relative()
                    .bg(rgb(0x020609))
                    .child(self.room.wall(&mut self.cabinets, w, cx))
                    .child(playback);
            }
            #[cfg(not(target_os = "tvos"))]
            let root = root.when(self.is_recording(), |d| {
                d.when(layer != Layer::Card, |d| {
                    d.bg(linear_gradient(
                        165.,
                        linear_color_stop(rgb(0x273a53), 0.),
                        linear_color_stop(rgb(NAVY), 0.93),
                    ))
                })
                .text_color(rgb(material::PAPER))
            });
            return root
                .when(self.music.expanded(), |d| {
                    d.when(layer != Layer::Card, |d| {
                        d.relative().bg(rgb(NAVY)).child(self.music.album_background())
                    })
                        .pt(area.origin.y)
                        .pb(bottom)
                        .pl(area.origin.x)
                        .pr(w.viewport_size().width - area.right())
                })
                .child(playback);
        }
        let material = self.materials[dark as usize].get_or_init(|| texture::page_tile(dark));
        let root = root.relative().child(texture::page(material, canvas));
        let mut stage = cinema::Stage::new(size.width.into(), size.height.into(), &nav);
        stage.ink = ink;
        if self.reader.is_some() {
            return root.child(self.reader(w, ink, cx));
        }
        let full = nav.top
            && self.detail.as_ref().map_or_else(
                || self.feature(&self.draw_results()).is_some_and(cinema::is_video),
                |t| t.source != requests::SOURCE && cinema::is_video(t),
            );
        let mut stage = if full {
            stage.full_screen(size.width.into())
        } else {
            stage
        };
        // Keep controls aligned with the rails, but allow title art to
        // reach both safe-area edges in single-column layouts.
        let bleed = self.page_bleeds(&nav);
        let root = if bleed {
            stage.bleed = f32::from(padding) + 8.;
            root.pl(area.origin.x)
                .pr(w.viewport_size().width - area.right())
        } else {
            root
        };
        // Keep the same scroll viewport during playback, collapse and restore.
        // Only the end of the list needs clearance for the floating controls.
        let keyboard = floating
            && self.shelf == Shelf::Search
            && self.detail.is_none()
            && self.searching
            && size.height < px(540.)
            && search_input::touch_first();
        let tabs = !expanded_guide && !keyboard;
        let mini_bottom = bottom
            + padding
            + px(if tabs {
                player_layout::NAV_CLEARANCE
            } else {
                0.
            });
        let mini_inset = floating.then_some((if bleed { padding } else { px(0.) }, mini_bottom));
        #[cfg(target_family = "wasm")]
        let native_dock = px(if behind {
            0.
        } else {
            attached::native_dock(if self.music.docked() || self.browsing_tv() {
                -1.
            } else if tabs && !side && !nav.top {
                f32::from(padding) + player_layout::NAV_CLEARANCE
            } else {
                0.
            })
        });
        #[cfg(not(target_family = "wasm"))]
        let native_dock = px(0.);
        #[cfg(target_family = "wasm")]
        let official_audio = self.apple_music.has_playback;
        #[cfg(not(target_family = "wasm"))]
        let official_audio = false;
        let trailing = mini_bottom + native_dock
            + px(if self.music.docked() || official_audio || (behind && !self.television) {
                70.
            } else if tabs {
                4.
            } else {
                0.
            });
        let root = root.when(!floating, |d| d.pb(padding + bottom + native_dock));
        // The first 50pt are the Home controls with a 12pt gap. Put their
        // clearance in the scrolling content so the viewport reaches the top.
        let toolbar = (self.browse_header() || music_chrome) && !expanded_guide;
        let portrait = size.width < px(580.);
        let wide_home = self.shelf == Shelf::Home && self.parent.is_none() && !portrait;
        let top_inset = if floating { padding + area.origin.y } else { px(0.) };
        let start = top_inset + px(if toolbar && !wide_home { 62. } else { 0. });
        let scroll_insets = if floating {
            Some((start, trailing))
        } else if toolbar && !wide_home {
            Some((start, px(0.)))
        } else {
            None
        };
        if floating && floating_guide {
            stage.guide_insets = Some((start.into(), trailing.into()));
        }
        if expanded_guide {
            let guide = self.guide_view(stage, ink, cx).into_any_element();
            return root
                .flex_col()
                .gap_0()
                .child(self.with_mini_player(guide, mini_inset, w, cx));
        }
        let menu = if music_chrome {
            self.music_bottom_navigation(cx).into_any_element()
        } else {
            self.nav(&nav, if full { material::PAPER } else { ink }, w, cx).into_any_element()
        };
        let page = if self
            .detail
            .as_ref()
            .is_some_and(|t| t.source == requests::SOURCE)
        {
            self.request_page(stage.width, stage.bleed, scroll_insets, ink, cx)
                .into_any_element()
        } else if self.detail.is_some() {
            self.title_page(stage, scroll_insets, ink, cx)
                .into_any_element()
        } else if self.shelf == Shelf::Games {
            self.games_page(stage.width, scroll_insets, ink, cx).into_any_element()
        } else if self.shelf == Shelf::Sports {
            self.sports_page(size.width.into(), scroll_insets, ink, cx)
                .into_any_element()
        } else {
            self.rails.display_metrics(w);
            self.library(
                stage,
                compact,
                size.width < px(580.),
                nav.top,
                ink,
                scroll_insets,
                cx,
            )
            .into_any_element()
        };
        // Only the buttons own touches. The title fades as the first row
        // moves up, leaving the rest of the canvas free for taps and swipes.
        let page = if toolbar {
            let x = if bleed { padding + px(8.) } else { px(8.) };
            let offset = match self.shelf {
                Shelf::Sports => self.sports.scroll_offset(),
                Shelf::Guide => 0.,
                Shelf::Live if self.preferences.directory => 0.,
                _ => -f32::from(self.scroll.offset().y),
            };
            let mark = (1. - offset / 52.).clamp(0., 1.);
            let home = self.shelf == Shelf::Home && self.parent.is_none();
            let label = stage.width >= 710. || (stage.width >= 346. && portrait && !music_chrome);
            let bar = div()
                .absolute()
                .top(top_inset)
                .left(x)
                .right(x)
                .flex()
                .items_center()
                .justify_end()
                .gap_2()
                .when(music_chrome, |d| d.child(
                    div().id("music-back").relative().flex_none().size(px(44.)).rounded_full()
                        .flex().items_center().justify_center().cursor_pointer()
                        .bg(rgba((ink << 8) | 12)).hover(|d| d.bg(rgba((ink << 8) | 24)))
                        .child(gpui::svg().data(br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path d="m15 4-8 8 8 8" fill="none" stroke="black" stroke-width="2.5" stroke-linecap="round" stroke-linejoin="round"/></svg>"#)
                            .size(px(21.)).text_color(rgb(ink)))
                        .on_click(cx.listener(|this,_,_,cx| this.music_back(cx)))
                ))
                .when(home && portrait, |d| {
                    d.child(self.home_bar(stage, true, ink, cx).flex_1().min_w_0().opacity(mark))
                })
                .when(!home, |d| {
                    d.child(div().flex_1().min_w_0().truncate().opacity(mark)
                        .text_size(px(if music_chrome {
                            // Keep the three 44pt controls and the back button at their
                            // normal size. Fit the Library label to the space between.
                            let available = f32::from(size.width) - 248.;
                            (available / 4.).clamp(17., if size.height < px(540.) { 30. } else { 34. })
                        } else if compact { 24. } else { 30. }))
                        .font_weight(FontWeight::BOLD).child(if music_chrome {
                            self.detail.as_ref().map(|t|t.title.clone()).unwrap_or_else(||self.browse_title().to_owned())
                        } else { self.browse_title().to_owned() }))
                })
                .child(self.browse_tools(label, ink, cx));
            div()
                .relative()
                .flex()
                .flex_col()
                .flex_1()
                .min_h_0()
                .min_w_0()
                .child(page)
                .when(!self.preferences.glass, |d| {
                    d.child(material::veil(f32::from(top_inset) + 54., ink, offset))
                })
                .child(bar)
                .into_any_element()
        } else {
            page
        };
        let page = if behind && self.music.expanded() && !floating {
            div()
                .flex()
                .flex_1()
                .min_h_0()
                .min_w_0()
                .pb(px(70.))
                .child(page)
                .into_any_element()
        } else {
            self.with_mini_player(page, mini_inset, w, cx)
        };
        self.library.load_visible_art(cx);
        self.on_device.load_visible_art(cx);
        if self.player.is_none() && self.detail.is_none() && self.parent.is_none()
            && !self.searching && !self.attached.loading_page()
        {
            self.library.prepare_tabs(self.preferences.live || cfg!(all(target_family = "wasm", feature = "static-site")), cx);
            self.on_device.prepare_tabs(self.preferences.live || cfg!(all(target_family = "wasm", feature = "static-site")), cx);
        }
        let change = (
            self.shelf,
            self.settings.title(),
            self.detail.is_some(),
            self.parent.is_some(),
            self.feature_index,
        );
        let shade = self.transition.alpha(change, w, cx);
        let root = if full {
            root.p_0().gap_0().flex_col().child(page).when(
                self.detail.is_none() && (self.in_menu || self.rail_focus.is_none()),
                |d| {
                    d.child(
                        div()
                            .absolute()
                            .left(px(32.))
                            .right(px(32.))
                            .top(px(26.))
                            .rounded_full()
                            .bg(rgba((NAVY << 8) | 209))
                            .child(menu),
                    )
                },
            )
        } else if side {
            root.flex_row().child(menu).child(page)
        } else if nav.top {
            root.flex_col().child(menu).child(page)
        } else if keyboard {
            // Keep the results accessible in the space above the software
            // keyboard. Done, a result tap or dismissing it brings back tabs.
            root.flex_col().child(page)
        } else {
            // Every bottom bar shares these bounds, including Details, Sports
            // and the mini player. Fixed panes reserve space in their parent.
            let root = if floating {
                root
            } else {
                root.pb(bottom + padding + px(74.) + native_dock)
            };
            // Scroll to the canvas edge. The bar floats above the content but
            // reserves enough trailing space to reach the very last control.
            let nav_limit = if music_chrome { 460. } else { 580. };
            let x = padding + ((size.width - padding * 2. - px(nav_limit)) * 0.5).max(px(0.));
            root.flex_col().child(page).child(
                div()
                    .absolute()
                    .left(x + area.origin.x)
                    .right(x + w.viewport_size().width - area.right())
                    .bottom(bottom + padding)
                    .rounded_full()
                    .when(!self.preferences.glass && !music_chrome, |d| d.bg(rgb(canvas)))
                    .occlude()
                    .child(menu),
            )
        };
        root.when(shade > 0, |d| {
            d.child(div().absolute().inset_0().bg(rgba((canvas << 8) | shade)))
        })
        .when(self.attached.starting() && self.loading.elapsed() >= 0.8, |d| {
            d.child(
                div()
                    .absolute()
                    .inset_0()
                    .flex()
                    .justify_center()
                    .items_end()
                    .pb_6()
                    .child(
                        div()
                            .rounded_full()
                            .bg(rgb(PERIWINKLE))
                            .text_color(rgb(NAVY))
                            .px_5()
                            .py_3()
                            .font_weight(FontWeight::BOLD)
                            .w(px(262.))
                            .children(self.page_progress(NAVY, cx)),
                    ),
            )
        })
    }
}
#[cfg(not(target_family = "wasm"))]
fn announce_device() {
    use std::io::Write;
    if instance::origin().is_some() {
        let mut output = std::io::stdout().lock();
        writeln!(
            output,
            "BLUEFIN-DEVICE {}",
            bluefin_universal::protocol::device_id()
        )
        .expect("Bluefin runtime pipe");
        output.flush().expect("Bluefin runtime handshake");
    }
}

#[cfg(target_os = "tvos")]
mod television;

#[cfg(not(target_os = "tvos"))]
pub fn run() {
    #[cfg(not(target_family = "wasm"))]
    bluefin_universal::prefer_hybrid_https();
    #[cfg(not(target_family = "wasm"))]
    announce_device();
    #[cfg(target_family = "wasm")]
    let app = gpui_platform::single_threaded_web();
    #[cfg(not(target_family = "wasm"))]
    let app = gpui_platform::application();
    app.run(|cx: &mut App| {
        motion::observe(cx);
        let _ = cx
            .text_system()
            .add_fonts(vec![std::borrow::Cow::Borrowed(include_bytes!(
                "../assets/lora/Lora.ttf"
            ))]);
        #[cfg(target_family = "wasm")]
        cx.text_system()
            .add_fonts(vec![std::borrow::Cow::Borrowed(include_bytes!(
                "../assets/inter/Inter[wght].ttf"
            ))])
            .unwrap();
        let bounds = Bounds::centered(None, size(px(1180.), px(760.)), cx);
        cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                // Focus moves to browser chrome during a gesture. The browser
                // already schedules or suspends frames for a hidden document.
                #[cfg(target_family = "wasm")]
                inactive_frame_interval: None,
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
    #[cfg(feature = "static-site")]
    if web_sys::window().and_then(|w|w.location().pathname().ok()).is_some_and(|p| matches!(p.as_str(), "/play.html" | "/play")) {
        return;
    }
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
    for (name, width, height, tv, shelf) in [
        ("games-phone-dark", 390., 844., false, Shelf::Games),
        ("games-tv-dark", 1280., 720., true, Shelf::Games),
        ("games-puzzle", 320., 568., false, Shelf::Games),
        ("games-bricks", 390., 844., false, Shelf::Games),
        ("games-chess", 390., 844., false, Shelf::Games),
        ("games-checkers", 1280., 720., true, Shelf::Games),
        ("games-party", 1280., 720., true, Shelf::Games),
        ("games-siege", 390., 844., false, Shelf::Games),
        ("games-collection", 390., 844., false, Shelf::Games),
        ("games-quiz-dark", 1280., 720., true, Shelf::Games),
        ("games-run", 844., 390., false, Shelf::Games),
        ("games-pairs-dark", 1180., 760., false, Shelf::Games),
        ("tablet-portrait-dark", 820., 1180., false, Shelf::Home),
        ("phone-small-dark", 320., 568., false, Shelf::Home),
        ("cinema-wide-dark", 1920., 800., false, Shelf::Home),
        ("title-landscape-dark", 844., 390., false, Shelf::Movies),
        ("title-long-dark", 1280., 720., true, Shelf::Movies),
        ("desktop", 1180., 760., false, Shelf::Home),
        ("laptop-1x", 1180., 760., false, Shelf::Home),
        ("phone-3x-dark", 390., 844., false, Shelf::Home),
        ("phone", 390., 844., false, Shelf::Home),
        ("tv", 1280., 720., true, Shelf::Home),
        ("landscape", 844., 390., false, Shelf::Home),
        ("dark", 844., 390., false, Shelf::Home),
        ("desktop-dark", 1180., 760., false, Shelf::Home),
        ("tv-dark", 1280., 720., true, Shelf::Home),
        ("tv-glass-dark", 1422., 800., true, Shelf::Home),
        ("phone-glass", 390., 844., false, Shelf::Home),
        ("title-dark", 1280., 720., true, Shelf::Movies),
        ("title-phone", 390., 844., false, Shelf::Movies),
        ("phone-dark", 390., 844., false, Shelf::Home),
        ("books", 1180., 760., false, Shelf::Books),
        ("books-phone", 390., 844., false, Shelf::Books),
        ("audiobooks", 1180., 760., false, Shelf::Audiobooks),
        ("movies", 1180., 760., false, Shelf::Movies),
        ("settings", 1180., 760., false, Shelf::Settings),
        ("settings-phone-dark", 390., 844., false, Shelf::Settings),
        ("settings-tv", 1280., 720., true, Shelf::Settings),
        ("connect-phone", 390., 844., false, Shelf::Settings),
        ("connect-tv-dark", 1280., 720., true, Shelf::Settings),
        ("source-options", 390., 844., false, Shelf::Settings),
        ("music", 1180., 760., false, Shelf::Music),
        ("music-transfer-dark", 390., 844., false, Shelf::Music),
        ("music-phone", 390., 844., false, Shelf::Music),
        ("music-landing-phone-dark", 390., 844., false, Shelf::Music),
        ("music-landing-wide-dark", 1280., 720., false, Shelf::Music),
        ("music-landing-landscape-dark", 844., 390., false, Shelf::Music),
        ("music-library-phone-dark", 390., 844., false, Shelf::Music),
        ("music-library-glass-dark", 390., 844., false, Shelf::Music),
        ("music-library-scroll-glass-dark", 390., 844., false, Shelf::Music),
        ("audiobooks-phone-glass", 320., 568., false, Shelf::Audiobooks),
        ("music-library-narrow-dark", 320., 640., false, Shelf::Music),
        ("music-library-wide-dark", 1280., 720., false, Shelf::Music),
        ("all-books", 1180., 760., false, Shelf::Books),
        ("live", 1180., 760., false, Shelf::Live),
        ("guide", 1180., 760., false, Shelf::Guide),
        ("guide-public-dark", 1280., 720., true, Shelf::Guide),
        ("guide-tv-dark", 1280., 720., true, Shelf::Guide),
        ("guide-phone", 390., 844., false, Shelf::Guide),
        ("more-phone", 390., 844., false, Shelf::More),
        ("sources-phone", 390., 844., false, Shelf::Sources),
        ("search-phone", 390., 844., false, Shelf::Search),
        ("search-tv-dark", 1280., 720., true, Shelf::Search),
        ("search-tablet-dark", 820., 980., false, Shelf::Search),
    ] {
        if std::env::var("BLUEFIN_RENDER_ONLY")
            .is_ok_and(|only| !only.split(',').any(|n| n == name))
        {
            continue;
        }
        let handle = app
            .open_window(size(px(width), px(height)), |w, cx| {
                cx.new(|cx| {
                    let mut root = Bluefin::new(w, cx);
                    root.television = tv;
                    if name.ends_with("dark") {
                        root.appearance = Some(WindowAppearance::Dark);
                    }
                    root.preferences = Availability {
                        enabled: true,
                        live: true,
                        country: "US".into(),
                        ..Default::default()
                    };
                    root.items = catalog::load(&root.preferences);
                    root.error.clear();
                    root.browse(shelf);
                    if name == "audiobooks-phone-glass" {
                        root.order = catalog::ordered(&["Audiobooks".into()]);
                    }
                    if name == "music-transfer-dark" {
                        root.music_page = music_library::Page::Transfer;
                    }
                    if name.starts_with("music-library-") || name.starts_with("music-landing-") {
                        root.all_titles = true;
                        if name.starts_with("music-library-") { root.music_page = music_library::Page::Collection; }
                        root.music_lane = music_library::Lane::Albums;
                        root.library.rows = (1..=12).map(|i| {
                            let item = serde_json::from_value(serde_json::json!({
                                "Type": "MusicAlbum", "Name": format!("Collection {i}"),
                                "Id": uuid::Uuid::from_u128(i), "AlbumArtist": "Sample artist"
                            })).unwrap();
                            instance::tile(&item, "Music".into(), Shelf::Music, None).unwrap()
                        }).collect();
                        if name.starts_with("music-landing-") {
                            // Distinct test pixels exercise the actual thumbnail renderer.
                            for n in 1..=12 {
                                let swatch = image::RgbaImage::from_fn(128,128,|x,y|
                                    image::Rgba([(x+21*n) as u8,(y+31*n) as u8, (x+y+100) as u8,255]));
                                root.library.seed_cover(uuid::Uuid::from_u128(n.into()),image_for(swatch));
                            }
                        }
                        assert_eq!(root.results().len(), 12);
                    }
                    match name {
                        "games-puzzle" => root.launch_game(0, cx),
                        "games-bricks" => root.launch_game(1, cx),
                        "games-chess" => root.launch_game(2, cx),
                        "games-checkers" => root.launch_game(3, cx),
                        "games-party" => root.launch_game(4, cx),
                        "games-siege" => root.launch_game(6, cx),
                        "games-quiz-dark" => root.launch_game(7, cx),
                        "games-pairs-dark" => root.launch_game(10, cx),
                        "games-run" => root.launch_game(11, cx),
                        "games-collection" => root.launch_game(12, cx),
                        _ => {}
                    }
                    // Home rotates on entry. The TV edge assertion below is
                    // specifically for the 1279×720 still, not a scope film.
                    if tv && shelf == Shelf::Home {
                        root.feature_index = 0;
                        assert_eq!(root.feature(&root.results()).unwrap().id, "sample-bunny");
                    }
                    root.preferences.glass = name.contains("glass");
                    if name.starts_with("title-") {
                        root.detail = root.results().first().map(|t| (*t).clone());
                        if name == "title-long-dark" {
                            root.detail.as_mut().unwrap().title = "An Extraordinary Journey Through the Mountains of the Northern Hemisphere".into();
                        }
                    }
                    // Network checks are explicit. The default run remains deterministic.
                    if let Some(i) = editions::index(shelf) {
                        if std::env::var_os("BLUEFIN_RENDER_PUBLISHER").is_some()
                            && matches!(name, "audiobooks" | "books")
                        {
                            let start = std::time::Instant::now();
                            while root.editions[i].poll(&root.preferences, shelf, &mut root.items) {
                                assert!(start.elapsed().as_secs() < 75, "Publisher timed out");
                                std::thread::sleep(std::time::Duration::from_millis(25));
                            }
                            assert!(
                                root.editions[i].error.is_empty(),
                                "{}",
                                root.editions[i].error
                            );
                            assert!(!root.editions[i].images.is_empty());
                        } else {
                            root.editions[i].started = true;
                        }
                    }
                    if name.starts_with("settings") {
                        root.settings.populate_fixture();
                    }
                    if name == "source-options" {
                        root.settings_key("down");
                        root.settings_key("enter");
                    }
                    if name.starts_with("connect-") {
                        root.open_instance();
                    }
                    if name == "all-books" {
                        root.all_titles = true;
                    }
                    if shelf == Shelf::Guide {
                        root.guide.loaded = true;
                        if matches!(name, "guide-public-dark" | "guide-phone")
                            && std::env::var_os("BLUEFIN_RENDER_PUBLISHER").is_some()
                        {
                            root.preferences.directory = true;
                            root.preferences.region = "US".into();
                        } else if name != "guide" && name != "guide-public-dark" {
                            // Render fixture only. No invented schedule ever ships.
                            let at = chrono::Utc::now().timestamp().div_euclid(1800) * 1800;
                            let ids: Vec<_> = root.live_channels().map(|t| t.id.clone()).collect();
                            for (i, channel_id) in ids.into_iter().enumerate() {
                                let shows = [
                                    "Morning Report",
                                    "The World Today",
                                    "At the Studio",
                                    "National News",
                                    "On Location",
                                    "The Interview",
                                ];
                                for j in 0..3 {
                                    let stamp = |offset: i64| {
                                        chrono::DateTime::from_timestamp(at + offset * 1800, 0)
                                            .unwrap()
                                            .to_rfc3339()
                                    };
                                    root.guide.programs.push(catalog::Programme {
                                        id: None,
                                        channel_id: channel_id.clone(),
                                        title: shows[(i + j) % shows.len()].to_owned(),
                                        description: String::new(),
                                        start: stamp([0, 1, 3][j]),
                                        end: stamp([1, 3, 4][j]),
                                    })
                                }
                            }
                        }
                    }
                    if shelf == Shelf::Search {
                        root.query = "bunny".into();
                        root.text_selection = 5..5;
                    }
                    root
                })
            })
            .unwrap();
        let scale = match name {
            "laptop-1x" => 1.,
            "phone-3x-dark" => 3.,
            _ => 2.,
        };
        app.simulate_window_scale_factor_change(handle.into(), scale)
            .unwrap();
        app.run_until_parked();
        if std::env::var_os("BLUEFIN_RENDER_PUBLISHER").is_some()
            && matches!(
                name,
                "tv-dark"
                    | "desktop-dark"
                    | "movies"
                    | "guide-public-dark"
                    | "guide-phone"
                    | "books-phone"
                    | "books"
            )
        {
            // The initial paint, rather than layout, schedules visible public previews.
            let _ = app.capture_screenshot(handle.into()).unwrap();
            let deadline = std::time::Instant::now()
                + std::time::Duration::from_secs(
                    if matches!(name, "guide-public-dark" | "guide-phone") {
                        65
                    } else {
                        12
                    },
                );
            loop {
                app.run_until_parked();
                let busy = handle
                    .update(&mut app, |root, _, _| {
                        if matches!(name, "guide-public-dark" | "guide-phone") {
                            let d = &root.guide.directory;
                            if d.page.is_some() || d.schedule.is_some() {
                                return true;
                            }
                            assert!(!d.rows.is_empty(), "{}", d.message);
                            eprintln!(
                                "Directory contains {} channels and {} programs on page one",
                                d.total,
                                d.programs.values().map(Vec::len).sum::<usize>()
                            );
                        }
                        if matches!(name, "books" | "books-phone") && !root.previews.loading() {
                            let first = root
                                .results()
                                .first()
                                .copied()
                                .expect("missing featured book");
                            assert!(
                                root.artwork(first).is_some(),
                                "missing featured cover on {name}"
                            );
                        }
                        root.previews.loading()
                    })
                    .unwrap();
                if !busy {
                    break;
                }
                assert!(
                    std::time::Instant::now() < deadline,
                    "Artwork failed to settle for {name}"
                );
                std::thread::sleep(std::time::Duration::from_millis(25));
            }
        }
        handle
            .update(&mut app, |root, _, _| {
                assert_eq!(
                    root.scroll.offset().y,
                    px(0.),
                    "{name}: initial content is clipped"
                )
            })
            .unwrap();
        if name == "music-library-scroll-glass-dark" {
            let _ = app.capture_screenshot(handle.into()).unwrap();
            handle.update(&mut app, |root, _, cx| {
                root.scroll.set_offset(gpui::point(px(0.), px(-428.)));
                cx.notify();
            }).unwrap();
            app.run_until_parked();
        }
        let image = app.capture_screenshot(handle.into()).unwrap();
        // Keep a diagnostic on a failed layout assertion. Only a validated
        // image can acquire the expected comparison filename.
        let pending = folder.join(format!("{name}.pending.png"));
        image.save(&pending).unwrap();
        assert_eq!(
            image.dimensions(),
            ((width * scale) as u32, (height * scale) as u32)
        );
        assert!(image.pixels().any(|p| p.0 != image.get_pixel(0, 0).0));
        // Empty margins must match an unscaled, unfiltered crop of the
        // shared material, including across both axes of the repeat.
        let field = image::load_from_memory(if name.ends_with("dark") {
            texture::NAVY
        } else {
            texture::SILVER
        })
        .unwrap()
        .to_rgb8();
        // The light theme composites a #f7f9ff wash with alpha 75/255
        // over the silver grain. The dark theme displays unmodified navy.
        let matches_material = |x: u32, y: u32| {
            let base = field.get_pixel(x % field.width(), y % field.height()).0;
            let pixel = &image.get_pixel(x, y).0[..3];
            if name.ends_with("dark") {
                return pixel == base;
            }
            // GPU targets can round the two components of source-over separately.
            let wash = [247u16, 249, 255];
            (0..3).all(|i| {
                let expected = (u16::from(base[i]) * 180 + wash[i] * 75 + 127) / 255;
                expected.abs_diff(u16::from(pixel[i])) <= 1
            })
        };
        let top = (0..image.width()).flat_map(|x| (0..6).map(move |y| (x, y)));
        let left = (0..image.height()).flat_map(|y| (0..6).map(move |x| (x, y)));
        if tv && matches!(shelf, Shelf::Movies | Shelf::Home) {
            // The TV feature extends underneath the navigation to both edges.
            // The 1279×720 opening still leaves one physical pixel of
            // pillarboxing per side at 2x in a 1280×720 window.
            // The rounded Home card stops above the 42 pt shortcuts, the
            // 12 pt gap and the 8 pt inset. Only its straight sides should
            // contain artwork. Verify both sides and all four corners.
            let mut sides = 0..image.height();
            if shelf == Shelf::Home {
                let r = (material::PANEL_RADIUS * scale) as u32;
                let bottom = image.height() - (62. * scale) as u32;
                sides = r..bottom - r;
                for x in [2, image.width() - 3] {
                    for y in [2, bottom - 3] {
                        assert!(matches_material(x, y), "{name} lost a rounded corner at {x},{y}");
                    }
                }
            }
            for edge in [
                (0..image.width()).map(|x| (x, 3)).collect::<Vec<_>>(),
                sides.clone().map(|y| (3, y)).collect::<Vec<_>>(),
                sides.map(|y| (image.width() - 4, y)).collect::<Vec<_>>(),
            ] {
                let painted = edge
                    .iter()
                    .filter(|&&(x, y)| !matches_material(x, y))
                    .count();
                assert!(
                    painted > edge.len() * 9 / 10,
                    "{name} has a margin around its TV feature"
                );
            }
        } else if name == "music-library-scroll-glass-dark" {
            // The first pair of album covers scrolls all the way through
            // the upper edge behind the controls. Only the sides stay clear.
            assert!(left.into_iter().all(|(x, y)| matches_material(x, y)));
            for x in [image.width() / 4, image.width() * 3 / 4] {
                assert!(!matches_material(x, 0), "Music clipped the album at x={x}");
            }
        } else if !tv && width < height && (shelf == Shelf::Home || name == "title-phone") {
            // Portrait home has a toolbar above the art. Details start
            // directly below the compact page inset, without a toolbar.
            let inset = if name == "title-phone" { 18. } else { 72. };
            let start = (inset * scale) as u32;
            for (x, y) in top.chain(left.filter(|&(_, y)| y < start)) {
                assert!(matches_material(x, y), "{name} changed the texture at {x},{y}");
            }
            // Fitting the 1279×720 still into the title's 16:9 frame at 2x
            // leaves one physical pixel per side. Home uses a full bleed crop.
            let gutter = u32::from(name == "title-phone");
            for x in [gutter, image.width() - 1 - gutter] {
                let painted = (start..start + 80)
                    .filter(|&y| !matches_material(x, y))
                    .count();
                assert!(painted > 70, "{name} has an inset feature at x={x}");
            }
        } else if name.starts_with("games-") && !matches!(name, "games-phone-dark" | "games-tv-dark") {
            // The playfield replaces the navigation and its material.
            assert!(!matches_material(0,0), "{name} still shows the browser");
        } else {
            for (x, y) in top.chain(left) {
                assert!(
                    matches_material(x, y),
                    "{name} changed the texture at {x},{y}"
                );
            }
        }
        if width == 390. {
            let scale = image.width() as f32 / width;
            for slot in 0..5 {
                let left = ((10. + slot as f32 * 74.) * scale) as u32;
                let right = (left + (74. * scale) as u32).min(image.width());
                let top = ((height - 70.) * scale) as u32;
                let bottom = ((height - 10.) * scale) as u32;
                let ink = (top..bottom)
                    .flat_map(|y| (left..right).map(move |x| (x, y)))
                    .filter(|(x, y)| {
                        let p = image.get_pixel(*x, *y);
                        let value = u16::from(p[0]) + u16::from(p[1]) + u16::from(p[2]);
                        if name.ends_with("dark") {
                            value > 380
                        } else {
                            value < 200
                        }
                    })
                    .count();
                assert!(
                    ink > 30,
                    "{name}: navigation slot {slot} is missing ({ink} ink pixels)"
                );
            }
        }
        std::fs::rename(pending, folder.join(format!("{name}.png"))).unwrap();
        // Release this view and drain its pending image and guide wakes while
        // the test dispatcher is still running. Retaining every open window
        // until dispatcher teardown can deadlock its scheduler on a late wake.
        handle
            .update(&mut app, |_, window, _| window.remove_window())
            .unwrap();
        app.run_until_parked();
    }
}

#[cfg(all(test, feature = "render-tests"))]
#[test]
fn remote_navigation_and_unicode_input_are_usable() {
    use gpui::{EntityInputHandler, Keystroke};
    let mut app = gpui::HeadlessAppContext::new(gpui_platform::bench_text_system());
    let window = app
        .open_window(size(px(390.), px(844.)), |w, cx| {
            cx.new(|cx| Bluefin::new(w, cx))
        })
        .unwrap();
    window
        .update(&mut app, |root, w, cx| {
            root.order = catalog::ordered(&[]);
            root.browse(Shelf::More);
            let event = |key: &str| KeyDownEvent {
                keystroke: Keystroke::parse(key).unwrap(),
                is_held: false,
                prefer_character_input: false,
            };
            root.key(&event("down"), w, cx);
            assert_eq!(root.selected, 1);
            root.key(&event("enter"), w, cx);
            assert_eq!(root.shelf, Shelf::Movies);
            root.in_menu = true;
            root.key(&event("right"), w, cx);
            assert_eq!(root.shelf, Shelf::Movies);
            root.key(&event("enter"), w, cx);
            assert_eq!(root.shelf, Shelf::Series);
            root.key(&event("up"), w, cx);
            assert!(root.in_menu && !root.all_titles);
            root.key(&event("escape"), w, cx);
            assert!(!root.in_menu);
            root.browse(Shelf::Settings);
            root.key(&event("enter"), w, cx);
            assert_eq!(root.settings.title(), "bluefin Connect");
            root.key(&event("escape"), w, cx);
            root.key(&event("down"), w, cx);
            root.key(&event("enter"), w, cx);
            assert_eq!(root.settings.title(), "Sources");
            root.preferences.live = true;
            root.browse(Shelf::Guide);
            root.key(&event("right"), w, cx);
            assert_eq!(root.shelf, Shelf::Guide);
            assert!(root.guide.cursor.is_some());
            root.key(&event("left"), w, cx);
            assert!(root.guide.cursor.is_none());
            root.key(&event("right"), w, cx);
            root.key(&event("home"), w, cx);
            assert!(root.guide.cursor.is_none());
            root.key(&event("up"), w, cx);
            assert!(root.guide.focused("now"));
            root.key(&event("right"), w, cx);
            root.key(&event("enter"), w, cx);
            assert!(root.guide.cursor.is_some());
            root.key(&event("left"), w, cx);
            root.key(&event("enter"), w, cx);
            assert!(root.guide.cursor.is_none());
            root.key(&event("down"), w, cx);
            assert!(root.guide.toolbar.is_none());
            root.key(&event("e"), w, cx);
            assert_eq!(root.shelf, Shelf::Live);
            root.key(&event("left"), w, cx);
            assert_eq!(root.shelf, Shelf::Guide);
            root.preferences.live = false;
            root.key(&event("right"), w, cx);
            assert_eq!(root.shelf, Shelf::Sources);
            root.browse(Shelf::Search);
            root.replace_text_in_range(None, "🌊 café 日本語", w, cx);
            assert_eq!(root.query, "🌊 café 日本語");
            root.set_selected_text_range(0..2, w, cx);
            root.replace_text_in_range(None, "Bluefin", w, cx);
            assert_eq!(root.query, "Bluefin café 日本語");
            root.replace_and_mark_text_in_range(Some(8..12), "été", Some(3..3), w, cx);
            assert_eq!(root.query, "Bluefin été 日本語");
            root.unmark_text(w, cx);
            root.key(&event("backspace"), w, cx);
            assert_eq!(root.query, "Bluefin ét 日本語");
            root.key(&event("escape"), w, cx);
            assert!(!root.searching);
            root.browse(Shelf::Sources);
            root.key(&event("down"), w, cx);
            assert_eq!(root.selected, 1);
            root.key(&event("tab"), w, cx);
            assert!(root.in_menu);
        })
        .unwrap();
}

#[cfg(all(test, feature = "render-tests"))]
mod touch_tests;
