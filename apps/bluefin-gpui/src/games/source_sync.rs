//! A source is read only while browsing Games. A local import always survives
//! source removal. Never transfer executable associations, host grants or paths.
use super::*;
use std::collections::{BTreeMap, BTreeSet};

pub(super) const HARBOR: &str = "https://bluefin.mov/games.json";
const INTERVAL: f64 = 300_000.;
type Batch = Vec<(String, Personal)>;

#[derive(Default)]
pub(super) struct Sources {
    // Only rows owned exclusively by sources have a record here.
    owners: BTreeMap<usize, BTreeSet<String>>,
    revisions: BTreeMap<String, String>,
    next: BTreeMap<String, f64>,
}
impl Sources {
    pub(super) fn pin(&mut self, index: usize) {
        self.owners.remove(&index);
    }
    pub(super) fn recheck(&mut self) {
        self.next.clear();
    }
    pub(super) fn forget(&mut self, link: &str) {
        self.revisions.remove(link);
        self.next.remove(link);
        self.owners.retain(|_, owners| {
            owners.remove(link);
            !owners.is_empty()
        });
    }
    pub(super) fn revision(&self, link: &str, automatic: bool) -> String {
        if automatic {
            self.revisions.get(link).cloned().unwrap_or_default()
        } else {
            String::new()
        }
    }
}

fn cartridge(game: &Personal) -> usize {
    match game {
        Personal::MemoryNes(b) | Personal::MemoryHandheld(b) | Personal::MemoryCart(_, b) => {
            b.len()
        }
        _ => 0,
    }
}

impl Games {
    pub(super) fn source_due(&self, now: f64) -> Option<&str> {
        if self.active() || !self.access.idle() || self.bookmarks.automatic.is_empty() {
            return None;
        }
        #[cfg(not(target_family = "wasm"))]
        if self.network.host().is_some() {
            return None;
        }
        self.bookmarks
            .automatic
            .iter()
            .find(|url| self.sources.next.get(*url).is_none_or(|due| now >= *due))
            .map(String::as_str)
    }

