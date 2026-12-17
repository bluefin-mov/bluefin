//! Validate a bounded HLS path, including actual media bytes. A playlist
//! alone is often a region error or an expired link served with status 200.
use bluefin_catalog::external_sources::public_url;
use url::Url;

#[derive(Debug, PartialEq)]
pub(crate) enum Target {
    Playlist(Url),
    Media(Url),
}

pub(crate) fn next(root: &Url, data: &[u8]) -> Option<Target> {
    let mut lines = std::str::from_utf8(data)
        .ok()?
        .trim_start_matches('\u{feff}')
        .lines()
        .map(str::trim);
    if lines.next()? != "#EXTM3U" {
        return None;
    }
    let mut variant = false;
    let mut media = false;
    let mut latest = None;
    for line in lines {
        if line.starts_with("#EXT-X-STREAM-INF:") {
            variant = true;
        } else if line.starts_with("#EXTINF:") {
            media = true;
        } else if line.starts_with("#EXT-X-KEY:") && !line.contains("METHOD=NONE") {
            // Never prefetch keys, licenses or protected media.
            return None;
        } else if !line.is_empty() && !line.starts_with('#') {
            let target = root.join(line).ok()?;
            // Match the player's destination policy. Never probe a second host
            // chosen by playlist contents, a local address or a credential URL.
            if target.origin() != root.origin() || public_url(target.as_str()).is_err() {
                return None;
            }
            if variant {
                return Some(Target::Playlist(target));
            }
            if media {
                latest = Some(Target::Media(target));
                media = false;
            }
        }
    }
    latest
}

pub(crate) fn media_prefix(bytes: &[u8]) -> bool {
    // MPEG transport packets can follow ID3 metadata. Require three
    // equally spaced sync bytes, or a valid fragmented MP4 box header.
    bytes
        .windows(377)
        .any(|w| w[0] == 0x47 && w[188] == 0x47 && w[376] == 0x47)
        || (bytes.len() >= 16
            && matches!(
                &bytes[4..8],
                b"styp" | b"ftyp" | b"moof" | b"sidx" | b"emsg"
            )
            && u32::from_be_bytes(bytes[..4].try_into().unwrap()) >= 8)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn follows_relative_variant_and_topical_media_only() {
        let root = Url::parse("https://tv.example.org/live/index.m3u8").unwrap();
        assert_eq!(
            next(
                &root,
                b"#EXTM3U\n#EXT-X-STREAM-INF:BANDWIDTH=900\nchild/list.m3u8"
            ),
            Some(Target::Playlist(root.join("child/list.m3u8").unwrap()))
        );
        assert_eq!(
            next(&root, b"#EXTM3U\n#EXTINF:3,\na.ts\n#EXTINF:3,\nb.ts"),
            Some(Target::Media(root.join("b.ts").unwrap()))
        );
        for input in [
            "no broadcast",
            "#EXTM3U\n#EXTINF:3,\n//elsewhere.example.org/x",
            "#EXTM3U\n#EXTINF:3,\nhttps://name@tv.example.org/x",
            "#EXTM3U\n#EXT-X-KEY:METHOD=AES-128\n#EXTINF:1,\nx",
            "#EXTM3U\n#EXTINF:2,",
        ] {
            assert!(next(&root, input.as_bytes()).is_none());
        }
    }
    #[test]
    fn rejects_fake_success_and_accepts_transport_or_fragment() {
        assert!(!media_prefix(b"<html>Stream unavailable</html>"));
        let mut bytes = [0; 564];
        for i in [0, 188, 376] {
            bytes[i] = 0x47;
        }
        assert!(media_prefix(&bytes));
        assert!(media_prefix(b"\x00\x00\x00\x18stypmsdh0000"));
        assert!(!media_prefix(&bytes[..340]));
    }
}
