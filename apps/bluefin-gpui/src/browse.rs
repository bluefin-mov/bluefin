//! Reuse the current page's ordering while GPUI repaints it. The model owns
//! all tiles. A draw borrows them afresh and activation still calls results().
use super::{Bluefin, Shelf, Tile, progress, surface::Target};

// A row may occur in more than one shelf, or come from a continuation
// outside the original results. Record the owning slice and exact offset
// instead of cloning titles, playback plans or provider credentials.
struct Position {
    source: usize,
    index: usize,
}

fn positions(sources: &[&[Tile]], rows: &[&Tile]) -> Option<Vec<Position>> {
    rows.iter()
        .map(|tile| {
            sources.iter().enumerate().find_map(|(source, rows)| {
                rows.element_offset(tile)
                    .map(|index| Position { source, index })
            })
        })
        .collect()
}

fn resolve<'a>(sources: &[&'a [Tile]], order: &[Position]) -> Vec<&'a Tile> {
    order.iter().map(|p| &sources[p.source][p.index]).collect()
}

pub(super) struct Order {
    lengths: Vec<usize>,
    history: u64,
    selection: Option<Target>,
    rows: Vec<Position>,
    groups: Option<Vec<(String, Vec<Position>)>>,
    filters: Option<(Vec<String>, String)>,
}

impl Bluefin {
    // Match the inputs to results() and display_groups(). A new source
    // omitted here simply disables reuse for any page that contains it.
    fn browse_sources(&self) -> Vec<&[Tile]> {
        vec![
            &self.library.rows,
            &self.on_device.rows,
            &self.attached.rows,
            &self.items,
            &self.requests.rows,
            &self.home.discoveries,
            &self.home.opened,
            &self.public_search.rows,
            &self.podcasts.rows,
            &self.plex.rows,
            &self.youtube.rows,
            &self.guide.directory.rows,
            &self.apple_music.rows,
            #[cfg(all(target_family = "wasm", feature = "static-site"))]
            &self.files.rows,
            #[cfg(all(target_family = "wasm", feature = "static-site"))]
            &self.files.loans,
        ]
    }

    pub(super) fn draw_results(&self) -> Vec<&Tile> {
        // Music has additional live lane state. Child pages can include
        // ordered playlists and independently paged episodes.
        if self.parent.is_some()
            || self.shelf == Shelf::Music
            || !(self.shelf.has_library() || matches!(self.shelf, Shelf::Home | Shelf::Search))
        {
            self.rails.order.borrow_mut().take();
            return self.results();
        }
        let sources = self.browse_sources();
        let history = if self.all_titles {
            0
        } else {
            progress::revision()
        };
        let selection = &self.home.selection;
        // Source reconciliation and reset_scroll invalidate Rails. A saved
        // checkpoint or keyboard feature rotation can also change Home
        // between source updates, including the number of visible shelves.
        if let Some(order) = self.rails.order.borrow().as_ref()
            && order.history == history
            && &order.selection == selection
            && order
                .lengths
                .iter()
                .copied()
                .eq(sources.iter().map(|s| s.len()))
        {
            return resolve(&sources, &order.rows);
        }
        if self.rails.order.borrow().is_some() {
            self.rails.invalidate();
        }
        #[cfg(test)]
        self.rails
            .order_builds
            .set(self.rails.order_builds.get() + 1);
        let tiles = self.results();
        *self.rails.order.borrow_mut() = positions(&sources, &tiles).map(|rows| Order {
            lengths: sources.iter().map(|s| s.len()).collect(),
            history,
            selection: selection.clone(),
            rows,
            groups: None,
            filters: None,
        });
        tiles
    }

    pub(super) fn draw_groups<'a>(&'a self, tiles: &[&'a Tile]) -> Vec<(String, Vec<&'a Tile>)> {
        let mut cache = self.rails.order.borrow_mut();
        let Some(order) = cache.as_mut() else {
            return self.display_groups(tiles);
        };
        let sources = self.browse_sources();
        if let Some(groups) = &order.groups {
            return groups
                .iter()
                .map(|(name, rows)| (name.clone(), resolve(&sources, rows)))
                .collect();
        }
        let groups = self.display_groups(tiles);
        order.groups = groups
            .iter()
            .map(|(name, rows)| Some((name.clone(), positions(&sources, rows)?)))
            .collect();
        groups
    }

    pub(super) fn draw_filters(&self) -> (Vec<String>, String) {
        let mut cache = self.rails.order.borrow_mut();
        if let Some(filters) = cache.as_ref().and_then(|o| o.filters.as_ref()) {
            return filters.clone();
        }
        let mut categories = Vec::new();
        let mut label = None;
        for tile in self.filter_choices() {
            if label.is_none() && !self.source.is_empty() && tile.source == self.source {
                label = Some(tile.source_title.clone());
            }
            if tile.parent.is_none()
                && self.shelf.accepts_title(tile)
                && !categories.contains(&tile.category)
            {
                categories.push(tile.category.clone());
            }
        }
        let filters = (
            categories,
            label.unwrap_or_else(|| {
                if self.source.is_empty() {
                    "All sources".into()
                } else {
                    self.source.clone()
                }
            }),
        );
        if let Some(order) = cache.as_mut() {
            order.filters = Some(filters.clone());
        }
        filters
    }
}