    // Build the whole plan before removing any row. Failed or over-budget
    // snapshots must never erase the last working copy of a library.
    fn replace_source(&mut self, link: &str, items: Batch) -> Result<(usize, usize), &'static str> {
        if items.len() > 128 || self.active() {
            return Err("Games are busy. Try again.");
        }
        let mut owners = self.sources.owners.clone();
        for entries in owners.values_mut() {
            entries.remove(link);
        }
        let mut additions: Batch = Vec::new();
        let mut rename = Vec::new();
        for (title, game) in items {
            if !matches!(
                game,
                Personal::MemoryNes(_)
                    | Personal::MemoryHandheld(_)
                    | Personal::MemoryCart(..)
                    | Personal::Level(_)
                    | Personal::Chip(_)
                    | Personal::SuperChip(_)
            ) || title.trim().is_empty()
                || title.chars().count() > 72
                || title.chars().any(|c| {
                    c.is_control() || matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}')
                })
            {
                return Err("Unsupported source entry. Your games are unchanged.");
            }
            if let Some(index) = self
                .personal
                .iter()
                .position(|old| import::same(old, &game))
            {
                if let Some(set) = owners.get_mut(&index) {
                    if set.is_empty() {
                        rename.push((index, title));
                    }
                    set.insert(link.to_owned());
                }
            } else if !additions.iter().any(|(_, old)| import::same(old, &game)) {
                additions.push((title, game));
            }
        }
        let removed: Vec<_> = owners
            .iter()
            .filter(|(_, s)| s.is_empty())
            .map(|(&i, _)| i)
            .collect();
        let retained = self.personal.len() - removed.len();
        let bytes = self
            .personal
            .iter()
            .enumerate()
            .filter(|(i, _)| removed.binary_search(i).is_err())
            .map(|(_, g)| cartridge(g))
            .chain(additions.iter().map(|(_, g)| cartridge(g)))
            .sum::<usize>();
        if retained + additions.len() > import::PERSONAL_LIMIT || bytes > 64 * 1024 * 1024 {
            return Err("Library full. No games changed. Use a smaller source.");
        }
        for (i, name) in rename {
            self.rows[BUILTINS + i].title = name;
        }
        for &i in removed.iter().rev() {
            self.personal.remove(i);
            self.rows.remove(i + BUILTINS);
            if let Some((index, console)) = self.suspended.take() {
                if index != i + BUILTINS {
                    self.suspended = Some((index - usize::from(index > i + BUILTINS), console));
                }
            }
        }
        if !removed.is_empty() {
            for (i, row) in self.rows.iter_mut().skip(BUILTINS).enumerate() {
                if row.id.starts_with("game-local-") {
                    row.id = format!("game-local-{i}");
                }
            }
        }
        self.sources.owners = owners
            .into_iter()
            .filter(|(_, set)| !set.is_empty())
            .map(|(i, set)| (i - removed.partition_point(|n| *n < i), set))
            .collect();
        for (name, game) in additions {
            let i = self.personal.len();
            self.add(name, game);
            if self.personal.len() > i {
                self.sources
                    .owners
                    .insert(i, BTreeSet::from([link.to_owned()]));
            }
        }
        self.offset = self
            .offset
            .min(self.personal.len().saturating_sub(1) / shelf::PAGE * shelf::PAGE);
        Ok((retained, self.personal.len() - retained))
    }
}
impl Bluefin {
    pub(super) fn read_is_current(
        &mut self,
        ticket: resources::Ticket,
        url: &str,
        automatic: bool,
    ) -> bool {
        let read = if automatic {
            resources::SourceRead::Automatic {
                still_granted: self.games.bookmarks.automatic.contains(url),
            }
        } else {
            resources::SourceRead::Reviewed
        };
        let browsing = self.shelf == Shelf::Games && !self.games.active();
        self.games.access.finish_read(ticket, browsing, read)
    }
    pub(super) fn source_result(
        &mut self,
        url: String,
        automatic: bool,
        revision: String,
        items: Option<Option<Batch>>,
    ) {
        let g = &mut self.games;
        let Some(items) = items else {
            g.notice = "Games are up to date.".into();
            return;
        };
        let Some(items) = items else {
            g.notice = "A game is incompatible. Your library is unchanged.".into();
            return;
        };
        let before = g.personal.len();
        let (first, added) = match g.replace_source(&url, items) {
            Ok(counts) => counts,
            Err(reason) => {
                g.notice = reason.into();
                return;
            }
        };
        if !automatic {
            if let Some(previous) = g.bookmarks.candidate.replace(url.clone())
                && previous != url
                && !g.bookmarks.links.contains(&previous)
            {
                g.sources.forget(&previous);
            }
        }
        g.sources.revisions.insert(url, revision);
        let removed = before - first;
        g.notice = format!(
            "Library updated. {added} added · {removed} removed · {} games",
            g.personal.len()
        );
        self.selected = self.selected.min(g.shelf().len().saturating_sub(1));
        if !automatic && added > 0 {
            self.show_import(first);
        }
    }
    pub(super) fn sync_sources(&mut self, now: f64, cx: &mut Context<Self>) {
        let Some(link) = self.games.source_due(now).map(str::to_owned) else {
            return;
        };
        self.games.sources.next.insert(link.clone(), now + INTERVAL);
        #[cfg(target_family = "wasm")]
        self.web_source(Some(link), true, cx);
        #[cfg(not(target_family = "wasm"))]
        if let Ok(url) = url::Url::parse(&link) {
            self.read_source(url, true, cx);
        }
    }
    pub(super) fn harbor_lights(&mut self, _cx: &mut Context<Self>) {
        #[cfg(target_family = "wasm")]
        self.web_source(Some(HARBOR.to_string()), false, _cx);
        #[cfg(not(target_family = "wasm"))]
        self.review_game_source(Some(HARBOR));
    }
    pub(super) fn stop_sync(&mut self, link: &str) {
        if self.games.bookmarks.automatic.remove(link) {
            self.games.access.activate();
            self.games.sources.next.remove(link);
            #[cfg(target_family = "wasm")]
            revoke(link);
            #[cfg(not(target_family = "wasm"))]
            self.games.network.cancel();
        }
    }
    fn enable_sync(&mut self, url: String) {
        if !self.games.bookmarks.links.contains(&url) {
            return;
        }
        self.games.sources.next.remove(&url);
        self.games.bookmarks.automatic.insert(url);
        self.games.notice = "Automatic sync is on for this device.".into();
        self.games.persist();
    }
    pub(super) fn sync_choice(&mut self, i: usize, cx: &mut Context<Self>) {
        let Some(url) = self.games.bookmarks.links.get(i).cloned() else {
            return;
        };
        if self.games.bookmarks.automatic.contains(&url) {
            self.stop_sync(&url);
            self.games.notice = "Automatic sync stopped. The saved address stays here.".into();
            self.games.persist();
        } else {
            #[cfg(not(target_family = "wasm"))]
            self.enable_sync(url);
            #[cfg(target_family = "wasm")]
            {
                let Some(ticket) = self.games.access.begin(true) else {
                    return;
                };
                cx.spawn(async move |this, cx| {
                    let ok = allow(&url).await.unwrap_or(false);
                    let _ = this.update(cx, |app, cx| {
                        if app.read_is_current(ticket, &url, false) && ok {
                            app.enable_sync(url);
                        }
                        cx.notify();
                    });
                })
                .detach();
            }
        }
        cx.notify();
    }
}

