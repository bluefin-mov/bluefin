//! Home ranks the same authorized tiles that activation rechecks. Dates,
//! playback plans and private titles never become public discovery queries.
use super::*;

#[derive(Default)]
pub(super) struct Home {
    pub selection: Option<surface::Target>,
    // Session-only snapshots of public listings that leave the active tab.
    pub discoveries: Vec<Tile>,
    pub opened: Vec<Tile>,
    pub online: requests::HomePicks,
    pub shortcuts: ScrollHandle,
    #[cfg(all(target_family = "wasm", feature = "static-site", not(test)))]
    pub waiting_for_library: Option<bool>,
}

impl Home {
    pub fn allows_art(&self, url: &str, prefs: &Availability) -> bool {
        self.online.browsing()
            && self
                .discoveries
                .iter()
                .any(|t| t.preview.as_deref() == Some(url) && Self::allowed(t, prefs))
    }

    pub fn allowed(t: &Tile, prefs: &Availability) -> bool {
        prefs.permits(t)
            && (t.source != requests::SOURCE || prefs.source_enabled("wikimedia"))
            && (t.shelf != Shelf::Podcasts || prefs.source_enabled(podcasts::SOURCE))
    }

    pub fn remember(&mut self, tile: &Tile) {
        // Never retain a file handle, library credential or a private stream.
        if !matches!(tile.source.as_str(), podcasts::SOURCE | editions::ARCHIVE) {
            return;
        }
        self.opened
            .retain(|t| t.id != tile.id || t.source != tile.source);
        self.opened.insert(0, tile.clone());
        self.opened.truncate(36);
    }
}

pub(super) fn label(t: &Tile) -> &'static str {
    match t.shelf {
        Shelf::Books => "Continue Reading",
        Shelf::Music if t.category == "MusicVideo" => "Continue Watching",
        Shelf::Podcasts if t.plan["item"]["kind"] == "movie" => "Continue Watching",
        Shelf::Music | Shelf::Podcasts | Shelf::Audiobooks | Shelf::Radio => "Continue Listening",
        _ => "Continue Watching",
    }
}

pub(super) fn direct(t: &Tile) -> bool {
    matches!(cinema::primary(t), Action::Play | Action::Read)
        && !matches!(t.source.as_str(), plex_source::SOURCE | requests::SOURCE)
        && !youtube::is_release(t)
}

fn server_continue(t: &Tile) -> bool {
    matches!(
        t.source.as_str(),
        instance::LIBRARY | instance::DEVICE | attached::SOURCE
    ) && direct(t)
        && (material::progress(t).is_some()
            || [
                "Continue Watching",
                "Continue Reading",
                "Continue Listening",
                "Resume",
                "Up Next",
                "Next Up",
            ]
            .iter()
            .any(|label| label.eq_ignore_ascii_case(&t.source_title)))
}

pub(super) fn continuing(t: &Tile) -> bool {
    if listing(t) {
        return false;
    }
    // The only child entries projected onto Home are resolved installments.
    t.parent.is_some()
        || server_continue(t)
        || (t.action != Action::Open && progress::checkpoint(t).is_some_and(|(_, done)| !done))
}

fn listing(t: &Tile) -> bool {
    matches!(
        t.source.as_str(),
        requests::SOURCE | public_search::apple::BOOKS
    )
}

fn public_group(t: &Tile) -> &'static str {
    if listing(t) {
        return match t.shelf {
            Shelf::Movies => "Explore movies",
            Shelf::Series => "Explore TV shows",
            Shelf::Podcasts => "Explore podcasts",
            Shelf::Music => "Explore music",
            Shelf::Books => "Explore books",
            Shelf::Audiobooks => "Explore audiobooks",
            _ => t.shelf.title(),
        };
    }
    match (t.shelf, t.action) {
        (Shelf::Live, _) if t.category == "Radio" => "Live radio",
        (Shelf::Live, _) => "Live TV",
        (Shelf::Movies, _) if t.category == "Film extras" => "Film extras",
        (Shelf::Movies, Action::Open) => "More movies",
        (Shelf::Series, Action::Open) => "More TV shows",
        (Shelf::Books, Action::Open) => "More books",
        (Shelf::Audiobooks, Action::Open) => "More audiobooks",
        (Shelf::Music, Action::Open) => "More music",
        _ => t.shelf.title(),
    }
}

