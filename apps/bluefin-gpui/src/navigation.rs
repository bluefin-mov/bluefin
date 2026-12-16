use super::{Bluefin, Shelf};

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
        let side = !top && width >= 600. && width > height && height >= 265.;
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
        let mut entries: Vec<_> = order
            .iter()
            .copied()
            .filter(|s| *s != Shelf::Settings && !(top && *s == Shelf::Search))
            .take(count)
            .map(Entry::Page)
            .collect();
        entries.push(Entry::Page(Shelf::More));
        if top {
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
        for (w, h) in [(390., 312.), (375., 305.), (462., 415.), (430., 383.), (580., 458.)] {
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
