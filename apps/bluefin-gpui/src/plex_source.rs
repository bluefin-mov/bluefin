//! Plex stays a source. Its resource token lives in the adapter and is never
//! placed on a media tile, in the public URL opener or in source preferences.
use super::{
    catalog::{Action, Shelf, Tile},
    image_for,
    instance::{self, Job},
};
use bluefin_universal::plex::{Item, Server};
use gpui::RenderImage;
use std::{
    collections::{HashMap, HashSet, VecDeque},
    sync::Arc,
};
pub const SOURCE: &str = "plex";

#[derive(Clone, PartialEq, Eq)]
struct View {
    shelf: Shelf,
    parent: Option<String>,
    term: String,
}
#[derive(Default)]
pub struct Library {
    pub server: Option<Server>,
    view: Option<View>,
    request: Option<Job<Vec<Item>>>,
    pub rows: Vec<Tile>,
    pub error: String,
    queue: VecDeque<(String, String)>,
    waiting: Vec<(String, Job<image::RgbaImage>)>,
    pub images: HashMap<String, Arc<RenderImage>>,
}
fn shelf(kind: &str) -> Option<Shelf> {
    match kind {
        "movie" | "clip" | "video" => Some(Shelf::Movies),
        "show" | "season" | "episode" => Some(Shelf::Series),
        "artist" | "album" | "track" => Some(Shelf::Music),
        "collection" => Some(Shelf::Collections),
        _ => None,
    }
}
async fn load(server: Server, view: View) -> Result<Vec<Item>, String> {
    if let Some(parent) = view.parent {
        return if let Some(section) = parent.strip_prefix("section-") {
            server.section(section).await
        } else {
            server.children(&parent).await
        };
    }
    match view.shelf {
        Shelf::Home => {
            let (recent, sections) = futures_util::join!(server.recent(), server.sections());
            match (recent, sections) {
                (Ok(mut items), Ok(folders)) => {
                    items.extend(folders);
                    Ok(items)
                }
                (Ok(items), Err(_)) | (Err(_), Ok(items)) => Ok(items),
                (Err(e), Err(_)) => Err(e),
            }
        }
        Shelf::Search if !view.term.is_empty() => {
            #[cfg(not(target_family = "wasm"))]
            tokio::time::sleep(std::time::Duration::from_millis(270)).await;
            #[cfg(target_family = "wasm")]
            super::host::delay(270).await;
            server.search(&view.term).await
        }
        Shelf::Movies | Shelf::Series | Shelf::Music => {
            let sections = server.sections().await?;
            let mut titles = vec![];
            for section in sections
                .iter()
                .filter(|i| shelf(&i.kind) == Some(view.shelf))
                .take(8)
            {
                match server.section(&section.id).await {
                    Ok(items) => titles.extend(items),
                    Err(error) if titles.is_empty() => return Err(error),
                    Err(_) => continue,
                }
            }
            Ok(titles)
        }
        _ => Ok(vec![]),
    }
}
impl Library {
    pub(super) fn page_loading(&self) -> bool {
        self.request.is_some()
    }

    pub fn notify_on_completion(&mut self, cx: &mut gpui::Context<super::Bluefin>) {
        if let Some(job) = self.request.as_mut() {
            job.notify_on_completion(cx);
        }
        for (_, job) in &mut self.waiting {
            job.notify_on_completion(cx);
        }
    }
    pub fn connect(&mut self, server: Server) {
        *self = Self {
            server: Some(server),
            ..Default::default()
        };
    }
    pub fn update(&mut self, page: Shelf, query: &str, parent: Option<&Tile>) -> bool {
        let Some(server) = &self.server else {
            return false;
        };
        let view = View {
            shelf: page,
            parent: parent.map(|p| p.id.clone()),
            term: if page == Shelf::Search {
                query.trim().into()
            } else {
                String::new()
            },
        };
        if self.view.as_ref() != Some(&view) {
            self.rows.clear();
            self.images.clear();
            self.queue.clear();
            self.waiting.clear();
            self.error.clear();
            self.view = Some(view.clone());
            self.request = Some(instance::run(load(server.clone(), view.clone())));
        }
        if let Some(answer) = self.request.as_ref().and_then(Job::poll) {
            self.request = None;
            let mut seen = HashSet::new();
            match answer {
                Err(e) => self.error = e,
                Ok(items) => {
                    for item in items {
                        let folder = item.has_children();
                        let Some(url) = (if folder {
                            Some(String::new())
                        } else {
                            server.web_url(&item.id)
                        }) else {
                            continue;
                        };
                        let id = if item.is_section {
                            format!("section-{}", item.id)
                        } else {
                            item.id
                        };
                        if !seen.insert(id.clone()) {
                            continue;
                        }
                        if let Some(thumb) = item.thumb
                            && self.queue.len() < 100
                        {
                            self.queue.push_back((id.clone(), thumb));
                        }
                        let label = if item.is_section {
                            "Plex libraries".to_owned()
                        } else if page == Shelf::Home {
                            "Recently added on Plex".into()
                        } else {
                            server.name().to_owned()
                        };
                        self.rows.push(Tile {
                            preview: None,
                            id,
                            title: item.title,
                            description: item.summary,
                            subtitle: item.subtitle,
                            credit: String::new(),
                            source: SOURCE.into(),
                            source_title: label,
                            source_url: url,
                            shelf: shelf(&item.kind).unwrap_or(page),
                            category: item.kind,
                            action: if folder { Action::Browse } else { Action::Open },
                            parent: view.parent.clone(),
                            plan: serde_json::Value::Null,
                            countries: vec![],
                        });
                    }
                }
            }
        }
        self.waiting.retain(|(id, job)| {
            let Some(answer) = job.poll() else {
                return true;
            };
            if let Ok(bytes) = answer {
                self.images.insert(id.clone(), image_for(bytes));
            }
            false
        });
        while self.waiting.len() < 3 {
            let Some((id, path)) = self.queue.pop_front() else {
                break;
            };
            let server = server.clone();
            self.waiting.push((
                id,
                instance::run(async move {
                    instance::load_artwork(server.thumbnail(&path).await?, instance::THUMBNAIL)
                        .await
                }),
            ));
        }
        self.request.is_some() || !self.waiting.is_empty()
    }
}
