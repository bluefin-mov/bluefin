//! Shared, on-demand book discovery for the native and browser GPUI hosts.
use super::{
    catalog::{Action, Availability, Shelf, Tile},
    host, image_for,
};
use bluefin_catalog::{archive_cover, free_libraries as free};
use gpui::RenderImage;
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, VecDeque},
    sync::Arc,
};

pub(super) const ARCHIVE: &str = "internet-archive";
// Classify once when decoding public listings. Search still gets the complete
// catalog, and rendering a shelf never has to rescan a book's synopsis.
pub(crate) const MATURE: &str = "Mature books";

pub(crate) fn recommendable(tile: &Tile) -> bool {
    !matches!(tile.shelf, Shelf::Books | Shelf::Audiobooks) || tile.category != MATURE
}

pub(crate) fn mature_label(label: &str) -> bool {
    label
        .split(|c: char| !c.is_alphanumeric())
        .any(|word| word.eq_ignore_ascii_case("erotica") || word.eq_ignore_ascii_case("erotic"))
}

pub(crate) fn mature_copy(title: &str, description: &str) -> bool {
    if mature_label(title) {
        return true;
    }
    let text = description.to_ascii_lowercase();
    [
        "erotic romance",
        "erotic fiction",
        "erotic novel",
        "erotic short stories",
        "erotic short story",
        "erotica collection",
        "explicit sexual content",
        "explicit sex scenes",
    ]
    .iter()
    .any(|phrase| text.contains(phrase))
}

