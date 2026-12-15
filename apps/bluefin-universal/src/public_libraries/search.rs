use super::{BrowseRequest, Libraries, Preferences, Value, egui, text, video_on_selection};
use bluefin_catalog::free_libraries::{Request, local_page, reviewed_records};

#[derive(Default)]
pub(super) struct CatalogSearch {
    pub(super) term: String,
    groups: Vec<(String, Vec<Value>)>,
    incomplete: bool,
}

impl Libraries {
    pub(crate) fn search_catalogs(&mut self, preferences: &Preferences, term: &str) {
        self.leave_page();
        self.error.clear();
        self.search = CatalogSearch {
            term: term.trim().to_owned(),
            ..Default::default()
        };
        if self.search.term.is_empty() || !preferences.enabled {
            return;
        }
        if !self.initialized
            && let Err(error) = self.refresh(preferences)
        {
            self.error = error;
            return;
        }
        for source in &self.sources {
            let id = text(source, "id");
            if !self.enabled(preferences, source) || self.descriptors.contains_key(id) {
                continue;
            }
            let mut input = self.input(preferences, id, "Browse");
            input["query"] = self.search.term.clone().into();
            let page = Request::parse(&input)
                .and_then(|request| local_page(&request, &reviewed_records(id)?));
            match page {
                Ok(page) => {
                    let rows: Vec<_> = page
                        .items
                        .into_iter()
                        .filter_map(|item| serde_json::to_value(item).ok())
                        .filter(|item| self.allowed(preferences, item))
                        .collect();
                    if !rows.is_empty() {
                        self.search
                            .groups
                            .push((text(source, "title").to_owned(), rows));
                    }
                }
                Err(_) => self.search.incomplete = true,
            }
        }
    }

    pub(super) fn search_results(&mut self, ui: &mut egui::Ui, preferences: &Preferences) {
        if self.search.term.is_empty() {
            return;
        }
        if self.search.groups.is_empty() {
            ui.label("No matches in the included catalogs.");
        }
        if self.search.incomplete {
            ui.label("Some included catalogs could not be searched.");
        }
        let mut selected = None;
        for (title, items) in &self.search.groups {
            ui.heading(title);
            for item in items.iter().filter(|item| self.allowed(preferences, item)) {
                ui.horizontal_wrapped(|ui| {
                    if ui.button(text(item, "title")).clicked() {
                        selected = Some((item.clone(), false));
                    }
                    if video_on_selection(item) && ui.button("Details").clicked() {
                        selected = Some((item.clone(), true));
                    }
                    ui.small(text(item, "creator"));
                });
            }
        }
        if let Some((item, details)) = selected {
            if details {
                self.select_details(item);
            } else {
                self.activate(ui.ctx(), preferences, item);
            }
            return;
        }
        let mut open = None;
        ui.horizontal_wrapped(|ui| {
            for source in &self.sources {
                if self.enabled(preferences, source)
                    && source["supportsSearch"] == true
                    && ui
                        .button(format!("Search {}", text(source, "title")))
                        .clicked()
                {
                    open = Some(text(source, "id").to_owned());
                }
            }
        });
        if let Some(source) = open {
            self.open(
                ui.ctx(),
                preferences,
                BrowseRequest {
                    source,
                    parent: None,
                    cursor: None,
                    query: self.search.term.clone(),
                },
            );
        }
    }
}
