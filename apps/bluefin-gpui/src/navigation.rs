use super::*;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Entry {
    Page(Shelf),
    Connect,
}

pub struct Layout {
    pub side: bool,
    pub top: bool,
    pub compact: bool,
    label_width: f32,
    pub entries: Vec<Entry>,
}

#[cfg(any(target_os = "tvos", test))]
const TOOLS: [Entry; 4] = [
    Entry::Page(Shelf::More),
    Entry::Page(Shelf::Search),
    Entry::Page(Shelf::Settings),
    Entry::Connect,
];

#[cfg(any(target_os = "tvos", test))]
#[derive(Default)]
pub(super) struct Sidebar {
    tools: Vec<usize>,
    preview: Option<(usize, Vec<Entry>)>,
}

#[cfg(any(target_os = "tvos", test))]
impl Sidebar {
    pub fn moving(&self) -> bool {
        self.preview.is_some()
    }

    // The primary section order is also edited in More. Keep utility positions
    // separately so moving Search or Connect never evicts a library section.
    pub fn apply(&self, nav: &mut Layout) {
        if let Some((_, entries)) = &self.preview {
            nav.entries.clone_from(entries);
            return;
        }
        // Old layouts persisted More, Search and Connect. Insert Settings
        // before Connect without discarding the other saved positions.
        if let &[more, search, connect] = self.tools.as_slice()
            && TOOLS.iter().all(|e| nav.entries.contains(e))
            && [more, search, connect]
                .iter()
                .all(|&i| i < nav.entries.len())
            && more != search
            && more != connect
            && search != connect
        {
            let mut slots = vec![(more, TOOLS[0]), (search, TOOLS[1]), (connect, TOOLS[3])];
            if let Some(free) = (0..nav.entries.len())
                .rev()
                .find(|i| ![more, search, connect].contains(i))
            {
                let reserved = if free < connect { connect - 1 } else { connect };
                for (i, _) in &mut slots {
                    if free < *i {
                        *i -= 1;
                    }
                    if *i >= reserved {
                        *i += 1;
                    }
                }
                slots.push((reserved, TOOLS[2]));
            }
            slots.sort_by_key(|&(i, _)| i);
            nav.entries.retain(|e| !TOOLS.contains(e));
            for (i, tool) in slots {
                nav.entries.insert(i, tool);
            }
            return;
        }
        if self.tools.len() != TOOLS.len() || !TOOLS.iter().all(|e| nav.entries.contains(e)) {
            return;
        }
        let mut slots: Vec<_> = self.tools.iter().copied().zip(TOOLS).collect();
        slots.sort_by_key(|&(i, _)| i);
        if slots.iter().any(|&(i, _)| i >= nav.entries.len())
            || slots.windows(2).any(|p| p[0].0 == p[1].0)
        {
            return;
        }
        nav.entries.retain(|e| !TOOLS.contains(e));
        for (i, tool) in slots {
            nav.entries.insert(i, tool);
        }
    }

    fn drop_order(entries: &[Entry], order: &[Shelf]) -> (Vec<Shelf>, Vec<usize>) {
        let tools = TOOLS
            .iter()
            .filter_map(|e| entries.iter().position(|v| v == e))
            .collect();
        let mut visible = entries.iter().filter_map(|e| match e {
            Entry::Page(s) if !TOOLS.contains(e) => Some(*s),
            _ => None,
        });
        let mut next = order.to_vec();
        for slot in &mut next {
            let entry = Entry::Page(*slot);
            if !TOOLS.contains(&entry) && entries.contains(&entry) {
                *slot = visible.next().unwrap();
            }
        }
        (next, tools)
    }
}

#[cfg(target_os = "tvos")]
impl Sidebar {
    pub fn load() -> Self {
        Self {
            tools: television::load_preferences()
                .map(|p| p.gpui_tv_tools)
                .unwrap_or_default(),
            ..Self::default()
        }
    }
}

