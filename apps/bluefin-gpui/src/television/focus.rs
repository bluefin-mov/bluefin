//! tvOS has one Metal surface. Use its painted button tree for both movement
//! and Select, rather than maintaining a second list of actions per screen.
use super::*;
use crate::tv_direction::{Direction, reveal_axis};
use gpui::{BorderStyle, ElementId, GlobalElementId, Pixels, TvControl};
use std::rc::Rc;

fn send_frames(frames: &[[f32; 5]], current: usize, reading: bool) {
    unsafe extern "C" {
        fn bluefin_tv_focus_frames(data: *const f32, count: usize, current: usize, reading: bool);
    }
    // Swift copies the five floats per item before the call returns.
    unsafe { bluefin_tv_focus_frames(frames.as_ptr().cast(), frames.len(), current, reading) }
}

#[derive(Default)]
pub(crate) struct Focus(Rc<RefCell<Map>>);

#[derive(Default)]
struct Map {
    controls: Vec<TvControl>,
    current: Option<GlobalElementId>,
    aim: Option<f32>,
    page: Option<Page>,
    parents: Vec<(Page, GlobalElementId)>,
    visible: bool,
    cadence: crate::tv_direction::Cadence,
    last_body: Option<GlobalElementId>,
    frames: Vec<[f32; 5]>,
    last_poster: Option<gpui::Point<Pixels>>,
}

#[derive(Clone, PartialEq, Eq)]
struct Page {
    shelf: Shelf,
    settings: &'static str,
    library: bool,
    sports_depth: usize,
    expanded: bool,
    channel_options: bool,
    folder: Option<(String, String)>,
    detail: Option<(String, String)>,
}

impl Page {
    fn new(ui: &Bluefin) -> Self {
        let identity = |t: &Tile| (t.source.clone(), t.id.clone());
        Self {
            shelf: ui.shelf,
            settings: if matches!(ui.shelf, Shelf::Remote | Shelf::Settings) {
                ui.settings.title()
            } else {
                ""
            },
            library: ui.all_titles,
            sports_depth: if ui.shelf == Shelf::Sports {
                ui.sports.depth()
            } else {
                0
            },
            expanded: ui.guide.expanded,
            channel_options: ui.guide.edit_checks.is_some(),
            folder: ui.parent.as_ref().map(identity),
            detail: ui.detail.as_ref().map(identity),
        }
    }
}

fn part(id: &ElementId) -> (&str, Option<usize>) {
    match id {
        ElementId::Name(s) => (s, None),
        ElementId::NamedInteger(s, i) => (s, Some(*i as usize)),
        _ => ("", None),
    }
}

fn label(c: &TvControl) -> &str {
    c.id.last().map_or("", |id| part(id).0)
}

fn index(c: &TvControl, name: &str) -> Option<usize> {
    c.id.iter().rev().find_map(|id| {
        let (key, i) = part(id);
        if key == name { i } else { None }
    })
}

fn card(c: &TvControl) -> bool {
    label(c).starts_with("card:")
}

fn card_button(c: &TvControl) -> bool {
    matches!(label(c), "card-info" | "shelf-info" | "shelf-action")
}

fn feature(c: &TvControl) -> bool {
    c.id.iter()
        .any(|id| matches!(part(id).0, "hero" | "detail-stage"))
}

fn menu(c: &TvControl) -> bool {
    index(c, "nav").is_some()
}

