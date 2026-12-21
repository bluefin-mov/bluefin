//! An Archive work is never itself a stream. Ask the reviewed provider for
//! its permitted files, then resolve the selected chapter again on Play.
use super::*;
use editions::ARCHIVE;
use serde_json::json;

const UNAVAILABLE: &str = "This recording is unavailable. Open the original on Internet Archive.";

enum Load {
    Page(usize),
    Play(Box<Tile>),
}

pub(super) struct Chapters {
    work: String,
    country: String,
    pending: Option<(Load, host::Pending)>,
}

impl Chapters {
    pub(super) fn loading(&self) -> bool { self.pending.is_some() }
}

fn input(p: &Availability, work: &Tile, action: &Load) -> Result<Value, String> {
    if work.source != ARCHIVE
        || work.shelf != Shelf::Audiobooks
        || work.action != Action::Chapters
        || !p.permits(work)
        || work.parent.is_some()
        || work.plan["license"].is_null()
    {
        return Err(UNAVAILABLE.into());
    }
    let mut request = json!({"sourceId": ARCHIVE, "enabled": true, "freeLibrariesEnabled": true, "country": p.country});
    match action {
        Load::Page(offset) => {
            request["operation"] = "freeLibraryBrowse".into();
            request["parentItemId"] = work.id.as_str().into();
            if *offset != 0 {
                request["cursor"] = format!("chapters:{offset}").into();
            }
        }
        Load::Play(chapter) => {
            if chapter.action != Action::Play
                || chapter.source != ARCHIVE
                || !p.permits(chapter)
                || chapter.parent.as_ref() != Some(&work.id)
            {
                return Err(UNAVAILABLE.into());
            }
            request["operation"] = "freeLibraryPlan".into();
            request["itemId"] = chapter.id.as_str().into();
            request["action"] = "play".into();
        }
    }
    free::Request::parse(&request)?;
    Ok(request)
}

fn page(work: &Tile, offset: usize, body: &Value, p: &Availability) -> Result<Vec<Tile>, String> {
    if body["schema"] != 1 || body["sourceId"] != ARCHIVE {
        return Err(UNAVAILABLE.into());
    }
    let items = body["items"]
        .as_array()
        .filter(|a| a.len() <= free::CHAPTER_PAGE_SIZE)
        .ok_or(UNAVAILABLE)?;
    let mut rows = Vec::new();
    for entry in items {
        let file: free::Item = serde_json::from_value(entry.clone()).map_err(|_| UNAVAILABLE)?;
        if file.kind != "audio"
            || file.source_id != ARCHIVE
            || file.has_children
            || !file.permitted_actions.iter().any(|a| a == "play")
            || file.source_url != work.source_url
            || file.allowed_countries != work.countries
            || entry["license"] != work.plan["license"]
            || !free::valid_item_id(ARCHIVE, &file.id)
            || !file.id.split_once(':').is_some_and(|(id, _)| id == work.id)
            || file.title.trim().is_empty()
        {
            continue;
        }
        let tile = Tile {
            id: file.id,
            title: file.title,
            credit: file.attribution,
            source_title: work.title.clone(),
            parent: Some(work.id.clone()),
            action: Action::Play,
            plan: json!({"item": entry}),
            ..work.clone()
        };
        if p.permits(&tile) {
            rows.push(tile);
        }
    }
    let next = offset + free::CHAPTER_PAGE_SIZE;
    if !body["nextCursor"].is_null() {
        if body["nextCursor"] != format!("chapters:{next}")
            || items.len() != free::CHAPTER_PAGE_SIZE
        {
            return Err(UNAVAILABLE.into());
        }
        rows.push(Tile {
            id: format!("more-{}-{next}", work.id),
            title: "More chapters".into(),
            parent: Some(work.id.clone()),
            action: Action::Browse,
            plan: json!({"offset": next}),
            ..work.clone()
        });
    }
    Ok(rows)
}

fn resolve(mut chapter: Tile, plan: Value) -> Result<Tile, String> {
    let parent = chapter
        .parent
        .as_deref()
        .and_then(|s| s.strip_prefix("archive-"))
        .ok_or(UNAVAILABLE)?;
    if plan["schema"] != 1
        || plan["sourceId"] != ARCHIVE
        || plan["itemId"] != chapter.id
        || plan["item"] != chapter.plan["item"]
        || plan["mimeType"] != "audio/mpeg"
    {
        return Err(UNAVAILABLE.into());
    }
    let raw = plan["streamUrl"].as_str().ok_or(UNAVAILABLE)?;
    let url = bluefin_catalog::external_sources::public_url(raw).map_err(|_| UNAVAILABLE)?;
    let host = url.host_str().ok_or(UNAVAILABLE)?;
    let (folder, file) = url.path().rsplit_once('/').ok_or(UNAVAILABLE)?;
    let file = file.to_ascii_lowercase();
    if !host.ends_with(".archive.org")
        || !raw.starts_with(&format!("https://{host}/"))
        || raw != url.as_str()
        || url.query().is_some()
        || url.fragment().is_some()
        || !folder.ends_with(&format!("/items/{parent}"))
        || folder.contains('%')
        || !file.ends_with(".mp3")
        || ["%2f", "%5c", "%00", "%25"]
            .iter()
            .any(|bad| file.contains(bad))
    {
        return Err(UNAVAILABLE.into());
    }
    chapter.plan = plan;
    Ok(chapter)
}