#[cfg(target_family = "wasm")]
#[wasm_bindgen::prelude::wasm_bindgen(module = "/game-controls.js")]
extern "C" {
    #[wasm_bindgen::prelude::wasm_bindgen(catch,js_name=pickGameSource)]
    async fn pick() -> Result<wasm_bindgen::JsValue, wasm_bindgen::JsValue>;
    #[wasm_bindgen::prelude::wasm_bindgen(catch,js_name=reloadGameSource)]
    async fn review(link: &str) -> Result<wasm_bindgen::JsValue, wasm_bindgen::JsValue>;
    #[wasm_bindgen::prelude::wasm_bindgen(catch,js_name=syncGameSource)]
    async fn sync(
        link: &str,
        revision: &str,
    ) -> Result<wasm_bindgen::JsValue, wasm_bindgen::JsValue>;
    #[wasm_bindgen::prelude::wasm_bindgen(catch,js_name=allowGameSync)]
    async fn allow(link: &str) -> Result<bool, wasm_bindgen::JsValue>;
    #[wasm_bindgen::prelude::wasm_bindgen(js_name=stopGameSync)]
    fn revoke(link: &str);
}
#[cfg(target_family = "wasm")]
impl Bluefin {
    pub(super) fn add_game_source(&mut self, cx: &mut Context<Self>) {
        self.web_source(None, false, cx);
    }
    pub(super) fn reload_game_source(&mut self, i: usize, cx: &mut Context<Self>) {
        if let Some(link) = self.games.bookmarks.links.get(i).cloned() {
            self.web_source(Some(link), false, cx);
        }
    }
    fn web_source(&mut self, link: Option<String>, automatic: bool, cx: &mut Context<Self>) {
        let Some(ticket) = self.games.access.begin(true) else {
            return;
        };
        let known = self
            .games
            .sources
            .revision(link.as_deref().unwrap_or_default(), automatic);
        cx.spawn(async move |this,cx|{
            let result=match link.as_deref(){
                None=>pick().await,
                Some(address) if automatic=>sync(address,&known).await,
                Some(address)=>review(address).await,
            };
            let _=this.update(cx,|app,cx|{
                if !app.read_is_current(ticket,link.as_deref().unwrap_or_default(),automatic){return;}
                cx.notify();
                let Ok(value)=result else {
                    app.games.notice="Couldn’t update the source. Check its address, sharing permissions and files.".into();
                    return;
                };
                let prop=|key:&str|js_sys::Reflect::get(&value,&key.into()).ok();
                let address=prop("sourceAddress").and_then(|v|v.as_string()).as_deref().and_then(bookmarks::address);
                let Some(address)=address.filter(|a|link.as_ref().is_none_or(|u|a==u)) else {
                    app.games.notice="Source update cancelled.".into();
                    return;
                };
                let revision=prop("sourceRevision").and_then(|v|v.as_string()).unwrap_or_default();
                let items=if !known.is_empty() && revision==known && prop("unchanged").and_then(|v|v.as_bool())==Some(true) {None}
                    else {Some(js_sys::Array::from(&value).iter().take(129).map(import::browser_game).collect())};
                app.source_result(address,automatic,revision,items);
            });
        }).detach();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn example(n: u8) -> (String, Personal) {
        (format!("Test {n}"), Personal::Chip(vec![0x12, n]))
    }
    #[test]
    fn atomic_updates_preserve_other_owners_local_copies_and_stable_rows() {
        let mut g = Games::default();
        let a = "https://one.example/games";
        let b = "https://two.example/games";
        assert_eq!(
            g.replace_source(a, vec![example(0), example(2), example(2), example(4)]),
            Ok((0, 3))
        );
        assert_eq!(g.replace_source(b, vec![example(2)]), Ok((3, 0)));
        let (name, game) = example(4);
        g.add(name, game);
        assert!(
            g.replace_source(
                a,
                vec![example(6), ("".into(), Personal::Chip(vec![0x12, 0]))]
            )
            .is_err()
        );
        assert_eq!(g.personal.len(), 3);
        assert_eq!(g.replace_source(a, vec![example(6)]), Ok((2, 1)));
        assert_eq!(g.rows[BUILTINS].title, "Test 2");
        assert_eq!(g.rows[BUILTINS].id, "game-local-0");
        assert_eq!(g.replace_source(b, vec![]), Ok((2, 0)));
        assert_eq!(g.rows[BUILTINS].title, "Test 4");
        g.sources.forget(a);
        assert_eq!(g.replace_source(a, vec![]), Ok((2, 0)));
        assert_eq!(g.rows.len(), BUILTINS + 2);
    }
    #[test]
    fn only_explicit_exact_saved_grants_sync_when_browsing_and_idle() {
        let mut g = Games::default();
        g.enter_library();
        let u = "https://files.example/games";
        for value in [
            json!([u]),
            json!([{"address":u,"automatic":"true"}]),
            json!([{"address":u,"automatic":true,"extra":1}]),
            json!([{"address":"http://files.example/games","automatic":true}]),
        ] {
            g.bookmarks = bookmarks::Bookmarks::load(&value);
            assert!(g.source_due(0.).is_none());
        }
        let granted = json!([{"address":u,"automatic":true}]);
        g.bookmarks = bookmarks::Bookmarks::load(&granted);
        assert_eq!(g.bookmarks.save(), granted);
        assert_eq!(g.source_due(0.), Some(u));
        let ticket = g.access.begin(true).unwrap();
        assert!(g.source_due(1.).is_none());
        assert!(g.access.complete(ticket, true));
        g.sources.next.insert(u.into(), INTERVAL);
        assert!(g.source_due(INTERVAL - 1.).is_none());
        assert_eq!(g.source_due(INTERVAL), Some(u));
        g.start(0, false);
        assert!(g.source_due(INTERVAL).is_none());
        g.leave();
        g.release_controller();
        assert!(g.source_due(INTERVAL).is_none());
        g.enter_library();
        assert_eq!(g.source_due(1.), Some(u));
        assert!(g.bookmarks.forget(0));
        assert!(g.source_due(INTERVAL).is_none());
    }
}
