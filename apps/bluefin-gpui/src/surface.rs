//! Scrolling and interaction state owned by a single browse page.
use crate::{Bluefin, Tile};
use gpui::{Context, ScrollHandle, Styled, div, px};
use std::{cell::RefCell, collections::HashMap, ops::Range};

#[derive(Default)]
pub(super) struct Rails(RefCell<HashMap<String, ScrollHandle>>);
impl Rails {
    pub fn clear(&mut self) {
        self.0.get_mut().clear();
    }
    pub fn handle(&self, name: &str) -> ScrollHandle {
        let mut rows = self.0.borrow_mut();
        if let Some(handle) = rows.get(name) {
            return handle.clone();
        }
        let handle = ScrollHandle::new();
        rows.insert(name.to_owned(), handle.clone());
        handle
    }
}

// Keep the full scroll extent, including the gaps between adjacent covers.
// A fast swipe may advance several cards before the next frame.
pub(super) const GAP: f32 = 12.;
const BUFFER: usize = 3;
pub(super) fn visible_range(handle: &ScrollHandle, count: usize, width: f32) -> Range<usize> {
    let stride = width + GAP;
    let offset = (-f32::from(handle.offset().x)).max(0.);
    let measured = f32::from(handle.bounds().size.width);
    let viewport = if measured > 0. { measured } else { 1920. };
    let first = ((offset / stride).floor() as usize).min(count);
    let end = ((offset + viewport) / stride).ceil() as usize;
    first.saturating_sub(BUFFER)..count.min(end + BUFFER)
}
pub(super) fn spacer(count: usize, width: f32) -> gpui::Div {
    div().flex_none().w(px(count as f32 * (width + GAP) - GAP))
}

// A button captures an identity. It never holds a playback plan or an index
// that could have been reassigned by a late source response.
#[derive(Clone)]
pub(super) struct Target {
    source: String,
    id: String,
}
impl From<&Tile> for Target {
    fn from(t: &Tile) -> Self {
        Self {
            source: t.source.clone(),
            id: t.id.clone(),
        }
    }
}
impl Target {
    pub fn element_id(&self) -> String {
        format!("card:{}:{}:{}", self.source.len(), self.source, self.id)
    }
}
impl Bluefin {
    pub(super) fn select_target(&mut self, target: &Target, detail: bool, cx: &mut Context<Self>) {
        let Some(tile) = self
            .results()
            .into_iter()
            .find(|t| t.source == target.source && t.id == target.id)
            .cloned()
        else {
            return;
        };
        self.searching = false;
        if detail {
            self.detail = Some(tile);
        } else {
            self.activate(tile, cx);
        }
    }
}

/// Navigation uses the same grouping, ranking and geometry as the drawn page.
/// Retain the selected identity if a provider inserts titles ahead of it.
impl Bluefin {
    pub(super) fn grouped<'a>(&self, tiles: &[&'a Tile]) -> Vec<(String, Vec<&'a Tile>)> {
        let mut groups = crate::catalog::shelves(tiles, self.shelf);
        if self.sort == crate::Sort::Featured
            && crate::editions::index(self.shelf).is_some()
            && let Some(featured) = tiles.first().filter(|t| t.action != crate::Action::Open)
        {
            for (_, rows) in &mut groups {
                rows.sort_by_key(|t| {
                    t.title.starts_with(&featured.title) && t.subtitle == featured.subtitle
                });
            }
        }
        groups
    }

    pub(super) fn rail_key(
        &mut self,
        key: &str,
        compact: bool,
        portrait: bool,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.all_titles || self.parent.is_some() || self.shelf == crate::Shelf::Search {
            return false;
        }
        if self.shelf == crate::Shelf::Live
            && (matches!(key, "escape" | "back") || (key == "left" && self.rail_focus.is_none()))
        {
            self.browse(crate::Shelf::Guide);
            self.changed(cx);
            return true;
        }
        if matches!(key, "escape" | "back" | "tab") {
            self.rail_focus = None;
            self.in_menu = true;
            self.scroll.set_offset(Default::default());
            return true;
        }
        if !matches!(
            key,
            "up" | "down" | "left" | "right" | "enter" | "space" | "i" | "info"
        ) {
            return false;
        }
        let tiles = self.results();
        let rows = self.grouped(&tiles);
        let current = self.rail_focus.as_ref().and_then(|target| {
            rows.iter().enumerate().find_map(|(row, (_, items))| {
                items
                    .iter()
                    .position(|t| target.matches(t))
                    .map(|column| (row, column))
            })
        });
        if matches!(key, "enter" | "space" | "i" | "info") {
            let tile = current
                .map(|(r, c)| rows[r].1[c])
                .or_else(|| tiles.first().copied());
            if let Some(tile) = tile.cloned() {
                if matches!(key, "i" | "info") {
                    self.detail = Some(tile);
                } else {
                    self.activate(tile, cx);
                }
            }
            return true;
        }
        if rows.is_empty()
            || matches!(
                (current, key),
                (None | Some((0, _)), "up") | (None | Some((_, 0)), "left")
            )
        {
            self.rail_focus = None;
            self.in_menu = true;
            self.scroll.set_offset(Default::default());
            return true;
        }
        let (row, col) = match (current, key) {
            (Some((r, c)), "down") => ((r + 1).min(rows.len() - 1), c),
            (Some((r, c)), "up") => (r.saturating_sub(1), c),
            (Some((r, c)), "right") => (r, c + 1),
            (Some((r, c)), "left") => (r, c.saturating_sub(1)),
            _ => (0, 0),
        };
        let (title, items) = &rows[row];
        let col = col.min(items.len() - 1);
        let focus = Target::from(items[col]);
        let rail = self.rails.handle(title);
        let width = card_width(is_book(items), compact, portrait);
        let x = col as f32 * (width + GAP);
        let mut offset = rail.offset();
        let viewport = f32::from(rail.bounds().size.width);
        if viewport > 0. {
            offset.x = px(f32::from(offset.x)
                .clamp(-x, (viewport - width).max(0.) - x)
                .min(0.));
            rail.set_offset(offset);
        }
        let page = self.scroll.bounds();
        let top = rail.bounds().origin.y - page.origin.y;
        let bottom = top + rail.bounds().size.height;
        let mut offset = self.scroll.offset();
        if bottom > page.size.height {
            offset.y -= bottom - page.size.height + px(8.);
        } else if top < px(50.) {
            offset.y += px(50.) - top;
        }
        self.scroll.set_offset(offset);
        self.rail_focus = Some(focus);
        true
    }
}

impl Target {
    pub fn matches(&self, tile: &Tile) -> bool {
        self.source == tile.source && self.id == tile.id
    }
}

pub(super) fn is_book(items: &[&Tile]) -> bool {
    items.first().is_some_and(|t| {
        matches!(
            t.shelf,
            crate::Shelf::Books | crate::Shelf::Audiobooks | crate::Shelf::Podcasts
        )
    })
}

pub(super) fn card_width(book: bool, compact: bool, portrait: bool) -> f32 {
    match (book, portrait, compact) {
        (true, true, _) => 144.,
        (true, false, _) => 164.,
        (false, true, _) => 202.,
        (false, false, true) => 214.,
        _ => 252.,
    }
}