// Scroll the innermost horizontal rail first, then its containing page. Frame
// coordinates already include the previous offset. Never move sibling rails.
fn reveal(c: &TvControl, show_top: bool) -> bool {
    let mut bounds = c.bounds;
    let mut moved = false;
    for handle in c.scroll.iter().rev() {
        let view = handle.bounds();
        let old = handle.offset();
        let max = handle.max_offset();
        // Leave the next row inside UIKit's visible focus area. Ending
        // every move at the last pixel forces a failed movement and breaks
        // tvOS momentum. Reserve space only on pages that can scroll.
        let inset = if max.y > px(0.) && (card(c) || card_button(c)) {
            ((view.size.height - bounds.size.height - px(16.)) * 0.5)
                .clamp(px(0.), view.size.height * 0.23)
        } else {
            px(0.)
        };
        let next = gpui::point(
            reveal_axis(
                bounds.left(),
                bounds.right(),
                view.left(),
                view.right(),
                old.x,
                max.x,
                false,
            ),
            reveal_axis(
                bounds.top(),
                bounds.bottom(),
                view.top() + inset,
                view.bottom() - inset,
                old.y,
                max.y,
                show_top,
            ),
        );
        if next != old {
            handle.set_offset(next);
            bounds.origin += next - old;
            moved = true;
        }
    }
    moved
}

impl Map {
    fn current(&self) -> Option<&TvControl> {
        self.current
            .as_ref()
            .and_then(|id| self.controls.iter().find(|c| c.id == *id))
    }

    fn enter(&mut self, page: Page) {
        if self.page.as_ref() == Some(&page) {
            return;
        }
        self.cadence = Default::default();
        self.last_body = None;
        let previous = self.page.replace(page.clone());
        let old = self.current.take();
        self.aim = None;
        if let Some(i) = self.parents.iter().rposition(|(p, _)| p == &page) {
            self.current = Some(self.parents[i].1.clone());
            self.parents.truncate(i);
        } else if let (Some(previous), Some(old)) = (previous, old)
            && self.controls.iter().any(|c| c.id == old && !menu(c))
        {
            if self.parents.len() >= 24 {
                self.parents.remove(0);
            }
            self.parents.push((previous, old));
        }
    }

    fn pick(&self, page: &Page, selected: usize) -> Option<&TvControl> {
        let body = || self.controls.iter().filter(|c| !menu(c));
        if let Some(c) = self.current().filter(|c| !menu(c)) {
            return Some(c);
        }
        // Async updates can move a poster to a different shelf. Prefer
        // its stable media identity to the first button on the page.
        if let Some(id) = self.current.as_ref().and_then(|id| id.last())
            && part(id).0.starts_with("card:")
        {
            if let Some(c) = body().find(|c| c.id.last() == Some(id)) {
                return Some(c);
            }
            // A personal library can replace the entire starter collection
            // after launch. Keep the viewer in the same place on screen.
            if let Some(point) = self.last_poster {
                let distance = |c: &TvControl| {
                    let delta = c.bounds.center() - point;
                    f32::from(delta.x).hypot(f32::from(delta.y))
                };
                if let Some(c) = body()
                    .filter(|c| card(c))
                    .min_by(|a, b| distance(a).total_cmp(&distance(b)))
                {
                    return Some(c);
                }
            }
        }
        body()
            .find(|c| match page.shelf {
                _ if page.detail.is_some() => {
                    label(c) == "feature-start" || index(c, "catalog-action") == Some(0)
                }
                Shelf::Games => index(c, "game") == Some(selected),
                Shelf::More => index(c, "open-section") == Some(selected),
                Shelf::Settings | Shelf::Remote => index(c, "setting") == Some(selected),
                Shelf::Search => label(c) == "search-field",
                Shelf::Guide => {
                    label(c) == "channel" && index(c, "guide-channel") == Some(selected)
                }
                _ => label(c) == "feature-start" || index(c, "title") == Some(selected),
            })
            .or_else(|| body().find(|c| card(c)))
            .or_else(|| body().next())
    }

    fn reveal(&self, c: &TvControl) -> bool {
        if c.scroll.is_empty() {
            return false;
        }
        // Hero actions, including both carousel arrows, belong to the whole
        // feature. The first row on pages without artwork includes its heading.
        let header = feature(c)
            || matches!(label(c), "discover-mode" | "all-titles-mode")
            || !self
                .controls
                .iter()
                .any(|other| !menu(other) && other.bounds.bottom() <= c.bounds.top());
        reveal(c, header)
    }

