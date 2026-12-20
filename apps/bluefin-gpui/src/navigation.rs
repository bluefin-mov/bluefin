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

impl Layout {
    pub fn new(order: &[Shelf], width: f32, height: f32, top_bar: bool) -> Self {
        let compact = width < 940. || height < 540.;
        let top = top_bar && width > height && width >= 650.;
        // A phone keyboard can turn the visual viewport into a short, wide
        // rectangle. A sidebar must still leave room for the full content pane.
        // A coarse pointer keeps the same four touch targets in both
        // orientations. Wide desktop windows retain their vertical rail.
        let side = !top
            && width >= 600.
            && width > height
            && height >= 265.
            && !search_input::touch_first();
        let count = if side {
            // Reserve the wordmark, rail insets and the overflow button.
            let overhead = if compact { 98. } else { 126. };
            let stride = if compact { 47. } else { 53. };
            (((height - overhead) / stride) as usize).clamp(2, 11) - 1
        } else if top {
            // Icons and labels sit beside each other on a TV. Even the longest
            // labels need to fit after moving Audiobooks into the first slot.
            ((width - 380.) / 145.).floor().clamp(2., 9.) as usize
        } else {
            4
        };
        // Keep both destinations reachable away from the Home header
        // in the same wide rail without increasing its measured height.
        let pin_tools = top || (cfg!(target_os = "tvos") && side && count >= 4);
        let count = if pin_tools && side { count - 2 } else { count };
        let mut entries: Vec<_> = order
            .iter()
            .copied()
            .filter(|s| *s != Shelf::Settings && !(pin_tools && *s == Shelf::Search))
            .take(count)
            .map(Entry::Page)
            .collect();
        entries.push(Entry::Page(Shelf::More));
        if pin_tools {
            entries.extend([Entry::Page(Shelf::Search), Entry::Connect]);
        }
        Self {
            side,
            top,
            compact,
            label_width: (width.min(600.) - 32.) / entries.len() as f32 - 4.,
            entries,
        }
    }

    pub fn label(&self, shelf: Shelf) -> &'static str {
        if !self.side && !self.top {
            match shelf {
                Shelf::Series if self.label_width < 58. => return "Shows",
                Shelf::Audiobooks if self.label_width < 72. => return "Audio",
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

    pub fn go_to(&mut self, entry: Entry) {
        self.in_menu = false;
        self.menu_slot = None;
        match entry {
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

#[cfg(any(target_os = "tvos", test))]
impl Bluefin {
    /// The header is drawn only when the separate TV tab strip is off.
    /// Keep its focus independent of the active rail and hero action.
    pub(super) fn remote_home_tool(&mut self, key: &str) -> bool {
        if self.television
            || !self.home_root()
            || self.searching
            || self.player.is_some()
            || self.detail.is_some()
            || self.reader.is_some()
        {
            self.home_tool = None;
            return false;
        }
        if let Some(entry) = self.home_tool {
            match key {
                "left" => self.home_tool = Some(Entry::Page(Shelf::Search)),
                "right" => self.home_tool = Some(Entry::Connect),
                "enter" | "space" => {
                    self.home_tool = None;
                    self.go_to(entry);
                }
                "down" | "escape" | "back" => self.home_tool = None,
                _ => {}
            }
            return true;
        }
        if key == "up"
            && ((!self.in_menu && self.rail_focus.is_none())
                || (self.in_menu && self.menu_slot.unwrap_or(0) == 0))
        {
            self.in_menu = false;
            self.menu_slot = None;
            self.rail_focus = None;
            self.scroll.set_offset(Default::default());
            self.home_tool = Some(Entry::Connect);
            return true;
        }
        false
    }
}
