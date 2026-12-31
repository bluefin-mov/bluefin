//! A same-document route stack. Only an opaque sequence number reaches
//! browser history. Queries, library IDs, titles and media grants stay out.
use super::*;
use futures_util::StreamExt;
use wasm_bindgen::{JsCast, JsValue, closure::Closure};

#[derive(Clone, PartialEq, Eq)]
struct Route {
    shelf: Shelf,
    library: bool,
    music: (music_library::Page, music_library::Lane, MusicSection),
    scope: search::Scope,
    guide: bool,
    folder: Option<String>,
    title: Option<String>,
    reader: bool,
    player: bool,
    game: bool,
    room: bool,
    settings: Option<(settings::Page, bool)>,
}
impl Route {
    fn current(app: &Bluefin) -> Self {
        Self {
            shelf: app.shelf,
            library: app.all_titles,
            music: (app.music_page, app.music_lane, app.music_section),
            scope: app.finder.scope,
            guide: app.shelf == Shelf::Guide && app.guide.expanded,
            folder: app.parent.as_ref().map(|t| t.id.clone()),
            title: app.detail.as_ref().map(|t| t.id.clone()),
            reader: app.reader.is_some(),
            player: app.player.is_some(),
            game: app.games.active(),
            room: app.room_separate(),
            settings: matches!(app.shelf, Shelf::Settings | Shelf::Remote)
                .then(|| app.settings.history_target()),
        }
    }
}
struct Entry {
    route: Route,
    // Editing a query updates this entry without creating a route per key.
    // Never capture text from settings, sign-in, or another input field.
    search_text: Option<String>,
    scroll: ScrollHandle,
}
#[derive(Default)]
pub(super) struct Trail {
    entries: Vec<Entry>,
    first: usize,
    at: usize,
    pending: Option<usize>,
    reversing: bool,
    listener: Option<Closure<dyn FnMut(web_sys::Event)>>,
}
const PREFIX: &str = "bluefin-view-";
impl Drop for Trail {
    fn drop(&mut self) {
        if let Some(w) = web_sys::window()
            && let Some(f) = self.listener.take()
        {
            let _ = w.remove_event_listener_with_callback("popstate", f.as_ref().unchecked_ref());
        }
    }
}
impl Trail {
    pub(super) fn listen(cx: &mut Context<Bluefin>) -> Self {
        let mut trail = Trail::default();
        let Some(w) = web_sys::window() else {
            return trail;
        };
        let (tx, mut rx) = futures_channel::mpsc::unbounded::<usize>();
        let listener = Closure::<dyn FnMut(web_sys::Event)>::new(move |event: web_sys::Event| {
            if let Ok(state) = js_sys::Reflect::get(&event, &"state".into())
                && let Some(n) = state
                    .as_string()
                    .and_then(|s| s.strip_prefix(PREFIX)?.parse().ok())
            {
                let _ = tx.unbounded_send(n);
            }
        });
        if w.add_event_listener_with_callback("popstate", listener.as_ref().unchecked_ref())
            .is_ok()
        {
            trail.listener = Some(listener);
            cx.spawn(async move |owner, cx| {
                while let Some(n) = rx.next().await {
                    if owner
                        .update(cx, |ui, cx| {
                            ui.trail.pending = Some(n);
                            cx.notify();
                        })
                        .is_err()
                    {
                        break;
                    }
                }
            })
            .detach();
        }
        trail
    }
    pub(super) fn forget_session(&mut self) {
        // Keep old popstate numbers out of the next session's range, even
        // if a user signs out several pages back in the browser's history.
        self.first = self.first.saturating_add(self.entries.len().max(96));
        self.at = 0;
        self.pending = None;
        self.reversing = false;
        self.entries.clear();
    }