pub const TOPICS: [&str; 9] = [
    "",
    "Fiction",
    "History",
    "Poetry",
    "Mystery",
    "Adventure",
    "Science Fiction",
    "Fantasy",
    "Romance",
];
pub fn index(shelf: Shelf) -> Option<usize> {
    match shelf {
        Shelf::Books => Some(0),
        Shelf::Audiobooks => Some(1),
        _ => None,
    }
}
pub(super) fn request(
    p: &Availability,
    shelf: Shelf,
    topic: &str,
    cursor: Option<&str>,
) -> Result<Value, String> {
    let kind = match shelf {
        Shelf::Books => "books",
        Shelf::Audiobooks => "audiobooks",
        _ => return Err("Choose a book format.".into()),
    };
    let mut v = json!({"operation":"freeLibraryBrowse","sourceId":ARCHIVE,"enabled":p.source_enabled(ARCHIVE),"freeLibrariesEnabled":p.enabled,"country":p.country,"archiveShelf":kind,"cursor":cursor});
    if !topic.is_empty() {
        v["archiveTopic"] = topic.into();
    }
    free::Request::parse(&v).map_err(str::to_owned)?;
    Ok(v)
}
pub(super) fn convert(
    p: &Availability,
    shelf: Shelf,
    cursor: Option<&str>,
    response: &Value,
) -> Result<(Vec<Tile>, Option<String>), String> {
    let invalid = "The publisher returned a different collection.";
    if response["schema"] != 1 || response["sourceId"] != ARCHIVE {
        return Err(invalid.into());
    }
    let rows = response["items"]
        .as_array()
        .filter(|a| a.len() <= free::PAGE_SIZE)
        .ok_or(invalid)?;
    let mut tiles = Vec::new();
    let kind = if shelf == Shelf::Books {
        "book"
    } else {
        "audiobook"
    };
    for value in rows {
        let item: free::Item = serde_json::from_value(value.clone()).map_err(|_| invalid)?;
        if item.source_id != ARCHIVE
            || item.kind != kind
            || !item.permitted_actions.iter().any(|a| a == "openSource")
        {
            continue;
        }
        let Some(slug) = item.id.strip_prefix("archive-") else {
            continue;
        };
        if !free::valid_item_id(ARCHIVE, &item.id)
            || slug == "."
            || slug.contains(':')
            || item.source_url != format!("https://archive.org/details/{slug}")
            || item.title.trim().is_empty()
        {
            continue;
        }
        // Archive search grants access to a work, never directly to a file.
        // Resolve the exact transcript and check its rights when Read is pressed.
        let browse = item.has_children && item.permitted_actions.iter().any(|a| a == "browse");
        let readable = shelf == Shelf::Books
            && browse
            && matches!(
                item.license.url.trim_end_matches('/'),
                "https://creativecommons.org/publicdomain/zero/1.0"
                    | "https://creativecommons.org/publicdomain/mark/1.0"
            );
        let chapters = shelf == Shelf::Audiobooks && browse;
        let category = if mature_copy(&item.title, &item.description) {
            MATURE
        } else if shelf == Shelf::Books {
            "Text"
        } else {
            "Audiobooks"
        };
        let tile = Tile {
            preview: None,
            id: item.id,
            title: item.title,
            credit: item.attribution,
            subtitle: item.creator,
            description: item.description,
            source: ARCHIVE.into(),
            source_title: "Internet Archive".into(),
            source_url: item.source_url,
            category: category.into(),
            parent: None,
            action: if readable {
                Action::Read
            } else if chapters {
                Action::Chapters
            } else {
                Action::Open
            },
            shelf,
            plan: if readable || chapters {
                json!({"license":item.license})
            } else {
                Value::Null
            },
            countries: item.allowed_countries,
        };
        if p.permits(&tile) {
            tiles.push(tile);
        }
    }
    let next = match &response["nextCursor"] {
        Value::Null => None,
        Value::String(s) => {
            let pos = free::Request::parse(&request(p, shelf, "", cursor)?)?.offset()?;
            if s != &format!("remote:{}", pos + free::PAGE_SIZE) {
                return Err(invalid.into());
            }
            Some(s.clone())
        }
        _ => return Err(invalid.into()),
    };
    Ok((tiles, next))
}
/// A store listing is never a text grant. Offer a separately credited
/// public edition only when both the work and its author match.
pub(super) fn alternate<'a>(
    listing: &Tile,
    available: impl Iterator<Item = &'a Tile>,
    prefs: &Availability,
) -> Option<&'a Tile> {
    if listing.shelf != Shelf::Books
        || listing.action != Action::Open
        || listing.source != "apple-books"
        || !prefs.permits(listing)
        || listing.title.trim().is_empty()
        || listing.subtitle.trim().is_empty()
    {
        return None;
    }
    let equal = |a: &str, b: &str| a.trim().eq_ignore_ascii_case(b.trim());
    available
        .filter(|item| {
            if item.action != Action::Read
                || item.shelf != Shelf::Books
                || item.parent.is_some()
                || !matches!(item.source.as_str(), ARCHIVE | "gutenberg")
            {
                return false;
            }
            let (title, author) = if item.source == ARCHIVE {
                item.title
                    .rsplit_once(" by ")
                    .unwrap_or((&item.title, &item.subtitle))
            } else {
                (item.title.as_str(), item.subtitle.as_str())
            };
            equal(title, &listing.title)
                && (equal(author, &listing.subtitle)
                    || author.split_once(", ").is_some_and(|(last, first)| {
                        equal(&format!("{first} {last}"), &listing.subtitle)
                    }))
                && prefs.book_request(item).is_ok()
        })
        .min_by_key(|t| t.source != "gutenberg")
}

