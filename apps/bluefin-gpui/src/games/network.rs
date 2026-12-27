//! Selected game sources run on this client. No server proxy, stored credentials,
//! redirect following or opening of native programs. Automatic reads require opt-in.
use super::*;
use sha2::{Digest, Sha256};
use std::{collections::HashSet, time::Duration};
use url::Url;
type Import = (String, &'static str, Vec<u8>);
type Result<T> = std::result::Result<T, &'static str>;
const LIMIT: usize = 64 * 1024 * 1024;
const INVALID: &str = "Choose an HTTPS game source without credentials or query parameters.";
const FORMAT: &str = "Choose a version 1 .bluefin-games file containing up to 128 games.";

fn check_url(url: Url) -> Result<Url> {
    if url.scheme() != "https"
        || url.host().is_none()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
        || url.as_str().len() > 2048
    {
        return Err(INVALID);
    }
    Ok(url)
}
struct Entry {
    title: String,
    url: Url,
    hash: String,
    kind: &'static str,
    limit: usize,
}
fn plan(base: &Url, data: &[u8]) -> Result<Vec<Entry>> {
    let manifest: Value = serde_json::from_slice(data).map_err(|_| FORMAT)?;
    let games = manifest["games"].as_array().ok_or(FORMAT)?;
    if manifest["version"] != 1
        || manifest.as_object().is_none_or(|m| m.len() != 2)
        || games.len() > 128
    {
        return Err(FORMAT);
    }
    let mut seen = HashSet::new();
    let mut entries = Vec::new();
    for game in games {
        let title = game["title"].as_str().ok_or(FORMAT)?.trim();
        let hash = game["sha256"].as_str().ok_or(FORMAT)?;
        if game.as_object().is_none_or(|g| g.len() != 3)
            || title.is_empty()
            || title.chars().count() > 72
            || title.chars().any(|c| {
                c.is_control() || matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}')
            })
            || hash.len() != 64
            || !hash
                .bytes()
                .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
        {
            return Err(FORMAT);
        }
        let url = check_url(
            base.join(game["url"].as_str().ok_or(FORMAT)?)
                .map_err(|_| INVALID)?,
        )?;
        if url.origin() != base.origin() {
            return Err("Every game must come from the source you approved.");
        }
        let (kind, limit) = match url
            .path()
            .rsplit_once('.')
            .map(|(_, ext)| ext.to_ascii_lowercase())
            .as_deref()
        {
            Some("ch8") => ("chip", 3584),
            Some("sc8" | "sch8") => ("schip", 3584),
            Some("nes") => ("nes", 2097168),
            Some("sms") => ("sms", cartridge::LIMIT),
            Some("gg") => ("gamegear", cartridge::LIMIT),
            Some("sg" | "sg1000") => ("sg1000", cartridge::LIMIT),
            Some("pce") => ("pce", cartridge::LIMIT),
            Some("gb" | "gbc") => ("handheld", 8388608),
            Some("bluefin-level") => ("level", 4096),
            _ => return Err("This source contains an unsupported file type."),
        };
        if seen.insert((kind, hash.to_owned())) {
            entries.push(Entry {
                title: title.into(),
                url,
                hash: hash.into(),
                kind,
                limit,
            })
        }
    }
    Ok(entries)
}
async fn read(client: &reqwest::Client, url: Url, limit: usize) -> Result<Vec<u8>> {
    const SIZE: &str = "Game source size limit exceeded.";
    const READ: &str = "Couldn’t read the game source. Check the address and network.";
    let mut response = client.get(url).send().await.map_err(|_| READ)?;
    if !response.status().is_success() {
        return Err(READ);
    }
    if response.content_length().is_some_and(|n| n > limit as u64) {
        return Err(SIZE);
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|_| READ)? {
        if chunk.len() > limit - bytes.len() {
            return Err(SIZE);
        }
        bytes.extend_from_slice(&chunk);
    }
    Ok(bytes)
}
async fn fetch(url: Url, known: &str) -> Result<(String, Option<Vec<Import>>)> {
    let client = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .https_only(true)
        .no_proxy()
        .timeout(Duration::from_secs(15))
        .build()
        .map_err(|_| "Game source unavailable.")?;
    let bytes = read(&client, url.clone(), 65536).await?;
    let revision = format!("{:x}", Sha256::digest(&bytes));
    if revision == known {
        return Ok((revision, None));
    }
    let entries = plan(&url, &bytes)?;
    let mut games = Vec::new();
    let mut remaining = LIMIT;
    for entry in entries {
        let bytes = read(&client, entry.url, remaining.min(entry.limit)).await?;
        if bytes.len() < 2 || format!("{:x}", Sha256::digest(&bytes)) != entry.hash {
            return Err("A game changed or failed verification. Nothing was imported.");
        }
        remaining -= bytes.len();
        games.push((entry.title, entry.kind, bytes));
    }
    Ok((revision, Some(games)))
}
#[derive(Default)]
pub(super) struct Source {
    pending: Option<Url>,
    cancel: Option<futures_util::future::AbortHandle>,
}
impl Source {
    pub(super) fn cancel(&mut self) {
        self.pending = None;
        if let Some(handle) = self.cancel.take() {
            handle.abort()
        }
    }
    pub(super) fn host(&self) -> Option<String> {
        self.pending
            .as_ref()
            .map(|url| url.origin().ascii_serialization())
    }
}
impl Drop for Source {
    fn drop(&mut self) {
        self.cancel()
    }
}
impl Bluefin {
    pub(crate) fn review_game_source(&mut self, address: Option<&str>) {
        self.games.network.cancel();
        if self.shelf != Shelf::Games || self.games.active() {
            return;
        }
        self.games.access.activate();
        let Some(raw) = address else { return };
        match Url::parse(raw.trim())
            .map_err(|_| INVALID)
            .and_then(check_url)
        {
            Ok(url) => {
                self.games.network.pending = Some(url);
                self.games.notice =
                    "Review this source. Only import games you have permission to use.".into();
                self.selected = 0;
                self.scroll.set_offset(Default::default());
            }
            Err(reason) => self.games.notice = reason.into(),
        }
    }
    pub(super) fn add_game_source(&mut self, cx: &mut Context<Self>) {
        let Some(url) = self.games.network.pending.take() else {
            #[cfg(target_os = "tvos")]
            {
                self.query.clear();
                self.searching = true;
            }
            #[cfg(not(target_os = "tvos"))]
            {
                let url = cx.read_from_clipboard().and_then(|entry| entry.text());
                self.review_game_source(Some(url.as_deref().unwrap_or("")));
            }
            cx.notify();
            return;
        };
        self.read_source(url, false, cx);
    }
    pub(super) fn read_source(&mut self, url: Url, automatic: bool, cx: &mut Context<Self>) {
        let Some(ticket) = self
            .games
            .access
            .begin(self.shelf == Shelf::Games && !self.games.active())
        else {
            return;
        };
        let address = url.to_string();
        let known = self.games.sources.revision(&address, automatic);
        let (stop, registration) = futures_util::future::AbortHandle::new_pair();
        self.games.network.cancel();
        self.games.network.cancel = Some(stop);
        self.games.notice = "Checking game files…".into();
        if !automatic {
            self.selected = 0;
        }
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    let runtime = tokio::runtime::Builder::new_current_thread()
                        .enable_all()
                        .build()
                        .map_err(|_| "Game source unavailable.")?;
                    runtime.block_on(async {
                        let task =
                            tokio::time::timeout(Duration::from_secs(45), fetch(url, &known));
                        futures_util::future::Abortable::new(task, registration)
                            .await
                            .map_err(|_| "Import canceled.")?
                            .map_err(|_| "Game source timed out.")?
                    })
                })
                .await;
            let _ = this.update(cx, |app, cx| {
                if !app.read_is_current(ticket, &address, automatic) {
                    return;
                }
                app.games.network.cancel = None;
                match result {
                    Err(reason) => app.games.notice = reason.into(),
                    Ok((revision, batch)) => {
                        let entries = batch.map(|games| {
                            games
                                .into_iter()
                                .map(|(name, kind, bytes)| {
                                    Games::parse_bytes(kind, bytes).map(|game| (name, game))
                                })
                                .collect::<Option<Vec<_>>>()
                        });
                        app.source_result(address, automatic, revision, entries);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reviewed_source_cannot_switch_origins_or_exceed_format() {
        let url = Url::parse("https://games.example.org/path/pack.bluefin-games").unwrap();
        let manifest = |path: &str| {
            let item = json!({"title":"My game","url":path,"sha256":"0".repeat(64)});
            plan(
                &url,
                &serde_json::to_vec(&json!({"version":1,"games":[item,item]})).unwrap(),
            )
        };
        let result = manifest("a.gbc").unwrap();
        assert_eq!(result.len(), 1);
        assert_eq!(result[0].url.path(), "/path/a.gbc");
        for bad in [
            "http://games.example.org/a.gb",
            "//other.example.org/a.gb",
            "https://a@games.example.org/a.gb",
            "other.exe",
            "a.gb?t=1",
            "a.gb#x",
            "a.gb.exe",
        ] {
            assert!(manifest(bad).is_err(), "{bad}");
        }
    }
}
