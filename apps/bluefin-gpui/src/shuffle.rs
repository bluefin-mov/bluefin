//! A shuffle is a snapshot of the displayed songs. Never retain credentials,
//! stream URLs or leases. Re-resolve each target against its library at play time.
use super::*;
use std::collections::HashSet;
use surface::Target;

pub(super) const LIMIT: usize = 160;

#[derive(Default)]
pub(super) struct Queue {
    pub focus: Option<usize>,
    pub(super) pending: Vec<Target>,
}

pub(super) fn song(tile: &Tile) -> bool {
    crate::sing::karaoke_song(tile)
        && tile.action == Action::Play
        && match tile.source.as_str() {
            attached::SOURCE | instance::DEVICE | instance::LIBRARY => tile.category == "Audio",
            // The tvOS public AVKit presenter does not report natural completion.
            _ => !cfg!(target_os = "tvos") && tile.plan["item"]["kind"] == "audio",
        }
}

// A song called "Holiday", or an artist called Billie Holiday, is not a
// seasonal classification. Prefer explicit tags, then unambiguous title words.
fn seasonal_title(text: &str) -> bool {
    let lower = text.to_lowercase();
    let mut previous = "";
    for word in lower
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
    {
        if matches!(
            word,
            "christmas"
                | "christmastime"
                | "xmas"
                | "yuletide"
                | "noël"
                | "hanukkah"
                | "chanukah"
                | "kwanzaa"
                | "navidad"
                | "weihnachten"
        ) || matches!(
            (previous, word),
            ("jingle", "bells") | ("happy", "holidays") | ("x", "mas") | ("holiday", "classics")
        ) {
            return true;
        }
        previous = word;
    }
    false
}

fn seasonal(tile: &Tile) -> bool {
    tile.plan["genres"].as_array().is_some_and(|tags| {
        tags.iter().filter_map(|v| v.as_str()).any(|tag| {
            let tag = tag.trim();
            tag.eq_ignore_ascii_case("holiday")
                || tag.eq_ignore_ascii_case("holidays")
                || tag.eq_ignore_ascii_case("holiday music")
                || seasonal_title(tag)
        })
    }) || seasonal_title(&tile.title)
        || tile.plan["album"].as_str().is_some_and(seasonal_title)
}

// The attached Apple app owns its audio session and queue. Do not switch
// players or accounts halfway through an album.
pub(super) fn tracks<'a>(rows: &[&'a Tile], parent: Option<&Tile>, skip: bool) -> Vec<&'a Tile> {
    let native = rows.iter().any(|t| t.source == attached::SOURCE && song(t));
    if skip && parent.is_some_and(|p| p.category == "MusicAlbum" && seasonal_title(&p.title)) {
        return Vec::new();
    }
    let mut seen = HashSet::new();
    rows.iter()
        .copied()
        .filter(|t| {
            song(t)
                && (t.source == attached::SOURCE) == native
                && (!skip || !seasonal(t))
                && (parent.is_some_and(|p| p.category == "Playlist")
                    || seen.insert((&t.source, &t.id)))
        })
        .collect()
}

impl Bluefin {
    pub(super) fn music_view(&self) -> bool {
        self.shelf == Shelf::Music
            || self
                .parent
                .as_ref()
                .is_some_and(|p| p.shelf == Shelf::Music)
    }

