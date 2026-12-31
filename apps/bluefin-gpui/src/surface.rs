//! Scrolling and interaction state owned by a single browse page.
use crate::{Bluefin, Tile, decode};
use gpui::{Bounds, Context, Pixels, ScrollHandle, Size, Styled, div, px};
use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    ops::Range,
    rc::Rc,
    sync::Arc,
};

#[derive(Clone, Default)]
pub(super) struct Rail {
    pub scroll: ScrollHandle,
    pub heading: Rc<Cell<Pixels>>,
}

#[derive(Default)]
pub(super) struct Rails {
    pub order: RefCell<Option<crate::browse::Order>>,
    #[cfg(test)]
    pub order_builds: Cell<usize>,
    handles: RefCell<HashMap<String, Rail>>,
    measured: Cell<Option<(f32, f32, Pixels)>>,
    display: Cell<Option<(f32, Pixels)>>,
    pub home_sections: Rc<RefCell<Vec<Bounds<Pixels>>>>,
    titles: RefCell<Vec<Bounds<Pixels>>>,
    title_count: Cell<usize>,
    pending: RefCell<PendingTitles>,
    title_parts: Rc<RefCell<HashMap<usize, TitleParts>>>,
}

// Keep only geometry. Artwork, text, selection and listeners belong to the
// current frame, including when a cover arrives during a gesture.
#[derive(Clone, Copy)]
pub(super) struct TitleParts {
    pub caption: Size<Pixels>,
    pub action: Size<Pixels>,
    label: &'static str,
}

// A large collection starts with a viewport-sized sample. Estimated bounds
// are used for navigation and spacers only. Never constrain a caption until
// its own block (including any heading) has actually been laid out.
#[derive(Default)]
struct PendingTitles {
    rendered: Range<usize>,
    exact: Vec<bool>,
}

impl PendingTitles {
    fn begin(&mut self, page: &ScrollHandle, count: usize, height: f32) -> RowWindow {
        // A refresh can occur deep in the list. Include both sides of the
        // current offset, and leave room for the header and short rows.
        let pitch = 96.;
        let screen = (height / 48.).ceil() as usize + 6;
        let center = ((-f32::from(page.offset().y) / pitch) as usize).min(count);
        self.rendered = center.saturating_sub(screen)..count.min(center + screen);
        self.exact = vec![false; count];
        let space = |n| (n > 0).then(|| vertical_space(n, pitch - GAP));
        RowWindow {
            range: self.rendered.clone(),
            before: space(self.rendered.start),
            after: space(count - self.rendered.end),
        }
    }

    fn measure(&mut self, page: &ScrollHandle, rows: &mut Vec<Bounds<Pixels>>) -> Option<()> {
        let range = self.rendered.clone();
        let first = 1 + usize::from(range.start != 0);
        if rows.is_empty() {
            let sample = page.bounds_for_item(first)?;
            let mut typical = page.bounds_for_item(first + 1)?;
            let gap = typical.top() - sample.bottom();
            // When a collection changes under a deep scroll, preserve the
            // provisional leading spacer instead of moving the visible item.
            if range.start != 0 {
                typical.size.height = px(96.) - gap;
            }
            let pitch = typical.size.height + gap;
            let start = sample.top() - pitch * range.start as f32;
            rows.extend((0..self.exact.len()).map(|i| {
                typical.origin.y = start + pitch * i as f32;
                typical
            }));
        }
        // Only touch a hidden suffix when newly measured heights differ.
        // The visible children already include each preceding height delta.
        let mut delta = px(0.);
        for (slot, index) in range.clone().enumerate() {
            if self.exact[index] && delta == px(0.) {
                continue;
            }
            let actual = page.bounds_for_item(first + slot)?;
            delta = actual.bottom() - rows[index].bottom();
            rows[index] = actual;
            self.exact[index] = true;
        }
        if delta != px(0.) {
            for row in &mut rows[range.end..] {
                row.origin.y += delta;
            }
        }
        Some(())
    }
}

impl Rails {
    pub fn clear(&mut self) {
        self.handles.get_mut().clear();
        self.invalidate();
    }
    pub fn invalidate(&self) {
        self.order.borrow_mut().take();
        self.measured.set(None);
        self.home_sections.borrow_mut().clear();
        self.titles.borrow_mut().clear();
        self.title_count.set(0);
        *self.pending.borrow_mut() = PendingTitles::default();
        self.title_parts.borrow_mut().clear();
    }