    fn step(
        &mut self,
        direction: Direction,
        scope: search::Scope,
        native: Option<usize>,
    ) -> Option<TvControl> {
        let fast = self.cadence.step(direction, std::time::Instant::now());
        let current = self.current()?;
        let mut aim = self.aim.unwrap_or_else(|| current.bounds.center().x.into());
        // Go straight to the first result after typing. Up from that row
        // still reaches the filters. With no results, use the active filter.
        if matches!(direction, Direction::Down)
            && label(current) == "search-field"
            && self
                .page
                .as_ref()
                .is_some_and(|page| page.shelf == Shelf::Search)
            && let Some(first) = self
                .controls
                .iter()
                .find(|c| label(c) == "title" && index(c, "title") == Some(0))
                .cloned()
        {
            self.aim = None;
            self.current = Some(first.id.clone());
            self.visible = !self.reveal(&first);
            return Some(first);
        }
        if matches!(direction, Direction::Down)
            && label(current) == "search-field"
            && let Some(i) = search::FACETS.iter().position(|(s, _)| *s == scope)
            && let Some(chip) = self.controls.iter().find(|c| index(c, "finder") == Some(i))
        {
            aim = chip.bounds.center().x.into();
        }
        // Nested actions overlap their parent on both axes. Use Right for a
        // trailing button, and Down for the action beneath a poster, keeping
        // a single horizontal step between neighboring posters.
        let trailing = |parent: &TvControl, button: &TvControl| {
            matches!(
                (label(parent), label(button)),
                ("title", "activate") | ("search-field", "clear-search")
            ) && button.id.starts_with(&parent.id)
        };
        let secondary = |parent: &TvControl, button: &TvControl| {
            card(parent) && card_button(button) && button.id.starts_with(&parent.id)
        };
        // The carousel arrows and the action pills can sit at different
        // heights when a feature switches between video and cover art.
        let feature_row = feature(current) && !direction.vertical();
        // The carousel controls share a logical row with the Home actions,
        // even if a book cover places the arrows below the Play button.
        let leave_home_feature = direction.vertical()
            && feature(current)
            && self.page.as_ref().is_some_and(|p| p.shelf == Shelf::Home && p.detail.is_none());
        // Prefer UIKit's target for ordinary movement. Virtualized rows,
        // nested buttons and the jump between a title and its first poster
        // need the full painted tree and the remembered horizontal aim.
        let retain_column = direction.vertical()
            && (self.aim.is_some() || label(current) == "search-field" || feature(current));
        let proposed = native.and_then(|i| self.controls.get(i)).filter(|c| {
            !retain_column
                && !feature_row
                && !menu(c)
                && !card_button(c)
                && direction.score(current.bounds, c.bounds, aim).is_some()
        });
        // While UIKit is repeating, move by content row. The first step
        // still reaches the Info buttons. Reversal, a pause
        // or a new button press restores precision immediately.
        let rapid_row = (fast && (card(current) || card_button(current))).then(|| {
            self.controls
                .iter()
                .filter(|c| card(c))
                .filter_map(|c| {
                    direction
                        .score(current.bounds, c.bounds, aim)
                        .map(|score| (score, c))
                })
                .min_by(|a, b| a.0.total_cmp(&b.0))
                .map(|(_, c)| c)
        });
        let next = self
            .controls
            .iter()
            .filter(|c| !menu(c))
            .filter_map(|c| {
                let score = match direction {
                    _ if rapid_row.flatten().is_some_and(|r| std::ptr::eq(c, r)) => -2.,
                    Direction::Right if trailing(current, c) => -1.,
                    Direction::Left if trailing(c, current) => -1.,
                    Direction::Down if secondary(current, c) => -1.,
                    Direction::Up if secondary(c, current) => -1.,
                    _ if card_button(c) => return None,
                    _ if feature_row && !feature(c) => return None,
                    _ if leave_home_feature && feature(c) => return None,
                    _ if proposed.is_some_and(|target| std::ptr::eq(c, target)) => -0.5,
                    Direction::Right
                        if feature_row && c.bounds.left() >= current.bounds.right() =>
                    {
                        (c.bounds.left() - current.bounds.right()).into()
                    }
                    Direction::Left if feature_row && c.bounds.right() <= current.bounds.left() => {
                        (current.bounds.left() - c.bounds.right()).into()
                    }
                    _ => direction.score(current.bounds, c.bounds, aim)?,
                };
                Some((score, c))
            })
            .min_by(|(a, _), (b, _)| a.total_cmp(b))?
            .1
            .clone();
        self.aim = direction.vertical().then_some(aim);
        self.current = Some(next.id.clone());
        self.visible = !self.reveal(&next);
        Some(next)
    }

