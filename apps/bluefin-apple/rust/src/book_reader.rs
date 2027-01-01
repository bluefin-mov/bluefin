//! Bounded, authenticated personal books. Uses the same checked account and mesh
//! resource route as native media, without issuing a video playback plan.
use super::*;
use base64::{engine::general_purpose::STANDARD, Engine as _};

const MAX_BYTES: usize = 5 * 1024 * 1024;
const MAX_TEXT_CHARACTERS: usize = 2_000_000;

fn format(bytes: &[u8], mime: &str) -> Result<&'static str> {
    let mime = mime
        .split(';')
        .next()
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    if bytes.is_empty() || bytes.len() > MAX_BYTES {
        return Err(err(
            "This book is empty or exceeds the 5 MiB in-app reading limit.",
        ));
    }
    if !matches!(
        mime.as_str(),
        "text/plain" | "application/pdf" | "application/octet-stream" | "application/epub+zip"
    ) {
        return Err(err("This book format needs an external reader. Bluefin currently reads text-based EPUB, plain text and PDF."));
    }
    if mime == "application/epub+zip"
        || (mime == "application/octet-stream" && bytes.starts_with(b"PK\x03\x04"))
    {
        return bytes
            .starts_with(b"PK\x03\x04")
            .then_some("application/epub+zip")
            .ok_or_else(|| err("The library returned an invalid EPUB."));
    }
    if bytes.starts_with(b"%PDF-") {
        if mime == "text/plain" {
            return Err(err(
                "The book's declared format does not match its contents.",
            ));
        }
        return Ok("application/pdf");
    }
    if mime == "application/pdf" || bytes.starts_with(b"PK\x03\x04") {
        return Err(err("This is not a supported plain-text or PDF book."));
    }
    let text = std::str::from_utf8(bytes).map_err(|_| err("This book is not UTF-8 plain text."))?;
    if text.trim().is_empty()
        || text.chars().count() > MAX_TEXT_CHARACTERS
        || text
            .chars()
            .any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t' | '\u{c}'))
    {
        return Err(err(
            "This book has no supported plain text within the in-app reading limit.",
        ));
    }
    Ok("text/plain")
}

/// EPUB is converted locally to inert bounded native text, never rendered as HTML.
fn prepared<'a>(bytes: &'a [u8], mime: &str) -> Result<(&'static str, std::borrow::Cow<'a, [u8]>)> {
    let mime = format(bytes, mime)?;
    if mime == "application/epub+zip" {
        return Ok((
            "text/plain",
            std::borrow::Cow::Owned(super::native_epub::text(bytes)?.into_bytes()),
        ));
    }
    Ok((mime, std::borrow::Cow::Borrowed(bytes)))
}

/// Preserve non-UUID identifiers exactly. Only recognized UUID encodings share identity.
fn same_id(left: &str, right: &str) -> bool {
    fn canonical(value: &str) -> Option<uuid::Uuid> {
        let bytes = value.as_bytes();
        let standard = bytes.len() == 36
            && [8, 13, 18, 23].iter().all(|&i| bytes[i] == b'-')
            && bytes
                .iter()
                .enumerate()
                .all(|(i, b)| [8, 13, 18, 23].contains(&i) || b.is_ascii_hexdigit());
        let compact = bytes.len() == 32 && bytes.iter().all(u8::is_ascii_hexdigit);
        (standard || compact)
            .then(|| uuid::Uuid::parse_str(value).ok())
            .flatten()
    }
    left == right
        || canonical(left)
            .zip(canonical(right))
            .is_some_and(|(left, right)| left == right)
}

