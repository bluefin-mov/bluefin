//! Session-only Plex connections. The user signs in at Plex, then explicitly
//! checks the short code. See https://developer.plex.tv/pms/ (Authenticating
//! with Plex, Traditional Token Authentication and Talking to PMS).
use crate::protocol::Result;
use serde_json::Value;
use std::sync::{Arc, LazyLock, OnceLock};
use url::Url;
use zeroize::Zeroizing;

pub const LINK_URL: &str = "https://plex.tv/link/";
const PINS: &str = "https://plex.tv/api/v2/pins";
const RESOURCES: &str =
    "https://clients.plex.tv/api/v2/resources?includeHttps=1&includeRelay=1&includeIPv6=1";
const INVALID: &str = "Plex returned an invalid response.";
const UNAVAILABLE: &str = "Could not reach Plex securely. Check the connection and try again.";
const LIMIT: &str = "The Plex response was too large.";
const PAGE_SIZE: usize = 100;
static CLIENT_ID: LazyLock<String> = LazyLock::new(|| uuid::Uuid::new_v4().to_string());

// Neither the PIN nor either kind of token belongs in Debug or serialized state.
#[derive(Clone)]
pub struct Pin {
    id: u64,
    code: Zeroizing<String>,
}

#[derive(Clone)]
pub struct Server(Arc<ServerData>);

struct ServerData {
    id: String,
    name: String,
    token: Zeroizing<String>,
    endpoints: Vec<Url>,
    verified: OnceLock<Url>,
}

#[derive(Clone, Debug)]
pub struct Item {
    pub id: String,
    pub title: String,
    pub kind: String,
    pub subtitle: String,
    pub summary: String,
    pub thumb: Option<String>,
    pub is_section: bool,
}

impl Item {
    pub fn has_children(&self) -> bool {
        self.is_section
            || matches!(
                self.kind.as_str(),
                "show" | "season" | "artist" | "album" | "photoalbum" | "collection"
            )
    }
}

/// Generate Plex's short, manually entered code. No polling or browser launch.
pub async fn start() -> Result<Pin> {
    Pin::parse(&Request::pin(None).json().await?)
}

impl Pin {
    fn parse(reply: &Value) -> Result<Self> {
        let id = reply["id"].as_u64().filter(|n| *n > 0).ok_or(INVALID)?;
        let code = reply["code"]
            .as_str()
            .filter(|s| s.len() == 4 && s.bytes().all(|b| b.is_ascii_alphanumeric()))
            .ok_or(INVALID)?;
        Ok(Self {
            id,
            code: Zeroizing::new(code.to_owned()),
        })
    }

    pub fn code(&self) -> &str {
        &self.code
    }

    /// Check once on user request. None means Plex has not approved the PIN yet.
    pub async fn check(&self) -> Result<Option<Vec<Server>>> {
        let reply = Request::pin(Some(self.id)).json().await?;
        let Some(account) = self.claim(reply)? else {
            return Ok(None);
        };
        // The account token is confined to this one request to Plex.
        let resources = Request::resources(&account).json().await?;
        servers(resources, &account).map(Some)
    }

    fn claim(&self, mut reply: Value) -> Result<Option<Zeroizing<String>>> {
        if reply["id"] != self.id || reply["code"] != self.code() {
            return Err(INVALID.into());
        }
        match reply.get_mut("authToken").ok_or(INVALID)?.take() {
            Value::Null => Ok(None),
            value => secret(value).map(Some).ok_or_else(|| INVALID.into()),
        }
    }
}

fn secret(value: Value) -> Option<Zeroizing<String>> {
    let Value::String(token) = value else {
        return None;
    };
    let token = Zeroizing::new(token);
    ((1..=4096).contains(&token.len()) && token.bytes().all(|b| b.is_ascii_graphic()))
        .then_some(token)
}