    // UIKit needs real focus regions for its directional search, swipes and
    // held-button repeat. Send only visible geometry, never library metadata.
    fn publish_frames(&mut self, w: &Window, focus: &TvControl) {
        let screen = visible_area(w);
        let mut current = None;
        self.frames.clear();
        for (index, c) in self.controls.iter().enumerate() {
            if !screen.intersects(&c.bounds) {
                continue;
            }
            let rect = c
                .scroll
                .iter()
                .fold(c.bounds.intersect(&screen), |r, h| r.intersect(&h.bounds()));
            if rect.size.width < px(8.) || rect.size.height < px(8.) {
                continue;
            }
            if c.id == focus.id {
                current = Some(self.frames.len());
            }
            self.frames.push([
                index as f32,
                f32::from(rect.left() - screen.left()) / f32::from(screen.size.width),
                f32::from(rect.top() - screen.top()) / f32::from(screen.size.height),
                f32::from(rect.size.width) / f32::from(screen.size.width),
                f32::from(rect.size.height) / f32::from(screen.size.height),
            ]);
        }
        if let Some(current) = current {
            send_frames(&self.frames, current, false);
        }
    }

    fn paint(
        &mut self,
        w: &mut Window,
        page: Page,
        slot: Option<usize>,
        selected: usize,
        background: Option<&GlobalElementId>,
    ) {
        self.enter(page.clone());
        // Right from any sidebar row returns to the saved control.
        // Resolve it before replacing the previous frame's controls.
        if slot.is_none() && self.current().is_some_and(menu) {
            self.current = self.last_body.take();
        }
        self.controls.clear();
        // The stacked channel caption duplicates the channel button.
        self.controls
            .extend(w.drain_tv_controls().filter(|c| label(c) != "station-name"));
        let focus = match slot {
            Some(i) => self.controls.iter().find(|c| index(c, "nav") == Some(i)),
            None => self.pick(&page, selected),
        }
        .cloned();
        self.visible = false;
        let Some(focus) = focus else {
            self.current = None;
            return;
        };
        if !menu(&focus) {
            self.last_body = Some(focus.id.clone());
            self.last_poster = card(&focus).then(|| focus.bounds.center());
        }
        if self.current.as_ref() != Some(&focus.id) {
            self.aim = None;
        }
        self.current = Some(focus.id.clone());
        // A page change or a newly populated row can replace the provisional
        // target. Paint the new button on the next frame, never over its label.
        let button = (!menu(&focus) && !card(&focus)).then_some(&focus.id);
        if self.reveal(&focus) || background != button {
            w.request_animation_frame();
        }
        let bounds = focus.bounds;
        let visible = focus
            .scroll
            .iter()
            .fold(visible_area(w), |b, s| b.intersect(&s.bounds()));
        self.visible = visible.contains(&bounds.center());
        if self.visible {
            self.publish_frames(w, &focus);
        }
        // Only artwork needs a foreground indicator. The sidebar keeps
        // its own selection and all other controls own their background.
        if self.visible && card(&focus) && !menu(&focus) {
            let rect = bounds.intersect(&visible);
            w.paint_quad(gpui::quad(
                rect.dilate(px(3.)).intersect(&visible_area(w)),
                px(19.),
                rgba(0),
                px(3.),
                rgb(PERIWINKLE),
                BorderStyle::Solid,
            ));
        }
    }
}

