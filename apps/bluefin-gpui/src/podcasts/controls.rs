//! Show-page actions share one ordering for pointer and remote navigation.
use super::*;
use crate::{NAVY, PERIWINKLE, nav_icon};
use gpui::{FontWeight, div, prelude::*, px, rgb};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Control {
    Back,
    Latest,
    Clear,
    Follow,
}

impl Library {
    pub(crate) fn controls_focused(&self) -> bool {
        self.control.is_some()
    }
}

impl Bluefin {
    pub(crate) fn podcast_groups<'a>(&self, groups: &mut Vec<(String, Vec<&'a Tile>)>) {
        let follows = &self.preferences.podcast_follows;
        if self.shelf != Shelf::Podcasts || !self.category.is_empty() || follows.is_empty() {
            return;
        }
        // Keep one focus target per show. Topic filters still use the original
        // show category, so following a show never takes it out of a search.
        let mut following = Vec::new();
        for (_, shows) in groups.iter_mut() {
            shows.retain(|tile| {
                if tile.source == SOURCE && follows.contains(&tile.id) {
                    following.push(*tile);
                    false
                } else {
                    true
                }
            });
        }
        if !following.is_empty() {
            groups.retain(|(_, shows)| !shows.is_empty());
            groups.insert(0, ("Following".into(), following));
        }
    }

    pub(super) fn podcast_actions(&self) -> &'static [Control] {
        use Control::*;
        if self.podcasts.show.is_none() {
            return &[Back];
        }
        if !self.query.trim().is_empty() {
            &[Back, Clear, Follow]
        } else if self
            .podcasts
            .episodes
            .first()
            .is_some_and(|e| e.published.is_some())
        {
            &[Back, Latest, Follow]
        } else {
            &[Back, Follow]
        }
    }

    fn toggle_follow(&mut self) -> Result<(), String> {
        let mut prefs = host::preferences()?;
        let parent = self
            .parent
            .as_ref()
            .filter(|t| {
                t.source == SOURCE
                    && prefs.permits(t)
                    && self
                        .podcasts
                        .show
                        .as_ref()
                        .is_some_and(|s| s.tile.id == t.id)
            })
            .ok_or("This show is unavailable.")?;
        let follows = &mut prefs.podcast_follows;
        if !follows.remove(&parent.id) {
            follows.insert(parent.id.clone());
        }
        #[cfg(target_family = "wasm")]
        index::remember(parent, follows.contains(&parent.id))?;
        host::save_podcast_follows(follows)?;
        self.preferences.podcast_follows = prefs.podcast_follows;
        // A show just moved to or from the first rail. The old scroll offset
        // and focused column no longer describe this layout.
        if let Some(view) = &mut self.podcasts.directory
            && view.category.is_empty()
        {
            view.scroll = Default::default();
            view.rails.clear();
            view.focus = None;
            view.preferred_column = 0;
        }
        Ok(())
    }

    fn podcast_action(&mut self, action: Control, cx: &mut Context<Self>) {
        if !self.podcast_actions().contains(&action) {
            return;
        }
        self.error.clear();
        match action {
            Control::Back => self.up_folder(),
            Control::Follow => {
                self.finish_podcast_search();
                if let Err(e) = self.toggle_follow() {
                    self.error = e;
                }
            }
            Control::Clear => {
                self.query.clear();
                self.finish_podcast_search();
                self.selected = 0;
                self.podcasts.control = None;
                self.reset_scroll();
            }
            Control::Latest => {
                let list = self.podcasts.rows.iter().collect::<Vec<_>>();
                let current = crate::progress::continuation(&list).unwrap_or(0);
                if let Some(ep) = list.get(current) {
                    // activate re-resolves the ID on the visible page and
                    // rechecks the device's current source choices.
                    self.selected = current;
                    self.activate((*ep).clone(), cx);
                }
            }
        }
        self.changed(cx);
    }

    pub(crate) fn podcast_controls_key(&mut self, key: &str, cx: &mut Context<Self>) -> bool {
        if self.shelf != Shelf::Podcasts || self.parent.is_none() {
            return false;
        }
        if let Some(control) = self.podcasts.control {
            match key {
                "left" | "right" => {
                    let actions = self.podcast_actions();
                    let index = actions
                        .iter()
                        .position(|&c| c == control)
                        .unwrap_or_default();
                    let next = if key == "left" {
                        index.saturating_sub(1)
                    } else {
                        (index + 1).min(actions.len() - 1)
                    };
                    self.podcasts.control = Some(actions[next]);
                }
                "up" | "tab" => {
                    self.podcasts.control = None;
                    self.in_menu = true;
                }
                "down" => {
                    if !self.podcasts.rows.is_empty() {
                        self.podcasts.control = None;
                        self.selected = 0;
                        self.scroll.scroll_to_item(1);
                    }
                }
                "enter" | "space" => self.podcast_action(control, cx),
                "back" | "escape" => self.podcast_action(Control::Back, cx),
                "i" | "info" => return true,
                _ => return false,
            }
        } else if key == "up" && self.selected == 0 {
            let actions = self.podcast_actions();
            self.podcasts.control = Some(match actions {
                [_, primary @ (Control::Latest | Control::Clear), ..] => *primary,
                _ => Control::Back,
            });
            self.scroll.set_offset(Default::default());
        } else {
            return false;
        }
        true
    }

    pub(crate) fn podcast_controls(&self, ink: u32, cx: &mut Context<Self>) -> gpui::Div {
        let mut page = div().flex().flex_col().gap_3();
        let Some(show) = &self.parent else {
            return page;
        };
        if self.podcasts.show.is_some() {
            let cover = if let Some(art) = self.artwork(show) {
                div()
                    .relative()
                    .size(px(72.))
                    .flex_none()
                    .child(crate::cinema::fitted(art, 72., 72., 8.))
                    .into_any_element()
            } else {
                div()
                    .size(px(72.))
                    .relative()
                    .flex()
                    .items_center()
                    .justify_center()
                    .when_some(self.previews.visible(show, cx), |d, layer| d.child(layer))
                    .child(nav_icon(Shelf::Podcasts).size(px(36.)).text_color(rgb(ink)))
                    .into_any_element()
            };
            page = page.child(
                div().flex().items_center().gap_3().child(cover).child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_1()
                        .min_w_0()
                        .gap_1()
                        .child(
                            div()
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(show.subtitle.clone()),
                        )
                        .child(
                            div()
                                .text_sm()
                                .line_clamp(2)
                                .text_ellipsis()
                                .child(show.description.clone()),
                        ),
                ),
            );
        }
        let mut bar = div().flex().flex_wrap().items_center().gap_2();
        for &action in self.podcast_actions() {
            let (id, label) = match action {
                Control::Back
                    if self
                        .podcasts
                        .directory
                        .as_ref()
                        .is_some_and(|view| view.shelf == Shelf::Search) =>
                {
                    ("podcast-back", "‹ Back to Search")
                }
                Control::Back => ("podcast-back", "‹ Back"),
                Control::Latest => {
                    let list = self.podcasts.rows.iter().collect::<Vec<_>>();
                    let label = match crate::progress::continuation(&list) {
                        Some(i) if crate::progress::fraction(list[i]).is_some() => "Resume",
                        Some(_) => "Play next",
                        None => "Play Latest",
                    };
                    ("podcast-latest", label)
                }
                Control::Clear => ("podcast-clear", "Clear Search"),
                Control::Follow => (
                    "podcast-follow",
                    if self.preferences.podcast_follows.contains(&show.id) {
                        "Unsubscribe"
                    } else {
                        "Subscribe"
                    },
                ),
            };
            let show_id = show.id.clone();
            let focused = self.podcasts.control == Some(action) && !self.in_menu && !self.searching;
            bar = bar.child(
                self.button(id, label, ink)
                    .px_3()
                    .text_sm()
                    .when(action == Control::Latest, |d| {
                        d.bg(rgb(PERIWINKLE)).text_color(rgb(NAVY))
                    })
                    .when(focused, |d| {
                        d.border_2()
                            .border_color(rgb(ink))
                            .font_weight(FontWeight::BOLD)
                    })
                    .on_click(cx.listener(move |ui, _, _, cx| {
                        if ui
                            .parent
                            .as_ref()
                            .is_some_and(|p| p.source == SOURCE && p.id == show_id)
                        {
                            ui.podcasts.control = None;
                            ui.podcast_action(action, cx);
                        }
                    })),
            );
        }
        page = page.child(bar);
        let count = self.podcasts.episodes.len();
        if count > 0 {
            let label = if count == 1 {
                "recent episode"
            } else {
                "recent episodes"
            };
            let prefix = if self.query.trim().is_empty() {
                String::new()
            } else {
                format!("{} of ", self.podcasts.rows.len())
            };
            page = page.child(div().text_sm().child(format!("{prefix}{count} {label}")));
        }
        page
    }
}