// Round-robin across media, so a large movie collection cannot crowd out
// a single album or book. Rotate each lane once per visit, never on a timer.
fn mix<'a>(rows: Vec<&'a Tile>, turn: usize, prefix: usize, out: &mut Vec<&'a Tile>) {
    let mut lanes: Vec<(Shelf, Vec<&Tile>)> = Vec::new();
    for t in rows {
        if let Some((_, lane)) = lanes.iter_mut().find(|(s, _)| *s == t.shelf) {
            lane.push(t);
        } else {
            lanes.push((t.shelf, vec![t]));
        }
    }
    if lanes.is_empty() {
        return;
    }
    // A tab that just finished fetching must not determine the initial medium.
    lanes.sort_by_key(|(s, _)| match s {
        Shelf::Movies => 0,
        Shelf::Series => 1,
        Shelf::Music => 2,
        Shelf::Books => 3,
        Shelf::Audiobooks => 4,
        Shelf::Podcasts => 5,
        _ => 6,
    });
    let count = lanes.len();
    for (i, (_, lane)) in lanes.iter_mut().enumerate() {
        let n = prefix.min(lane.len());
        let start = (turn / count + usize::from(i < turn % count)) % n;
        lane[..n].rotate_left(start);
        lane.reverse();
    }
    lanes.rotate_left(turn % count);
    while !lanes.is_empty() {
        lanes.retain_mut(|(_, lane)| {
            out.extend(lane.pop());
            !lane.is_empty()
        });
    }
}

impl Bluefin {
    // Give saved peers the first use of a slow connection. Bound this
    // wait so a sleeping library never blocks automatic public discovery.
    #[cfg(all(target_family = "wasm", feature = "static-site", not(test)))]
    pub(super) fn defer_discovery(&mut self, cx: &mut Context<Self>) -> bool {
        if self.home.waiting_for_library.is_none() {
            let saved = host::restore_connect() && self.library.rows.is_empty();
            self.home.waiting_for_library = Some(saved);
            if saved {
                let deadline = cx
                    .background_executor()
                    .timer(std::time::Duration::from_secs(8));
                cx.spawn(async move |this, cx| {
                    deadline.await;
                    let _ = this.update(cx, |ui, cx| {
                        ui.home.waiting_for_library = Some(false);
                        ui.changed(cx);
                    });
                })
                .detach();
            }
        }
        self.home.waiting_for_library == Some(true) && self.library.rows.is_empty()
    }

    pub(super) fn home_root(&self) -> bool {
        self.shelf == Shelf::Home
            && self.parent.is_none()
            && self.query.is_empty()
            && self.source.is_empty()
            && self.category.is_empty()
            && !self.all_titles
            && self.sort == Sort::Featured
    }