fn servers(mut resources: Value, account: &str) -> Result<Vec<Server>> {
    let mut servers: Vec<Server> = Vec::new();
    for device in resources.as_array_mut().ok_or(INVALID)? {
        if !device["provides"]
            .as_str()
            .is_some_and(|v| v.split(',').any(|s| s.trim() == "server"))
            || device["presence"] == false
        {
            continue;
        }
        let Some(token) = device.get_mut("accessToken").and_then(|v| secret(v.take())) else {
            continue;
        };
        let Some(id) = device["clientIdentifier"].as_str() else {
            continue;
        };
        if token.as_str() == account
            || !(1..=128).contains(&id.len())
            || !id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
            || servers.iter().any(|s| s.id() == id)
        {
            continue;
        }

        // Bound the retries and reserve a slot for each form of connectivity.
        let mut routes = [None, None, None];
        for connection in array(&device["connections"]) {
            let priority = if connection["relay"] == true {
                2
            } else if connection["local"] == true {
                0
            } else {
                1
            };
            if routes[priority].is_none() {
                routes[priority] = endpoint(connection);
            }
        }
        let endpoints: Vec<_> = routes.into_iter().flatten().collect();
        if endpoints.is_empty() {
            continue;
        }
        servers.push(Server(Arc::new(ServerData {
            id: id.to_owned(),
            name: device["name"]
                .as_str()
                .filter(|s| !s.trim().is_empty())
                .unwrap_or("Plex Media Server")
                .chars()
                .take(128)
                .collect(),
            token,
            endpoints,
            verified: OnceLock::new(),
        })));
        if servers.len() == 64 {
            break;
        }
    }
    Ok(servers)
}

// Accept only a bare, advertised TLS origin. Reject ambiguous URL spellings
// before the URL parser can normalize away credentials or path components.
fn endpoint(connection: &Value) -> Option<Url> {
    let uri = connection["uri"].as_str()?;
    let authority = uri.strip_prefix("https://")?;
    let authority = authority.strip_suffix('/').unwrap_or(authority);
    if connection["protocol"] != "https"
        || authority.len() > 260
        || authority.ends_with(':')
        || authority.contains(['/', '\\', '@', '%', '?', '#'])
        || !authority.bytes().all(|b| b.is_ascii_graphic())
    {
        return None;
    }
    let url = Url::parse(uri).ok()?;
    let port = url.port_or_known_default()?;
    if port == 0 || connection.get("port").is_some_and(|v| v != port) {
        return None;
    }
    match url.host()? {
        url::Host::Domain(host)
            if host.ends_with('.') || host == "localhost" || host.ends_with(".localhost") =>
        {
            None
        }
        url::Host::Ipv4(ip)
            if ip.is_loopback()
                || ip.is_unspecified()
                || ip.is_link_local()
                || ip.is_multicast() =>
        {
            None
        }
        url::Host::Ipv6(ip)
            if ip.is_loopback()
                || ip.is_unspecified()
                || ip.is_unicast_link_local()
                || ip.is_multicast()
                || ip.to_ipv4_mapped().is_some() =>
        {
            None
        }
        _ => Some(url),
    }
}

impl Server {
    pub fn id(&self) -> &str {
        &self.0.id
    }
    pub fn name(&self) -> &str {
        &self.0.name
    }

    /// Contact only the selected server. Check its unauthenticated identity
    /// before releasing the resource's token to any advertised origin.
    async fn origin(&self) -> Result<&Url> {
        if let Some(url) = self.0.verified.get() {
            return Ok(url);
        }
        for candidate in &self.0.endpoints {
            let mut url = candidate.clone();
            url.set_path("/identity");
            if let Ok(reply) = Request::new(url, Kind::Identity, None).json().await
                && reply["MediaContainer"]["machineIdentifier"] == self.id()
            {
                return Ok(self.0.verified.get_or_init(|| candidate.clone()));
            }
        }
        Err(
            "Could not verify this Plex server over HTTPS. Check that it is online and accessible."
                .into(),
        )
    }

