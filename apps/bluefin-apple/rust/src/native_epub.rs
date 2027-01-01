//! Bounded offline EPUB text import. No extraction, scripts, CSS, URI loads or DRM handling.
use super::{err, Result};
use quick_xml::{
    events::{BytesStart, Event},
    Reader,
};
use std::{
    collections::{BTreeMap, BTreeSet},
    io::{Cursor, Read},
};
use zip::{CompressionMethod, ZipArchive};

const MAX_ARCHIVE: usize = 5 * 1024 * 1024;
const MAX_ENTRIES: usize = 2048;
const MAX_EXPANDED: u64 = 32 * 1024 * 1024;
const MAX_ENTRY: usize = 4 * 1024 * 1024;
const MAX_METADATA: usize = 512 * 1024;
const MAX_CHAPTERS: usize = 256;
const MAX_OUTPUT: usize = 5 * 1024 * 1024;
const MAX_CHARACTERS: usize = 2_000_000;

type Archive<'a> = ZipArchive<Cursor<&'a [u8]>>;
fn invalid() -> String {
    err("This EPUB is invalid or exceeds the in-app reading limits.")
}
fn unsupported() -> String {
    err("This EPUB needs an external reader. Bluefin reads unencrypted text-based EPUB, PDF and plain text.")
}