    // A display change can alter pixel snapping without resizing the window.
    pub fn display_metrics(&self, window: &gpui::Window) {
        let metrics = (window.scale_factor(), window.rem_size());
        if self
            .display
            .replace(Some(metrics))
            .is_some_and(|old| old != metrics)
        {
            self.invalidate();
        }
    }

    // The first layout measures real rows, including wrapped titles. During
    // scrolling keep their exact extents, but omit expensive offscreen children.
    pub fn viewport(&self, page: &ScrollHandle, width: f32, height: f32) -> Option<Viewport> {
        // set_offset can overshoot either end. Choose the same rows that
        // GPUI will expose when it clamps the offset during prepaint.
        let offset = page.offset().y.clamp(-page.max_offset().y, px(0.));
        let (w, h, previous) = self.measured.replace(Some((width, height, offset)))?;
        let bounds = page.bounds();
        if w != width || h != height || bounds.size.height <= px(0.) {
            return None;
        }
        Some(Viewport {
            bounds,
            offset,
            previous,
        })
    }

    pub fn title_window(
        &self,
        page: &ScrollHandle,
        viewport: Option<Viewport>,
        count: usize,
    ) -> RowWindow {
        let mut rows = self.titles.borrow_mut();
        let mut pending = self.pending.borrow_mut();
        let reset = self.title_count.replace(count) != count || viewport.is_none();
        if reset {
            rows.clear();
            self.title_parts.borrow_mut().clear();
            *pending = PendingTitles::default();
        }
        if count > 256 {
            if reset || pending.measure(page, &mut rows).is_none() {
                rows.clear();
                self.title_parts.borrow_mut().clear();
                return pending.begin(page, count, self.measured.get().map_or(844., |m| m.1));
            }
        } else if !reset && rows.is_empty() {
            rows.extend((1..=count).filter_map(|i| page.bounds_for_item(i)));
            if rows.len() != count {
                rows.clear();
            }
        }
        let window = RowWindow::new(viewport, &rows, count, px(240.));
        pending.rendered = window.range.clone();
        self.title_parts
            .borrow_mut()
            .retain(|i, _| window.range.contains(i));
        window
    }

    // Unlike title_bounds, never fall back to the last frame's children on
    // a fresh layout. They may be spacers, or belong to a different page.
    pub fn measured_title(&self, index: usize) -> Option<Bounds<Pixels>> {
        if self.pending.borrow().exact.get(index) == Some(&false) {
            return None;
        }
        self.titles.borrow().get(index).copied()
    }

    pub fn title_row(&self, index: usize, label: &'static str) -> (gpui::Div, Option<TitleParts>) {
        if let Some(parts) = self
            .title_parts
            .borrow()
            .get(&index)
            .filter(|p| p.label == label)
        {
            return (div(), Some(*parts));
        }
        let cache = self.title_parts.clone();
        let row = div().on_children_prepainted(move |children, _, _| {
            // Podcast episodes omit the artwork at the start of the row.
            if let [.., caption, action] = children.as_slice() {
                cache.borrow_mut().insert(
                    index,
                    TitleParts {
                        caption: caption.size,
                        action: action.size,
                        label,
                    },
                );
            }
        });
        (row, None)
    }

    pub fn title_bounds(&self, page: &ScrollHandle, index: usize) -> Option<Bounds<Pixels>> {
        if index >= self.title_count.get() {
            return None;
        }
        let rows = self.titles.borrow();
        if rows.is_empty() {
            // The first keyboard event can precede the first scroll frame.
            let pending = self.pending.borrow();
            let range = &pending.rendered;
            if !range.contains(&index) {
                return None;
            }
            page.bounds_for_item(1 + usize::from(range.start != 0) + index - range.start)
        } else {
            rows.get(index).copied()
        }
    }

    // A keyboard move can follow a touch jump, leaving the selection far
    // outside the rendered slice. Reveal the logical row before choosing the
    // next slice, using the same minimum displacement as scroll_to_item.
    pub fn reveal_title(&self, page: &ScrollHandle, index: usize) -> bool {
        let Some(row) = self.title_bounds(page, index) else {
            return false;
        };
        let view = page.bounds();
        let mut offset = page.offset();
        if row.size.height > view.size.height || row.top() + offset.y < view.top() {
            offset.y = view.top() - row.top();
        } else if row.bottom() + offset.y > view.bottom() {
            offset.y = view.bottom() - row.bottom();
        }
        page.set_offset(offset);
        true
    }