    async fn request(&self, path: &str, kind: Kind) -> Result<Request<'_>> {
        let mut url = self.origin().await?.clone();
        url.set_path(path);
        Ok(Request::new(url, kind, Some(&self.0.token)))
    }

    pub async fn sections(&self) -> Result<Vec<Item>> {
        self.request("/library/sections", Kind::List)
            .await?
            .items(true)
            .await
    }

    /// The first page, in descending order of addition to the library.
    pub async fn recent(&self) -> Result<Vec<Item>> {
        let mut request = self.request("/library/all", Kind::List).await?;
        request
            .url
            .query_pairs_mut()
            .append_pair("sort", "addedAt:desc");
        request.items(false).await
    }

    pub async fn section(&self, id: &str) -> Result<Vec<Item>> {
        let path = format!("/library/sections/{}/all", checked_id(id)?);
        self.request(&path, Kind::List).await?.items(false).await
    }

    pub async fn children(&self, id: &str) -> Result<Vec<Item>> {
        let path = format!("/library/metadata/{}/children", checked_id(id)?);
        self.request(&path, Kind::List).await?.items(false).await
    }

    pub async fn search(&self, query: &str) -> Result<Vec<Item>> {
        let query = query.trim();
        if query.is_empty() || query.len() > 512 {
            return Err("Enter a short Plex search term.".into());
        }
        let mut request = self.request("/hubs/search", Kind::List).await?;
        request
            .url
            .query_pairs_mut()
            .append_pair("query", query)
            .append_pair("limit", "10");
        request.items(false).await
    }

    pub async fn thumbnail(&self, thumb: &str) -> Result<Vec<u8>> {
        if !valid_thumb(thumb) {
            return Err("Invalid Plex thumbnail.".into());
        }
        let bytes = self.request(thumb, Kind::Image).await?.send().await?;
        if !(bytes.starts_with(&[0xff, 0xd8, 0xff])
            || bytes.starts_with(b"\x89PNG\r\n\x1a\n")
            || (bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WEBP")))
        {
            return Err("Unsupported Plex thumbnail.".into());
        }
        Ok(bytes)
    }

    /// Plex Web uses its own login. No local server address or credentials.
    pub fn web_url(&self, id: &str) -> Option<String> {
        let id = checked_id(id).ok()?;
        Some(format!(
            "https://app.plex.tv/desktop/#!/server/{}/details?key=%2Flibrary%2Fmetadata%2F{id}",
            self.id()
        ))
    }
}

fn checked_id(id: &str) -> Result<&str> {
    if (1..=20).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_digit()) {
        Ok(id)
    } else {
        Err("Invalid Plex library identifier.".into())
    }
}

fn valid_thumb(value: &str) -> bool {
    let Some(path) = value.strip_prefix("/library/metadata/") else {
        return false;
    };
    let Some((id, suffix)) = path.split_once('/') else {
        return false;
    };
    checked_id(id).is_ok()
        && (suffix == "thumb"
            || suffix
                .strip_prefix("thumb/")
                .is_some_and(|stamp| checked_id(stamp).is_ok()))
}

fn array(value: &Value) -> &[Value] {
    value.as_array().map(Vec::as_slice).unwrap_or_default()
}

fn item(row: &Value, is_section: bool) -> Option<Item> {
    let key = &row[if is_section { "key" } else { "ratingKey" }];
    let id = if let Some(n) = key.as_u64() {
        n.to_string()
    } else {
        checked_id(key.as_str()?).ok()?.to_owned()
    };
    let title = row["title"].as_str()?.trim();
    if title.is_empty() {
        return None;
    }
    let kind = row["type"].as_str()?;
    let subtitle = ["grandparentTitle", "parentTitle", "librarySectionTitle"]
        .iter()
        .find_map(|key| row[key].as_str())
        .unwrap_or(kind);
    let thumb = ["thumb", "parentThumb", "grandparentThumb"]
        .iter()
        .filter_map(|key| row[key].as_str())
        .find(|s| valid_thumb(s))
        .map(str::to_owned);
    Some(Item {
        id,
        title: title.chars().take(512).collect(),
        kind: kind.chars().take(40).collect(),
        subtitle: subtitle.chars().take(512).collect(),
        summary: row["summary"]
            .as_str()
            .unwrap_or_default()
            .chars()
            .take(4096)
            .collect(),
        thumb,
        is_section,
    })
}

