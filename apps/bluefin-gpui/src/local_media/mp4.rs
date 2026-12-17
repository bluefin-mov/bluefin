use super::{LIMIT, Source, TEXT, Value, be, tags};

fn descriptor(data: &[u8], tag: u8) -> Option<&[u8]> {
    if *data.first()? != tag {
        return None;
    }
    let mut n = 0usize;
    for i in 1..=4 {
        let b = *data.get(i)?;
        n = n * 128 + usize::from(b & 127);
        if b & 128 == 0 {
            return data.get(i + 1..)?.get(..n);
        }
    }
    None
}

fn mp4_audio(sample: &[u8]) -> Option<&'static str> {
    if sample.get(16..18)? != [0, 0] {
        return None;
    }
    let mut children = sample.get(36..)?;
    while children.len() >= 8 {
        let n = be(children)? as usize;
        if n < 8 {
            return None;
        }
        let (atom, next) = children.split_at_checked(n)?;
        if &atom[4..8] == b"esds" {
            let es = descriptor(atom.get(12..)?, 3)?;
            if es.get(2)? & 0xe0 != 0 {
                return None;
            }
            let config = descriptor(es.get(3..)?, 4)?;
            return match *config.first()? {
                0x6b => Some("mp3"),
                0x40 => match descriptor(config.get(13..)?, 5)?.first()? >> 3 {
                    1 => Some("mp4a.40.1"),
                    2 => Some("mp4a.40.2"),
                    3 => Some("mp4a.40.3"),
                    4 => Some("mp4a.40.4"),
                    5 => Some("mp4a.40.5"),
                    29 => Some("mp4a.40.29"),
                    _ => None,
                },
                _ => None,
            };
        }
        children = next;
    }
    None
}

#[derive(Default)]
struct Tracks {
    audio: usize,
    video: usize,
}
impl Tracks {
    fn sample(&mut self, data: &[u8], size: u64, info: &mut Value) -> Option<()> {
        if be(data.get(4..)?)? != 1 {
            return None;
        }
        let entry = data.get(8..)?;
        let n = be(entry)? as usize;
        if n < 8 || n as u64 > size.checked_sub(8)? {
            return None;
        }
        let tag = entry.get(4..8)?;
        let (field, count, codec) = match tag {
            b"avc1" | b"avc3" | b"hvc1" | b"hev1" | b"av01" | b"vp09" | b"vp08" => {
                ("videoCodec", &mut self.video, std::str::from_utf8(tag).ok())
            }
            b"mp4a" => (
                "audioCodec",
                &mut self.audio,
                mp4_audio(&entry[..n.min(entry.len())]),
            ),
            b"alac" | b"Opus" | b"fLaC" | b"ac-3" | b"ec-3" => {
                ("audioCodec", &mut self.audio, std::str::from_utf8(tag).ok())
            }
            _ => return Some(()),
        };
        *count += 1;
        if *count == 1
            && let Some(codec) = codec
        {
            info[field] = Value::String(codec.to_ascii_lowercase());
        } else {
            info.as_object_mut()?.remove(field);
        }
        Some(())
    }
}

// A fixed-depth walk skips media, cover art and unrelated boxes by size.
// Keep absolute offsets in u64 so files larger than 4 GiB work on wasm32.
pub(super) async fn scan(file: &impl Source, info: &mut Value, lyrics: bool) -> Option<()> {
    let path: &[&[u8; 4]] = if lyrics {
        &[b"moov", b"udta", b"meta", b"ilst"]
    } else {
        &[b"moov", b"trak", b"mdia", b"minf", b"stbl", b"stsd"]
    };
    let mut ends = [0u64; 6];
    ends[0] = file.len();
    let (mut at, mut depth) = (0u64, 0usize);
    let mut tracks = Tracks::default();
    let mut left = LIMIT;
    for _ in 0..192 {
        while ends[depth].checked_sub(at)? < 8 {
            if depth == 0 {
                return Some(());
            }
            at = ends[depth];
            depth -= 1;
        }
        let header = file.read(at, 16).await?;
        let tag = header.get(4..8)?;
        let (len, skip) = match be(&header)? {
            1 => (u64::from_be_bytes(header.get(8..16)?.try_into().ok()?), 16),
            0 => (ends[depth] - at, 8),
            n => (u64::from(n), 8),
        };
        let end = at.checked_add(len)?;
        if end > ends[depth] || len < skip {
            return None;
        }
        let body = at + skip;
        at = end;
        let size = len - skip;
        if depth == path.len() {
            if tag == b"covr" && size > 16 && size <= LIMIT as u64 && info["imageOffset"].is_null()
            {
                let head = file.read(body, 16).await?;
                if u64::from(be(&head)?) == size
                    && head.get(4..8)? == b"data"
                    && matches!(be(head.get(8..)?)?, 13 | 14)
                {
                    info["imageOffset"] = (body + 16).into();
                    info["imageBytes"] = (size - 16).into();
                }
                continue;
            }
            let field = match tag {
                b"\xa9lyr" => "lyrics",
                b"\xa9nam" => "title",
                b"\xa9ART" => "artist",
                b"\xa9alb" => "album",
                _ => continue,
            };
            if size <= 16 || size > TEXT as u64 + 16 {
                continue;
            }
            left = left.checked_sub(size as usize)?;
            let data = file.read(body, size as usize).await?;
            if be(&data)? as u64 == size
                && data.get(4..8)? == b"data"
                && be(data.get(8..)?)? == 1
                && let Some(text) = tags::decode(data.get(16..)?, 3)
            {
                tags::record(info, field, text);
            }
        } else if tag == path[depth] {
            if tag == b"stsd" {
                let count = size.min(4096) as usize;
                left = left.checked_sub(count)?;
                tracks.sample(&file.read(body, count).await?, size, info)?;
            } else {
                depth += 1;
                ends[depth] = end;
                at = body + if tag == b"meta" { 4 } else { 0 };
            }
        }
    }
    None
}