    fn shuffle_action(&mut self, index: usize, cx: &mut Context<Self>) {
        if !self.music_view() || self.player.is_some() || self.attached.starting() {
            return;
        }
        self.error.clear();
        if index == 1 {
            let next = !self.preferences.skip_holidays;
            match host::save_skip_holidays(next) {
                Ok(()) => self.preferences.skip_holidays = next,
                Err(e) => self.error = e,
            }
            return;
        }
        let mut songs = tracks(
            &self.results(),
            self.parent.as_ref(),
            self.preferences.skip_holidays,
        );
        if songs.is_empty() {
            self.error =
                "No songs left to shuffle. Include holiday songs or choose another album.".into();
            return;
        }
        // Randomize before limiting so later pages are eligible, too.
        if songs.len() > LIMIT || songs[0].source != attached::SOURCE {
            songs.sort_by_cached_key(|_| uuid::Uuid::new_v4());
            songs.truncate(LIMIT);
        }
        if songs[0].source == attached::SOURCE {
            let keys = songs.iter().map(|t| t.id.clone()).collect();
            self.attached.shuffle(keys);
        } else {
            let first = songs.pop().unwrap().clone();
            let pending = songs.into_iter().map(Target::from).collect();
            self.activate(first, cx);
            if self.player.is_some() {
                self.shuffle.pending = pending;
            }
        }
    }

    pub(super) fn advance_shuffle(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.shuffle.pending.is_empty() {
            return;
        }
        let Some(player) = self.player.as_ref() else {
            return;
        };
        let ended = match player {
            instance::Player::Library(service, _) => service.natural_completion(),
            #[cfg(target_family = "wasm")]
            instance::Player::Public(player) => player.0.ended(),
            #[cfg(not(any(target_family = "wasm", target_os = "tvos")))]
            instance::Player::Public(player) => player.0.take_natural_completion(),
            #[cfg(target_os = "tvos")]
            instance::Player::Public(_) => false,
        };
        if !ended {
            return;
        }
        let mut remaining = std::mem::take(&mut self.shuffle.pending);
        self.stop(w);
        let rows = self.results();
        while let Some(next) = remaining.pop() {
            if let Some(tile) = rows
                .iter()
                .copied()
                .find(|t| next.matches(t) && song(t))
                .cloned()
            {
                self.activate(tile, cx);
                if self.player.is_some() {
                    self.shuffle.pending = remaining;
                }
                return;
            }
        }
    }