fn items(reply: &Value, sections: bool) -> Result<Vec<Item>> {
    let container = reply
        .get("MediaContainer")
        .filter(|v| v.is_object())
        .ok_or(INVALID)?;
    Ok(std::iter::once(container)
        .chain(array(&container["Hub"]))
        .flat_map(|group| {
            array(&group["Metadata"])
                .iter()
                .chain(array(&group["Directory"]))
        })
        .filter_map(|row| item(row, sections))
        .take(PAGE_SIZE)
        .collect())
}

#[derive(PartialEq, Eq)]
enum Kind {
    Start,
    Check,
    Resources,
    Identity,
    List,
    Image,
}

struct Request<'a> {
    url: Url,
    kind: Kind,
    token: Option<&'a str>,
}

impl<'a> Request<'a> {
    fn new(url: Url, kind: Kind, token: Option<&'a str>) -> Self {
        Self { url, kind, token }
    }

    fn pin(id: Option<u64>) -> Self {
        match id {
            None => Self::new(Url::parse(PINS).unwrap(), Kind::Start, None),
            Some(id) => Self::new(
                Url::parse(&format!("{PINS}/{id}")).unwrap(),
                Kind::Check,
                None,
            ),
        }
    }

    fn resources(account: &'a str) -> Self {
        Self::new(
            Url::parse(RESOURCES).unwrap(),
            Kind::Resources,
            Some(account),
        )
    }