pub(super) fn read(api: &Api<'_>) -> Result<Value> {
    let id = text(api.v, "itemId")?;
    // Checked path components also reject empty IDs, traversal and query injection.
    let target = api.url(&["Items", id, "Download"])?;
    let me = api.get(&["Users", "Me"], vec![])?;
    if !same_id(text(&me, "Id")?, text(api.v, "userId")?) {
        return Err(err(
            "The reading account does not match the authenticated account.",
        ));
    }
    if me["Policy"]["EnableContentDownloading"] != true {
        return Err(err(
            "Your library account does not permit opening book files.",
        ));
    }
    let item = api.get(&["Users", text(api.v, "userId")?, "Items", id], vec![])?;
    if item["Type"] != "Book" || item["IsFolder"] == true || !same_id(text(&item, "Id")?, id) {
        return Err(err("Select a readable book from your authorized library."));
    }
    let (url, _mesh_tunnel) = api.media_fetch(target)?;
    let response = api
        .client
        .get(url)
        .header("Authorization", api.auth(true)?)
        .timeout(Duration::from_secs(30))
        .send()
        .map_err(|_| err("The book could not be loaded from your library."))?;
    if response.status() != reqwest::StatusCode::OK {
        return Err(format!(
            "Book request returned HTTP {}",
            response.status().as_u16()
        ));
    }
    if response
        .content_length()
        .is_some_and(|n| n > MAX_BYTES as u64)
    {
        return Err(err("This book exceeds the 5 MiB in-app reading limit."));
    }
    let mime = response
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .unwrap_or("")
        .to_owned();
    let mut bytes = Vec::new();
    response
        .take(MAX_BYTES as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| err("The book transfer was interrupted."))?;
    let (mime, content) = prepared(&bytes, &mime)?;
    Ok(json!({"itemId": id, "mimeType": mime, "bytes": STANDARD.encode(content)}))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn plain_text_and_pdf_are_identified_without_playback() {
        assert_eq!(
            format(
                b"Alice's adventures\n\nChapter one.",
                "text/plain; charset=utf-8"
            )
            .unwrap(),
            "text/plain"
        );
        assert_eq!(
            format(b"%PDF-1.7\nbody", "application/octet-stream").unwrap(),
            "application/pdf"
        );
        assert_eq!(
            format("漢字 and accents á".as_bytes(), "application/octet-stream").unwrap(),
            "text/plain"
        );
    }
    #[test]
    fn binary_empty_mismatched_oversize_and_epub_fail_explicitly() {
        assert!(format(b"", "text/plain").is_err());
        assert!(format(b" \r\n\t", "text/plain").is_err());
        assert!(format(b"a\0b", "application/octet-stream").is_err());
        assert!(format(b"%PDF-1.7", "text/plain").is_err());
        assert!(format(b"not a PDF", "application/pdf").is_err());
        assert!(prepared(b"PK\x03\x04epub", "application/epub+zip").is_err());
        assert!(prepared(b"PK\x03\x04epub", "application/octet-stream").is_err());
        assert!(format(&vec![b'a'; MAX_BYTES + 1], "text/plain").is_err());
        assert!(format(&vec![b'a'; MAX_TEXT_CHARACTERS + 1], "text/plain").is_err());
        assert!(format(b"<html>login</html>", "text/html").is_err());
    }
    #[test]
    fn arbitrary_identifiers_remain_exact_and_only_uuid_forms_are_canonical() {
        assert!(same_id("book-one", "book-one"));
        assert!(!same_id("book-one", "Book-One"));
        assert!(!same_id("book-one", "bookone"));
        assert!(!same_id("ab-c", "a-bc"));
        assert!(same_id(
            "ABCDEF01-2345-6789-ABCD-EF0123456789",
            "abcdef0123456789abcdef0123456789"
        ));
        assert!(!same_id(
            "abcdef01-2345-6789-abcd-ef0123456789",
            "abcdef01-2345-6789-abcd-ef0123456788"
        ));
        assert!(!same_id(
            "urn:uuid:abcdef01-2345-6789-abcd-ef0123456789",
            "abcdef0123456789abcdef0123456789"
        ));
    }
    fn fixture(
        replies: Vec<(&'static str, Vec<u8>)>,
    ) -> (String, std::thread::JoinHandle<Vec<String>>) {
        use std::{
            io::{Read, Write},
            net::TcpListener,
            time::Instant,
        };
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        listener.set_nonblocking(true).unwrap();
        let server = format!("http://{}", listener.local_addr().unwrap());
        let worker = std::thread::spawn(move || {
            let mut requests = Vec::new();
            for (mime, body) in replies {
                let deadline = Instant::now() + Duration::from_secs(5);
                let mut stream = loop {
                    match listener.accept() {
                        Ok((stream, _)) => break stream,
                        Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                            assert!(
                                Instant::now() < deadline,
                                "reader fixture request timed out"
                            );
                            std::thread::sleep(Duration::from_millis(2));
                        }
                        Err(e) => panic!("reader fixture: {e}"),
                    }
                };
                stream
                    .set_read_timeout(Some(Duration::from_secs(5)))
                    .unwrap();
                let mut request = Vec::new();
                let mut byte = [0];
                while !request.ends_with(b"\r\n\r\n") {
                    assert!(request.len() < 16_384);
                    stream.read_exact(&mut byte).unwrap();
                    request.push(byte[0]);
                }
                requests.push(String::from_utf8(request).unwrap());
                write!(stream, "HTTP/1.1 200 OK\r\nContent-Type: {mime}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len()).unwrap();
                stream.write_all(&body).unwrap();
            }
            requests
        });
        (server, worker)
    }
    fn account() -> Vec<u8> {
        serde_json::to_vec(&json!({"Id":"reader", "Policy":{"EnableContentDownloading":true}}))
            .unwrap()
    }
    #[test]
    fn authenticated_personal_book_uses_only_selected_read_route() {
        let (server, requests) = fixture(vec![
            ("application/json", account()),
            (
                "application/json",
                serde_json::to_vec(&json!({"Id":"selected", "Type":"Book"})).unwrap(),
            ),
            (
                "text/plain; charset=utf-8",
                b"Alice's complete chapter.".to_vec(),
            ),
        ]);
        let input = json!({"server":server,"allowLocalHttp":true,"userId":"reader","token":"reader-test-token", "itemId":"selected"});
        let result = read(&Api::new(&input).unwrap()).unwrap();
        assert_eq!(result["itemId"], "selected");
        assert_eq!(result["mimeType"], "text/plain");
        assert_eq!(
            STANDARD.decode(result["bytes"].as_str().unwrap()).unwrap(),
            b"Alice's complete chapter."
        );
        let requests = requests.join().unwrap();
        assert_eq!(requests.len(), 3);
        assert!(requests[0].starts_with("GET /Users/Me "));
        assert!(requests[1].starts_with("GET /Users/reader/Items/selected "));
        assert!(requests[2].starts_with("GET /Items/selected/Download "));
        assert!(requests
            .iter()
            .all(|r| r.contains("Token=\"reader-test-token\"")));
        assert!(requests.iter().all(|r| !r.contains("PlaybackInfo")));
    }
    #[test]
    fn denied_download_account_never_fetches_book() {
        let (server, requests) = fixture(vec![(
            "application/json",
            serde_json::to_vec(&json!({
            "Id":"reader", "Policy":{"EnableContentDownloading":false}}))
            .unwrap(),
        )]);
        let input = json!({"server":server,"allowLocalHttp":true,"userId":"reader","token":"reader-test-token", "itemId":"selected"});
        assert!(read(&Api::new(&input).unwrap())
            .unwrap_err()
            .contains("does not permit"));
        assert_eq!(requests.join().unwrap().len(), 1);
    }
    #[test]
    fn different_authenticated_account_never_fetches_book() {
        let (server, requests) = fixture(vec![("application/json", account())]);
        let input = json!({"server":server,"allowLocalHttp":true,"userId":"different-reader","token":"reader-test-token", "itemId":"selected"});
        assert!(read(&Api::new(&input).unwrap())
            .unwrap_err()
            .contains("does not match"));
        assert_eq!(requests.join().unwrap().len(), 1);
    }
    #[test]
    fn different_book_identity_never_downloads_a_file() {
        let (server, requests) = fixture(vec![
            ("application/json", account()),
            (
                "application/json",
                serde_json::to_vec(&json!({"Id":"Selected", "Type":"Book"})).unwrap(),
            ),
        ]);
        let input = json!({"server":server,"allowLocalHttp":true,"userId":"reader","token":"reader-test-token", "itemId":"selected"});
        assert!(read(&Api::new(&input).unwrap())
            .unwrap_err()
            .contains("Select a readable book"));
        assert_eq!(requests.join().unwrap().len(), 2);
    }
    #[test]
    fn authenticated_epub_is_converted_offline_to_native_text() {
        let (server, requests) = fixture(vec![
            ("application/json", account()),
            (
                "application/json",
                serde_json::to_vec(&json!({"Id":"selected","Type":"Book"})).unwrap(),
            ),
            (
                "application/epub+zip",
                super::super::native_epub::tests::sample(),
            ),
        ]);
        let input = json!({"server":server,"allowLocalHttp":true,"userId":"reader","token":"reader-test-token","itemId":"selected"});
        let result = read(&Api::new(&input).unwrap()).unwrap();
        assert_eq!(result["itemId"], "selected");
        assert_eq!(result["mimeType"], "text/plain");
        let text =
            String::from_utf8(STANDARD.decode(result["bytes"].as_str().unwrap()).unwrap()).unwrap();
        assert!(text.starts_with("First chapter"));
        assert!(text.ends_with("Second in spine order."));
        assert_eq!(requests.join().unwrap().len(), 3);
    }
}