    fn save(&mut self, entry: Entry) {
        let Some(history) = web_sys::window().and_then(|w| w.history().ok()) else {
            return;
        };
        if self.listener.is_none() || self.reversing {
            return;
        }
        if !self.entries.is_empty() {
            if self.entries[self.at].route == entry.route {
                self.entries[self.at] = entry;
                return;
            }
            // An in-app Back button already displayed the previous view.
            // Consume its browser entry instead of creating a second copy.
            if self.at > 0
                && self.entries[self.at].route.shelf == entry.route.shelf
                && self.entries[self.at - 1].route == entry.route
                && history.back().is_ok()
            {
                self.reversing = true;
                return;
            }
        }
        let idx = if self.entries.is_empty() {
            0
        } else {
            self.at + 1
        };
        let state = JsValue::from_str(&format!("{PREFIX}{}", self.first + idx));
        let result = if idx == 0 {
            history.replace_state_with_url(&state, "", None)
        } else {
            history.push_state_with_url(&state, "", None)
        };
        if result.is_ok() {
            self.entries.truncate(idx);
            self.entries.push(entry);
            self.at = idx;
            if self.entries.len() > 96 {
                self.entries.remove(0);
                self.at -= 1;
                self.first += 1;
            }
        }
    }
}
impl Bluefin {
    pub(super) fn browser_navigation(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(index) = self.trail.pending.take() else {
            if self.data_pending
                || self.trail.entries.is_empty()
                || self.trail.entries[self.trail.at].route.game != self.games.active()
                || self.trail.entries[self.trail.at].route.player != self.player.is_some()
                || self.trail.entries[self.trail.at].route.room != self.room_separate()
            {
                let route = Route::current(self);
                self.trail.save(Entry {
                    route,
                    search_text: (self.shelf == Shelf::Search).then(|| self.query.clone()),
                    scroll: self.scroll.clone(),
                });
            }
            return;
        };
        let Some(idx) = index.checked_sub(self.trail.first) else {
            self.trail.reversing = false;
            return;
        };
        if idx >= self.trail.entries.len() {
            self.trail.reversing = false;
            return;
        }
        let backwards = idx < self.trail.at;
        self.trail.at = idx;
        if std::mem::take(&mut self.trail.reversing) {
            return;
        }
        let target = self.trail.entries[idx].route.clone();
        let scroll = self.trail.entries[idx].scroll.clone();
        self.searching = false;
        self.marked = None;
        w.stop_touch_momentum();
        if !target.game { self.games.leave(); }
        if !target.room {
            self.room.gallery = None;
        }
        if self.player.is_some() && !target.player {
            self.dock_music();
        } else if target.player && self.music.docked() {
            self.restore_player();
        }
        if target.room && target.player && self.player.is_some() {
            self.enter_room(cx);
        }
        if !target.reader {
            self.reader = None;
        }
        if self.shelf != target.shelf {
            self.browse(target.shelf);
        }
        if let Some(page) = target.settings
            && page != self.settings.history_target()
        {
            if self.shelf == Shelf::Settings && page.0 == settings::Page::Sources {
                self.open_library_sources();
            } else if backwards {
                self.settings_key("escape");
            }
        }
        if self.all_titles != target.library {
            self.source.clear();
            self.category.clear();
            self.reset_scroll();
        }
        if matches!(self.shelf,Shelf::Music|Shelf::Radio) && (self.music_page, self.music_lane, self.music_section) != target.music {
            (self.music_page, self.music_lane, self.music_section) = target.music;
            self.query.clear();
            self.text_selection = 0..0;
            self.marked = None;
            self.searching = false;
            self.selected = 0;
            self.source.clear();
            self.category.clear();
        }
        self.all_titles = target.library;
        self.finder.scope = target.scope;
        if let Some(text) = &self.trail.entries[idx].search_text {
            self.query.clone_from(text);
            let end = self.query.encode_utf16().count();
            self.text_selection = end..end;
        }
        self.searching = false;
        self.restore_browse_target(target.folder.as_deref(), target.title.as_deref());
        self.guide.expanded = target.guide;
        if !target.guide {
            self.guide.genre = None;
        }
        self.scroll = scroll;
        self.in_menu = false;
        self.menu_slot = None;
        self.rails.invalidate();
        // Forward must never resurrect a stream or grant from a prior account.
        self.trail.entries[idx].route = Route::current(self);
        self.changed(cx);
    }
}