#[cfg(target_os = "tvos")]
impl Bluefin {
    pub(super) fn move_sidebar_key(&mut self, input: &str, slot: usize, nav: &Layout) -> bool {
        let Some((origin, entries)) = &mut self.sidebar.preview else {
            if input != "i" {
                return false;
            }
            self.sidebar.preview = Some((slot, nav.entries.clone()));
            self.menu_slot = Some(slot);
            return true;
        };
        match input {
            "up" | "down" => {
                let to = if input == "up" {
                    slot.saturating_sub(1)
                } else {
                    (slot + 1).min(entries.len() - 1)
                };
                entries.swap(slot, to);
                self.menu_slot = Some(to);
            }
            "escape" => {
                self.menu_slot = Some(*origin);
                self.sidebar.preview = None;
            }
            "enter" | "i" => {
                let (next, tools) = Sidebar::drop_order(entries, &self.order);
                let result = television::load_preferences().and_then(|mut prefs| {
                    prefs.tab_order = next.iter().map(|s| s.title().to_owned()).collect();
                    prefs.gpui_tv_tools = tools.clone();
                    television::save_preferences(&prefs)
                });
                match result {
                    Ok(()) => {
                        self.sidebar.tools = tools;
                        self.order = next;
                        self.error.clear();
                    }
                    Err(e) => {
                        self.menu_slot = Some(*origin);
                        self.error = e;
                    }
                }
                self.sidebar.preview = None;
            }
            _ => {}
        }
        true
    }
}

impl Layout {
    pub fn new(order: &[Shelf], width: f32, height: f32, top_bar: bool) -> Self {
        Self::for_device(order, width, height, top_bar, cfg!(target_os = "tvos"))
    }

    fn for_device(order: &[Shelf], width: f32, height: f32, top_bar: bool, apple_tv: bool) -> Self {
        let compact = width < 940. || height < 540.;
        let top = !apple_tv && top_bar && width > height && width >= 650.;
        // A phone keyboard can turn the visual viewport into a short, wide
        // rectangle. A sidebar must still leave room for the full content pane.
        // A coarse pointer keeps the same four touch targets in both
        // orientations. Wide desktop windows retain their vertical rail.
        let side = apple_tv
            || (!top
                && width >= 600.
                && width > height
                && height >= 265.
                && !search_input::touch_first());
        let count = if side {
            // Reserve the wordmark, rail insets and the overflow button.
            let overhead = if compact { 98. } else { 126. };
            let stride = if compact { 47. } else { 53. };
            (((height - overhead) / stride) as usize).clamp(2, if apple_tv { 12 } else { 11 }) - 1
        } else if top {
            // Icons and labels sit beside each other on a TV. Even the longest
            // labels need to fit after moving Audiobooks into the first slot.
            ((width - 380.) / 145.).floor().clamp(2., 9.) as usize
        } else {
            4
        };
        // Keep utility destinations reachable away from the Home header
        // in the same wide rail without increasing its measured height.
        let pin_tools = top || (apple_tv && count >= 4);
        let count = if pin_tools && side { count - 3 } else { count };
        let mut entries: Vec<_> = order
            .iter()
            .copied()
            .filter(|s| *s != Shelf::Settings && !(pin_tools && *s == Shelf::Search))
            .take(count)
            .map(Entry::Page)
            .collect();
        entries.push(Entry::Page(Shelf::More));
        if pin_tools {
            entries.push(Entry::Page(Shelf::Search));
            if apple_tv {
                entries.push(Entry::Page(Shelf::Settings));
            }
            entries.push(Entry::Connect);
        }
        Self {
            side,
            top,
            compact,
            label_width: (width.min(600.) - 32.) / entries.len() as f32 - 4.,
            entries,
        }
    }