    pub(super) fn shuffle_bar(
        &self,
        rows: &[&Tile],
        ink: u32,
        cx: &Context<Self>,
    ) -> Option<gpui::Div> {
        if !self.music_view() || !rows.iter().any(|t| song(t)) {
            return None;
        }
        let skip = self.preferences.skip_holidays;
        let first = rows.iter().position(|item| song(item))?;
        let target = Target::from(rows[first]);
        let play = div()
            .id("music-play-all")
            .flex()
            .flex_1()
            .min_w_0()
            .items_center()
            .justify_center()
            .h(px(44.))
            .rounded(px(14.))
            .cursor_pointer()
            .font_weight(FontWeight::SEMIBOLD)
            .text_sm()
            .bg(rgba((PERIWINKLE << 8) | 59))
            .hover(|d| d.bg(rgba((PERIWINKLE << 8) | 90)))
            .child("Play")
            .on_click(cx.listener(move |this, _, _, cx| {
                this.selected = first;
                this.select_target(&target, false, cx);
                this.changed(cx);
            }));
        Some(
            div().flex().gap_2().child(play).children(
                ["Shuffle", if skip { "Holidays off" } else { "Holidays on" }]
                    .into_iter()
                    .enumerate()
                    .map(|(i, label)| {
                        div()
                            .id(["shuffle-play", "shuffle-holidays"][i])
                            .flex()
                            .items_center()
                            .justify_center()
                            .flex_1()
                            .min_w_0()
                            .h(px(44.))
                            .rounded(px(14.))
                            .cursor_pointer()
                            .text_size(px(13.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .bg(if i == 0 {
                                rgba((PERIWINKLE << 8) | 59)
                            } else {
                                rgba((ink << 8) | 16)
                            })
                            .hover(|d| d.bg(rgba((PERIWINKLE << 8) | 90)))
                            .when(!self.in_menu && self.shuffle.focus == Some(i), |d| {
                                d.bg(rgb(PERIWINKLE)).text_color(rgb(NAVY))
                            })
                            .child(label)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.shuffle_action(i, cx);
                                this.changed(cx);
                            }))
                    }),
            ),
        )
    }

    pub(super) fn shuffle_key(&mut self, key: &str, cx: &mut Context<Self>) -> bool {
        if !self.music_view() {
            return false;
        }
        if let Some(index) = self.shuffle.focus {
            if !self.results().iter().any(|t| song(t)) {
                self.shuffle.focus = None;
                return false;
            }
            match key {
                "left" if index == 1 => self.shuffle.focus = Some(0),
                "right" => self.shuffle.focus = Some(1),
                "enter" | "space" => self.shuffle_action(index, cx),
                "down" => self.shuffle.focus = None,
                "left" | "tab" | "up" => {
                    self.shuffle.focus = None;
                    self.in_menu = true;
                }
                "escape" | "back" => {
                    self.shuffle.focus = None;
                    return false;
                }
                _ => return false,
            }
            return true;
        }
        if key != "up" {
            return false;
        }
        let rows = self.results();
        let at_top = if self.parent.is_some() || self.all_titles {
            self.selected == 0
        } else {
            self.rail_focus.as_ref().is_none_or(|target| {
                self.feature(&rows).is_none()
                    && self
                        .grouped(&rows)
                        .first()
                        .is_some_and(|row| row.1.iter().any(|t| target.matches(t)))
            })
        };
        if at_top && rows.iter().any(|t| song(t)) {
            self.rail_focus = None;
            self.shuffle.focus = Some(0);
            self.scroll.set_offset(Default::default());
            return true;
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(title: &str, album: &str, genres: &str) -> Tile {
        attached::decode(
            &serde_json::json!({
                "key":uuid::Uuid::new_v4(), "kind":"Audio", "title":title, "album":album,
                "subtitle":"Billie Holiday", "genres":genres
            }),
            &None,
        )
        .unwrap()
    }

    #[test]
    fn shuffle_uses_music_metadata_without_filtering_standalone_play() {
        let regular = row("Holiday", "The Collection", "Jazz");
        let songs = [
            row("A song", "Feliz Navidad", ""),
            row("Last Christmas", "", "Pop"),
            row("Instrumental", "", "Jazz|HOLIDAY"),
            row("Instrumental", "A Charlie Brown Christmas", "Jazz"),
            row("Jingle Bells", "", ""),
            row("Happy Chanukah", "", ""),
            row("Noël", "", ""),
            row("X-Mas", "", ""),
        ];
        let mut all = vec![&regular];
        all.extend(&songs);
        assert_eq!(tracks(&all, None, false).len(), all.len());
        let queue = tracks(&all, None, true);
        assert_eq!(queue.len(), 1);
        assert_eq!(queue[0].title, "Holiday");
        assert!(songs.iter().all(song));
        assert!(!seasonal_title("Christmastown"));
        let mut album = row("Christmas", "", "");
        album.category = "MusicAlbum".into();
        assert!(tracks(&all, Some(&album), true).is_empty());
        album.category = "Playlist".into();
        assert_eq!(tracks(&all, Some(&album), true).len(), 1);
        assert!(tracks(&all[1..], None, true).is_empty());
    }

    #[test]
    fn shuffle_excludes_other_media_duplicates_and_mixed_audio_sessions() {
        let track = row("Song", "", "");
        let mut video = row("Video", "", "");
        video.category = "MusicVideo".into();
        let mut public = row("A free song", "", "");
        public.source = "public".into();
        public.plan = serde_json::json!({"item":{"kind":"audio"}});
        let mut podcast = public.clone();
        podcast.shelf = Shelf::Podcasts;
        let mut book = public.clone();
        book.shelf = Shelf::Audiobooks;
        let mut link = public.clone();
        link.action = Action::Open;
        let rows = [&video, &podcast, &book, &link, &public, &track, &track];
        let selected = tracks(&rows, None, false);
        assert_eq!(selected.len(), 1);
        assert_eq!(selected[0].id, track.id);
        assert_eq!(tracks(&rows[..5], None, false).len(), 1);
    }
}
