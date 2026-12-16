//! Unbundled publishers are played directly in an anonymous browser media
//! element. No feed fetch, server-side resolution, playlist or private player.
use bluefin_catalog::external_sources::public_url;

pub(super) fn enclosure(raw: &str, content: &str) -> Option<&'static str> {
    if raw.len() > 4096 || !raw.is_ascii() {
        return None;
    }
    let url = public_url(raw).ok()?;
    let domain = url.domain()?;
    // Reject even explicit default ports, empty userinfo, alternate URL
    // spellings, dot segments and non-public DNS names before assigning src.
    if raw != url.as_str()
        || !raw.starts_with(&format!("https://{domain}/"))
        || url.fragment().is_some()
        || !domain.contains('.')
        || domain.len() > 253
        || domain.split('.').any(|label| {
            label.is_empty()
                || label.len() > 63
                || label.starts_with('-')
                || label.ends_with('-')
                || !label
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || c == b'-')
        })
        || matches!(
            domain.rsplit('.').next()?,
            "local"
                | "localhost"
                | "internal"
                | "home"
                | "lan"
                | "corp"
                | "arpa"
                | "onion"
                | "test"
                | "invalid"
                | "example"
        )
        || domain == "bluefin.mov"
        || domain.ends_with(".bluefin.mov")
    {
        return None;
    }
    #[cfg(target_family = "wasm")]
    if web_sys::window()?
        .location()
        .hostname()
        .ok()?
        .eq_ignore_ascii_case(domain)
    {
        return None;
    }
    let path = url.path().to_ascii_lowercase();
    if ["%2e", "%2f", "%5c", "%00", "%25"]
        .iter()
        .any(|esc| path.contains(esc))
        || url.query_pairs().any(|(key, _)| {
            matches!(
                key.to_ascii_lowercase().as_str(),
                "token"
                    | "access_token"
                    | "auth"
                    | "authorization"
                    | "api_key"
                    | "apikey"
                    | "key"
                    | "passwd"
                    | "secret"
                    | "signature"
                    | "sig"
                    | "hdnea"
                    | "hdnts"
                    | "password"
                    | "api-key"
                    | "x-plex-token"
                    | "x-emby-token"
                    | "x-amz-credential"
                    | "x-amz-signature"
            )
        })
    {
        return None;
    }
    let (name, ext) = path.rsplit('/').next()?.rsplit_once('.')?;
    if name.is_empty() {
        return None;
    }
    match (content, ext) {
        ("audio", "mp3") => Some("audio/mpeg"),
        ("audio", "m4a") => Some("audio/mp4"),
        ("audio", "aac") => Some("audio/aac"),
        ("audio", "ogg" | "opus") => Some("audio/ogg"),
        ("video", "mp4" | "m4v") => Some("video/mp4"),
        ("video", "webm") => Some("video/webm"),
        _ => None,
    }
}
