//! The document owns the dialog and the official iframe. Rust owns the
//! selection, account boundary, cancellation and admission check.
use super::{Result, Session, Tile, Url, Value, instance, parse_public_selection, protocol};
use bluefin_contract::youtube::{Preparation, PublicEligibility, PublicKind, PublicSelection};
use wasm_bindgen::prelude::*;

const ERROR: &str = "YouTube could not be opened. Check your browser settings.";

#[wasm_bindgen(module = "/youtube.js")]
extern "C" {
    #[wasm_bindgen(catch, js_name = readYouTube)]
    async fn read_json(
        path: &str,
        limit: usize,
        signal: &web_sys::AbortSignal,
    ) -> std::result::Result<JsValue, JsValue>;
    #[wasm_bindgen(catch, js_name = openYouTube)]
    fn route(url: &str, video: bool) -> std::result::Result<bool, JsValue>;
    type Dialog;
    #[wasm_bindgen(catch, js_name = youtubeDialog)]
    fn dialog(url: &str, title: &str) -> std::result::Result<Dialog, JsValue>;
    #[wasm_bindgen(method, catch)]
    async fn consent(this: &Dialog) -> std::result::Result<JsValue, JsValue>;
    #[wasm_bindgen(method, catch)]
    async fn show(
        this: &Dialog,
        id: &str,
        start: u32,
        allowed: bool,
    ) -> std::result::Result<JsValue, JsValue>;
    #[wasm_bindgen(method)]
    fn close(this: &Dialog);
}

struct Guard(web_sys::AbortController);
impl Drop for Guard {
    fn drop(&mut self) {
        self.0.abort();
    }
}

pub(super) fn base() -> Option<Url> {
    if cfg!(feature = "static-site") {
        return None;
    }
    instance::origin().or_else(|| {
        let origin = web_sys::window()?.location().origin().ok()?;
        if origin == "https://appassets.androidplatform.net" {
            return None;
        }
        protocol::server(&origin).ok()
    })
}

pub(super) async fn highlights() -> Result<Value> {
    let path = "Bluefin/Public/YouTube/Highlights";
    let url = base().and_then(|base| base.join(path).ok());
    read(url.as_ref().map(Url::as_str).unwrap_or(""), 1_048_576).await
}

pub(super) async fn read(url: &str, limit: usize) -> Result<Value> {
    let guard = Guard(web_sys::AbortController::new().map_err(|_| ERROR)?);
    let text = read_json(url, limit, &guard.0.signal())
        .await
        .map_err(|_| ERROR)?;
    serde_json::from_str(&text.as_string().ok_or(ERROR)?).map_err(|_| ERROR.into())
}

async fn eligible(selection: &PublicSelection, session: Option<Session>) -> Result<bool> {
    if let Some(s) = session {
        let body = serde_json::json!({"videoId":selection.id});
        let value = protocol::request(
            &s.base,
            &s.token,
            "POST",
            "Bluefin/YouTube/Prepare",
            &[],
            Some(body),
        )
        .await?;
        let reply: Preparation = serde_json::from_value(value).map_err(|_| ERROR)?;
        return Ok(reply.allows_player(&selection.id, super::now()));
    }
    let path = format!("Bluefin/Public/YouTube/video/{}", selection.id);
    let url = protocol::api_url(&base().ok_or(ERROR)?, &path, &[])?;
    let reply: PublicEligibility =
        serde_json::from_value(read(url.as_str(), 65_536).await?).map_err(|_| ERROR)?;
    Ok(reply.allows_player(selection, super::now()))
}

struct Player(Dialog);
impl Drop for Player {
    fn drop(&mut self) {
        self.0.close();
    }
}

pub(super) fn open(tile: &Tile, session: Option<&Session>) -> Result<Option<instance::Job<()>>> {
    let video = parse_public_selection(&tile.source_url).filter(|s| s.kind == PublicKind::Video);
    // Hand off account pages and native hosts synchronously while the
    // originating click still has browser user activation.
    // Standalone Home has no service to verify embedding eligibility.
    // Open the official release directly during the initiating gesture.
    let can_prepare = !super::is_release(tile) || session.is_some() || base().is_some();
    if route(&tile.source_url, video.is_some() && can_prepare).map_err(|_| ERROR)? {
        return Ok(None);
    }
    let selected = video.ok_or(ERROR)?;
    let player = Player(dialog(&selected.watch_url, &tile.title).map_err(|_| ERROR)?);
    let session = session.cloned();
    Ok(Some(instance::run(async move {
        if player.0.consent().await.map_err(|_| ERROR)?.as_bool() == Some(true) {
            let allowed = eligible(&selected, session).await.unwrap_or(false);
            player
                .0
                .show(&selected.id, selected.start_seconds, allowed)
                .await
                .map_err(|_| ERROR)?;
        }
        drop(player);
        Ok(())
    })))
}