    pub(super) fn arrange_home<'a>(&'a self, rows: &mut Vec<&'a Tile>) {
        let mut recent = Vec::new();
        let mut owned = Vec::new();
        let mut ready = Vec::new();
        let mut folders = Vec::new();
        let mut discover = Vec::new();
        let mut links = Vec::new();
        let mut extras = Vec::new();
        for t in rows.drain(..).filter(|t| t.parent.is_none()) {
            // Catalog records carry no playback position. Avoid scanning
            // the saved queue or promoting unrelated external links here.
            if listing(t) {
                discover.push(t);
                continue;
            }
            if let Some((rank, done)) = progress::checkpoint(t).filter(|_| t.action != Action::Open)
            {
                if t.action == Action::Chapters || series::direct(t) || t.source == podcasts::SOURCE
                {
                    let mut children: Vec<_> = self
                        .items
                        .iter()
                        .chain(&self.home.opened)
                        .filter(|c| {
                            c.action == Action::Play
                                && c.source == t.source
                                && c.parent.as_ref() == Some(&t.id)
                                && self.preferences.permits(c)
                        })
                        .collect();
                    // Retained podcast episodes are stored current then next.
                    if t.source == podcasts::SOURCE {
                        children.reverse();
                    }
                    if let Some(i) = progress::continuation(&children) {
                        recent.push((rank, children[i]));
                        continue;
                    }
                }
                if !done {
                    recent.push((rank, t));
                    continue;
                }
            }
            if server_continue(t) {
                recent.push((usize::MAX, t));
            } else if self.library_member(t) {
                if direct(t) {
                    owned.push(t);
                } else {
                    folders.push(t);
                }
            } else if t.category == "Film extras" {
                extras.push(t);
            } else if direct(t) || t.action == Action::Chapters || t.source == podcasts::SOURCE {
                ready.push(t);
            } else {
                links.push(t);
            }
        }
        // A saved position on a sample film should not displace the
        // connected library's Resume shelf when it arrives from a peer.
        recent.sort_by_key(|(rank, t)| (!self.library_member(t), *rank));
        rows.extend(recent.into_iter().map(|(_, t)| t));
        mix(owned, self.feature_index, usize::MAX, rows);
        // Bring new public picks into the spotlight without moving a saved
        // position or a playable library item behind a publisher link.
        let turn = self.feature_index;
        // Every initial Explore row has at least six covers. Keep those
        // stable when live pages append to the end of a row.
        if turn % 4 != 0 {
            mix(discover, turn - turn / 4 - 1, 6, rows);
            mix(ready, turn, usize::MAX, rows);
        } else {
            mix(ready, turn / 4, usize::MAX, rows);
            mix(discover, turn / 4, 6, rows);
        }
        rows.extend(folders);
        rows.extend(links);
        rows.extend(extras);
    }

    pub(super) fn home_groups<'a>(&self, tiles: &[&'a Tile]) -> Vec<(String, Vec<&'a Tile>)> {
        let mut groups: Vec<(String, Vec<&Tile>)> = Vec::new();
        let mut resume = Vec::new();
        let mut personal = Vec::new();
        let mut public = Vec::new();
        let featured = self.feature(tiles);
        // arrange_home puts every continuation before the mixed lanes.
        // Only inspect that prefix for resume state. Rechecking every
        // library title here would repeat the history and server lookups.
        let mut titles = tiles.iter().copied().peekable();
        while let Some(t) = titles.next_if(|t| continuing(t)) {
            if !featured.is_some_and(|f| std::ptr::eq(f, t)) {
                resume.push(t);
            }
        }
        for t in titles {
            if self.library_member(t) {
                personal.push(t);
            } else {
                public.push(t);
            }
        }
        if !resume.is_empty() {
            let title = label(resume[0]);
            let title = if resume.iter().all(|t| label(t) == title) {
                title
            } else {
                "Continue"
            };
            groups.push((title.into(), resume));
        }
        // Category position stays predictable while recommendations change.
        public.sort_by_key(|t| {
            let name = public_group(t);
            let kind = match t.shelf {
                Shelf::Movies => 0,
                Shelf::Series => 1,
                Shelf::Music => 2,
                Shelf::Books => 3,
                Shelf::Audiobooks => 4,
                Shelf::Podcasts => 5,
                Shelf::Live => 6,
                _ => 7,
            };
            let section = if name.starts_with("Explore ") {
                0
            } else if name.starts_with("More ") {
                3
            } else if name == "Film extras" {
                4
            } else {
                1
            };
            (section, kind)
        });
        // Index collection names without changing first-seen shelf order.
        let mut names = std::collections::HashMap::new();
        if let Some((name, _)) = groups.first() {
            names.insert(name.clone(), 0);
        }
        let mut mine: Vec<(Shelf, usize)> = Vec::new();
        for (owned, list) in [(true, personal), (false, public)] {
            for t in list {
                if owned
                    && t.source == "browser-files"
                    && featured.is_some_and(|f| std::ptr::eq(t, f))
                {
                    continue;
                }
                let generated;
                let title = if !owned {
                    public_group(t)
                } else if matches!(
                    t.source.as_str(),
                    instance::LIBRARY | instance::DEVICE | attached::SOURCE
                ) && t.source_title != t.shelf.title()
                    && !matches!(
                        t.source_title.as_str(),
                        "" | "Your library" | "Library" | "My Library"
                    )
                {
                    t.source_title.as_str()
                } else if t.shelf == Shelf::Podcasts {
                    "Following"
                } else {
                    if let Some((_, i)) = mine.iter().find(|(s, _)| *s == t.shelf) {
                        groups[*i].1.push(t);
                        continue;
                    }
                    generated = format!("My {}", t.shelf.title());
                    let index = names.get(&generated).copied().unwrap_or(groups.len());
                    mine.push((t.shelf, index));
                    &generated
                };
                if let Some(&index) = names.get(title) {
                    groups[index].1.push(t);
                } else {
                    names.insert(title.to_owned(), groups.len());
                    groups.push((title.to_owned(), vec![t]));
                }
            }
        }
        groups
    }
}

pub(super) fn badge(
    t: &Tile,
    title: &'static str,
    progress: Option<f32>,
    glass: bool,
) -> gpui::Div {
    div()
        .flex_none()
        .flex()
        .items_center()
        .gap_2()
        .rounded_full()
        .px_3()
        .py_2()
        .relative()
        .when(glass, |d| d.child(material::navigation(1000., SILVER)))
        .when(!glass, |d| {
            d.bg(rgba((NAVY << 8) | 217))
                .border_1()
                .border_color(rgba((SILVER << 8) | 60))
        })
        .text_color(rgb(material::PAPER))
        .font_weight(FontWeight::SEMIBOLD)
        .text_size(px(13.))
        .child(nav_icon(t.shelf).size(px(16.)).text_color(rgb(SILVER)))
        .child(title)
        .when_some(progress, |d, value| {
            d.child(
                div()
                    .text_color(rgb(SILVER))
                    .child(format!("{:.0}%", (value * 100.).clamp(1., 99.))),
            )
        })
}