impl Bluefin {
    pub(crate) fn focus_overlay(&self, w: &mut Window) -> impl IntoElement + use<> {
        let map = self.tv_focus.0.clone();
        let page = Page::new(self);
        let selected = self.selected;
        let slot = self.in_menu.then(|| {
            let size = visible_area(w).size;
            let mut nav = Layout::new(
                &self.order,
                size.width.into(),
                size.height.into(),
                self.television,
            );
            self.sidebar.apply(&mut nav);
            self.menu_slot
                .unwrap_or_else(|| nav.current(self.shelf))
                .min(nav.entries.len() - 1)
        });
        let reading = self.reader.is_some() || self.games.active();
        let playing = self.player.is_some();
        let mut background = None;
        if !reading && !playing && slot.is_none() {
            let m = map.borrow();
            if m.page.as_ref() == Some(&page) {
                let target = if m.current().is_some_and(menu) {
                    m.controls
                        .iter()
                        .find(|c| Some(&c.id) == m.last_body.as_ref())
                } else {
                    m.current()
                };
                if let Some(button) = target.filter(|c| !menu(c) && !card(c)) {
                    // Leave the artwork visible through the glass. Its rim and
                    // contents are drawn after this translucent base layer.
                    let tint = if self.preferences.glass {
                        rgba((PERIWINKLE << 8) | 132)
                    } else {
                        rgb(PERIWINKLE)
                    };
                    w.set_tv_background(button.id.clone(), tint);
                    background = Some(button.id.clone());
                }
            }
        }
        gpui::canvas(
            |_, _, _| (),
            move |_, _, w, _| {
                if reading {
                    // Give UIKit a quiet target in each direction instead of
                    // moving among the hidden controls behind the book.
                    const READER: [[f32; 5]; 5] = [
                        [0., 0.4, 0.4, 0.2, 0.2],
                        [1., 0.1, 0.4, 0.2, 0.2],
                        [2., 0.7, 0.4, 0.2, 0.2],
                        [3., 0.4, 0.1, 0.2, 0.2],
                        [4., 0.4, 0.7, 0.2, 0.2],
                    ];
                    send_frames(&READER, 0, true);
                } else if !playing {
                    map.borrow_mut()
                        .paint(w, page, slot, selected, background.as_ref());
                }
            },
        )
        .absolute()
        .inset_0()
        .size_full()
    }

    fn focused_card(&self, c: &TvControl) -> Option<Tile> {
        let target = surface::Target::from_element_id(label(c))?;
        self.results()
            .into_iter()
            .chain(self.home_release())
            .find(|t| target.matches(t))
            .cloned()
    }

    fn track_control(&mut self, c: &TvControl) {
        if let Some(i) = ["title", "setting", "destination", "guide-channel", "game"]
            .into_iter()
            .find_map(|key| index(c, key))
        {
            self.selected = i;
        }
        if self.shelf == Shelf::Guide {
            self.guide.star = label(c) == "star";
        }
        self.finder.cursor = index(c, "finder");
        self.rail_focus = surface::Target::from_element_id(label(c));
        self.feature_choice = match label(c) {
            "feature-info" => 1,
            "feature-all" => 2,
            _ => 0,
        };
    }