/// Bound central-directory allocation before constructing the ZIP reader. These
/// small in-app books do not need ZIP64, appended data or multipart containers.
fn entry_count(bytes: &[u8]) -> Result<usize> {
    if bytes.len() < 22 || bytes.len() > MAX_ARCHIVE || !bytes.starts_with(b"PK\x03\x04") {
        return Err(invalid());
    }
    let start = bytes.len().saturating_sub(65_557);
    let end = (start..=bytes.len() - 22)
        .rev()
        .find(|&i| {
            bytes[i..].starts_with(b"PK\x05\x06")
                && i + 22 + usize::from(u16::from_le_bytes([bytes[i + 20], bytes[i + 21]]))
                    == bytes.len()
        })
        .ok_or_else(invalid)?;
    let u16_at = |n| u16::from_le_bytes([bytes[end + n], bytes[end + n + 1]]);
    let u32_at = |n| u32::from_le_bytes(bytes[end + n..end + n + 4].try_into().unwrap());
    let count = usize::from(u16_at(10));
    if u16_at(4) != 0
        || u16_at(6) != 0
        || u16_at(8) != u16_at(10)
        || !(1..=MAX_ENTRIES).contains(&count)
        || u64::from(u32_at(16)) + u64::from(u32_at(12)) != end as u64
    {
        return Err(invalid());
    }
    Ok(count)
}
fn safe_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 1024
        && !name.starts_with('/')
        && !name.contains(['\\', ':', '\0'])
        && !name.chars().any(char::is_control)
        && name
            .trim_end_matches('/')
            .split('/')
            .all(|p| !p.is_empty() && p != "." && p != "..")
}
fn open(bytes: &[u8]) -> Result<Archive<'_>> {
    let count = entry_count(bytes)?;
    let archive = ZipArchive::new(Cursor::new(bytes)).map_err(|_| invalid())?;
    if archive.len() != count {
        return Err(invalid());
    }
    let mut names = BTreeSet::new();
    let mut expanded = 0_u64;
    for i in 0..archive.len() {
        let file = archive.by_index_data(i).map_err(|_| invalid())?;
        let name = file.name().map_err(|_| invalid())?;
        if !safe_name(&name)
            || !names.insert(name.into_owned())
            || file.encrypted()
            || !matches!(
                file.compression(),
                CompressionMethod::Stored | CompressionMethod::Deflated
            )
            || file
                .unix_mode()
                .is_some_and(|mode| mode & 0o170000 == 0o120000)
        {
            return Err(unsupported());
        }
        expanded = expanded.checked_add(file.size()).ok_or_else(invalid)?;
        if expanded > MAX_EXPANDED {
            return Err(invalid());
        }
    }
    if names.contains("META-INF/encryption.xml") || names.contains("META-INF/rights.xml") {
        return Err(unsupported());
    }
    Ok(archive)
}
fn resource(archive: &mut Archive<'_>, path: &str, limit: usize) -> Result<Vec<u8>> {
    let mut file = archive.by_name(path).map_err(|_| invalid())?;
    if file.size() > limit as u64 || file.is_dir() {
        return Err(invalid());
    }
    let mut data = Vec::new();
    (&mut file)
        .take(limit as u64 + 1)
        .read_to_end(&mut data)
        .map_err(|_| invalid())?;
    if data.len() > limit || data.len() as u64 != file.size() {
        return Err(invalid());
    }
    Ok(data)
}
fn xml_text(bytes: &[u8]) -> Result<String> {
    let text = match bytes {
        [0xff, 0xfe, rest @ ..] | [0xfe, 0xff, rest @ ..] => {
            if rest.len() % 2 != 0 {
                return Err(invalid());
            }
            let little = bytes.starts_with(&[0xff, 0xfe]);
            let words = rest
                .chunks_exact(2)
                .map(|w| {
                    if little {
                        u16::from_le_bytes([w[0], w[1]])
                    } else {
                        u16::from_be_bytes([w[0], w[1]])
                    }
                })
                .collect::<Vec<_>>();
            String::from_utf16(&words).map_err(|_| invalid())?
        }
        _ => std::str::from_utf8(bytes)
            .map_err(|_| invalid())?
            .trim_start_matches('\u{feff}')
            .to_owned(),
    };
    if text.len() > MAX_ENTRY
        || text
            .chars()
            .any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t'))
    {
        return Err(invalid());
    }
    Ok(text)
}
struct Xml<'a> {
    reader: Reader<&'a [u8]>,
    depth: usize,
    events: usize,
    root: bool,
}
impl<'a> Xml<'a> {
    fn new(text: &'a str) -> Self {
        Self {
            reader: Reader::from_str(text),
            depth: 0,
            events: 0,
            root: false,
        }
    }
    fn next(&mut self) -> Result<Event<'a>> {
        self.events += 1;
        if self.events > 250_000 {
            return Err(invalid());
        }
        let event = self.reader.read_event().map_err(|_| invalid())?;
        match &event {
            Event::Start(_) | Event::Empty(_) => {
                if self.depth == 0 {
                    if self.root {
                        return Err(invalid());
                    }
                    self.root = true;
                }
                if self.depth >= 64 {
                    return Err(invalid());
                }
                if matches!(&event, Event::Start(_)) {
                    self.depth += 1;
                }
            }
            Event::End(_) => {
                self.depth = self.depth.checked_sub(1).ok_or_else(invalid)?;
            }
            Event::DocType(text) => {
                // External identifiers are never fetched. Custom entity subsets
                // are unsupported, so there is no expansion or external entity path.
                if text.len() > 2048 || text.contains('[') || text.contains(']') {
                    return Err(unsupported());
                }
            }
            Event::Eof if self.depth != 0 || !self.root => return Err(invalid()),
            Event::Text(text) if self.depth == 0 && !text.as_ref().trim().is_empty() => {
                return Err(invalid())
            }
            _ => {}
        }
        Ok(event)
    }
}
fn attributes(e: &BytesStart<'_>) -> Result<BTreeMap<String, String>> {
    let mut result = BTreeMap::new();
    for (i, value) in e.attributes().enumerate() {
        if i >= 64 {
            return Err(invalid());
        }
        let value = value.map_err(|_| invalid())?;
        if value.key.as_ref() == "xml:base" {
            return Err(unsupported());
        }
        let name = value.key.as_ref();
        let decoded = value
            .normalized_value(quick_xml::XmlVersion::Implicit1_0)
            .map_err(|_| invalid())?;
        if name.len() > 256
            || decoded.len() > 4096
            || result
                .insert(name.to_owned(), decoded.into_owned())
                .is_some()
        {
            return Err(invalid());
        }
    }
    Ok(result)
}
fn local(e: &BytesStart<'_>) -> Result<String> {
    Ok(e.local_name().as_ref().to_ascii_lowercase())
}
fn required<'a>(fields: &'a BTreeMap<String, String>, name: &str) -> Result<&'a str> {
    fields
        .get(name)
        .filter(|s| !s.is_empty())
        .map(String::as_str)
        .ok_or_else(invalid)
}
fn href(base: &str, reference: &str) -> Result<String> {
    if reference.is_empty()
        || reference.len() > 1024
        || reference.starts_with('/')
        || reference.contains(['\\', ':', '?'])
    {
        return Err(unsupported());
    }
    let reference = reference.split('#').next().ok_or_else(invalid)?;
    let mut parts: Vec<String> = base
        .split('/')
        .filter(|p| !p.is_empty())
        .map(str::to_owned)
        .collect();
    for part in reference.split('/') {
        let mut decoded = Vec::new();
        let mut bytes = part.as_bytes().iter().copied();
        while let Some(byte) = bytes.next() {
            if byte == b'%' {
                let a = char::from(bytes.next().ok_or_else(invalid)?)
                    .to_digit(16)
                    .ok_or_else(invalid)?;
                let b = char::from(bytes.next().ok_or_else(invalid)?)
                    .to_digit(16)
                    .ok_or_else(invalid)?;
                decoded.push((a * 16 + b) as u8);
            } else {
                decoded.push(byte);
            }
        }
        let decoded = String::from_utf8(decoded).map_err(|_| invalid())?;
        if decoded.contains(['/', '\\', ':', '\0']) || decoded.chars().any(char::is_control) {
            return Err(invalid());
        }
        match decoded.as_str() {
            "" | "." => {}
            ".." => {
                if parts.pop().is_none() {
                    return Err(invalid());
                }
            }
            _ => parts.push(decoded),
        }
    }
    let result = parts.join("/");
    if !safe_name(&result) {
        return Err(invalid());
    }
    Ok(result)
}
fn package_path(text: &str) -> Result<String> {
    let mut xml = Xml::new(text);
    let mut stack = Vec::new();
    let mut selected = None;
    loop {
        let event = xml.next()?;
        let empty = matches!(&event, Event::Empty(_));
        match event {
            Event::Start(e) | Event::Empty(e) => {
                let name = local(&e)?;
                let fields = attributes(&e)?;
                if stack == ["container", "rootfiles"]
                    && name == "rootfile"
                    && selected.is_none()
                    && fields
                        .get("media-type")
                        .is_none_or(|m| m == "application/oebps-package+xml")
                {
                    selected = Some(href("", required(&fields, "full-path")?)?);
                }
                if !empty {
                    stack.push(name);
                }
            }
            Event::End(_) => {
                stack.pop();
            }
            Event::Eof => return selected.ok_or_else(invalid),
            _ => {}
        }
    }
}
#[derive(Clone)]
struct Chapter {
    path: String,
    media: String,
}
fn chapters(text: &str, package: &str) -> Result<Vec<Chapter>> {
    let mut xml = Xml::new(text);
    let mut stack = Vec::new();
    let mut manifest = BTreeMap::new();
    let mut spine = Vec::new();
    let mut refs = BTreeSet::new();
    let mut fixed = false;
    loop {
        let event = xml.next()?;
        let empty = matches!(&event, Event::Empty(_));
        match event {
            Event::Start(e) | Event::Empty(e) => {
                let name = local(&e)?;
                let fields = attributes(&e)?;
                if stack == ["package", "manifest"] && name == "item" {
                    if manifest.len() >= MAX_ENTRIES {
                        return Err(invalid());
                    }
                    let id = required(&fields, "id")?.to_owned();
                    let item = Chapter {
                        path: required(&fields, "href")?.to_owned(),
                        media: required(&fields, "media-type")?.to_owned(),
                    };
                    if manifest.insert(id, item).is_some() {
                        return Err(invalid());
                    }
                }
                if stack == ["package", "spine"] && name == "itemref" {
                    if spine.len() >= MAX_CHAPTERS {
                        return Err(invalid());
                    }
                    let id = required(&fields, "idref")?.to_owned();
                    if !refs.insert(id.clone()) {
                        return Err(invalid());
                    }
                    if fields.get("properties").is_some_and(|s| {
                        s.split_whitespace()
                            .any(|v| v == "rendition:layout-pre-paginated")
                    }) {
                        return Err(unsupported());
                    }
                    spine.push(id);
                }
                fixed = name == "meta"
                    && fields
                        .get("property")
                        .is_some_and(|p| p == "rendition:layout");
                if !empty {
                    stack.push(name);
                }
            }
            Event::Text(text) if fixed && text.as_ref().trim() == "pre-paginated" => {
                return Err(unsupported())
            }
            Event::End(_) => {
                stack.pop();
                fixed = false;
            }
            Event::Eof => break,
            _ => {}
        }
    }
    if spine.is_empty() {
        return Err(invalid());
    }
    let base = package.rsplit_once('/').map(|(base, _)| base).unwrap_or("");
    spine
        .into_iter()
        .map(|id| {
            let mut chapter = manifest.remove(&id).ok_or_else(invalid)?;
            if !matches!(
                chapter.media.as_str(),
                "application/xhtml+xml" | "text/html"
            ) {
                return Err(unsupported());
            }
            chapter.path = href(base, &chapter.path)?;
            Ok(chapter)
        })
        .collect()
}
fn block(name: &str) -> bool {
    matches!(
        name,
        "p" | "div"
            | "section"
            | "article"
            | "h1"
            | "h2"
            | "h3"
            | "h4"
            | "h5"
            | "h6"
            | "li"
            | "ul"
            | "ol"
            | "table"
            | "tr"
            | "blockquote"
            | "pre"
    )
}
struct Text {
    value: String,
    characters: usize,
}
impl Text {
    fn new() -> Self {
        Self {
            value: String::new(),
            characters: 0,
        }
    }
    fn push(&mut self, text: &str) -> Result<()> {
        self.append(text, false)
    }
    fn append(&mut self, text: &str, preserve: bool) -> Result<()> {
        for ch in text.chars() {
            if ch.is_control() && !matches!(ch, '\n' | '\r' | '\t') {
                return Err(invalid());
            }
            let ch = if !preserve && ch.is_whitespace() {
                ' '
            } else {
                ch
            };
            if !preserve
                && ch == ' '
                && self
                    .value
                    .chars()
                    .next_back()
                    .is_none_or(char::is_whitespace)
            {
                continue;
            }
            if self.characters >= MAX_CHARACTERS || self.value.len() + ch.len_utf8() > MAX_OUTPUT {
                return Err(invalid());
            }
            self.value.push(ch);
            self.characters += 1;
        }
        Ok(())
    }
    fn newline(&mut self, count: usize) -> Result<()> {
        while self.value.ends_with(' ') {
            self.value.pop();
            self.characters -= 1;
        }
        let existing = self
            .value
            .chars()
            .rev()
            .take_while(|&ch| ch == '\n')
            .count();
        if !self.value.is_empty() {
            for _ in existing..count {
                if self.characters >= MAX_CHARACTERS || self.value.len() >= MAX_OUTPUT {
                    return Err(invalid());
                }
                self.value.push('\n');
                self.characters += 1;
            }
        }
        Ok(())
    }
}
fn append_chapter(text: &str, out: &mut Text) -> Result<()> {
    let mut xml = Xml::new(text);
    let mut stack = Vec::new();
    let mut body = None;
    let mut body_seen = false;
    let mut skip = None;
    let mut pre = None;
    loop {
        let event = xml.next()?;
        let empty = matches!(&event, Event::Empty(_));
        match event {
            Event::Start(e) | Event::Empty(e) => {
                let name = local(&e)?;
                let fields = attributes(&e)?;
                let depth = stack.len();
                if name == "body" && stack == ["html"] {
                    if body_seen {
                        return Err(invalid());
                    }
                    body_seen = true;
                    body = Some(depth);
                }
                if body.is_some() && skip.is_none() {
                    if name == "pre" {
                        pre = Some(depth);
                    }
                    if matches!(
                        name.as_str(),
                        "script" | "style" | "template" | "iframe" | "object" | "svg"
                    ) || fields.contains_key("hidden")
                        || fields.get("aria-hidden").is_some_and(|s| s == "true")
                    {
                        skip = Some(depth);
                    } else if name == "br" {
                        out.newline(1)?;
                    } else if block(&name) {
                        out.newline(2)?;
                    } else if name == "img" {
                        if let Some(alt) = fields.get("alt") {
                            out.push(alt)?;
                        }
                    }
                }
                if !empty {
                    stack.push(name);
                } else if skip == Some(depth) {
                    skip = None;
                }
            }
            Event::End(e) => {
                let name = e.local_name().as_ref().to_ascii_lowercase();
                stack.pop();
                if pre == Some(stack.len()) {
                    pre = None;
                }
                if skip == Some(stack.len()) {
                    skip = None;
                } else if skip.is_none() && body.is_some() && block(&name) {
                    out.newline(2)?;
                }
                if name == "body" && body == Some(stack.len()) {
                    body = None;
                }
            }
            Event::Text(text) if body.is_some() && skip.is_none() => out.append(
                &text.xml_content(quick_xml::XmlVersion::Implicit1_0),
                pre.is_some(),
            )?,
            Event::CData(text) if body.is_some() && skip.is_none() => {
                out.append(&text.as_ref(), pre.is_some())?
            }
            Event::GeneralRef(reference) if body.is_some() && skip.is_none() => {
                if let Some(ch) = reference.resolve_char_ref().map_err(|_| invalid())? {
                    out.push(&ch.to_string())?;
                } else {
                    let name = reference.as_ref();
                    out.push(
                        quick_xml::escape::resolve_predefined_entity(&name).ok_or_else(invalid)?,
                    )?;
                }
            }
            Event::Eof => break,
            _ => {}
        }
    }
    if !body_seen {
        return Err(unsupported());
    }
    Ok(())
}