/// Only a single public DjVu transcript of this exact work can be selected.
/// A PDF, a private/removed file or a changed grant keeps the source fallback.
pub(super) fn transcript(work: &Tile, response: &Value) -> Result<Tile, String> {
    let unavailable =
        "No complete plain-text edition is available. Open the publisher’s copy instead.";
    if response["schema"] != 1
        || response["sourceId"] != ARCHIVE
        || !response["nextCursor"].is_null()
    {
        return Err(unavailable.into());
    }
    let rows = response["items"]
        .as_array()
        .filter(|rows| rows.len() <= free::CHAPTER_PAGE_SIZE)
        .ok_or(unavailable)?;
    let mut matches = rows.iter().filter(|item| {
        item["title"]
            .as_str()
            .is_some_and(|s| s.ends_with("_djvu.txt"))
    });
    let selected = matches.next().ok_or(unavailable)?;
    let file: free::Item = serde_json::from_value(selected.clone()).map_err(|_| unavailable)?;
    if matches.next().is_some()
        || file.source_id != ARCHIVE
        || file.kind != "book"
        || file.has_children
        || !file.permitted_actions.iter().any(|a| a == "read")
        || !free::valid_item_id(ARCHIVE, &file.id)
        || !file
            .id
            .split_once(':')
            .is_some_and(|(parent, _)| parent == work.id)
        || file.source_url != work.source_url
        || file.allowed_countries != work.countries
        || selected["license"] != work.plan["license"]
    {
        return Err(unavailable.into());
    }
    let mut tile = work.clone();
    tile.parent = Some(work.id.clone());
    tile.id = file.id;
    tile.credit = format!("{}\n{}", file.attribution, file.license.url);
    tile.plan = json!({"item":selected});
    Ok(tile)
}

// Archive's generic item tile isn't readable from a static browser origin.
// These public Standard Ebooks editions were matched against Archive's EPUB
// filenames, including the translator. Never turn a search result into a URL.
#[cfg(any(test, all(target_family = "wasm", feature = "static-site")))]
fn standard_ebooks_cover(id: &str) -> Option<String> {
    let slug = id.strip_prefix("archive-")?;
    let edition = match slug {
        "laozi_tao-te-ching" => "laozi_tao-te-ching_james-legge",
        "seneca-dialogues-aubrey-stewart" => "seneca_dialogues_aubrey-stewart",
        "miguel-de-cervantes-saavedra_don-quixote_john-ormsby"
        | "mary-shelley_frankenstein"
        | "marcus-aurelius_meditations_george-long"
        | "oscar-wilde_the-picture-of-dorian-gray"
        | "h-g-wells_the-time-machine"
        | "louisa-may-alcott_little-women"
        | "oscar-wilde_the-importance-of-being-earnest"
        | "jane-austen_pride-and-prejudice"
        | "henry-david-thoreau_walden"
        | "p-t-barnum_the-art-of-money-getting"
        | "james-joyce_dubliners"
        | "friedrich-nietzsche_beyond-good-and-evil_helen-zimmern"
        | "benjamin-franklin_the-autobiography-of-benjamin-franklin"
        | "robert-louis-stevenson_treasure-island"
        | "agatha-christie_the-mysterious-affair-at-styles"
        | "jack-london_the-call-of-the-wild" => slug,
        _ => return None,
    };
    Some(format!(
        "https://standardebooks.org/ebooks/{}/downloads/cover-thumbnail.jpg",
        edition.replace('_', "/")
    ))
}

fn cover_request(id: &str) -> Value {
    json!({"operation":"freeLibraryCover","sourceId":ARCHIVE,"itemId":id,"enabled":true,"freeLibrariesEnabled":true})
}
fn decode_cover(id: &str, response: &Value) -> Option<Arc<RenderImage>> {
    let bytes = archive_cover::decode(&cover_request(id), response).ok()?;
    let mut reader =
        image::ImageReader::with_format(std::io::Cursor::new(bytes), image::ImageFormat::Jpeg);
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(1024);
    limits.max_image_height = Some(1024);
    limits.max_alloc = Some(12 * 1024 * 1024);
    reader.limits(limits);
    let thumb = reader.decode().ok()?.thumbnail(240, 320);
    Some(image_for(thumb.to_rgba8()))
}