    pub(super) fn remote(
        &mut self,
        key: &str,
        native: Option<usize>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Dispatch {
        if self.in_menu || !matches!(key, "up" | "down") {
            self.tv_focus.0.borrow_mut().cadence = Default::default();
        }
        if self.reader.is_some() || self.player.is_some() || self.searching
            || self.games.active() {
            return Dispatch::Key;
        }
        if self.move_shelf_key(key, cx) {
            return Dispatch::Handled;
        }
        let layout = visible_area(w).size;
        let mut nav = Layout::new(
            &self.order,
            layout.width.into(),
            layout.height.into(),
            self.television,
        );
        self.sidebar.apply(&mut nav);
        if self.in_menu {
            let i = self
                .menu_slot
                .unwrap_or_else(|| nav.current(self.shelf))
                .min(nav.entries.len() - 1);
            if self.move_sidebar_key(key, i, &nav) {
                return Dispatch::Handled;
            }
            if key == "escape" {
                if i == nav.current(self.shelf) && self.shelf == Shelf::Home {
                    return Dispatch::Exit;
                }
                self.menu_slot = None;
                self.tv_focus.0.borrow_mut().parents.clear();
                if self.shelf != Shelf::Home {
                    self.browse(Shelf::Home);
                }
                return Dispatch::Handled;
            }
            if matches!(key, "space" | "left") {
                return Dispatch::Handled;
            }
            if key == "up" && i == 0 && self.home_root() {
                let item = self
                    .tv_focus
                    .0
                    .borrow()
                    .controls
                    .iter()
                    .find(|c| label(c) == "local-setup")
                    .cloned();
                if let Some(item) = item {
                    self.tv_focus.0.borrow_mut().current = Some(item.id);
                    self.in_menu = false;
                    self.menu_slot = None;
                }
                return Dispatch::Handled;
            }
            // Moving out of the sidebar never opens the row under the cursor.
            // Keep the current page, scroll offsets and last focused control.
            if key == "right" || key == "enter" && nav.entries[i] == Entry::Page(self.shelf) {
                if key == "enter" && self.shelf == Shelf::Search && self.detail.is_none() {
                    self.searching = true;
                }
                self.in_menu = false;
                self.menu_slot = None;
                return Dispatch::Handled;
            }
            if key == "enter" {
                if nav.entries[i] == Entry::Connect {
                    self.open_instance();
                } else {
                    self.tv_focus.0.borrow_mut().parents.clear();
                    self.go_to(nav.entries[i]);
                }
                return Dispatch::Handled;
            }
            return Dispatch::Key;
        }
        if key == "escape" {
            let parent = self
                .tv_focus
                .0
                .borrow()
                .parents
                .last()
                .map(|(p, _)| (p.shelf, p.library));
            if self.detail.is_none()
                && self.parent.is_none()
                && !self.all_titles
                && !self.guide.expanded
                && self.guide.edit_checks.is_none()
                && (self.shelf != Shelf::Sports || self.sports.depth() == 0)
                && (self.shelf != Shelf::Settings || self.settings.overview())
                && let Some((parent, library)) = parent
                && parent != self.shelf
                && !(self.shelf == Shelf::Sources && self.settings.public_from_settings)
            {
                // Sources can also be opened from an empty personal library.
                // Restore its mode before matching the saved control.
                self.browse(parent);
                self.searching = false;
                self.all_titles = library;
                self.changed(cx);
                return Dispatch::Handled;
            }
            return Dispatch::Key;
        }
        // Never activate the previous page during a navigation transition.
        if self.tv_focus.0.borrow().page.as_ref() != Some(&Page::new(self)) {
            return Dispatch::Handled;
        }
        if let Some(direction) = Direction::parse(key) {
            let next = self
                .tv_focus
                .0
                .borrow_mut()
                .step(direction, self.finder.scope, native);
            if let Some(c) = next {
                self.track_control(&c);
            } else if self.detail.is_none()
                && self.guide.edit_checks.is_none()
                && !self.guide.expanded
                && key == "left"
            {
                self.in_menu = true;
                self.menu_slot = None;
                self.finder.cursor = None;
            }
            return Dispatch::Handled;
        }
        let Some(c) = self
            .tv_focus
            .0
            .borrow()
            .current()
            .cloned()
            .filter(|c| !menu(c))
        else {
            return Dispatch::Handled;
        };
        if !self.tv_focus.0.borrow().visible {
            return Dispatch::Handled;
        }
        // The label is never a remote stop. Hold the leading card to
        // reorder its shelf. Other cards retain their detail shortcut.
        if key == "i" && card(&c) && self.detail.is_none() {
            let group = |v: &TvControl| {
                v.id.iter()
                    .find_map(|id| part(id).0.strip_prefix("category-")?.parse::<usize>().ok())
            };
            if let Some(row) = group(&c) {
                let first = self
                    .tv_focus
                    .0
                    .borrow()
                    .controls
                    .iter()
                    .find(|v| card(v) && group(v) == Some(row))
                    .is_some_and(|v| v.id == c.id);
                if first && self.begin_shelf_move(row, cx) {
                    return Dispatch::Handled;
                }
            }
        }
        if key == "i" {
            if let Some(tile) = self.focused_card(&c).or_else(|| {
                (label(&c).starts_with("feature-") && self.detail.is_none())
                    .then(|| self.feature(&self.results()).cloned())
                    .flatten()
            }) {
                self.show_search_detail(tile);
            } else if let Some(i) = index(&c, "title") {
                if let Some(t) = self.results().get(i).copied().cloned() {
                    self.show_search_detail(t);
                }
            }
            return Dispatch::Handled;
        }
        if key == "space" {
            if let Some(tile) = self.focused_card(&c) {
                self.activate(tile, cx);
                return Dispatch::Handled;
            }
            if let Some(i) = index(&c, "title") {
                self.play(i, cx);
                return Dispatch::Handled;
            }
            // Play/Pause must never toggle a preference, reorder a tab
            // or confirm a destructive action.
            if !matches!(
                label(&c),
                "feature-start"
                    | "channel"
                    | "program"
                    | "no-program"
                    | "search-field"
                    | "activate"
                    | "guide-action"
            ) {
                return Dispatch::Handled;
            }
        }
        if matches!(key, "enter" | "space") {
            self.track_control(&c);
            return Dispatch::Activate(c);
        }
        Dispatch::Handled
    }
}

pub(super) enum Dispatch {
    Key,
    Exit,
    Handled,
    Activate(TvControl),
}

impl Focus {
    // Edit changes the row index. Keep the arrow attached to the section
    // the viewer moved, falling back to its title at a list boundary.
    pub(crate) fn follow_section(&self, row: usize) {
        let mut map = self.0.borrow_mut();
        let Some(c) = map.current() else { return };
        let action = label(c);
        map.current = map
            .controls
            .iter()
            .find(|v| index(v, "destination") == Some(row) && label(v) == action)
            .map(|v| v.id.clone());
    }