impl Bluefin {
    pub(super) fn archive_audio_activate(
        &mut self,
        tile: Tile,
        prefs: &Availability,
        cx: &mut Context<Self>,
    ) {
        if self.home_root() && tile.action == Action::Play {
            // The retained chapter is metadata only. Reopen the work and get
            // a new plan from the Archive, just as on its chapter page.
            let Some(work) = self
                .home
                .opened
                .iter()
                .find(|work| {
                    work.source == ARCHIVE
                        && tile.parent.as_ref() == Some(&work.id)
                        && prefs.permits(work)
                })
                .cloned()
            else {
                self.error = UNAVAILABLE.into();
                return;
            };
            self.public_search.audio = Some(Chapters {
                work: work.id.clone(),
                country: prefs.country.clone(),
                pending: None,
            });
            self.public_search.rows = self
                .home
                .opened
                .iter()
                .filter(|t| {
                    t.source == ARCHIVE && t.parent.as_ref() == Some(&work.id) && prefs.permits(t)
                })
                .cloned()
                .collect();
            self.parent = Some(work);
            self.selected = 0;
            self.reset_scroll();
        }
        let action = match tile.action {
            Action::Chapters => {
                self.public_search.pause();
                self.public_search.audio = Some(Chapters {
                    work: tile.id.clone(),
                    country: prefs.country.clone(),
                    pending: None,
                });
                self.parent = Some(tile);
                self.selected = 0;
                self.reset_scroll();
                Load::Page(0)
            }
            Action::Browse => Load::Page(tile.plan["offset"].as_u64().unwrap_or(0) as usize),
            Action::Play => Load::Play(Box::new(tile)),
            _ => return,
        };
        let (Some(work), Some(state)) = (&self.parent, &mut self.public_search.audio) else {
            self.error = UNAVAILABLE.into();
            return;
        };
        self.public_search.status = if matches!(action, Load::Play(_)) {
            "Opening recording…".into()
        } else {
            "Loading chapters…".into()
        };
        match input(prefs, work, &action).and_then(host::edition) {
            Ok(job) => state.pending = Some((action, job)),
            Err(_) => self.archive_fallback(work.clone()),
        }
        self.changed(cx);
    }

    fn archive_fallback(&mut self, work: Tile) {
        self.public_search.status = UNAVAILABLE.into();
        if !self
            .public_search
            .rows
            .iter()
            .any(|r| r.parent.as_ref() == Some(&work.id) && r.action == Action::Open)
        {
            self.public_search.rows.push(Tile {
                id: format!("open-{}", work.id),
                title: "Open on Internet Archive".into(),
                parent: Some(work.id.clone()),
                action: Action::Open,
                plan: Value::Null,
                ..work
            });
        }
    }

    pub(super) fn archive_audio_tick(&mut self, work: Tile, cx: &mut Context<Self>) {
        let directory = &mut self.public_search;
        let Some(state) = directory.audio.as_mut().filter(|state| {
            state.work == work.id
                && state.country == self.preferences.country
                && self.preferences.permits(&work)
        }) else {
            *directory = Directory::default();
            self.parent = None;
            self.error = UNAVAILABLE.into();
            return;
        };
        let Some((action, mut job)) = state.pending.take() else {
            return;
        };
        let Some(result) = job.poll() else {
            job.notify_on_completion(cx);
            state.pending = Some((action, job));
            return;
        };
        directory.status.clear();
        let Some(prefs) = host::preferences()
            .ok()
            .filter(|p| p.permits(&work) && p.country == state.country)
        else {
            *directory = Directory::default();
            self.parent = None;
            self.error = UNAVAILABLE.into();
            return;
        };
        match action {
            Load::Page(offset) => {
                let Ok(rows) = result.and_then(|body| page(&work, offset, &body, &prefs)) else {
                    self.archive_fallback(work);
                    return;
                };
                directory
                    .rows
                    .retain(|r| r.parent.is_none() || r.action == Action::Play);
                for row in rows {
                    if !directory
                        .rows
                        .iter()
                        .any(|t| t.source == ARCHIVE && t.id == row.id)
                    {
                        directory.rows.push(row);
                    }
                }
                if !directory
                    .rows
                    .iter()
                    .any(|r| r.parent.as_ref() == Some(&work.id))
                {
                    self.archive_fallback(work);
                } else if offset == 0 {
                    self.selected = crate::progress::continuation(&self.results()).unwrap_or(0);
                }
            }
            Load::Play(chapter)
                if prefs.permits(&chapter) && self.detail.is_none() && self.player.is_none() =>
            {
                let meta = (*chapter).clone();
                let Ok(tile) = result.and_then(|body| resolve(*chapter, body)) else {
                    self.archive_fallback(work);
                    return;
                };
                match host::Player::new(&tile) {
                    Ok(player) => {
                        self.home
                            .opened
                            .retain(|t| t.source != ARCHIVE || t.parent.as_ref() != Some(&work.id));
                        let mut files = directory.rows.iter().filter(|t| {
                            t.source == ARCHIVE
                                && t.parent.as_ref() == Some(&work.id)
                                && t.action == Action::Play
                        });
                        if files.any(|t| t.id == meta.id)
                            && let Some(next) = files.next()
                        {
                            self.home.remember(next);
                        }
                        self.home.remember(&meta);
                        self.home.remember(&work);
                        self.player = Some(instance::Player::Public(player));
                        self.playing = Some(tile);
                    }
                    Err(_) => self.archive_fallback(work),
                }
            }
            Load::Play(_) => (),
        }
    }
}

#[cfg(test)]
#[path = "audio_tests.rs"]
mod tests;