    pub(super) fn tab_label_size(&self, shelf: Shelf) -> f32 {
        // Allow the complete name to fit the four equal hit regions on a
        // narrow phone. The ellipsis remains a separate stationary target.
        if shelf == Shelf::Audiobooks {
            (self.label_width / 5.9).clamp(9., 11.)
        } else {
            11.
        }
    }

    pub fn label(&self, shelf: Shelf) -> &'static str {
        if !self.side && !self.top {
            match shelf {
                Shelf::Series if self.label_width < 58. => return "Shows",
                Shelf::Collections if self.label_width < 69. => return "Sets",
                Shelf::Podcasts if self.label_width < 55. => return "Pods",
                Shelf::YouTube if self.label_width < 51. => return "Videos",
                _ => {}
            }
        }
        shelf.title()
    }

    pub fn current(&self, shelf: Shelf) -> usize {
        let active = if shelf == Shelf::Live {
            Shelf::Guide
        } else {
            shelf
        };
        self.entries
            .iter()
            .position(|e| *e == Entry::Page(active))
            .or_else(|| {
                self.entries
                    .iter()
                    .position(|e| *e == Entry::Page(Shelf::More))
            })
            .unwrap_or(0)
    }
}

impl Bluefin {
    // When all sources are disabled or empty, public catalog
    // search works before pairing. Keep folders, filters and retries intact.
    pub(super) fn needs_library(&self) -> bool {
        (self.shelf.cinema() || (self.shelf == Shelf::Collections && self.world_shelf().is_none()))
            && self.parent.is_none()
            && self.source.is_empty()
            && self.category.is_empty()
            && self.query.is_empty()
            && !self.attached.connected
            && self.library.session.is_none()
            && self.plex.server.is_none()
            && !self.library.busy()
            && !self.on_device.busy()
            && self.attached.error.is_empty()
            && self.library.error.is_empty()
            && self.on_device.error.is_empty()
            && self.plex.error.is_empty()
            && self.error.is_empty()
    }

    pub(super) fn library_choice(&mut self, index: usize) {
        self.in_menu = false;
        self.menu_slot = None;
        match index {
            0 if self.preferences.source_enabled("wikimedia") => {
                let scope = search::Scope::Media(self.shelf);
                self.browse(Shelf::Search);
                self.finder.scope = scope;
            }
            0 => self.browse(Shelf::Sources),
            1 => self.open_instance(),
            _ => self.open_library_sources(),
        }
    }

