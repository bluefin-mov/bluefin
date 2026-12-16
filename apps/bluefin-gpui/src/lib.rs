//! Shared GPUI surface. Source policy, identities and playback stay in Bluefin's shared core.
mod attached;
mod catalog;
mod channels;
mod editions;
mod guide;
mod podcasts;
mod requests;
mod sing;
mod sports;
mod youtube;
use guide::Guide;
mod data_flow;
#[cfg(target_family = "wasm")]
#[path = "browser.rs"]
mod host;
#[cfg(not(target_family = "wasm"))]
#[path = "desktop.rs"]
mod host;
mod instance;
mod navigation;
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
fn nav_icon(shelf: Shelf) -> gpui::Svg {
    let path = match shelf {
        Shelf::Home => "M3 10 12 3l9 7M5 9v12h5v-7h4v7h5V9",
        Shelf::Movies => "M4 3h16v18H4zM4 8h16M4 16h16M8 3v18M16 3v18",
        Shelf::Music => {
            "M9 18V5l11-2v13M9 7l11-2M9 18c0 2-5 4-6 1s6-5 6-1M20 16c0 2-5 4-6 1s6-5 6-1"
        }
        Shelf::Books => "M12 5v16M12 5C8 2 5 3 2 4v15c4-1 6-1 10 2 4-3 6-3 10-2V4c-3-1-6-2-10 1",
        Shelf::Audiobooks => "M3 16v-4a9 9 0 0 1 18 0v4M3 14h4v7H3zM17 14h4v7h-4z",
        Shelf::Podcasts => {
            "M6 17a9 9 0 1 1 12 0M9 14a5 5 0 1 1 6 0M11 15h2v6h-2zM11 10a1 1 0 1 1 2 0a1 1 0 1 1-2 0"
        }
        Shelf::YouTube => "M2 5h20v14H2zM10 9v6l5-3z",
        Shelf::Live => "M3 7h18v14H3zM8 2l4 5 4-5M10 11l5 3-5 3z",
        Shelf::Guide => "M3 5h18v16H3zM3 10h18M8 2v6M16 2v6M7 14h3M14 14h3M7 18h3",
        Shelf::Search => "M16 16l6 6M18 10a8 8 0 1 1-16 0 8 8 0 0 1 16 0",
        Shelf::Sources => "M4 5h16M4 12h16M4 19h16M8 2v6M16 9v6M10 16v6",
        Shelf::Settings => "M4 6h16M4 12h16M4 18h16M9 3v6M15 9v6M9 15v6",
        Shelf::Series => "M3 5h18v13H3zM9 21h6",
        Shelf::Sports => "M3 5h18v14H3zM12 5v14M15 12a3 3 0 1 1-6 0 3 3 0 1 1 6 0",
        Shelf::Collections => "M3 8h18v12H3zM5 5h14M8 2h8",
        Shelf::More => "M4 12h1M11 12h1M18 12h1",
    };
    gpui::svg().data(format!(r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path fill="none" stroke="black" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" d="{path}"/></svg>"#).as_bytes())
}
struct Reader {
    tile: Tile,
    pending: Option<host::Pending>,
    pages: Vec<String>,
    page: usize,
}
struct Bluefin {
    data_pending: bool,
    #[cfg(test)]
    data_passes: usize,
    focus: FocusHandle,
    scroll: ScrollHandle,
    rails: surface::Rails,
    rail_focus: Option<surface::Target>,
    items: Vec<Tile>,
    preferences: Availability,
    order: Vec<Shelf>,
    shelf: Shelf,
    query: String,
    searching: bool,
    text_selection: Range<usize>,
    marked: Option<Range<usize>>,
    all_titles: bool,
    creator: String,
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
    in_menu: bool,
    menu_slot: Option<usize>,
    television: bool,
    error: String,
    settings: settings::Settings,
    attached: attached::Library,
    library: instance::Library,
    on_device: instance::Library,
    plex: plex_source::Library,
    sports: sports::Sports,
    youtube: youtube::Library,
    podcasts: podcasts::Library,
    requests: requests::Directory,
    sing: sing::Panel,
    player: Option<instance::Player>,
    playing: Option<Tile>,
    frame: Option<Arc<RenderImage>>,
    bunny: Arc<RenderImage>,
    sintel: Arc<RenderImage>,
    spring: Arc<RenderImage>,
    pride: Arc<RenderImage>,
    pride_solo: Arc<RenderImage>,
    mark: Arc<RenderImage>,
    light_mark: Arc<RenderImage>,
    selection: Arc<RenderImage>,
    materials: [std::sync::OnceLock<Arc<RenderImage>>; 2],
    appearance: Option<WindowAppearance>,
}
impl Bluefin {
    fn new(w: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus = cx.focus_handle();
        w.focus(&focus, cx);
        let (preferences, error) = match host::preferences() {
            Ok(p) => (p, String::new()),
            Err(e) => (Availability::default(), e),
        };
        let mut root = Self {
            data_pending: true,
            #[cfg(test)]
            data_passes: 0,
            items: catalog::load(&preferences),
            order: catalog::ordered(&preferences.order),
            television: preferences.top_bar,
            preferences,
            focus,
            error,
            shelf: Shelf::Home,
            query: String::new(),
            searching: false,
            text_selection: 0..0,
            marked: None,
            all_titles: false,
            creator: String::new(),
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
            in_menu: false,
            menu_slot: None,
            scroll: ScrollHandle::new(),
            rails: Default::default(),
            rail_focus: None,
            settings: settings::Settings::startup(),
            attached: Default::default(),
            library: Default::default(),
            on_device: Default::default(),
            plex: Default::default(),
            sports: Default::default(),
            youtube: Default::default(),
            podcasts: Default::default(),
            requests: Default::default(),
            sing: Default::default(),
            player: None,
            playing: None,
            frame: None,
            bunny: decode(include_bytes!("../assets/bunny.webp")),
            sintel: decode(include_bytes!("../assets/sintel.jpg")),
            spring: decode(include_bytes!("../assets/spring.jpg")),
            pride: decode(include_bytes!("../assets/pride-audiobook.jpg")),
            pride_solo: decode(include_bytes!("../assets/pride-audiobook-solo.jpg")),
            selection: decode(texture::ACCENT),
            materials: Default::default(),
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
        };
        root.launch_invitation();
        root
    }
    fn reset_scroll(&mut self) {
        self.scroll = ScrollHandle::new();
        self.rails.clear();
        self.rail_focus = None;
    }
    fn browse(&mut self, shelf: Shelf) {
        self.data_pending = true;
        self.previews.leave();
        self.guide.directory.cancel_tuning();
        if let Some(i) = editions::index(self.shelf) {
            self.editions[i].leave();
        }
        if self.shelf == Shelf::Settings {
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
        self.shelf = shelf;
        self.selected = 0;
        self.parent = None;
        self.detail = None;
        self.reader = None;
        self.all_titles = false;
        self.creator.clear();
        self.category.clear();
        self.source.clear();
        self.query.clear();
        self.text_selection = 0..0;
        self.marked = None;
        self.searching = shelf == Shelf::Search;
        self.reset_scroll();
    }
    fn up_folder(&mut self) {
        self.parent = self.library.ancestors.pop();
        self.on_device.ancestors = self.library.ancestors.clone();
        self.selected = 0;
        self.reset_scroll();
    }
    fn activate(&mut self, tile: Tile, cx: &mut Context<Self>) {
        self.error.clear();
        self.searching = false;
        self.guide.directory.cancel_tuning();
        if tile.source == requests::SOURCE {
            self.detail = Some(tile);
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
        self.detail = None;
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
                    self.playing = Some(tile);
                }
                Err(e) => self.error = e,
            },
            Action::Read => match host::read_book(&tile) {
                Ok(pending) => {
                    self.reader = Some(Reader {
                        tile,
                        pending: Some(pending),
                        pages: vec![],
                        page: 0,
                    })
                }
                Err(e) => self.error = e,
            },
            Action::Chapters | Action::Browse => {
                self.parent = Some(tile);
                self.selected = 0;
                self.reset_scroll();
            }
            Action::Open => cx.open_url(&tile.source_url),
        }
    }
    fn play(&mut self, index: usize, cx: &mut Context<Self>) {
        if let Some(tile) = self.results().get(index).copied().cloned() {
            self.selected = index;
            self.activate(tile, cx);
        }
    }
    fn stop(&mut self, w: &mut Window) {
        self.player = None;
        self.playing = None;
        self.sing = Default::default();
        if let Some(frame) = self.frame.take() {
            let _ = w.drop_image(frame);
        }
    }
    fn reload(&mut self) {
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
                self.error.clear();
            }
            Err(e) => self.error = e,
        }
    }
    fn key(&mut self, e: &KeyDownEvent, w: &mut Window, cx: &mut Context<Self>) {
        let key = e.keystroke.key.as_str();
        // A held remote Select must not activate a newly opened confirmation.
        if e.is_held && matches!(key, "enter" | "space") {
            cx.stop_propagation();
            return;
        }
        let bounds = w.viewport_size();
        let nav = Layout::new(
            &self.order,
            bounds.width.into(),
            bounds.height.into(),
            self.television,
        );
        let side = nav.side;
        if self.sing_key(key, cx) {
            cx.stop_propagation();
            return;
        }
        if let Some(p) = &self.player {
            match key {
                "escape" | "back" => self.stop(w),
                "space" | "enter" => p.toggle(),
                _ => return,
            }
        } else if self
            .detail
            .as_ref()
            .is_some_and(|t| t.source == requests::SOURCE)
        {
            self.request_key(key);
        } else if self.reader.is_some() || self.detail.is_some() {
            match key {
                "escape" | "back" => {
                    self.reader = None;
                    self.detail = None;
                }
                "enter" | "space" if self.detail.is_some() => {
                    if let Some(item) = self.detail.clone() {
                        if self.tv_details(&item) && !self.airing_now(&item) {
                            self.record_detail();
                        } else {
                            self.activate(item, cx);
                        }
                    }
                }
                "right" if self.reader.is_some() => {
                    let r = self.reader.as_mut().unwrap();
                    r.page = (r.page + 1).min(r.pages.len().saturating_sub(1));
                    self.reset_scroll();
                }
                "left" if self.reader.is_some() => {
                    let r = self.reader.as_mut().unwrap();
                    r.page = r.page.saturating_sub(1);
                    self.reset_scroll();
                }
                _ => return,
            }
        } else if (e.keystroke.modifiers.platform || e.keystroke.modifiers.control) && key == "f"
            || key == "/" && !self.searching
        {
            self.browse(Shelf::Search);
        } else if self.searching {
            match key {
                "escape" | "back" | "down" | "tab" | "enter" if self.shelf == Shelf::Settings => {
                    self.finish_field(!matches!(key, "escape" | "back"));
                    if matches!(key, "tab" | "enter" | "down") {
                        self.settings_key("down");
                    }
                }
                "escape" | "down" | "enter" | "tab" => {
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
                    if self.menu_slot.is_some()
                        && matches!(key, "down" | "right" | "up")
                        && matches!(nav.entries[current], Entry::Page(_))
                    {
                        self.go_to(nav.entries[current]);
                    }
                    self.in_menu = false;
                    self.menu_slot = None;
                    0
                }
                _ => return,
            };
            if delta != 0 {
                self.menu_slot =
                    Some((current as i32 + delta).rem_euclid(nav.entries.len() as i32) as usize);
            }
        } else if self.shelf == Shelf::Sports {
            self.sports_key(key, cx);
        } else if self.shelf == Shelf::Settings {
            self.settings_key(key);
        } else if self.shelf == Shelf::More {
            match key {
                "tab" | "escape" | "back" => self.in_menu = true,
                "up" if self.selected == 0 && !e.keystroke.modifiers.alt => self.in_menu = true,
                "left" | "right" => self.reorder(self.selected, if key == "left" { -1 } else { 1 }),
                "up" if e.keystroke.modifiers.alt => {
                    self.reorder(self.selected, -1);
                }
                "down" if e.keystroke.modifiers.alt => {
                    self.reorder(self.selected, 1);
                }
                "up" => self.selected = self.selected.saturating_sub(1),
                "down" => self.selected = (self.selected + 1).min(self.order.len() - 1),
                "enter" | "space" => self.browse(self.order[self.selected]),
                _ => return,
            }
            self.scroll.scroll_to_item(self.selected + 1);
        } else if self.shelf == Shelf::Sources {
            let sources = bluefin_catalog::free_libraries::sources(Some(&self.preferences.country));
            match key {
                "tab" | "escape" | "back" | "left" => self.in_menu = true,
                "up" if self.selected == 0 => self.in_menu = true,
                "up" => self.selected = self.selected.saturating_sub(1),
                "down" => self.selected = (self.selected + 1).min(sources.len() + 4),
                "enter" | "space" => {
                    let mut p = self.preferences.clone();
                    match self.selected {
                        0 => p.enabled = !p.enabled,
                        1 => p.live = !p.live,
                        2 => p.country = "unselected".into(),
                        3 => p.country = "US".into(),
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
        } else {
            if self.rail_key(key, nav.compact, bounds.width < px(580.), cx) {
                cx.stop_propagation();
                if matches!(key, "enter" | "space") {
                    self.changed(cx);
                } else {
                    cx.notify();
                }
                return;
            }
            let count = self.results().len();
            match key {
                "escape" | "back" if self.parent.is_some() => {
                    self.up_folder();
                }
                "back" | "escape" | "left" if self.shelf == Shelf::Live => {
                    self.browse(Shelf::Guide)
                }
                "tab" | "left" | "escape" => self.in_menu = true,
                "pagedown"
                    if self.library.has_more()
                        || self.on_device.has_more()
                        || self.attached.has_more() =>
                {
                    self.library.next();
                    self.on_device.next();
                    self.attached.next();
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
                    self.detail = self
                        .results()
                        .get(self.selected)
                        .map(|tile| (*tile).clone());
                }
                _ => return,
            }
            self.scroll.scroll_to_item(self.selected + 1);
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
        div()
            .id(id)
            .when(
                self.shelf == Shelf::Sources
                    && !self.in_menu
                    && match id {
                        "libraries-enabled" => self.selected == 0,
                        "live-enabled" => self.selected == 1,
                        "country-none" => self.selected == 2,
                        "country-us" => self.selected == 3,
                        "reload" => {
                            self.selected
                                == bluefin_catalog::free_libraries::sources(Some(
                                    &self.preferences.country,
                                ))
                                .len()
                                    + 4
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
            .rounded_full()
            .px_4()
            .py_2()
            .bg(rgba((ink << 8) | 20))
            .hover(|d| d.bg(rgba((ink << 8) | 40)))
            .when(self.shelf == Shelf::Guide && self.guide.focused(id), |d| {
                d.bg(rgb(PERIWINKLE)).text_color(rgb(NAVY))
            })
            .text_sm()
            .font_weight(FontWeight::SEMIBOLD)
            .relative()
            .when(
                match id {
                    "hero-play" | "detail-activate" => true,
                    "discover-mode" => !self.all_titles,
                    "all-titles-mode" => self.all_titles,
                    _ => false,
                },
                |button| button.child(texture::layer(&self.selection, 1000.)),
            )
            .child(div().relative().child(label.into()))
    }
    fn nav(&self, nav: &Layout, ink: u32, cx: &mut Context<Self>) -> impl IntoElement {
        let tint = |alpha| rgba((ink << 8) | alpha);
        let mut rail = div()
            .id("menu")
            .flex()
            .flex_none()
            .border_1()
            .border_color(tint(51))
            .bg(linear_gradient(
                125.,
                linear_color_stop(tint(32), 0.),
                linear_color_stop(tint(8), 1.),
            ))
            .rounded(px(if nav.top { 36. } else { 24. }))
            .p(px(6.))
            .gap(px(3.));
        let mark = || {
            if ink == NAVY {
                self.light_mark.clone()
            } else {
                self.mark.clone()
            }
        };
        if nav.side {
            rail = rail
                .flex_col()
                .w(px(if nav.compact { 154. } else { 174. }))
                .h_full()
                .child(
                    div()
                        .flex()
                        .gap_2()
                        .items_center()
                        .px_3()
                        .py_3()
                        .font_weight(FontWeight::BOLD)
                        .child(img(mark()).size(px(28.)))
                        .child("Bluefin"),
                );
        } else {
            rail = rail.flex_row().items_center().justify_between().w_full();
        }
        let active = nav.current(self.shelf);
        let focus = self.menu_slot.unwrap_or(active).min(nav.entries.len() - 1);
        for (i, entry) in nav.entries.iter().copied().enumerate() {
            let selected = if self.in_menu {
                i == focus
            } else {
                i == active
            };
            let color = if selected { NAVY } else { ink };
            let (icon, label) = match entry {
                Entry::Page(shelf) => (
                    nav_icon(shelf)
                        .size(px(if nav.side || nav.top { 20. } else { 18. }))
                        .text_color(rgb(color))
                        .into_any_element(),
                    shelf.title(),
                ),
                Entry::Connect => (
                    img(if color == NAVY {
                        self.light_mark.clone()
                    } else {
                        self.mark.clone()
                    })
                    .size(px(24.))
                    .into_any_element(),
                    "Connect",
                ),
            };
            rail = rail.child(
                div()
                    .id(("nav", i))
                    .cursor_pointer()
                    .flex()
                    .items_center()
                    .rounded_full()
                    .h(px(if nav.side && nav.compact { 44. } else { 50. }))
                    .min_w_0()
                    .when(nav.side, |d| d.w_full().px_3().gap_2())
                    .when(nav.top, |d| d.flex_grow(1.).justify_center().gap_2().px_2())
                    .when(!nav.top && !nav.side, |d| {
                        d.flex_1().flex_col().justify_center().gap_1().px_1()
                    })
                    .text_size(px(if nav.top {
                        if nav.compact { 15. } else { 18. }
                    } else if nav.side {
                        15.
                    } else {
                        11.
                    }))
                    .font_weight(FontWeight::SEMIBOLD)
                    .relative()
                    .overflow_hidden()
                    .when(selected, |d| {
                        d.bg(rgb(PERIWINKLE))
                            .text_color(rgb(NAVY))
                            .child(texture::layer(&self.selection, 1000.))
                    })
                    .when(selected && self.in_menu, |d| {
                        d.border_2().border_color(rgb(NAVY))
                    })
                    .when(!selected, |d| d.hover(|d| d.bg(tint(24))))
                    .child(icon)
                    .child(div().relative().whitespace_nowrap().child(label))
                    .on_click(cx.listener(move |this, _, w, cx| {
                        w.focus(&this.focus, cx);
                        this.go_to(entry);
                        this.changed(cx);
                    })),
            );
        }
        rail
    }
    fn artwork(&self, t: &Tile) -> Option<Arc<RenderImage>> {
        match (t.source.as_str(), t.parent.as_deref().unwrap_or(&t.id)) {
            (instance::LIBRARY, _) => self.library.image(t),
            (instance::DEVICE, _) => self.on_device.image(t),
            (plex_source::SOURCE, _) => self.plex.images.get(&t.id).cloned(),
            ("internet-archive", id) => self.editions[editions::index(t.shelf)?]
                .images
                .get(id)
                .cloned(),
            ("blender", "sample-bunny") => Some(self.bunny.clone()),
            ("blender", "sintel") => Some(self.sintel.clone()),
            ("commons", "commons-spring") => Some(self.spring.clone()),
            ("librivox", "book-253") => Some(self.pride.clone()),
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
                    "| Search channels or categories…"
                } else {
                    "Search channels or categories…"
                }
                .to_owned()
            } else if cfg!(target_os = "tvos") {
                "Press Play/Pause to search".to_owned()
            } else if self.shelf == Shelf::YouTube {
                "Search YouTube".to_owned()
            } else if self.shelf == Shelf::Podcasts {
                "Search podcasts".to_owned()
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
        div()
            .id("search-field")
            .relative()
            .flex()
            .items_center()
            .gap_2()
            .rounded_full()
            .px_4()
            .py_3()
            .border_1()
            .border_color(rgba((ink << 8) | if self.searching { 180 } else { 40 }))
            .bg(rgba((ink << 8) | 12))
            .when(
                self.shelf == Shelf::Guide && self.guide.focused("search-field"),
                |d| d.bg(rgb(PERIWINKLE)).text_color(rgb(NAVY)),
            )
            .child(nav_icon(Shelf::Search).size(px(20.)).text_color(rgb(ink)))
            .child(div().flex_1().min_w_0().overflow_hidden().child(text))
            .child(
                gpui::canvas(
                    |_, _, _| (),
                    move |bounds, _, w, cx| {
                        w.handle_input(&focus, ElementInputHandler::new(bounds, entity), cx);
                    },
                )
                .absolute()
                .inset_0()
                .size_full(),
            )
            .on_click(cx.listener(|this, _, w, cx| {
                this.searching = true;
                w.focus(&this.focus, cx);
                this.changed(cx);
            }))
    }
    fn more(&self, ink: u32, cx: &mut Context<Self>) -> impl IntoElement {
        let mut page = div().flex().flex_col().gap_2().child(
            div().text_sm().child("Select a section to open it. Move it with the arrows or press Left and Right on your remote."));
        for (i, shelf) in self.order.iter().copied().enumerate() {
            let selected = self.selected == i && !self.in_menu;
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
                    .rounded_xl()
                    .bg(rgba((ink << 8) | 16))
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
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.go_to(Entry::Page(shelf));
                                this.changed(cx);
                            })),
                    )
                    .when(i > 0, |d| d.child(step(-1, "↑")))
                    .when(i + 1 < self.order.len(), |d| d.child(step(1, "↓"))),
            );
        }
        page
    }
    fn sources(&self, ink: u32, cx: &mut Context<Self>) -> impl IntoElement {
        let p = &self.preferences;
        let mut page = div().flex().flex_col().gap_3()
            .child(div().text_sm().child("Source choices are stored on this device and apply to every title you open."))
            .child(self.button("libraries-enabled", if p.enabled { "Public libraries · On" } else { "Public libraries · Off" }, ink).on_click(cx.listener(|this, _, _, cx| { let mut p = this.preferences.clone(); p.enabled = !p.enabled; this.save_sources(p); this.changed(cx); })))
            .child(self.button("live-enabled", if p.live { "Free live TV & radio · On" } else { "Free live TV & radio · Off" }, ink).on_click(cx.listener(|this, _, _, cx| { let mut p = this.preferences.clone(); p.live = !p.live; this.save_sources(p); this.changed(cx); })))
            .child(div().pt_3().text_xl().font_weight(FontWeight::BOLD).child("Content country"))
            .child(div().text_sm().child("Public-domain book and audiobook sources require a United States content-country selection. Choose the country where you use Bluefin."))
            .child(div().flex().flex_wrap().gap_2()
                .child(self.button("country-none", if p.country == "unselected" { "✓ Not selected" } else { "Not selected" }, ink).on_click(cx.listener(|this, _, _, cx| { let mut p = this.preferences.clone(); p.country = "unselected".into(); this.save_sources(p); this.changed(cx); })))
                .child(self.button("country-us", if p.country == "US" { "✓ United States" } else { "United States" }, ink).on_click(cx.listener(|this, _, _, cx| { let mut p = this.preferences.clone(); p.country = "US".into(); this.save_sources(p); this.changed(cx); })))
                .when(p.country != "unselected" && p.country != "US", |d| d.child(div().px_4().py_2().child(format!("Current: {}", p.country)))))
            .child(div().pt_3().text_xl().font_weight(FontWeight::BOLD).child("Libraries"));
        for (i, source) in bluefin_catalog::free_libraries::sources(Some(&p.country))
            .into_iter()
            .enumerate()
        {
            let id = source.id.clone();
            let on = p.sources.get(&source.id).copied().unwrap_or(true);
            page = page.child(
                div()
                    .id(("source-row", i))
                    .when(self.selected == i + 4 && !self.in_menu, |d| {
                        d.border_2().border_color(rgb(PERIWINKLE))
                    })
                    .flex()
                    .flex_col()
                    .gap_2()
                    .rounded_xl()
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
                                    .rounded_full()
                                    .px_3()
                                    .py_2()
                                    .bg(rgba((ink << 8) | 20))
                                    .child(if on { "On" } else { "Off" })
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        let mut p = this.preferences.clone();
                                        p.sources.insert(id.clone(), !on);
                                        this.save_sources(p);
                                        this.changed(cx);
                                    })),
                            ),
                    )
                    .child(div().text_sm().child(source.description))
                    .when_some(source.eligibility.reason, |d, reason| {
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
        )
    }
    fn discovery(
        &self,
        tiles: &[&Tile],
        compact: bool,
        portrait: bool,
        _ink: u32,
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
        if self.shelf == Shelf::Music && self.creator.is_empty() {
            let mut artists: Vec<(String, usize)> = Vec::new();
            for tile in tiles {
                if let Some((_, count)) =
                    artists.iter_mut().find(|(name, _)| *name == tile.subtitle)
                {
                    *count += 1;
                } else {
                    artists.push((tile.subtitle.clone(), 1));
                }
            }
            let mut row = div()
                .id("artist-shelf")
                .flex()
                .w_full()
                .gap_3()
                .flex_none()
                .min_w_0()
                .overflow_x_scroll()
                .restrict_scroll_to_axis()
                .track_scroll(&self.rails.handle("artists"));
            for (i, (artist, count)) in artists.into_iter().enumerate() {
                let label = artist.clone();
                let initials: String = artist
                    .split_whitespace()
                    .filter_map(|s| s.chars().next())
                    .take(2)
                    .collect();
                row = row.child(
                    div()
                        .id(("artist", i))
                        .flex()
                        .flex_col()
                        .flex_none()
                        .w(px(if portrait { 146. } else { 178. }))
                        .gap_2()
                        .cursor_pointer()
                        .child(
                            div()
                                .relative()
                                .flex()
                                .items_center()
                                .justify_center()
                                .w_full()
                                .h(px(if portrait { 146. } else { 178. }))
                                .rounded(px(24.))
                                .overflow_hidden()
                                .bg(rgb(PERIWINKLE))
                                .child(texture::layer(&self.selection, 24.))
                                .child(
                                    div()
                                        .relative()
                                        .text_size(px(48.))
                                        .line_height(px(60.))
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(rgb(NAVY))
                                        .child(initials),
                                ),
                        )
                        .child(
                            div()
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(artist.clone()),
                        )
                        .child(div().text_sm().child(format!(
                            "{count} {}",
                            if count == 1 { "track" } else { "tracks" }
                        )))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.creator = label.clone();
                            this.all_titles = false;
                            this.selected = 0;
                            this.reset_scroll();
                            this.changed(cx);
                        })),
                );
            }
            page = page
                .child(
                    div()
                        .text_xl()
                        .font_weight(FontWeight::BOLD)
                        .child("Artists"),
                )
                .child(row);
        }
        for (title, rows) in self.grouped(tiles) {
            let rail = self.rails.handle(&title);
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
            let book = surface::is_book(&rows);
            let ideal = surface::card_width(book, compact, portrait);
            let range = surface::visible_range(&rail, rows.len(), ideal);
            let remaining = rows.len() - range.end;
            if range.start > 0 {
                row = row.child(surface::spacer(range.start, ideal));
            }
            for t in &rows[range] {
                let t = *t;
                let action = surface::Target::from(t);
                let secondary = action.clone();
                let width = ideal;
                let height = if book { width } else { width * 0.59 };
                let mut cover = div()
                    .relative()
                    .flex()
                    .flex_col()
                    .justify_between()
                    .w_full()
                    .h(px(height))
                    .rounded_xl()
                    .overflow_hidden()
                    .bg(rgb(PERIWINKLE))
                    .text_color(rgb(NAVY));
                if let Some(art) = self.artwork(t) {
                    cover = cover.child(img(art).size_full().rounded_xl().object_fit(if book {
                        ObjectFit::Contain
                    } else {
                        ObjectFit::Cover
                    }));
                } else {
                    cover = cover
                        .when_some(self.previews.visible(t, cx), |d, layer| d.child(layer))
                        .child(texture::layer(&self.selection, 12.))
                        .child(
                            div()
                                .relative()
                                .flex()
                                .flex_1()
                                .items_center()
                                .justify_center()
                                .p_3()
                                .child(
                                    nav_icon(t.shelf)
                                        .size(px(if book { 42. } else { 38. }))
                                        .text_color(rgb(NAVY)),
                                ),
                        )
                        .child(
                            div()
                                .absolute()
                                .top_2()
                                .left_3()
                                .right_3()
                                .text_xs()
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(t.source_title.clone()),
                        );
                }
                let direct = matches!(
                    t.action,
                    Action::Play | Action::Browse | Action::Chapters | Action::Read
                );
                let control = if direct {
                    div().id("shelf-info").size(px(44.)).flex().items_center().justify_center().rounded_full()
                        .child(gpui::svg()
                            .data(br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><circle cx="12" cy="12" r="9" fill="none" stroke="black" stroke-width="1.8"/><path d="M12 11v6M12 7v.3" stroke="black" stroke-width="2.2" stroke-linecap="round"/></svg>"#)
                            .size(px(23.)).text_color(rgb(SILVER)))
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
                cover = cover.child(
                    control
                        .absolute()
                        .bottom_2()
                        .right_2()
                        .bg(rgba((NAVY << 8) | 215))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            this.select_target(&secondary, direct, cx);
                            this.changed(cx);
                        })),
                );
                row = row.child(
                    div()
                        .id(action.element_id())
                        .relative()
                        .when(
                            !self.in_menu && self.rail_focus.as_ref().is_some_and(|f| f.matches(t)),
                            |d| d.bg(rgb(PERIWINKLE)).text_color(rgb(NAVY)).rounded_xl(),
                        )
                        .flex()
                        .flex_col()
                        .flex_none()
                        .w(px(width))
                        .gap_2()
                        .cursor_pointer()
                        .child(cover)
                        .child(
                            div()
                                .font_weight(FontWeight::SEMIBOLD)
                                .w_full()
                                .min_w_0()
                                .overflow_hidden()
                                .text_ellipsis()
                                .line_height(px(22.))
                                .child(t.title.clone()),
                        )
                        .child(
                            div()
                                .w_full()
                                .min_w_0()
                                .overflow_hidden()
                                .text_ellipsis()
                                .text_sm()
                                .child(if t.shelf == Shelf::Live {
                                    t.category.clone()
                                } else {
                                    t.subtitle.clone()
                                }),
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.select_target(&action, !direct, cx);
                            this.changed(cx);
                        })),
                );
            }
            if remaining > 0 {
                row = row.child(surface::spacer(remaining, ideal));
            }
            page = page
                .child(
                    div()
                        .text_xl()
                        .line_height(px(30.))
                        .font_weight(FontWeight::BOLD)
                        .child(title),
                )
                .child(row);
        }
        page
    }
    fn library(
        &self,
        compact: bool,
        portrait: bool,
        top: bool,
        ink: u32,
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
            .gap_3()
            .px_2();
        let mut header = div().flex().flex_col().flex_none().gap_3().pb_2();
        let title = if self.shelf == Shelf::Settings {
            self.settings.title()
        } else if !self.creator.is_empty() {
            self.creator.as_str()
        } else {
            self.parent
                .as_ref()
                .map_or(self.shelf.title(), |t| t.title.as_str())
        };
        let home = self.shelf == Shelf::Home && self.parent.is_none();
        if !top
            || self.parent.is_some()
            || !self.creator.is_empty()
            || matches!(self.shelf, Shelf::Settings | Shelf::Sources | Shelf::More)
        {
            header = header.child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_size(px(if compact { 28. } else { 36. }))
                            .line_height(px(if compact { 38. } else { 46. }))
                            .font_weight(FontWeight::BOLD)
                            .child(title.to_owned()),
                    )
                    .when(home && !top, |d| {
                        d.child(
                            self.button("local-setup", "Connect", ink)
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.open_instance();
                                    this.changed(cx);
                                })),
                        )
                    })
                    .when(home && !portrait, |d| {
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
                    .when(
                        !top && !matches!(
                            self.shelf,
                            Shelf::Search | Shelf::YouTube | Shelf::Podcasts
                        ) && self.shelf != Shelf::More
                            && self.shelf != Shelf::Settings
                            && self.shelf != Shelf::Sources
                            && self.shelf != Shelf::Guide,
                        |d| {
                            d.child(self.button("search", "Search", ink).on_click(cx.listener(
                                |this, _, _, cx| {
                                    this.browse(Shelf::Search);
                                    this.changed(cx);
                                },
                            )))
                        },
                    ),
            );
        }
        if self.shelf == Shelf::Settings {
            return list.child(header).child(self.settings_view(ink, cx));
        }
        if self.shelf == Shelf::More {
            return list
                .child(header)
                .when(!self.error.is_empty(), |d| d.child(self.error.clone()))
                .child(self.more(ink, cx));
        }
        if self.shelf == Shelf::Guide {
            return div()
                .id("guide")
                .flex()
                .flex_col()
                .flex_1()
                .min_h_0()
                .min_w_0()
                .child(self.guide_view(portrait, ink, cx));
        }
        if self.shelf == Shelf::Sources {
            return list
                .child(header)
                .when(!self.error.is_empty(), |d| d.child(self.error.clone()))
                .child(self.sources(ink, cx));
        }
        let filtered = self.results();
        if self.shelf == Shelf::Search && !self.requests.status.is_empty() {
            header = header.child(div().text_sm().child(self.requests.status.clone()));
        }
        if self.shelf == Shelf::Podcasts && !self.podcasts.status.is_empty() {
            header = header.child(div().text_sm().child(self.podcasts.status.clone()));
        }
        if self.shelf == Shelf::YouTube && !self.youtube.status.is_empty() {
            header = header.child(div().text_sm().child(self.youtube.status.clone()));
        }
        if matches!(self.shelf, Shelf::Search | Shelf::YouTube | Shelf::Podcasts)
            && self.parent.is_none()
        {
            header = header.child(self.search_field(ink, cx));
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
        if self.library.busy() || self.on_device.busy() {
            header = header.child(div().text_sm().child("Loading your library…"));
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
        if self.library.has_more() || self.on_device.has_more() || self.attached.has_more() {
            header = header.child(
                div().flex().child(
                    self.button("next-library", "Load more from your library", ink)
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.library.next();
                            this.on_device.next();
                            this.attached.next();
                            this.changed(cx)
                        })),
                ),
            );
        }
        if !self.attached.error.is_empty() {
            header = header.child(
                self.button(
                    "attached-retry",
                    format!("{}  Retry", self.attached.error),
                    ink,
                )
                .on_click(cx.listener(|this, _, _, cx| {
                    this.attached.retry();
                    this.changed(cx);
                })),
            );
        }
        if !self.attached.connected
            && self.library.session.is_none()
            && self.plex.server.is_none()
            && matches!(
                self.shelf,
                Shelf::Collections | Shelf::Series | Shelf::Sports
            )
        {
            header = header.child(
                div()
                    .flex()
                    .child(self.button("add-library", "Bluefin Connect", ink).on_click(
                        cx.listener(|this, _, _, cx| {
                            this.open_instance();
                            this.changed(cx)
                        }),
                    )),
            );
        }
        if !self.creator.is_empty() {
            header = header.child(self.button("back-artist", "‹ All artists", ink).on_click(
                cx.listener(|this, _, _, cx| {
                    this.creator.clear();
                    this.all_titles = false;
                    this.selected = 0;
                    this.changed(cx);
                }),
            ));
        }
        if !home && self.parent.is_none() && self.shelf != Shelf::Search {
            header = header.child(
                div()
                    .flex()
                    .gap_2()
                    .child(
                        self.button("discover-mode", "Discover", ink)
                            .when(!self.all_titles, |d| {
                                d.bg(rgb(PERIWINKLE)).text_color(rgb(NAVY))
                            })
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.all_titles = false;
                                this.sort = Sort::Featured;
                                this.selected = 0;
                                this.changed(cx);
                            })),
                    )
                    .child(
                        self.button("all-titles-mode", "All titles", ink)
                            .when(self.all_titles, |d| {
                                d.bg(rgb(PERIWINKLE)).text_color(rgb(NAVY))
                            })
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.all_titles = true;
                                this.selected = 0;
                                this.changed(cx);
                            })),
                    ),
            );
        }
        if self.parent.is_some() {
            header = header
                .child(
                    self.button("back-books", "‹ Back", ink)
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.up_folder();
                            this.changed(cx);
                        })),
                )
                .child(
                    div().text_sm().child(
                        self.parent
                            .as_ref()
                            .map(|t| t.subtitle.clone())
                            .unwrap_or_default(),
                    ),
                );
        } else if !home || self.all_titles {
            let mut categories = Vec::new();
            for item in self.items.iter().chain(&self.podcasts.rows).filter(|t| {
                t.parent.is_none()
                    && (self.shelf == Shelf::Home
                        || self.shelf == Shelf::Search
                        || t.shelf == self.shelf)
            }) {
                if !categories.contains(&item.category.as_str()) {
                    categories.push(item.category.as_str());
                }
            }
            if categories.len() > 1 && (self.shelf != Shelf::Home || self.all_titles) {
                let mut chips = div().flex().flex_wrap().gap_2();
                for (i, label) in std::iter::once("All").chain(categories).enumerate() {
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
                            .bg(if active {
                                rgba((PERIWINKLE << 8) | 210)
                            } else {
                                wash
                            })
                            .when(active, |d| d.text_color(rgb(NAVY)))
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
            let source_label = if self.source.is_empty() {
                "All sources".to_owned()
            } else {
                self.items
                    .iter()
                    .find(|t| t.source == self.source)
                    .map_or(self.source.clone(), |t| t.source_title.clone())
            };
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
                                    for item in this.items.iter().filter(|t| {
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
            && self.parent.is_none()
            && self.preferences.source_enabled("internet-archive")
        {
            let page = &self.editions[i];
            let mut topics = div()
                .id("edition-subjects")
                .w_full()
                .flex()
                .gap_2()
                .flex_none()
                .min_w_0()
                .overflow_x_scroll()
                .restrict_scroll_to_axis()
                .track_scroll(&self.rails.handle("subjects"));
            for (n, topic) in editions::TOPICS.into_iter().enumerate() {
                let active = page.topic == topic;
                topics = topics.child(
                    div()
                        .id(("subject", n))
                        .flex_none()
                        .px_3()
                        .py_2()
                        .cursor_pointer()
                        .rounded_full()
                        .text_sm()
                        .bg(if active {
                            rgba((PERIWINKLE << 8) | 255)
                        } else {
                            wash
                        })
                        .when(active, |d| d.text_color(rgb(NAVY)))
                        .child(if n == 0 { "All subjects" } else { topic })
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if this.editions[i].topic == topic {
                                return;
                            }
                            this.items.retain(|t| {
                                t.source != "internet-archive" || t.shelf != this.shelf
                            });
                            this.editions[i] = Default::default();
                            this.editions[i].topic = topic;
                            this.selected = 0;
                            this.source.clear();
                            this.reset_scroll();
                            this.changed(cx);
                        })),
                );
            }
            header = header.child(topics);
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
        let discovery = !self.all_titles && self.shelf != Shelf::Search && self.parent.is_none();
        let hero = discovery
            && matches!(
                self.shelf,
                Shelf::Home | Shelf::Movies | Shelf::Series | Shelf::Books | Shelf::Audiobooks
            )
            && self.query.is_empty()
            && self.category.is_empty()
            && self.source.is_empty()
            && self.sort == Sort::Featured;
        if hero {
            if let Some(first) = filtered.first().filter(|t| t.action != Action::Open) {
                let edition = editions::index(first.shelf).is_some();
                let art_height = px(if edition {
                    185.
                } else if portrait {
                    188.
                } else if compact {
                    215.
                } else {
                    280.
                });
                {
                    let tile = surface::Target::from(*first);
                    let detail = tile.clone();
                    header = header.child(
                        div()
                            .id("hero")
                            .relative()
                            .flex()
                            .rounded(px(22.))
                            .overflow_hidden()
                            .bg(wash)
                            .when(portrait, |d| d.flex_col_reverse())
                            .gap_3()
                            .items_center()
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .flex_1()
                                    .min_w_0()
                                    .p_4()
                                    .gap_3()
                                    .child(
                                        div()
                                            .text_size(px(if compact { 28. } else { 42. }))
                                            .line_height(px(if compact { 36. } else { 50. }))
                                            .font_weight(FontWeight::BOLD)
                                            .line_clamp(2)
                                            .text_ellipsis()
                                            .child(first.title.clone()),
                                    )
                                    .child(div().text_sm().line_clamp(2).text_ellipsis().child(
                                        if edition
                                            || (compact && !portrait)
                                            || first.category == "Episode"
                                            || first.description.trim().is_empty()
                                        {
                                            first.subtitle.clone()
                                        } else {
                                            first
                                                .description
                                                .split_inclusive(". ")
                                                .next()
                                                .unwrap_or("")
                                                .trim()
                                                .to_owned()
                                        },
                                    ))
                                    .child(
                                        div()
                                            .flex()
                                            .gap_2()
                                            .flex_wrap()
                                            .child(
                                                self.button(
                                                    "hero-play",
                                                    if first.source_title == "Continue Watching"
                                                        && first.action == Action::Play
                                                    {
                                                        "Resume"
                                                    } else {
                                                        first.action.label()
                                                    },
                                                    ink,
                                                )
                                                .bg(rgb(PERIWINKLE))
                                                .text_color(rgb(NAVY))
                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                    this.select_target(&tile, false, cx);
                                                    this.changed(cx);
                                                })),
                                            )
                                            .child(
                                                self.button("hero-details", "Details", ink)
                                                    .on_click(cx.listener(
                                                        move |this, _, _, cx| {
                                                            this.select_target(&detail, true, cx);
                                                            this.changed(cx);
                                                        },
                                                    )),
                                            ),
                                    ),
                            )
                            .child(
                                div()
                                    .relative()
                                    .overflow_hidden()
                                    .rounded(px(22.))
                                    .when(portrait, |d| d.w_full())
                                    .when(!portrait, |d| d.w(gpui::relative(0.49)))
                                    .h(art_height)
                                    .flex_none()
                                    .map(|box_| match self.artwork(first) {
                                        Some(art) => box_.child(
                                            img(art)
                                                .absolute()
                                                .top_0()
                                                .left_0()
                                                .w_full()
                                                .h(art_height)
                                                .rounded(px(22.))
                                                .object_fit(if edition {
                                                    ObjectFit::Contain
                                                } else {
                                                    ObjectFit::Cover
                                                }),
                                        ),
                                        None => box_
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .bg(wash)
                                            .when_some(
                                                self.previews.visible(first, cx),
                                                |d, layer| d.child(layer),
                                            )
                                            .child(
                                                nav_icon(first.shelf)
                                                    .size(px(52.))
                                                    .text_color(rgb(ink)),
                                            ),
                                    }),
                            ),
                    );
                }
            }
        }
        if filtered.is_empty()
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
        if discovery && !filtered.is_empty() {
            return list
                .child(self.discovery(&filtered, compact, portrait, ink, cx))
                .children(more_editions);
        }
        let mut previous = None;
        for (index, item) in filtered.iter().enumerate() {
            let selected = index == self.selected && !self.in_menu && !self.searching;
            let mut block = div()
                .id(("block", index))
                .flex()
                .flex_col()
                .flex_none()
                .gap_2();
            if previous != Some(item.shelf)
                && (self.shelf == Shelf::Home || self.shelf == Shelf::Search)
                && self.sort == Sort::Featured
            {
                block = block.child(
                    div()
                        .pt_3()
                        .text_xl()
                        .font_weight(FontWeight::BOLD)
                        .child(item.shelf.title()),
                );
            }
            previous = Some(item.shelf);
            let tile = surface::Target::from(*item);
            let action_tile = tile.clone();
            let mut row = div()
                .id(("title", index))
                .cursor_pointer()
                .flex()
                .items_center()
                .gap_3()
                .rounded_xl()
                .p_3()
                .bg(wash)
                .when(selected, |d| {
                    d.bg(rgba((PERIWINKLE << 8) | 190)).text_color(rgb(NAVY))
                })
                .when(!selected, |d| d.hover(|d| d.bg(rgba((ink << 8) | 28))));
            if let Some(art) = self.artwork(item) {
                row = row.child(
                    img(art)
                        .w(px(if portrait { 58. } else { 84. }))
                        .h(px(54.))
                        .object_fit(ObjectFit::Cover)
                        .rounded_md(),
                );
            } else {
                row = row.child(
                    div()
                        .flex()
                        .items_center()
                        .justify_center()
                        .w(px(if portrait { 58. } else { 84. }))
                        .h(px(54.))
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
            row = row
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_1()
                        .min_w_0()
                        .gap_1()
                        .child(
                            div()
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(item.title.clone()),
                        )
                        .child(div().text_sm().child(if item.shelf == Shelf::Live {
                            item.category.clone()
                        } else {
                            item.subtitle.clone()
                        }))
                        .when(!portrait, |d| {
                            d.child(div().text_xs().child(item.source_title.clone()))
                        }),
                )
                .child(
                    self.button(
                        "activate",
                        if item.source == requests::SOURCE {
                            "Details"
                        } else {
                            item.action.label()
                        },
                        ink,
                    )
                    .px_3()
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
        list.children(more_editions).child(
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
    fn detail(&self, ink: u32, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.detail.as_ref().unwrap();
        let tile = t.clone();
        let url = t.source_url.clone();
        div()
            .id("detail")
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .restrict_scroll_to_axis()
            .gap_4()
            .p_3()
            .child(
                div().flex().child(
                    self.button("close-detail", "‹ Back to library", ink)
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.detail = None;
                            this.changed(cx);
                        })),
                ),
            )
            .when_some(self.artwork(t), |d, art| {
                d.child(
                    img(art)
                        .w_full()
                        .h(px(240.))
                        .object_fit(ObjectFit::Contain)
                        .rounded_xl(),
                )
            })
            .child(
                div()
                    .text_3xl()
                    .font_weight(FontWeight::BOLD)
                    .child(t.title.clone()),
            )
            .child(div().child(t.subtitle.clone()))
            .child(
                div()
                    .text_sm()
                    .child(format!("{} · {}", t.category, t.source_title)),
            )
            .child(div().child(t.description.clone()))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_2()
                    .when(self.tv_details(t) && !self.airing_now(t), |d| {
                        d.child(self.recording_controls(t, ink, cx))
                    })
                    .when(!self.tv_details(t) || self.airing_now(t), |d| {
                        d.child(
                            self.button("detail-activate", t.action.label(), ink)
                                .bg(rgb(PERIWINKLE))
                                .text_color(rgb(NAVY))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.activate(tile.clone(), cx);
                                    this.changed(cx);
                                })),
                        )
                    })
                    .when(!url.is_empty(), |d| {
                        d.child(
                            self.button(
                                "detail-source",
                                if t.shelf == Shelf::Live {
                                    "Broadcaster & schedule ↗"
                                } else {
                                    "Open source ↗"
                                },
                                ink,
                            )
                            .on_click(move |_, _, cx| cx.open_url(&url)),
                        )
                    }),
            )
            .child(div().text_sm().child(t.credit.clone()))
    }
    fn reader(&self, ink: u32, cx: &mut Context<Self>) -> impl IntoElement {
        let reader = self.reader.as_ref().unwrap();
        let url = reader.tile.source_url.clone();
        let mut view = div().flex().flex_col().flex_1().min_h_0().gap_3().child(
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap_2()
                .child(
                    self.button("close-reader", "‹ Library", ink)
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.reader = None;
                            this.changed(cx);
                        })),
                )
                .child(
                    div()
                        .flex_1()
                        .font_weight(FontWeight::BOLD)
                        .child(reader.tile.title.clone()),
                )
                .child(
                    self.button("reader-source", "Open source ↗", ink)
                        .on_click(move |_, _, cx| cx.open_url(&url)),
                ),
        );
        if reader.pending.is_some() {
            return view.child(div().p_4().child("Loading the complete reviewed edition…"));
        }
        if !self.error.is_empty() {
            view = view.child(div().p_3().child(self.error.clone()));
        }
        if let Some(text) = reader.pages.get(reader.page) {
            view = view
                .child(
                    div()
                        .id("book-text")
                        .flex_1()
                        .min_h_0()
                        .overflow_y_scroll()
                        .restrict_scroll_to_axis()
                        .track_scroll(&self.scroll)
                        .px_4()
                        .py_3()
                        .text_size(px(18.))
                        .line_height(px(29.))
                        .child(text.clone()),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap_2()
                        .child(
                            self.button("previous-page", "‹ Previous", ink)
                                .when(reader.page == 0, |d| d.opacity(0.4))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    let r = this.reader.as_mut().unwrap();
                                    r.page = r.page.saturating_sub(1);
                                    this.reset_scroll();
                                    this.changed(cx);
                                })),
                        )
                        .child(div().text_sm().child(format!(
                            "{} / {}",
                            reader.page + 1,
                            reader.pages.len()
                        )))
                        .child(
                            self.button("next-page", "Next ›", ink)
                                .when(reader.page + 1 == reader.pages.len(), |d| d.opacity(0.4))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    let r = this.reader.as_mut().unwrap();
                                    r.page = (r.page + 1).min(r.pages.len() - 1);
                                    this.reset_scroll();
                                    this.changed(cx);
                                })),
                        ),
                )
                .child(div().text_xs().child(reader.tile.credit.clone()));
        }
        view
    }
    fn playback(&mut self, w: &mut Window, cx: &mut Context<Self>) -> gpui::Div {
        if let Some(page) = self.podcast_playback(w, cx) {
            return page;
        }
        if let Some(sing) = self.sing_playback(w, cx) {
            return sing;
        }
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
        let tile = self.playing.as_ref().unwrap();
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
                            this.changed(cx);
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
                        this.changed(cx);
                    })),
            );
        }

        if let Some(parent) = tile.parent.as_ref() {
            let siblings: Vec<_> = self
                .items
                .iter()
                .filter(|t| t.source == tile.source && t.parent.as_ref() == Some(parent))
                .collect();
            if let Some(index) = siblings.iter().position(|t| t.id == tile.id) {
                let mut chapters = div().flex().flex_wrap().items_center().gap_3();
                if index > 0 {
                    let previous = siblings[index - 1].clone();
                    chapters = chapters.child(
                        self.button("previous-chapter", "‹ Previous chapter", SILVER)
                            .on_click(cx.listener(move |this, _, w, cx| {
                                this.stop(w);
                                this.activate(previous.clone(), cx);
                                this.changed(cx);
                            })),
                    );
                }
                chapters = chapters.child(div().text_sm().child(format!(
                    "Chapter {} of {}",
                    index + 1,
                    siblings.len()
                )));
                if index + 1 < siblings.len() {
                    let next = siblings[index + 1].clone();
                    chapters = chapters.child(
                        self.button("next-chapter", "Next chapter ›", SILVER)
                            .on_click(cx.listener(move |this, _, w, cx| {
                                this.stop(w);
                                this.activate(next.clone(), cx);
                                this.changed(cx);
                            })),
                    );
                }
                view = view.child(chapters);
            }
        }
        view
    }
}
impl Render for Bluefin {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.synchronize(cx);
        self.pairing_tick(w, cx);
        let dark = matches!(
            self.appearance.unwrap_or_else(|| w.appearance()),
            WindowAppearance::Dark | WindowAppearance::VibrantDark
        );
        let (canvas, ink) = if dark { (NAVY, SILVER) } else { (SILVER, NAVY) };
        let size = w.viewport_size();
        let nav = Layout::new(
            &self.order,
            size.width.into(),
            size.height.into(),
            self.television,
        );
        let side = nav.side;
        let compact = nav.compact;
        let root = div()
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::key))
            .size_full()
            .overflow_hidden()
            .flex()
            .bg(rgb(canvas))
            .text_color(rgb(ink))
            .gap_3()
            .p(px(if compact {
                10.
            } else if nav.top {
                32.
            } else {
                22.
            }))
            .when(cfg!(target_family = "wasm"), |d| d.font_family("Ubuntu"));
        if self.player.is_some() {
            return root.child(self.playback(w, cx));
        }
        let material = self.materials[dark as usize]
            .get_or_init(|| decode(if dark { texture::NAVY } else { texture::SILVER }));
        let root = root.relative().child(texture::layer(material, 0.));
        let menu = self.nav(&nav, ink, cx).into_any_element();
        let page = if self.reader.is_some() {
            self.reader(ink, cx).into_any_element()
        } else if self
            .detail
            .as_ref()
            .is_some_and(|t| t.source == requests::SOURCE)
        {
            self.request_page(ink, cx).into_any_element()
        } else if self.detail.is_some() {
            self.detail(ink, cx).into_any_element()
        } else if self.shelf == Shelf::Sports {
            self.sports_page(size.width.into(), ink, cx)
                .into_any_element()
        } else {
            self.library(compact, size.width < px(580.), nav.top, ink, cx)
                .into_any_element()
        };
        if side {
            root.flex_row().child(menu).child(page)
        } else if nav.top {
            root.flex_col().child(menu).child(page)
        } else {
            root.flex_col().child(page).child(menu)
        }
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
    announce_device();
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
    for (name, width, height, tv, shelf) in [
        ("desktop", 1180., 760., false, Shelf::Home),
        ("laptop-1x", 1180., 760., false, Shelf::Home),
        ("phone-3x-dark", 390., 844., false, Shelf::Home),
        ("phone", 390., 844., false, Shelf::Home),
        ("tv", 1280., 720., true, Shelf::Home),
        ("landscape", 844., 390., false, Shelf::Home),
        ("dark", 844., 390., false, Shelf::Home),
        ("desktop-dark", 1180., 760., false, Shelf::Home),
        ("tv-dark", 1280., 720., true, Shelf::Home),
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
        ("music-phone", 390., 844., false, Shelf::Music),
        ("all-books", 1180., 760., false, Shelf::Books),
        ("live", 1180., 760., false, Shelf::Live),
        ("guide", 1180., 760., false, Shelf::Guide),
        ("guide-public-dark", 1280., 720., true, Shelf::Guide),
        ("guide-tv-dark", 1280., 720., true, Shelf::Guide),
        ("guide-phone", 390., 844., false, Shelf::Guide),
        ("more-phone", 390., 844., false, Shelf::More),
        ("sources-phone", 390., 844., false, Shelf::Sources),
        ("search-phone", 390., 844., false, Shelf::Search),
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
        let image = app.capture_screenshot(handle.into()).unwrap();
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
        let top = (0..image.width()).flat_map(|x| (0..6).map(move |y| (x, y)));
        let left = (0..image.height()).flat_map(|y| (0..6).map(move |x| (x, y)));
        for (x, y) in top.chain(left) {
            assert_eq!(
                &image.get_pixel(x, y).0[..3],
                &field.get_pixel(x % field.width(), y % field.height()).0,
                "{name} changed the texture at {x},{y}"
            );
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
        image.save(folder.join(format!("{name}.png"))).unwrap();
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
            assert_eq!(root.settings.title(), "Bluefin Connect");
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