    pub fn handle(&self, name: &str) -> ScrollHandle {
        self.layout(name).scroll
    }
    pub fn layout(&self, name: &str) -> Rail {
        let mut rows = self.handles.borrow_mut();
        if let Some(rail) = rows.get(name) {
            return rail.clone();
        }
        rows.entry(name.to_owned()).or_default().clone()
    }
}

#[derive(Clone, Copy)]
pub(super) struct Viewport {
    bounds: Bounds<Pixels>,
    offset: Pixels,
    previous: Pixels,
}

// One spacer per hidden run. Use the two measured edges so all internal
// gaps, wrapped captions and section headings retain their exact extents.
// Coordinates are unscrolled, including for nested Home sections.
pub(super) struct RowWindow {
    pub range: Range<usize>,
    pub before: Option<gpui::Div>,
    pub after: Option<gpui::Div>,
}

impl RowWindow {
    pub fn new(
        viewport: Option<Viewport>,
        rows: &[Bounds<Pixels>],
        count: usize,
        margin: Pixels,
    ) -> Self {
        let Some(page) = viewport.filter(|_| rows.len() == count) else {
            return Self {
                range: 0..count,
                before: None,
                after: None,
            };
        };
        let start = rows.partition_point(|r| r.bottom() + page.offset < page.bounds.top() - margin);
        let end = rows.partition_point(|r| r.top() + page.offset <= page.bounds.bottom() + margin);
        let space = |run: &[Bounds<Pixels>]| {
            Some(
                div()
                    .flex_none()
                    .h(run.last()?.bottom() - run.first()?.top()),
            )
        };
        Self {
            range: start..end,
            before: space(&rows[..start]),
            after: space(&rows[end..]),
        }
    }
}

pub(super) fn vertical_space(count: usize, height: f32) -> gpui::Div {
    div().flex_none().h(px(count as f32 * (height + GAP) - GAP))
}
impl Viewport {
    pub fn lines(&self, rail: Bounds<Pixels>, count: usize, height: f32) -> Range<usize> {
        if rail.size.width <= px(0.) {
            return 0..count.min(10);
        }
        let offset = f32::from(self.bounds.top() - rail.top() - self.offset + self.previous);
        let first = ((offset - 300.) / (height + GAP)).floor() as usize;
        let last =
            ((offset + f32::from(self.bounds.size.height) + 300.) / (height + GAP)).ceil() as usize;
        first.min(count)..last.min(count)
    }

    // A measured row uses the current scroll offset before layout.
    // Keep a small overlap for art preparation without laying out another
    // screen of fallback jackets, captions and click targets on every pan.
    pub fn outside_content(&self, bounds: Bounds<Pixels>, rail: bool) -> bool {
        self.outside(bounds, rail, px(40.))
    }

    // Rail bounds already include the page's last painted offset. Direct
    // children in bounds_for_item are measured before scrolling instead.
    pub fn distant(&self, bounds: Bounds<Pixels>, rail: bool) -> bool {
        self.outside(bounds, rail, px(240.))
    }

    fn outside(&self, bounds: Bounds<Pixels>, rail: bool, margin: Pixels) -> bool {
        let shift = if rail {
            self.offset - self.previous
        } else {
            self.offset
        };
        bounds.size.height > px(0.)
            && (bounds.bottom() + shift < self.bounds.top() - margin
                || bounds.top() + shift > self.bounds.bottom() + margin)
    }
}

// Keep the full scroll extent, including the gaps between adjacent covers.
// A fast swipe may advance several cards before the next frame.
pub(super) const GAP: f32 = 12.;
const BUFFER: usize = 3;
pub(super) fn visible_range(handle: &ScrollHandle, count: usize, width: f32) -> Range<usize> {
    card_range(handle, count, width, 1920., BUFFER)
}