#[derive(Default)]
pub struct Page {
    pub topic: &'static str,
    pub started: bool,
    pub next: Option<String>,
    pending: Option<host::Pending>,
    waiting: VecDeque<String>,
    covers: Vec<(String, host::Pending)>,
    pub images: BTreeMap<String, Arc<RenderImage>>,
    pub error: String,
}
impl Page {
    pub fn notify_on_completion(&mut self, cx: &mut gpui::Context<super::Bluefin>) {
        for job in self
            .pending
            .iter_mut()
            .chain(self.covers.iter_mut().map(|(_, job)| job))
        {
            job.notify_on_completion(cx);
        }
    }
    pub fn loading(&self) -> bool {
        self.pending.is_some()
    }
    pub fn leave(&mut self) {
        if self.pending.take().is_some() && self.next.is_none() {
            self.started = false
        }
        for (id, _) in self.covers.drain(..) {
            self.waiting.push_front(id);
        }
    }
    pub fn fetch(&mut self, p: &Availability, shelf: Shelf) {
        if self.loading() {
            return;
        }
        self.started = true;
        self.error.clear();
        match request(p, shelf, self.topic, self.next.as_deref()).and_then(host::edition) {
            Ok(job) => self.pending = Some(job),
            Err(e) => self.error = e,
        }
    }
    pub fn poll(&mut self, p: &Availability, shelf: Shelf, items: &mut Vec<Tile>) -> bool {
        if !p.source_enabled(ARCHIVE) {
            return false;
        }
        if !self.started {
            self.fetch(p, shelf)
        }
        if let Some(result) = self.pending.as_ref().and_then(host::Pending::poll) {
            self.pending = None;
            match result.and_then(|v| convert(p, shelf, self.next.as_deref(), &v)) {
                Err(e) => self.error = e,
                Ok((tiles, next)) => {
                    for mut t in tiles.into_iter().filter(recommendable) {
                        if items.iter().any(|x| x.id == t.id && x.source == ARCHIVE) {
                            continue;
                        }
                        self.shelf_cover(&mut t);
                        items.push(t);
                    }
                    self.next = next.filter(|_| {
                        items
                            .iter()
                            .filter(|x| x.shelf == shelf && x.source == ARCHIVE)
                            .count()
                            < 120
                    });
                }
            }
        }
        self.poll_covers();
        self.loading() || !self.covers.is_empty()
    }

    // Only ordinary shelf browsing comes through here. Online search calls
    // queue_cover directly, keeping even recognized IDs on Archive alone.
    fn shelf_cover(&mut self, tile: &mut Tile) {
        #[cfg(all(target_family = "wasm", feature = "static-site"))]
        if self.topic.is_empty() && tile.shelf == Shelf::Books && tile.source == ARCHIVE {
            // The publisher now redirects this standalone edition to an
            // anthology. Preserve its original CC0 Archive item tile instead.
            // https://archive.org/download/joseph-conrad_heart-of-darkness/__ia_thumb.jpg
            if tile.id == "archive-joseph-conrad_heart-of-darkness" {
                self.images.insert(
                    tile.id.clone(),
                    super::decode(include_bytes!("../assets/heart-of-darkness.jpg")),
                );
                return;
            }
            if let Some(url) = standard_ebooks_cover(&tile.id) {
                tile.preview = Some(url);
                tile.credit.push_str("\nCover from Standard Ebooks.");
                return;
            }
        }
        self.queue_cover(&tile.id);
    }

    pub(super) fn queue_cover(&mut self, id: &str) {
        if !self.images.contains_key(id)
            && !self.waiting.iter().any(|queued| queued == id)
            && !self.covers.iter().any(|(pending, _)| pending == id)
        {
            self.waiting.push_back(id.to_owned());
        }
    }