    pub(super) fn description(&self, ui: &Bluefin) -> String {
        let map = self.0.borrow();
        let kind = if ui.games.active() {
            ui.games.control_description()
        } else if ui.player.is_some() {
            "player".into()
        } else if let Some(reader) = &ui.reader {
            reader.focus_description().into()
        } else if let Some(c) = map.current() {
            let (name, number) = part(c.id.last().unwrap());
            if let Some(i) = index(c, "nav") {
                format!("menu-{i}")
            } else if card(c) {
                let i = map
                    .controls
                    .iter()
                    .filter(|x| card(x))
                    .position(|x| x.id == c.id)
                    .unwrap_or_default();
                format!("card-{i}")
            } else if let Some(row) = index(c, "guide-channel") {
                format!("{name}-{row}")
            } else if name.starts_with("sports-") {
                "sport".into()
            } else if let Some(i) = number {
                format!("{name}-{i}")
            } else if name.chars().all(|v| v.is_ascii_alphabetic() || v == '-') {
                name.to_owned()
            } else {
                "control".into()
            }
        } else {
            "empty".into()
        };
        format!(
            "{:?} {} {} {} {}",
            ui.shelf,
            if ui.detail.is_some() {
                "detail"
            } else if ui.shelf == Shelf::Settings && !ui.settings.overview() {
                "submenu"
            } else if ui.guide.expanded {
                "expanded"
            } else if ui.shelves.moving() || ui.sidebar.moving() {
                "moving"
            } else if ui.editing_menu {
                "editing"
            } else if ui.all_titles {
                "library"
            } else {
                "page"
            },
            kind,
            if ui.scroll.offset().y == px(0.) {
                "top"
            } else {
                "scrolled"
            },
            if map.visible { "visible" } else { "hidden" }
        )
    }
}