pub(super) fn card_range(
    handle: &ScrollHandle,
    count: usize,
    width: f32,
    fallback: f32,
    neighbors: usize,
) -> Range<usize> {
    let stride = width + GAP;
    let offset = (-f32::from(handle.offset().x)).max(0.);
    let measured = f32::from(handle.bounds().size.width);
    let viewport = if measured > 0. { measured } else { fallback };
    let first = ((offset / stride).floor() as usize).min(count);
    let end = ((offset + viewport) / stride).ceil() as usize;
    first.saturating_sub(neighbors)..count.min(end + neighbors)
}
pub(super) fn spacer(count: usize, width: f32) -> gpui::Div {
    div().flex_none().w(px(count as f32 * (width + GAP) - GAP))
}

// A button captures an identity. It never holds a playback plan or an index
// that could have been reassigned by a late source response.
#[derive(Clone, PartialEq, Eq)]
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
    #[cfg(any(target_os = "tvos", test))]
    pub(super) fn from_element_id(id: &str) -> Option<Self> {
        let (size, rest) = id.strip_prefix("card:")?.split_once(':')?;
        let (source, rest) = rest.split_at_checked(size.parse().ok()?)?;
        Some(Self {
            source: source.into(),
            id: rest.strip_prefix(':')?.into(),
        })
    }
    pub fn element_id(&self) -> String {
        format!("card:{}:{}:{}", self.source.len(), self.source, self.id)
    }
}
impl Bluefin {
    pub(super) fn select_target(&mut self, target: &Target, detail: bool, cx: &mut Context<Self>) {
        let Some(tile) = self
            .results()
            .into_iter()
            .chain(self.home_release())
            .find(|t| t.source == target.source && t.id == target.id)
            .cloned()
        else {
            return;
        };
        self.searching = false;
        if detail
            && !((self.shelf == crate::Shelf::Search || self.in_franchise())
                && tile.source == crate::podcasts::SOURCE
                && tile.action == crate::Action::Browse)
        {
            self.show_search_detail(tile);
        } else {
            self.activate(tile, cx);
        }
    }
}

/// Navigation uses the same grouping, ranking and geometry as the drawn page.
/// Retain the selected identity if a provider inserts titles ahead of it.
impl Bluefin {
    pub(super) fn grouped<'a>(&'a self, tiles: &[&'a Tile]) -> Vec<(String, Vec<&'a Tile>)> {
        let mut groups = self.display_groups(tiles);
        groups.retain(|(_, items)| !items.is_empty());
        groups
    }
    // Empty slots reserve space while a page loads, but are never focus targets.
    pub(super) fn display_groups<'a>(&'a self, tiles: &[&'a Tile]) -> Vec<(String, Vec<&'a Tile>)> {
        if self.home_root() {
            let mut groups = self.home_groups(tiles);
            if cfg!(target_os = "tvos") {
                self.shelves.sort(self.shelf, &mut groups, |g| &g.0);
            }
            return groups;
        }
        let mut groups = crate::catalog::shelves(tiles, self.shelf);
        if let Some(i) = groups.iter().position(|(_, rows)| {
            rows.first().is_some_and(|t| {
                matches!(t.source.as_str(), crate::requests::SOURCE | "apple-books")
            })
        }) {
            // Keep the first playable publisher row stationary when the
            // podcast index arrives. Subscriptions and resume still lead.
            let first = usize::from(self.shelf == crate::Shelf::Podcasts && i > 0);
            groups[first..=i].rotate_right(1);
        }
        self.podcast_groups(&mut groups);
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
        if self.parent.is_none() && self.query.is_empty() && self.sort == crate::Sort::Featured {
            let available = matches!(
                self.shelf,
                crate::Shelf::Home
                    | crate::Shelf::Movies
                    | crate::Shelf::Series
                    | crate::Shelf::Books
                    | crate::Shelf::Audiobooks
                    | crate::Shelf::Music
                    | crate::Shelf::Podcasts
            );
            if available {
                let mut recent = crate::progress::recent(tiles);
                let mut favorites = Vec::new();
                for (_, row) in &mut groups {
                    row.retain(|t| {
                        if recent.iter().any(|r| r.id == t.id && r.source == t.source) {
                            return false;
                        }
                        if self.shelf == crate::Shelf::Music && crate::progress::is_favorite(t) {
                            favorites.push(*t);
                            return false;
                        }
                        true
                    });
                }
                groups.retain(|(_, r)| !r.is_empty());
                if !favorites.is_empty() {
                    groups.insert(0, ("Favorite songs".into(), favorites));
                }
                if !recent.is_empty() {
                    groups.insert(0, ("Continue".into(), std::mem::take(&mut recent)));
                }
            }
        }
        self.world_groups(&mut groups);
        // A store's first page should never displace the in-app reader.
        // Explicit shelf ordering remains authoritative.
        if self.shelf == crate::Shelf::Books
            && let Some(i) = groups
                .iter()
                .position(|(name, _)| name == "Read in Bluefin")
        {
            let first = usize::from(i > 0 && groups[0].0 == "Continue");
            groups[first..=i].rotate_right(1);
        }
        self.shelves.sort(self.shelf, &mut groups, |g| &g.0);
        groups
    }