    fn method(&self) -> &'static str {
        if self.kind == Kind::Start {
            "POST"
        } else {
            "GET"
        }
    }

    fn headers(&self) -> Vec<(&'static str, &str)> {
        static SIZE: LazyLock<String> = LazyLock::new(|| PAGE_SIZE.to_string());
        let accept = if self.kind == Kind::Image {
            "image/jpeg, image/png, image/webp"
        } else {
            "application/json"
        };
        let mut headers = vec![
            ("Accept", accept),
            ("X-Plex-Client-Identifier", CLIENT_ID.as_str()),
            ("X-Plex-Product", "Bluefin"),
            ("X-Plex-Version", env!("CARGO_PKG_VERSION")),
        ];
        if self.kind == Kind::List {
            headers.push(("X-Plex-Container-Start", "0"));
            headers.push(("X-Plex-Container-Size", SIZE.as_str()));
        }
        if let Some(token) = self.token {
            headers.push(("X-Plex-Token", token));
        }
        headers
    }

    fn timeout_ms(&self) -> u32 {
        if self.kind == Kind::Identity {
            4_000
        } else {
            15_000
        }
    }

    fn limit(&self) -> usize {
        match self.kind {
            Kind::Start | Kind::Check | Kind::Identity => 64 * 1024,
            Kind::Resources | Kind::Image => 2 * 1024 * 1024,
            Kind::List => 4 * 1024 * 1024,
        }
    }

    fn error(&self, status: u16) -> String {
        match status {
            404 | 410 if self.kind == Kind::Check => "This Plex code expired. Request a new one.",
            401 | 403 => "Plex denied access. Reconnect your account.",
            413 => LIMIT,
            429 => "Plex is busy. Wait a moment and try again.",
            _ => UNAVAILABLE,
        }
        .into()
    }

    async fn json(&self) -> Result<Value> {
        let bytes = Zeroizing::new(self.send().await?);
        serde_json::from_slice(&bytes).map_err(|_| INVALID.into())
    }

    async fn items(self, sections: bool) -> Result<Vec<Item>> {
        items(&self.json().await?, sections)
    }

    #[cfg(not(target_arch = "wasm32"))]
    async fn send(&self) -> Result<Vec<u8>> {
        use futures_util::StreamExt;
        use reqwest::{Method, header::HeaderValue};
        // The shared client disables both redirects and proxy discovery.
        let method = Method::from_bytes(self.method().as_bytes()).map_err(|_| INVALID)?;
        let mut request = crate::protocol::client()
            .request(method, self.url.clone())
            .timeout(std::time::Duration::from_millis(self.timeout_ms().into()));
        for (name, value) in self.headers() {
            let mut header = HeaderValue::from_bytes(value.as_bytes()).map_err(|_| INVALID)?;
            header.set_sensitive(name == "X-Plex-Token");
            request = request.header(name, header);
        }
        let response = request.send().await.map_err(|_| UNAVAILABLE)?;
        if !response.status().is_success() {
            return Err(self.error(response.status().as_u16()));
        }
        let limit = self.limit();
        if response.content_length().is_some_and(|n| n > limit as u64) {
            return Err(LIMIT.into());
        }
        let mut stream = response.bytes_stream();
        let mut bytes = Vec::new();
        while let Some(chunk) = stream.next().await {
            let chunk = chunk.map_err(|_| UNAVAILABLE)?;
            if chunk.len() > limit - bytes.len() {
                return Err(LIMIT.into());
            }
            bytes.extend_from_slice(&chunk);
        }
        Ok(bytes)
    }

    #[cfg(target_arch = "wasm32")]
    async fn send(&self) -> Result<Vec<u8>> {
        struct Cancel(web_sys::AbortController);
        impl Drop for Cancel {
            fn drop(&mut self) {
                self.0.abort();
            }
        }
        let cancel = Cancel(web_sys::AbortController::new().map_err(|_| UNAVAILABLE)?);
        let headers = js_sys::Object::new();
        for (name, value) in self.headers() {
            js_sys::Reflect::set(&headers, &name.into(), &value.into()).map_err(|_| INVALID)?;
        }
        plex_fetch(
            self.url.as_str(),
            self.method(),
            &headers,
            &cancel.0.signal(),
            self.limit(),
            self.timeout_ms(),
        )
        .await
        .map(|value| value.to_vec())
        .map_err(|e| self.error(e.as_f64().unwrap_or_default() as u16))
    }
}