pub(super) fn text(bytes: &[u8]) -> Result<String> {
    let mut archive = open(bytes)?;
    {
        let first = archive.by_index_data(0).map_err(|_| invalid())?;
        if first.name().map_err(|_| invalid())?.as_ref() != "mimetype"
            || first.compression() != CompressionMethod::Stored
        {
            return Err(invalid());
        }
    }
    if resource(&mut archive, "mimetype", 64)? != b"application/epub+zip" {
        return Err(invalid());
    }
    let container = xml_text(&resource(
        &mut archive,
        "META-INF/container.xml",
        MAX_METADATA,
    )?)?;
    let package = package_path(&container)?;
    let opf = xml_text(&resource(&mut archive, &package, MAX_METADATA)?)?;
    let chapters = chapters(&opf, &package)?;
    let mut out = Text::new();
    for chapter in chapters {
        let document = xml_text(&resource(&mut archive, &chapter.path, MAX_ENTRY)?)?;
        out.newline(2)?;
        append_chapter(&document, &mut out)?;
    }
    let value = out.value.trim().to_owned();
    if value.is_empty() {
        return Err(unsupported());
    }
    Ok(value)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::io::Write;
    const CONTAINER: &str = r#"<?xml version="1.0"?><container xmlns="urn:oasis:names:tc:opendocument:xmlns:container"><rootfiles><rootfile full-path="OPS/package.opf" media-type="application/oebps-package+xml"/></rootfiles></container>"#;
    const PACKAGE: &str = r#"<package xmlns="http://www.idpf.org/2007/opf" version="3.0"><metadata/><manifest><item id="second" href="Text/second.xhtml" media-type="application/xhtml+xml"/><item id="first" href="Text/first.xhtml" media-type="application/xhtml+xml"/><item id="image" href="https://example.invalid/never-fetch.png" media-type="image/png"/></manifest><spine><itemref idref="first"/><itemref idref="second"/></spine></package>"#;
    const FIRST: &str = r#"<!DOCTYPE html><html xmlns="http://www.w3.org/1999/xhtml"><head><title>Not reading text</title><script>neverRun()</script></head><body><h1>First chapter</h1><p>First &amp; <em>fine</em>.</p><script>Never displayed</script><style>body{display:none}</style><p hidden="hidden">Hidden</p><p><img src="https://example.invalid/never-fetch.png" alt="A small picture"/></p></body></html>"#;
    const SECOND: &str = r#"<html xmlns="http://www.w3.org/1999/xhtml"><body><h1>Second chapter</h1><p>Second in spine order.</p></body></html>"#;
    fn archive(files: Vec<(&str, Vec<u8>)>, compressed: bool) -> Vec<u8> {
        let mut writer = zip::ZipWriter::new(Cursor::new(Vec::new()));
        for (name, bytes) in files {
            let method = if compressed && name != "mimetype" {
                CompressionMethod::Deflated
            } else {
                CompressionMethod::Stored
            };
            writer
                .start_file(
                    name,
                    zip::write::SimpleFileOptions::default().compression_method(method),
                )
                .unwrap();
            writer.write_all(&bytes).unwrap();
        }
        writer.finish().unwrap().into_inner()
    }
    fn files(package: &str, first: &str, second: &str) -> Vec<(&'static str, Vec<u8>)> {
        vec![
            ("mimetype", b"application/epub+zip".to_vec()),
            ("META-INF/container.xml", CONTAINER.as_bytes().to_vec()),
            ("OPS/package.opf", package.as_bytes().to_vec()),
            ("OPS/Text/second.xhtml", second.as_bytes().to_vec()),
            ("OPS/Text/first.xhtml", first.as_bytes().to_vec()),
        ]
    }
    pub(crate) fn sample() -> Vec<u8> {
        archive(files(PACKAGE, FIRST, SECOND), true)
    }
    #[test]
    fn epub_spine_order_is_kept_and_active_or_remote_content_is_inert() {
        for compressed in [true, false] {
            let result = text(&archive(files(PACKAGE, FIRST, SECOND), compressed)).unwrap();
            assert!(
                result.starts_with("First chapter\n\nFirst & fine."),
                "{result}"
            );
            assert!(result.ends_with("Second chapter\n\nSecond in spine order."));
            assert!(result.contains("A small picture"));
            for excluded in [
                "neverRun",
                "Never displayed",
                "display:none",
                "Hidden",
                "Not reading text",
                "https://",
            ] {
                assert!(!result.contains(excluded));
            }
        }
    }
    #[test]
    fn unicode_html_entities_utf16_and_preformatted_lines_remain_readable() {
        let source = r#"<html><body><p>漢字 &nbsp; &#x3B1; &eacute; &mdash;.</p><pre>line one
  line two</pre></body></html>"#;
        let mut content = files(PACKAGE, source, SECOND);
        let mut utf16 = vec![0xff, 0xfe];
        for word in source.encode_utf16() {
            utf16.extend(word.to_le_bytes());
        }
        content[4].1 = utf16;
        let result = text(&archive(content, true)).unwrap();
        assert!(result.contains("漢字 α é —."), "{result}");
        assert!(result.contains("line one\n  line two"), "{result}");
    }
    #[test]
    fn xml_entities_external_chapters_traversal_and_bad_spine_fail_closed() {
        let bad_packages = [
            PACKAGE.replace("Text/first.xhtml", "https://example.invalid/chapter.xhtml"),
            PACKAGE.replace("Text/first.xhtml", "../../../outside.xhtml"),
            PACKAGE.replace("Text/first.xhtml", "Text/%00bad.xhtml"),
            PACKAGE.replace("idref=\"first\"", "idref=\"missing\""),
            PACKAGE.replace("idref=\"second\"", "idref=\"first\""),
            PACKAGE
                .replace("<itemref idref=\"first\"/>", "")
                .replace("<itemref idref=\"second\"/>", ""),
        ];
        for package in bad_packages {
            assert!(text(&archive(files(&package, FIRST, SECOND), true)).is_err());
        }
        for source in [
            r#"<!DOCTYPE html [<!ENTITY file SYSTEM "file:///never-read">]><html><body>&file;</body></html>"#,
            r#"<html><body><p>&notDeclared;</p></body></html>"#,
            r#"<html><body><p>&#0;</p></body></html>"#,
            r#"<html><body><p>Broken</body></html>"#,
            r#"<not-a-chapter>Do not silently lose this chapter.</not-a-chapter>"#,
        ] {
            assert!(text(&archive(files(PACKAGE, source, SECOND), true)).is_err());
        }
    }
    #[test]
    fn protected_packages_and_unsupported_fixed_layout_are_not_opened() {
        for name in ["META-INF/encryption.xml", "META-INF/rights.xml"] {
            let mut content = files(PACKAGE, FIRST, SECOND);
            content.push((name, b"<protected/>".to_vec()));
            assert!(text(&archive(content, true))
                .unwrap_err()
                .contains("external reader"));
        }
        let fixed = PACKAGE.replace(
            "<metadata/>",
            r#"<metadata><meta property="rendition:layout">pre-paginated</meta></metadata>"#,
        );
        assert!(text(&archive(files(&fixed, FIRST, SECOND), true))
            .unwrap_err()
            .contains("external reader"));
        let image = PACKAGE.replace(
            "id=\"first\" href=\"Text/first.xhtml\" media-type=\"application/xhtml+xml\"",
            "id=\"first\" href=\"page.svg\" media-type=\"image/svg+xml\"",
        );
        assert!(text(&archive(files(&image, FIRST, SECOND), true)).is_err());
    }
    #[test]
    fn native_archive_resource_and_output_budgets_are_enforced() {
        let large = format!(
            "<html><body><p>{}</p></body></html>",
            "a".repeat(MAX_CHARACTERS + 1)
        );
        assert!(text(&archive(files(PACKAGE, &large, SECOND), true)).is_err());
        let deep = format!(
            "<html><body>{}word{}</body></html>",
            "<div>".repeat(80),
            "</div>".repeat(80)
        );
        assert!(text(&archive(files(PACKAGE, &deep, SECOND), true)).is_err());
        let mut names = files(PACKAGE, FIRST, SECOND);
        names.push(("../escape", b"never extracted".to_vec()));
        assert!(text(&archive(names, true)).is_err());
        let mut invalid_count = sample();
        let end = invalid_count.len() - 22;
        invalid_count[end + 10..end + 12].copy_from_slice(&u16::MAX.to_le_bytes());
        assert!(text(&invalid_count).is_err());
        let mut wrong_mime = files(PACKAGE, FIRST, SECOND);
        wrong_mime[0].1 = b"application/zip".to_vec();
        assert!(text(&archive(wrong_mime, true)).is_err());
    }
    #[test]
    fn relative_encoded_paths_and_namespaces_resolve_inside_the_container() {
        assert_eq!(
            href("OPS/Package", "../Text/chapter%20one.xhtml#part").unwrap(),
            "OPS/Text/chapter one.xhtml"
        );
        for path in [
            "../../../outside.xhtml",
            "/outside.xhtml",
            "https://example.invalid/x",
            "Text/%2Fescape",
            "Text/%5cescape",
        ] {
            assert!(href("OPS", path).is_err(), "{path}");
        }
        let container = r#"<c:container xmlns:c="urn:oasis:names:tc:opendocument:xmlns:container"><c:rootfiles><c:rootfile full-path="OPS/package.opf"/></c:rootfiles></c:container>"#;
        assert_eq!(package_path(container).unwrap(), "OPS/package.opf");
    }
    #[test]
    fn encrypted_zip_entries_bad_crc_symlinks_and_expansion_metadata_are_rejected() {
        let original = archive(files(PACKAGE, FIRST, SECOND), false);
        let central = original
            .windows(4)
            .position(|w| w == b"PK\x01\x02")
            .unwrap();
        let mut encrypted = original.clone();
        encrypted[6] |= 1;
        encrypted[central + 8] |= 1;
        assert!(text(&encrypted).is_err());
        let mut bad_crc = original.clone();
        let word = bad_crc.windows(4).position(|w| w == b"fine").unwrap();
        bad_crc[word] = b'F';
        assert!(text(&bad_crc).is_err());
        let mut symlink = original.clone();
        symlink[central + 5] = 3;
        symlink[central + 38..central + 42].copy_from_slice(&(0o120777_u32 << 16).to_le_bytes());
        assert!(text(&symlink).is_err());
        let mut expansion = original;
        expansion[central + 24..central + 28]
            .copy_from_slice(&((MAX_EXPANDED + 1) as u32).to_le_bytes());
        assert!(text(&expansion).is_err());
    }
}