    pub(super) fn rail_key(
        &mut self,
        key: &str,
        compact: bool,
        portrait: bool,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.all_titles
            || (self.parent.is_some() && !self.in_franchise())
            || self.shelf == crate::Shelf::Search
        {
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
            // Keep the TV viewport so the previous control stays available
            // when returning to a virtualized row from the menu.
            if !cfg!(target_os = "tvos") {
                self.rail_focus = None;
                self.scroll.set_offset(Default::default());
            }
            self.in_menu = true;
            return true;
        }
        if !matches!(
            key,
            "up" | "down" | "left" | "right" | "enter" | "space" | "i" | "info"
        ) {
            return false;
        }
        let tiles = self.results();
        let mut rows = self.grouped(&tiles);
        rows.retain(|(name, r)| {
            !r.is_empty() && (self.television || self.shelves.mode(self.shelf, name) != 0)
        });
        let current = self.rail_focus.as_ref().and_then(|target| {
            rows.iter().enumerate().find_map(|(row, (_, items))| {
                items
                    .iter()
                    .position(|t| target.matches(t))
                    .map(|column| (row, column))
            })
        });
        let featured = self.feature(&tiles);
        // A feature is a real focus stop. Never require a diagonal move or
        // horizontal rewind to get from the end of a long row to navigation.
        if featured.is_some() && !portrait {
            match (current, key) {
                (None, "right") => {
                    let last = if self.television && self.shelf != crate::Shelf::Home {
                        2
                    } else {
                        1
                    };
                    if self.feature_choice == last && self.shelf == crate::Shelf::Home {
                        self.rotate_feature(true);
                    } else {
                        self.feature_choice = (self.feature_choice + 1).min(last);
                    }
                    return true;
                }
                (None, "left") if self.feature_choice > 0 => {
                    self.feature_choice -= 1;
                    return true;
                }
                (None, "enter") if self.feature_choice == 2 => {
                    self.all_titles = true;
                    self.selected = 0;
                    self.reset_scroll();
                    return true;
                }
                (Some((0, _)), "up") => {
                    self.feature_choice = 0;
                    self.rail_focus = None;
                    self.scroll.set_offset(Default::default());
                    return true;
                }
                _ => {}
            }
        }
        if matches!(key, "enter" | "space" | "i" | "info") {
            let tile = current
                .map(|(r, c)| rows[r].1[c])
                .or(featured)
                .or_else(|| tiles.first().copied());
            if let Some(tile) = tile.cloned() {
                if (self.home_root() && tile.action == crate::Action::Open)
                    || matches!(key, "i" | "info")
                    || (current.is_none()
                        && featured.is_some()
                        && self.feature_choice == 1
                        && key == "enter")
                {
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
        // Reaching the last visible library shelf with a remote should never
        // require navigating back to a button above the feature.
        if let Some((r, c)) = current
            && self.has_library_page()
            && ((key == "down" && r + 1 == rows.len())
                || (key == "right" && c + 1 == rows[r].1.len()))
        {
            self.next_library_page(cx);
            return true;
        }
        let (row, col) = match (current, key) {
            (Some((r, _)), "down") => ((r + 1).min(rows.len() - 1), self.preferred_column),
            (Some((r, _)), "up") => (r.saturating_sub(1), self.preferred_column),
            (None, "down") => (0, self.preferred_column),
            (Some((r, c)), "right") => (r, c + 1),
            (Some((r, c)), "left") => (r, c.saturating_sub(1)),
            _ => (0, 0),
        };
        let (title, items) = &rows[row];
        let col = col.min(items.len() - 1);
        let focus = Target::from(items[col]);
        let rail = self.rails.handle(title);
        let viewport = f32::from(rail.bounds().size.width);
        let page_width = f32::from(self.scroll.bounds().size.width);
        let width = if self.shelf == crate::Shelf::Home
            && row < 2
            && viewport >= 460.
            && viewport < page_width * 0.6
        {
            ((viewport - 2. * GAP) / 3.).floor()
        } else {
            card_width(
                self.shelf,
                is_book(items) && !landscape_row(items),
                compact,
                portrait,
            )
        };
        let x = col as f32 * (width + GAP);
        let mut offset = rail.offset();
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
        if matches!(key, "left" | "right") {
            self.preferred_column = col;
        }
        self.rail_focus = Some(focus);
        true
    }
}

impl Target {
    pub fn matches(&self, tile: &Tile) -> bool {
        self.source == tile.source && self.id == tile.id
    }
}

// These opaque posters have a fixed layout slot. Building a shelf to measure
// its height should never decode every WebP on that shelf. Detail views and
// the first visible paint share the same pixels for the life of this window.
#[derive(Clone)]
pub(super) struct Poster {
    webp: &'static [u8],
    #[cfg(target_family = "wasm")]
    preparing: Rc<Cell<bool>>,
    decoded: Rc<std::cell::OnceCell<Arc<gpui::RenderImage>>>,
}

pub(super) fn posters() -> [Poster; 4] {
    let art: [&[u8]; 4] = [
        include_bytes!("../assets/bunny-poster.webp"),
        include_bytes!("../assets/sintel-poster.webp"),
        include_bytes!("../assets/spring-poster.webp"),
        #[cfg(not(all(target_family = "wasm", feature = "static-site")))]
        include_bytes!("../assets/hitch-hiker-poster.webp"),
        #[cfg(all(target_family = "wasm", feature = "static-site"))]
        &[], // No US-only poster in the worldwide bundle. Index 3 is disabled below.
    ];
    art.map(|webp| Poster {
        webp,
        #[cfg(target_family = "wasm")]
        preparing: Default::default(),
        decoded: Default::default(),
    })
}

impl Poster {
    pub fn image(&self) -> Arc<gpui::RenderImage> {
        self.decoded.get_or_init(|| decode(self.webp)).clone()
    }

    // Start after the first paint, only for bundled art actually requested
    // by this page. A fast swipe or a missing API can still decode inline.
    #[cfg(target_family = "wasm")]
    fn prepare(&self) {
        if self.decoded.get().is_some() || self.preparing.replace(true) {
            return;
        }
        let poster = self.clone();
        wasm_bindgen_futures::spawn_local(async move {
            use wasm_bindgen::prelude::*;
            #[wasm_bindgen(inline_js = r#"
                export async function bundledPoster(bytes) {
                    if (typeof OffscreenCanvas !== 'function' || typeof createImageBitmap !== 'function') return
                    const bitmap = await createImageBitmap(new Blob([bytes], {type:'image/webp'}))
                    try {
                        const {width, height} = bitmap
                        const ctx = new OffscreenCanvas(width, height).getContext('2d', {willReadFrequently:true})
                        ctx.drawImage(bitmap, 0, 0)
                        return new Uint8Array(ctx.getImageData(0, 0, width, height).data.buffer)
                    } finally { bitmap.close() }
                }
            "#)]
            extern "C" {
                #[wasm_bindgen(catch, js_name = bundledPoster)]
                async fn bundled_poster(
                    bytes: &[u8],
                ) -> Result<Option<js_sys::Uint8Array>, JsValue>;
            }
            if poster.decoded.get().is_none()
                && let Ok(Some(data)) = bundled_poster(poster.webp).await
                && poster.decoded.get().is_none()
                && let Ok((w, h)) = image::ImageReader::with_format(
                    std::io::Cursor::new(poster.webp),
                    image::ImageFormat::WebP,
                )
                .into_dimensions()
                && let Some(rgba) = image::RgbaImage::from_raw(w, h, data.to_vec())
            {
                let _ = poster.decoded.set(crate::image_for(rgba));
            }
        });
    }

    pub fn card(&self, radius: f32) -> impl gpui::IntoElement + use<> {
        let poster = self.clone();
        gpui::canvas(
            |_, _, _| (),
            move |slot, _, window, _| {
                if slot.intersect(&window.content_mask().bounds).is_empty() {
                    #[cfg(target_family = "wasm")]
                    poster.prepare();
                    return;
                }
                let image = poster.image();
                let bounds = gpui::ObjectFit::Contain.get_bounds(slot, image.size(0));
                let _ = window.paint_image(
                    bounds,
                    bounds,
                    gpui::Corners::all(px(radius)),
                    image,
                    0,
                    false,
                );
            },
        )
        .absolute()
        .inset_0()
    }
}

pub(super) fn bundled_film(tile: &Tile) -> Option<usize> {
    match (tile.source.as_str(), tile.id.as_str()) {
        ("blender", "sample-bunny") => Some(0),
        ("blender", "sintel") => Some(1),
        ("commons", "commons-spring") => Some(2),
        #[cfg(not(all(target_family = "wasm", feature = "static-site")))]
        ("loc", "film-2023602025") => Some(3),
        _ => None,
    }
}

// The aspect ratio is determined by the catalog, never by the first
// thumbnail to finish. Continue Watching can mix episodes and films.
pub(super) fn poster_title(tile: &Tile) -> bool {
    (tile.shelf.cinema() && tile.source == crate::requests::SOURCE)
        || (tile.shelf == crate::Shelf::Series
            && tile.parent.is_none()
            && tile.action == crate::Action::Browse)
        || matches!(tile.category.as_str(), "Movie" | "Series")
        || (tile.category == "Films" && tile.action == crate::Action::Play)
}
pub(super) fn is_book(items: &[&Tile]) -> bool {
    (!items.is_empty() && items.iter().all(|tile| poster_title(tile)))
        || items.first().is_some_and(|t| {
            t.category != "MusicVideo"
                && matches!(
                    t.shelf,
                    crate::Shelf::Radio
                        | crate::Shelf::Books
                        | crate::Shelf::Audiobooks
                        | crate::Shelf::Podcasts
                        | crate::Shelf::Music
                )
        })
}

// Choose once per row from catalog evidence, never from decode order.
// Use the same decision for virtualized cells and directional focus.
pub(super) fn landscape_row(items: &[&Tile]) -> bool {
    let mut score = 0;
    for item in items.iter().take(6) {
        if !item.shelf.cinema() {
            return false;
        }
        if crate::series::direct(item) {
            score += 1;
        } else if item.source == crate::requests::SOURCE {
            if let Some(wide) = item.plan["wideArt"].as_bool() {
                score += if wide { 1 } else { -1 };
            }
        } else {
            return false;
        }
    }
    score > 0
}

// Keep the catalog's portrait jackets, artist circles and square sleeves.
// The remote and virtualized row must use exactly the same horizontal pitch.
pub(super) fn media_shelf(shelf: crate::Shelf) -> bool {
    use crate::Shelf::*;
    cfg!(target_os = "tvos") && matches!(shelf, Music | Podcasts | Books | Audiobooks)
}

pub(super) fn media_credit(tile: &Tile) -> &str {
    let subtitle = tile.subtitle.trim();
    if tile.shelf == crate::Shelf::Music
        && tile.category == "Audio"
        && matches!(subtitle, "Audio" | "")
    {
        if let Some(album) = tile.plan["album"].as_str().map(str::trim)
            && !album.is_empty()
            && album != tile.title
        {
            return album;
        }
        return "Song";
    }
    if subtitle == tile.title { "" } else { subtitle }
}

pub(super) fn card_width(shelf: crate::Shelf, book: bool, compact: bool, portrait: bool) -> f32 {
    if book && media_shelf(shelf) {
        return if shelf == crate::Shelf::Books {
            178.
        } else {
            198.
        };
    }
    match (book, portrait, compact) {
        (true, true, _) => 144.,
        (true, false, _) => 164.,
        (false, true, _) => 202.,
        (false, false, true) => 214.,
        _ => 252.,
    }
}

#[test]
fn remote_card_identity_preserves_unicode_and_embedded_delimiters() {
    let tile = Target {
        source: "a:ç".into(),
        id: "b:23:other".into(),
    };
    let key = tile.element_id();
    let parsed = Target::from_element_id(&key).unwrap();
    assert_eq!(parsed.source, tile.source);
    assert_eq!(parsed.id, tile.id);
    for bad in ["title", "card:1:ç:id", "card:22:x:id", "card:1:xy"] {
        assert!(Target::from_element_id(bad).is_none());
    }
}