// Keep locally selected videos and titles without cleared artwork legible.
pub(super) fn backdrop(tile: &Tile, width: f32, height: f32, radius: f32) -> gpui::Div {
    let art = jacket::wave_size(width * 1.15);
    let seed = tile
        .id
        .bytes()
        .fold(0u32, |n, b| n.wrapping_mul(31).wrapping_add(b.into()));
    div()
        .absolute()
        .top_0()
        .left_0()
        .w(px(width))
        .h(px(height))
        .rounded(px(radius))
        .overflow_hidden()
        .bg(gpui::linear_gradient(
            205.,
            gpui::linear_color_stop(rgba((PERIWINKLE << 8) | 155), 0.),
            gpui::linear_color_stop(rgb(NAVY), 0.9),
        ))
        .child(
            div()
                .absolute()
                .inset_0()
                .left(px(radius))
                .right(px(radius))
                .overflow_hidden()
                .child(
                    div()
                        .absolute()
                        .top(px(-art * 0.33))
                        .right(px(-art * 0.08))
                        .child(
                            jacket::waves(seed, false)
                                .size(px(art))
                                .text_color(rgba((SILVER << 8) | 70)),
                        ),
                ),
        )
}

impl Bluefin {
    pub(super) fn home_preview(&self, t: &Tile) -> bool {
        t.preview.as_deref().is_some_and(|url| {
            url.starts_with("bluefin-series:")
                || self.attached.allows_preview(url)
                || self.home.allows_art(url, &self.preferences)
        })
    }

    pub(super) fn home_shortcuts(
        &self,
        ink: u32,
        measured: bool,
        cx: &Context<Self>,
    ) -> impl IntoElement {
        let mut line = div()
            .id("home-browse")
            .flex()
            .items_center()
            .w_full()
            .min_w_0()
            .gap_2()
            .overflow_x_scroll()
            .restrict_scroll_to_axis()
            .track_scroll(&self.home.shortcuts);
        let chip = |id: &'static str, icon, title: &'static str| {
            div()
                .id(id)
                .flex_none()
                .flex()
                .items_center()
                .gap(px(7.))
                .px_3()
                .h(px(42.))
                .rounded_full()
                .cursor_pointer()
                .relative()
                .when(self.preferences.glass, |d| {
                    d.child(material::rim(1000., ink, false))
                })
                .when(!self.preferences.glass, |d| {
                    d.border_1()
                        .border_color(rgba((ink << 8) | 33))
                        .bg(rgba((ink << 8) | 15))
                })
                .text_size(px(14.))
                .font_weight(FontWeight::SEMIBOLD)
                .hover(|d| d.bg(rgba(0xffffff1a)))
                .child(nav_icon(icon).size(px(18.)).text_color(rgb(ink)))
                .child(title)
        };
        let online = self.home.online.available(&self.preferences);
        if online {
            line = line.child(
                chip("home-online", Shelf::Search, self.home.online.label())
                    .w(px(154.))
                    .justify_center()
                    .on_click(cx.listener(|ui, _, _, cx| ui.more_home_picks(cx))),
            );
        }
        let scroll = &self.home.shortcuts;
        let clip = scroll.bounds();
        for (index, s) in [
            Shelf::Movies,
            Shelf::Series,
            Shelf::Books,
            Shelf::Audiobooks,
            Shelf::Podcasts,
            Shelf::Music,
            Shelf::Sports,
            Shelf::Guide,
            Shelf::Radio,
            Shelf::YouTube,
            Shelf::Collections,
        ]
        .into_iter()
        .enumerate()
        {
            if measured
                && clip.size.width > px(0.)
                && let Some(b) = scroll.bounds_for_item(index + usize::from(online))
                && b.size.width > px(0.)
                && (b.left() + scroll.offset().x > clip.right() + px(24.)
                    || b.right() + scroll.offset().x < clip.left() - px(24.))
            {
                // Keep child indices, spacing and total travel unchanged.
                line = line.child(div().flex_none().w(b.size.width).h(b.size.height));
                continue;
            }
            line = line.child(chip(s.title(), s, s.title()).on_click(cx.listener(
                move |ui, _, _, cx| {
                    ui.browse(s);
                    ui.changed(cx);
                },
            )));
        }
        line
    }
}