    pub(super) fn poll_covers(&mut self) {
        self.covers.retain(|(id, job)| {
            let Some(result) = job.poll() else {
                return true;
            };
            if let Some(art) = result.ok().and_then(|r| decode_cover(id, &r)) {
                self.images.insert(id.clone(), art);
            }
            false
        });
        while self.covers.len() < 3 {
            let Some(id) = self.waiting.pop_front() else {
                break;
            };
            if let Ok(job) = host::edition(cover_request(&id)) {
                self.covers.push((id, job))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn prefs() -> Availability {
        Availability {
            enabled: true,
            country: "unselected".into(),
            ..Default::default()
        }
    }
    #[test]
    fn stores_offer_a_separate_edition_only_for_enabled_matching_public_works() {
        let mut p = prefs();
        p.country = "US".into();
        let books = super::super::catalog::load(&p);
        let book = books.iter().find(|b| b.id == "book-11").unwrap();
        let mut store = book.clone();
        store.source = "apple-books".into();
        store.action = Action::Open;
        store.id = "ebook-123456".into();
        store.plan = Value::Null;
        store.subtitle = "Lewis Carroll".into();
        assert_eq!(alternate(&store, books.iter(), &p).unwrap().id, book.id);
        store.subtitle = "Someone Else".into();
        assert!(alternate(&store, books.iter(), &p).is_none());
        store.subtitle = book.subtitle.clone();
        p.sources.insert("gutenberg".into(), false);
        assert!(alternate(&store, books.iter(), &p).is_none());
        p.sources.clear();
        p.hidden.push("gutenberg|book-11".into());
        assert!(alternate(&store, books.iter(), &p).is_none());
        p.hidden.clear();
        store.shelf = Shelf::Audiobooks;
        assert!(alternate(&store, books.iter(), &p).is_none());
    }
    #[test]
    fn publisher_covers_are_exact_and_search_uses_only_archive() {
        assert_eq!(
            standard_ebooks_cover("archive-laozi_tao-te-ching").as_deref(),
            Some(
                "https://standardebooks.org/ebooks/laozi/tao-te-ching/james-legge/downloads/cover-thumbnail.jpg"
            )
        );
        assert!(standard_ebooks_cover("archive-joseph-conrad_heart-of-darkness").is_none());
        assert!(standard_ebooks_cover("archive-some-author_unknown-book").is_none());
        assert!(standard_ebooks_cover("archive-mary-shelley_frankenstein/..").is_none());
        let id = "archive-mary-shelley_frankenstein";
        let mut search = Page::default();
        search.queue_cover(id);
        search.queue_cover(id);
        assert_eq!(search.waiting.len(), 1);
        assert_eq!(search.waiting[0], id);
    }

    #[test]
    fn editions_preserve_publisher_and_format_and_refuse_wrong_cursors() {
        let mut p = prefs();
        let v = request(&p, Shelf::Books, "Fiction", None).unwrap();
        let r = free::Request::parse(&v).unwrap();
        let mut page=free::remote_response(&r,&json!({"response":{"docs":[{"identifier":"work-one","title":"Test","mediatype":"texts","creator":"Example","licenseurl":"https://creativecommons.org/publicdomain/zero/1.0/"}]}})).unwrap();
        let read =
            |p: &Availability, sh: Shelf, v: &Value| convert(p, sh, None, v).unwrap().0.len();
        assert_eq!(read(&p, Shelf::Books, &page), 1);
        assert_eq!(read(&p, Shelf::Audiobooks, &page), 0);
        p.hidden.push("internet-archive|archive-work-one".into());
        assert_eq!(read(&p, Shelf::Books, &page), 0);
        p.hidden.clear();
        page["items"][0]["sourceUrl"] = json!("https://archive.org/details/different");
        assert_eq!(read(&p, Shelf::Books, &page), 0);
        page["nextCursor"] = json!("remote:0");
        assert!(convert(&p, Shelf::Books, None, &page).is_err());
        p.enabled = false;
        assert!(request(&p, Shelf::Books, "", None).is_err());
    }
    #[test]
    fn a_transcript_requires_the_original_work_license_and_an_exact_public_file() {
        let mut p = prefs();
        let source = free::Request::parse(&request(&p, Shelf::Books, "", None).unwrap()).unwrap();
        let row = json!({"identifier":"one","title":"Book","mediatype":"texts",
            "creator":"Author","licenseurl":"https://creativecommons.org/publicdomain/zero/1.0/"});
        let page = free::remote_response(&source, &json!({"response":{"docs":[row]}})).unwrap();
        let work = convert(&p, Shelf::Books, None, &page)
            .unwrap()
            .0
            .pop()
            .unwrap();
        assert_eq!(work.action, Action::Read);
        let mut store = work.clone();
        store.action = Action::Open;
        store.source = "apple-books".into();
        let mut copy = work.clone();
        copy.title = "Book by Author".into();
        copy.subtitle = "Standard Ebooks".into();
        assert_eq!(
            alternate(&store, [&copy].into_iter(), &p).unwrap().id,
            work.id
        );
        let input = p.book_request(&work).unwrap();
        assert_eq!(input["parentItemId"], work.id);
        let files = free::Request::parse(&input).unwrap();
        let contents = |items| {
            free::remote_response(
                &files,
                &json!({"metadata":row,
            "server":"ia800001.us.archive.org","dir":"/1/items/one","files":items}),
            )
            .unwrap()
        };
        let page = contents(json!([{"name":"book.pdf"},{"name":"one_djvu.txt"}]));
        let file = transcript(&work, &page).unwrap();
        assert_eq!(file.parent.as_deref(), Some(work.id.as_str()));
        let input = p.book_request(&file).unwrap();
        assert_eq!(input["itemId"], file.id);
        assert_eq!(input["operation"], "freeLibraryResource");
        assert_eq!(input["action"], "read");
        assert!(input.get("url").is_none());
        for rows in [
            json!([{"name":"book.pdf"}]),
            json!([{"name":"book_djvu.txt","private":true}]),
            json!([{"name":"1_djvu.txt"},{"name":"2_djvu.txt"}]),
            json!([{"name":"book_files.txt"}]),
        ] {
            assert!(transcript(&work, &contents(rows)).is_err());
        }
        let mut altered = page.clone();
        altered["items"][1]["license"]["url"] = json!("https://example.invalid");
        assert!(transcript(&work, &altered).is_err());
        let mut altered = page;
        altered["items"][1]["id"] = json!(file.id.replace("archive-one:", "archive-other:"));
        assert!(transcript(&work, &altered).is_err());
        p.hidden.push(format!("internet-archive|{}", work.id));
        assert!(p.book_request(&file).is_err());
        p.hidden.clear();
        p.hidden.push(file.id.clone());
        assert!(p.book_request(&file).is_err());
    }

    #[cfg(not(target_family = "wasm"))]
    #[test]
    #[ignore = "reads the public publisher catalog and covers"]
    fn publisher_pages_and_cover_art() {
        let p = prefs();
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap()
            .block_on(async {
                let source =
                    bluefin_catalog::free_libraries_http::FreeLibraryClient::new().unwrap();
                for shelf in [Shelf::Books, Shelf::Audiobooks] {
                    let page = source
                        .dispatch(&request(&p, shelf, "", None).unwrap())
                        .await
                        .unwrap();
                    let (rows, next) = convert(&p, shelf, None, &page).unwrap();
                    assert!(!rows.is_empty());
                    let mut found = false;
                    for item in rows.iter().take(4) {
                        if let Ok(v) = archive_cover::fetch(&cover_request(&item.id)).await {
                            if decode_cover(&item.id, &v).is_some() {
                                found = true;
                                break;
                            }
                        }
                    }
                    assert!(found);
                    let cursor = next.as_deref().unwrap();
                    let more = source
                        .dispatch(&request(&p, shelf, "", Some(cursor)).unwrap())
                        .await
                        .unwrap();
                    let (more, _) = convert(&p, shelf, Some(cursor), &more).unwrap();
                    assert!(more.iter().any(|b| !rows.iter().any(|a| a.id == b.id)));
                    println!(
                        "{shelf:?} {} + {} works with a decoded publisher cover",
                        rows.len(),
                        more.len()
                    );
                }
            });
    }
}