    pub(super) fn library_start(
        &self,
        stage: cinema::Stage,
        ink: u32,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let lookup = if !self.preferences.source_enabled("wikimedia") {
            "Set up public search"
        } else {
            match self.shelf {
                Shelf::Series => "Search TV shows",
                Shelf::Movies => "Search movies",
                _ => "Search franchises",
            }
        };
        let caption = match self.shelf {
            Shelf::Series => {
                "Find a TV show by name, or connect your library to browse and play shows."
            }
            Shelf::Movies => {
                "Find a movie by name, or connect your library to browse and play movies."
            }
            _ => {
                "Look up a film series, or connect your library to open your own box sets and collections."
            }
        };
        let mut actions = div().flex().flex_col().gap_2().w_full().max_w(px(410.));
        for (i, (label, icon)) in [
            (lookup, Shelf::Search),
            ("bluefin Connect", Shelf::Home),
            ("Library sources", Shelf::Sources),
        ]
        .into_iter()
        .enumerate()
        {
            let focus = !self.in_menu && self.selected == i;
            let color = if focus && !self.preferences.glass {
                NAVY
            } else {
                ink
            };
            actions = actions.child(
                div()
                    .id(("library-start", i))
                    .relative()
                    .w_full()
                    .min_h(px(if stage.height < 540. { 44. } else { 54. }))
                    .flex()
                    .items_center()
                    .justify_center()
                    .gap_2()
                    .cursor_pointer()
                    .rounded(px(19.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(rgb(color))
                    .when(!self.preferences.glass, |d| {
                        d.bg(if focus {
                            rgba((PERIWINKLE << 8) | 255)
                        } else {
                            rgba((ink << 8) | 21)
                        })
                    })
                    .when(self.preferences.glass, |d| {
                        d.child(material::glass(19., ink, focus))
                    })
                    .hover(|d| d.opacity(0.86))
                    .active(|d| d.opacity(0.72))
                    .child(if i == 1 {
                        fin(23., color).into_any_element()
                    } else {
                        nav_icon(icon)
                            .size(px(21.))
                            .text_color(rgb(color))
                            .into_any_element()
                    })
                    .child(div().relative().min_w_0().truncate().child(label))
                    .on_click(cx.listener(move |ui, _, _, cx| {
                        ui.library_choice(i);
                        ui.changed(cx);
                    })),
            );
        }
        div()
            .flex()
            .flex_col()
            .items_center()
            .flex_none()
            .gap_4()
            .pt(px(((stage.height - 510.) * 0.38).clamp(0., 160.)))
            .when(stage.height >= 540., |d| {
                d.child(
                    nav_icon(self.shelf)
                        .size(px(62.))
                        .text_color(rgb(PERIWINKLE)),
                )
            })
            .child(div().max_w(px(372.)).text_center().px_2().child(caption))
            .child(actions)
    }

    /// Replay only passive destinations that are still in the current
    /// results. History cannot start a stream, open a URL, or request access.
    #[cfg(any(test, all(target_family = "wasm", feature = "static-site")))]
    pub(super) fn restore_browse_target(&mut self, folder: Option<&str>, title: Option<&str>) {
        if self.parent.as_ref().map(|t| t.id.as_str()) != folder {
            self.close_detail();
            if self.parent.is_some() {
                self.up_folder();
            }
            if let Some(id) = folder
                && self.parent.as_ref().is_none_or(|p| p.id != id)
                && let Some(tile) = self.results().into_iter()
                    .find(|t| t.id == id && matches!(t.action, Action::Browse | Action::Chapters))
                    .cloned()
            {
                if self.parent.is_some() {
                    self.library.ancestors.extend(self.parent.clone());
                    self.on_device.ancestors = self.library.ancestors.clone();
                }
                self.browse_children(tile);
            }
        }
        if self.detail.as_ref().map(|t| t.id.as_str()) != title {
            self.close_detail();
            if let Some(id) = title
                && let Some(tile) = self.results().into_iter().find(|t| t.id == id).cloned()
            {
                self.show_search_detail(tile);
            }
        }
    }

    pub fn go_to(&mut self, entry: Entry) {
        self.in_menu = false;
        self.menu_slot = None;
        match entry {
            // Preserve the previous page and scroll position underneath the
            // native Music tab. A portable decoder still owns its own dock.
            #[cfg(target_family = "wasm")]
            Entry::Page(Shelf::Music) if self.player.is_none() && !self.music.docked()
                && super::attached::open_music_library() => {}
            Entry::Page(page) => self.browse(page),
            Entry::Connect => self.open_instance(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::ordered;

    #[test]
    fn bottom_navigation_names_audiobooks_even_on_small_phones() {
        for width in [320., 375., 390., 430.] {
            let nav = Layout::new(&ordered(&[]), width, 844., false);
            assert_eq!(nav.label(Shelf::Audiobooks), "Audiobooks");
            assert!(nav.tab_label_size(Shelf::Audiobooks) >= 9.);
        }
    }

    #[test]
    fn moving_sidebar_tools_and_pages_preserves_overflow_and_saved_order() {
        let order = ordered(&[]);
        let mut layout = Layout::for_device(&order, 1920., 1080., false, true);
        let mut desired = layout.entries.clone();
        let connect = desired.pop().unwrap();
        desired.insert(1, connect);
        desired.swap(0, 3);
        let (next, tools) = Sidebar::drop_order(&desired, &order);
        let sidebar = Sidebar {
            tools,
            preview: None,
        };
        assert!(!sidebar.moving());
        assert_eq!(&next[8..], &order[8..]);
        layout = Layout::for_device(&next, 1920., 1080., false, true);
        sidebar.apply(&mut layout);
        assert_eq!(layout.entries, desired);
        assert_eq!(layout.current(Shelf::Home), 3);
        let mut smaller = Layout::for_device(&next, 720., 420., false, true);
        sidebar.apply(&mut smaller);
        assert!(smaller.entries.contains(&Entry::Connect));
    }

    #[test]
    fn apple_tv_keeps_the_sidebar_on_resize_and_after_a_saved_layout_change() {
        let order = ordered(&["Search".into(), "Music".into()]);
        for (w, h) in [(1920., 1080.), (1422., 800.), (960., 540.), (575., 360.)] {
            for saved in [false, true] {
                let nav = Layout::for_device(&order, w, h, saved, true);
                assert!(nav.side && !nav.top);
                assert_eq!(nav.entries[0], Entry::Page(Shelf::Music));
                assert!(nav.entries.ends_with(&[
                    Entry::Page(Shelf::More),
                    Entry::Page(Shelf::Search),
                    Entry::Page(Shelf::Settings),
                    Entry::Connect,
                ]));
                let more = nav.current(Shelf::More);
                assert_eq!(nav.current(Shelf::Settings), more + 2);
                assert_eq!(nav.entries[more], Entry::Page(Shelf::More));
                assert_eq!(nav.current(Shelf::Search), more + 1);
            }
        }
    }

    #[test]
    fn tv_pins_search_and_connect_and_never_duplicates_reordered_pages() {
        let order = ordered(&["Settings".into(), "Search".into(), "Audiobooks".into()]);
        let tv = Layout::new(&order, 1920., 1080., true);
        assert!(tv.top && !tv.side);
        assert_eq!(tv.entries[0], Entry::Page(Shelf::Audiobooks));
        assert!(tv.entries.len() > 7);
        assert!(tv.entries.ends_with(&[
            Entry::Page(Shelf::More),
            Entry::Page(Shelf::Search),
            Entry::Connect
        ]));
        assert_eq!(
            tv.entries
                .iter()
                .filter(|e| **e == Entry::Page(Shelf::Search))
                .count(),
            1
        );
        assert_eq!(
            tv.entries[tv.current(Shelf::Settings)],
            Entry::Page(Shelf::More)
        );
        let phone = Layout::new(&order, 390., 844., true);
        assert!(!phone.side && !phone.top);
        assert_eq!(phone.entries.len(), 5);
        assert_eq!(phone.entries[0], Entry::Page(Shelf::Search));
    }

    #[test]
    fn opening_a_keyboard_does_not_promote_a_phone_to_a_sidebar() {
        for (w, h) in [
            (390., 312.),
            (375., 305.),
            (462., 415.),
            (430., 383.),
            (580., 458.),
        ] {
            let nav = Layout::new(&ordered(&[]), w, h, false);
            assert!(!nav.side && !nav.top);
        }
        assert!(Layout::new(&ordered(&[]), 844., 390., false).side);
    }

    #[test]
    fn short_landscape_and_tall_desktop_rails_fit_available_height() {
        for h in [268., 320., 375., 390., 480., 560., 620., 720., 800., 1024.] {
            let nav = Layout::new(&ordered(&[]), 1366., h, false);
            let used = if nav.compact {
                98. + nav.entries.len() as f32 * 47.
            } else {
                126. + nav.entries.len() as f32 * 53.
            };
            assert!(nav.side && used <= h, "height {h}");
            assert_eq!(nav.entries.last(), Some(&Entry::Page(Shelf::More)));
        }
    }
}

impl Bluefin {
    pub(super) fn music_navigation_active(&self) -> bool {
        !cfg!(target_os = "tvos") && !self.television
            && (self.shelf == Shelf::Music
                || self.shelf == Shelf::Radio && self.music_section == MusicSection::Radio)
    }

    pub(super) fn music_back(&mut self, cx: &mut Context<Self>) {
        if self.detail.is_some() {
            self.close_detail();
        } else if self.parent.is_some()
            || self.music_page == music_library::Page::Transfer
            || self.music_page == music_library::Page::Collection && self.music_section == MusicSection::Library
        {
            self.parent = None;
            self.music_home(cx);
        } else {
            self.browse(Shelf::Home);
        }
        self.changed(cx);
    }

    pub(super) fn music_bottom_navigation(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        let accent = 0xabb8ff;
        let glass = || div().absolute().inset_0().rounded_full()
            .child(material::navigation(34., material::PAPER))
            .bg(rgba(0x252529b8))
            .border_1().border_color(rgba(0xffffff22));
        let mut tabs = div().id("music-bottom-tabs").relative().flex().flex_1().min_w_0()
            .items_center().h(px(66.)).p(px(5.)).rounded_full()
            .child(glass());
        for (id, section, title, path) in [
            ("music-tab-home", MusicSection::Home, "Home", "M3 10.5 12 3l9 7.5M5 9v11h5v-6h4v6h5V9"),
            ("music-tab-new", MusicSection::New, "New", "M3 3h7v7H3ZM14 3h7v7h-7ZM3 14h7v7H3ZM14 14h7v7h-7Z"),
            ("music-tab-radio", MusicSection::Radio, "Radio", "M12 10v11M8 21h8M9 7a4 4 0 0 0 0 6M15 7a4 4 0 0 1 0 6M6 4a8 8 0 0 0 0 12M18 4a8 8 0 0 1 0 12"),
            ("music-tab-library", MusicSection::Library, "Library", "M4 4h3v16H4ZM10 4h3v16h-3ZM16 4l3-1 4 16-3 1Z"),
        ] {
            let selected = self.music_section == section;
            let color = if selected { accent } else { 0xeaeaec };
            let icon = gpui::svg().data(format!(r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path d="{path}" fill="none" stroke="black" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"/></svg>"#).as_bytes());
            tabs = tabs.child(div().id(id).relative().flex().flex_1().min_w_0().h(px(56.))
                .items_center().justify_center().cursor_pointer()
                .child(div().relative().w_full().max_w(px(90.)).h(px(54.)).rounded_full().flex().flex_col()
                    .items_center().justify_center().gap(px(3.))
                    .when(selected, |d| d.bg(rgba(0xffffff20)).border_1().border_color(rgba(0xffffff12)))
                    .hover(|d| d.bg(rgba(0xffffff18)))
                    .child(icon.size(px(23.)).text_color(rgb(color)))
                    .child(div().text_size(px(10.)).line_height(px(12.))
                        .font_weight(FontWeight::SEMIBOLD).text_color(rgb(color)).child(title)))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.parent = None;
                    this.close_detail();
                    this.select_music_section(section, cx);
                })));
        }
        let selected = self.music_section == MusicSection::Search;
        let search = div().id("music-tab-search").relative().flex_none().size(px(66.))
            .rounded_full().cursor_pointer()
            .child(glass()).flex().items_center().justify_center()
            .when(selected, |d| d.child(div().absolute().top(px(6.)).bottom(px(6.)).left(px(6.)).right(px(6.)).rounded_full().bg(rgba(0xffffff20))))
            .child(nav_icon(Shelf::Search).relative().size(px(25.))
                .text_color(rgb(if selected { accent } else { 0xeaeaec })))
            .on_click(cx.listener(|this, _, _, cx| {
                this.parent = None;
                this.close_detail();
                this.select_music_section(MusicSection::Search, cx);
            }));
        div().id("music-bottom-navigation").flex().w_full().h(px(66.)).items_center().gap(px(10.))
            .child(tabs).child(search)
    }
}