#[cfg(target_arch = "wasm32")]
#[wasm_bindgen::prelude::wasm_bindgen(inline_js = r#"
export async function plexFetch(url, method, headers, signal, limit, timeout) {
    const controller = new AbortController();
    const abort = () => controller.abort();
    signal.addEventListener('abort', abort, {once: true});
    if (signal.aborted) abort();
    const timer = setTimeout(abort, timeout);
    try {
        const response = await fetch(url, {
            method, headers, signal: controller.signal, redirect: 'error',
            credentials: 'omit', cache: 'no-store', referrerPolicy: 'no-referrer'
        });
        if (!response.ok) throw response.status;
        if (Number(response.headers.get('content-length')) > limit) throw 413;
        const reader = response.body.getReader();
        const chunks = [];
        let size = 0;
        for (;;) {
            const {done, value} = await reader.read();
            if (done) break;
            size += value.length;
            if (size > limit) throw 413;
            chunks.push(value);
        }
        const bytes = new Uint8Array(size);
        let offset = 0;
        for (const chunk of chunks) {
            bytes.set(chunk, offset);
            offset += chunk.length;
        }
        return bytes;
    } finally {
        abort();
        clearTimeout(timer);
        signal.removeEventListener('abort', abort);
    }
}
"#)]
extern "C" {
    #[wasm_bindgen::prelude::wasm_bindgen(catch, js_name = plexFetch)]
    async fn plex_fetch(
        url: &str,
        method: &str,
        headers: &js_sys::Object,
        signal: &web_sys::AbortSignal,
        limit: usize,
        timeout: u32,
    ) -> std::result::Result<js_sys::Uint8Array, wasm_bindgen::JsValue>;
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;
    use serde_json::json;
    use std::time::Duration;
    use tiny_http::{Header, Response, Server as HttpServer};

    fn resource() -> Value {
        json!({
            "provides":"server,player", "name":"Family", "clientIdentifier":"ab12cd34",
            "accessToken":"server-only", "presence":true,
            "connections":[
                {"protocol":"https","uri":"https://relay.example","relay":true},
                {"protocol":"https","uri":"https://remote.example:443/","port":443},
                {"protocol":"http","uri":"http://insecure.example","local":true},
                {"protocol":"https","uri":"https://192-168-1-5.abc.plex.direct:32400","port":32400,"local":true}
            ]
        })
    }

    #[test]
    fn manual_link_uses_the_short_pin_api_without_credentials_or_query_parameters() {
        let start = Request::pin(None);
        let check = Request::pin(Some(124));
        assert_eq!(start.method(), "POST");
        assert_eq!(start.url.as_str(), "https://plex.tv/api/v2/pins");
        assert_eq!(check.method(), "GET");
        assert_eq!(check.url.as_str(), "https://plex.tv/api/v2/pins/124");
        assert!(check.error(404).contains("expired"));
        for request in [start, check] {
            let headers = request.headers();
            assert!(headers.contains(&("Accept", "application/json")));
            assert!(headers.contains(&("X-Plex-Client-Identifier", CLIENT_ID.as_str())));
            assert!(headers.iter().all(|(name, _)| *name != "X-Plex-Token"));
        }
    }

    #[test]
    fn short_code_claim_is_bound_to_the_original_pin() {
        let mut reply = json!({"id":124,"code":"9D4G","authToken":null});
        let pin = Pin::parse(&reply).unwrap();
        assert_eq!(pin.code(), "9D4G");
        assert_eq!(LINK_URL, "https://plex.tv/link/");
        assert!(pin.claim(reply.clone()).unwrap().is_none());
        reply["authToken"] = json!("account-only");
        let token = pin.claim(reply.clone()).unwrap().unwrap();
        let discovery = Request::resources(&token);
        assert_eq!(discovery.url.host_str(), Some("clients.plex.tv"));
        assert!(!discovery.url.as_str().contains("account-only"));
        assert!(
            discovery
                .headers()
                .contains(&("X-Plex-Token", "account-only"))
        );
        reply["id"] = json!(125);
        assert!(pin.claim(reply.clone()).is_err());
        reply["id"] = json!(124);
        reply["code"] = json!("2J89");
        assert!(pin.claim(reply).is_err());
        assert!(Pin::parse(&json!({"id":1,"code":"ab&c"})).is_err());
        assert!(Pin::parse(&json!({"id":"../1","code":"AD1C"})).is_err());
    }

    #[test]
    fn only_online_servers_with_their_own_token_and_https_are_listed() {
        let mut devices = vec![];
        for (index, (field, bad)) in [
            ("provides", json!("player,notserver")),
            ("presence", json!(false)),
            ("accessToken", Value::Null),
            ("accessToken", json!("account-only")),
            ("accessToken", json!("bad\r\nHeader: x")),
            (
                "connections",
                json!([{"protocol":"http","uri":"http://insecure.example"}]),
            ),
            ("clientIdentifier", json!("abc/../id#")),
        ]
        .into_iter()
        .enumerate()
        {
            let mut device = resource();
            device["clientIdentifier"] = json!(format!("bad{index}"));
            device[field] = bad;
            devices.push(device);
        }
        devices.extend([resource(), resource()]);
        let list = servers(Value::Array(devices), "account-only").unwrap();
        assert_eq!(list.len(), 1);
        let server = &list[0];
        assert_eq!(server.name(), "Family");
        assert_eq!(
            server
                .0
                .endpoints
                .iter()
                .map(Url::as_str)
                .collect::<Vec<_>>(),
            [
                "https://192-168-1-5.abc.plex.direct:32400/",
                "https://remote.example/",
                "https://relay.example/"
            ]
        );
        assert_eq!(
            server.web_url("97").unwrap(),
            "https://app.plex.tv/desktop/#!/server/ab12cd34/details?key=%2Flibrary%2Fmetadata%2F97"
        );
        assert!(server.web_url("97?token=x").is_none());
    }

    #[test]
    fn reject_unsafe_origins_and_non_metadata_artwork() {
        for uri in [
            "http://host",
            "https://user:secret@host",
            "https://@host/",
            "https://host?token=x",
            "https://host/#x",
            "https://host:0",
            "https://host/%2e%2e",
            "https://host/path",
            "https://host\\other",
            "https://127.1",
            "https://169.254.169.254",
            "https://[::1]",
            "https://localhost",
            "https://localhost.:443",
            "https://host:",
        ] {
            assert!(
                endpoint(&json!({"protocol":"https","uri":uri})).is_none(),
                "{uri}"
            );
        }
        assert!(
            endpoint(&json!({"protocol":"https","uri":"https://host:123","port":456})).is_none()
        );
        for path in [
            "//other/1/thumb",
            "https://other/thumb",
            "/library/metadata/1/thumb?x=1",
            "/library/metadata/1/thumb/../2",
            "/library/metadata/%2e%2e/thumb",
            "/library/parts/1/file",
        ] {
            assert!(!valid_thumb(path), "{path}");
        }
    }

    #[test]
    fn item_projection_drops_arbitrary_keys_and_bounds_results() {
        let bad = json!({"ratingKey":"../3","title":"Invalid","type":"movie"});
        let good = json!({"ratingKey":"2","title":"Film","type":"movie","key":"https://untrusted.example/","thumb":"//other/2/thumb"});
        let mut rows = vec![bad];
        rows.extend(vec![good; PAGE_SIZE + 1]);
        let page = items(&json!({"MediaContainer":{"Metadata":rows}}), false).unwrap();
        assert_eq!(page.len(), PAGE_SIZE);
        assert!(
            page.iter()
                .all(|item| item.id == "2" && item.thumb.is_none() && !item.has_children())
        );
        assert!(items(&json!({"error":"test"}), false).is_err());
    }

    // Only the fixture substitutes a loopback transport for the advertised
    // origins. Production server selection requires the HTTPS checks above.
    fn fixture() -> (HttpServer, Server) {
        let http = HttpServer::http("127.0.0.1:0").unwrap();
        let url = Url::parse(&format!("http://{}/", http.server_addr())).unwrap();
        let mut server = servers(json!([resource()]), "account-only")
            .unwrap()
            .remove(0);
        Arc::get_mut(&mut server.0).unwrap().endpoints = vec![url];
        (http, server)
    }

    fn receive(http: &HttpServer, path: &str) -> tiny_http::Request {
        let request = http.recv_timeout(Duration::from_secs(4)).unwrap().unwrap();
        assert_eq!(request.url(), path);
        assert_eq!(request.method(), &tiny_http::Method::Get);
        let header = |name: &'static str| {
            request
                .headers()
                .iter()
                .find(|h| h.field.equiv(name))
                .map(|h| h.value.as_str())
        };
        assert_eq!(header("X-Plex-Client-Identifier"), Some(CLIENT_ID.as_str()));
        assert_eq!(header("X-Plex-Product"), Some("Bluefin"));
        assert_eq!(
            header("X-Plex-Token"),
            (path != "/identity").then_some("server-only")
        );
        if path != "/identity" && !path.contains("/thumb") {
            assert_eq!(header("X-Plex-Container-Start"), Some("0"));
            assert_eq!(header("X-Plex-Container-Size"), Some("100"));
        }
        request
    }

    #[tokio::test]
    async fn identity_precedes_authenticated_browse_search_and_thumbnail() {
        let (http, server) = fixture();
        let fixture = std::thread::spawn(move || {
            let respond = |path: &str, body: Value| {
                receive(&http, path)
                    .respond(Response::from_string(
                        json!({"MediaContainer":body}).to_string(),
                    ))
                    .unwrap();
            };
            respond("/identity", json!({"machineIdentifier":"ab12cd34"}));
            respond(
                "/library/sections",
                json!({"Directory":[{"key":"3","type":"show","title":"TV"}]}),
            );
            let show = json!({"ratingKey":"10","type":"show","title":"Series","thumb":"/library/metadata/10/thumb/9"});
            respond("/library/sections/3/all", json!({"Metadata":[show]}));
            respond(
                "/library/metadata/10/children",
                json!({"Metadata":[{"ratingKey":11,"type":"season","title":"Season 1","parentTitle":"Series"}]}),
            );
            respond(
                "/hubs/search?query=Series+%26+More%3F&limit=10",
                json!({"Hub":[{"Directory":[show]},{"Metadata":[{"ratingKey":"99","type":"movie","title":"Film"}]}]}),
            );
            respond(
                "/library/all?sort=addedAt%3Adesc",
                json!({"Metadata":[show]}),
            );
            receive(&http, "/library/metadata/10/thumb/9")
                .respond(Response::from_data(vec![0xff, 0xd8, 0xff, 0xd9]))
                .unwrap();
        });
        let section = server.sections().await.unwrap().remove(0);
        assert!(section.is_section && section.has_children());
        let show = server.section(&section.id).await.unwrap().remove(0);
        assert!(show.has_children() && !show.is_section);
        let season = server.children(&show.id).await.unwrap().remove(0);
        assert_eq!(
            (season.id.as_str(), season.subtitle.as_str()),
            ("11", "Series")
        );
        let matches = server.search(" Series & More? ").await.unwrap();
        assert_eq!(
            (matches[0].id.as_str(), matches[1].title.as_str()),
            ("10", "Film")
        );
        assert_eq!(server.recent().await.unwrap()[0].title, "Series");
        assert_eq!(
            server
                .clone()
                .thumbnail(show.thumb.as_deref().unwrap())
                .await
                .unwrap(),
            [0xff, 0xd8, 0xff, 0xd9]
        );
        fixture.join().unwrap();
    }

    #[tokio::test]
    async fn no_token_after_identity_mismatch_or_redirect() {
        let (http, server) = fixture();
        let fixture = std::thread::spawn(move || {
            receive(&http, "/identity")
                .respond(Response::from_string(
                    r#"{"MediaContainer":{"machineIdentifier":"other"}}"#,
                ))
                .unwrap();
            receive(&http, "/identity")
                .respond(
                    Response::empty(302)
                        .with_header(Header::from_bytes("Location", "/elsewhere").unwrap()),
                )
                .unwrap();
            assert!(
                http.recv_timeout(Duration::from_millis(250))
                    .unwrap()
                    .is_none()
            );
        });
        assert!(server.sections().await.is_err());
        assert!(server.sections().await.is_err());
        fixture.join().unwrap();
    }

    #[tokio::test]
    async fn bounded_even_for_chunked_bodies_and_no_response_text_in_errors() {
        let (http, server) = fixture();
        let fixture = std::thread::spawn(move || {
            receive(&http, "/identity")
                .respond(Response::from_string(
                    r#"{"MediaContainer":{"machineIdentifier":"ab12cd34"}}"#,
                ))
                .unwrap();
            receive(&http, "/library/sections")
                .respond(Response::from_string("server-only").with_status_code(403))
                .unwrap();
            let body = std::io::Cursor::new(vec![0u8; 2 * 1024 * 1024 + 1]);
            let response = Response::new(tiny_http::StatusCode(200), vec![], body, None, None);
            let _ = receive(&http, "/library/metadata/10/thumb").respond(response);
        });
        assert!(!server.sections().await.unwrap_err().contains("server-only"));
        assert_eq!(
            server
                .thumbnail("/library/metadata/10/thumb")
                .await
                .unwrap_err(),
            LIMIT
        );
        fixture.join().unwrap();
    }
}
