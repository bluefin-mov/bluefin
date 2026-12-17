use super::{LIMIT, Source, TEXT, Value, be, sync_safe};
use std::fmt::Write;

pub(super) fn decode(bytes: &[u8], encoding: u8) -> Option<String> {
    let (bytes, encoding) = if let Some(rest) = bytes.strip_prefix(&[255, 254]) {
        (rest, 1)
    } else if let Some(rest) = bytes.strip_prefix(&[254, 255]) {
        (rest, 2)
    } else {
        (bytes, encoding)
    };
    let value = match encoding {
        0 => bytes.iter().copied().map(char::from).collect(),
        1 | 2 if bytes.len() % 2 == 0 => {
            let units = bytes.chunks_exact(2).map(|pair| {
                if encoding == 1 {
                    u16::from_le_bytes([pair[0], pair[1]])
                } else {
                    u16::from_be_bytes([pair[0], pair[1]])
                }
            });
            char::decode_utf16(units)
                .collect::<Result<String, _>>()
                .ok()?
        }
        3 => std::str::from_utf8(bytes)
            .ok()?
            .trim_start_matches('\u{feff}')
            .to_owned(),
        _ => return None,
    };
    Some(value.trim_end_matches('\0').trim().to_owned())
}

pub(super) fn record(info: &mut Value, field: &str, value: String) {
    if value.is_empty() || field.len() > 16 {
        return;
    }
    match field.to_ascii_lowercase().as_str() {
        key @ ("title" | "artist" | "album")
            if value.chars().count() <= 512 && info[key].is_null() =>
        {
            info[key] = Value::String(value)
        }
        "lyrics" | "uslt" | "syncedlyrics" | "unsyncedlyrics" if value.len() <= TEXT => {
            if let Some(lines) = info["lyrics"].as_array_mut()
                && lines.len() < 5
            {
                lines.push(Value::String(value));
            }
        }
        _ => {}
    }
}

fn take<'a>(bytes: &mut &'a [u8], count: usize) -> Option<&'a [u8]> {
    let (head, tail) = bytes.split_at_checked(count)?;
    *bytes = tail;
    Some(head)
}
fn terminated(bytes: &mut &[u8], encoding: u8) -> Option<String> {
    let step = if matches!(encoding, 1 | 2) { 2 } else { 1 };
    let n = bytes
        .chunks_exact(step)
        .position(|unit| unit.iter().all(|b| *b == 0))?
        * step;
    let text = take(bytes, n)?;
    take(bytes, step)?;
    decode(text, encoding)
}

fn id3_frame(kind: &[u8], mut data: &[u8], info: &mut Value) -> Option<()> {
    let encoding = take(&mut data, 1)?[0];
    let field = match kind {
        b"TIT2" => "title",
        b"TPE1" => "artist",
        b"TALB" => "album",
        b"TXXX" => {
            let key = terminated(&mut data, encoding)?;
            if !matches!(
                key.to_ascii_lowercase().as_str(),
                "uslt" | "lyrics" | "syncedlyrics" | "unsyncedlyrics"
            ) {
                return None;
            }
            "lyrics"
        }
        b"USLT" => {
            take(&mut data, 3)?;
            terminated(&mut data, encoding)?;
            "lyrics"
        }
        b"SYLT" => {
            take(&mut data, 3)?;
            if take(&mut data, 2)? != [2, 1] {
                return None;
            }
            terminated(&mut data, encoding)?;
            let mut timed = String::new();
            for _ in 0..2000 {
                if data.is_empty() {
                    break;
                }
                let text = terminated(&mut data, encoding)?;
                let ms = be(take(&mut data, 4)?)?;
                if !timed.is_empty() {
                    timed.push('\n')
                }
                write!(
                    timed,
                    "[{}:{:02}.{:03}]{}",
                    ms / 60000,
                    ms / 1000 % 60,
                    ms % 1000,
                    text
                )
                .ok()?;
                if timed.len() > TEXT {
                    return None;
                }
            }
            if data.is_empty() {
                record(info, "lyrics", timed)
            }
            return Some(());
        }
        _ => return None,
    };
    record(info, field, decode(data, encoding)?);
    Some(())
}
// Save a range into the original file. Skip linked artwork, unsupported
// encodings and non-front covers. Never expand binary data into JSON.
fn picture(mut body: &[u8], offset: usize, info: &mut Value) -> Option<()> {
    let len = body.len();
    let encoding = take(&mut body, 1)?[0];
    let mime = terminated(&mut body, 0)?;
    if !matches!(mime.as_str(), "image/jpeg" | "image/png")
        || !matches!(take(&mut body, 1)?[0], 0 | 3)
    {
        return None;
    }
    let _ = terminated(&mut body, encoding)?;
    if body.is_empty() || body.len() > LIMIT {
        return None;
    }
    info["imageOffset"] = (offset + len - body.len()).into();
    info["imageBytes"] = body.len().into();
    Some(())
}

pub(super) fn id3(header: &[u8], mut data: &[u8], info: &mut Value) -> Option<()> {
    let total = data.len();
    let version = *header.get(3)?;
    if !matches!(version, 3 | 4) || header.get(5)? & 0xc0 != 0 {
        return None;
    }
    for _ in 0..1024 {
        if data.len() < 10 {
            break;
        }
        let h = take(&mut data, 10)?;
        let n = if version == 4 {
            sync_safe(&h[4..])?
        } else {
            be(&h[4..])? as usize
        };
        if n == 0 {
            break;
        }
        let body = take(&mut data, n)?;
        if &h[..4] == b"APIC" && h[9] == 0 && info["imageOffset"].is_null() {
            let _ = picture(body, 10 + total - data.len() - body.len(), info);
        }
        if n <= TEXT * 2 && h[9] == 0 {
            let _ = id3_frame(&h[..4], body, info);
        }
    }
    Some(())
}
fn comments(mut data: &[u8], info: &mut Value) -> Option<()> {
    let number =
        |data: &mut &[u8]| Some(u32::from_le_bytes(take(data, 4)?.try_into().ok()?) as usize);
    let vendor = number(&mut data)?;
    take(&mut data, vendor)?;
    let count = number(&mut data)?;
    for _ in 0..count.min(1024) {
        let size = number(&mut data)?;
        let item = take(&mut data, size)?;
        if size <= TEXT + 128
            && let Ok(text) = std::str::from_utf8(item)
            && let Some((field, value)) = text.split_once('=')
        {
            record(info, field, value.trim_end_matches('\0').trim().to_owned());
        }
    }
    Some(())
}

// Read only block headers and the comments, skipping artwork and audio.
pub(super) async fn flac(file: &impl Source, info: &mut Value) -> Option<()> {
    let mut at = 4;
    for _ in 0..128 {
        let header = be(&file.read(at, 4).await?)?;
        let n = header & 0xffffff;
        at += 4;
        if header >> 24 & 127 == 4 {
            if n as usize > LIMIT {
                return None;
            }
            return comments(&file.read(at, n as usize).await?, info);
        }
        if header >> 31 != 0 {
            break;
        }
        at += u64::from(n);
    }
    None
}

pub(super) async fn ogg(file: &impl Source, info: &mut Value) -> Option<()> {
    let (mut at, mut first, mut serial) = (0, true, None);
    let mut packet = Vec::new();
    for _ in 0..128 {
        let header = file.read(at, 27).await?;
        if !header.starts_with(b"OggS") {
            return None;
        }
        let stream = be(header.get(14..)?)?;
        if serial.replace(stream).is_some_and(|s| s != stream) {
            return None;
        }
        at += 27;
        let count = *header.get(26)? as usize;
        let table = file.read(at, count).await?;
        if table.len() != count {
            return None;
        }
        at += count as u64;
        let mut skip = 0;
        let mut want = 0;
        let mut done = false;
        for size in table {
            if first {
                skip += size as u64;
                first = size == 255;
            } else {
                want += size as usize;
                if size < 255 {
                    done = true;
                    break;
                }
            }
        }
        at += skip;
        if packet.len() + want > LIMIT {
            return None;
        }
        if want > 0 {
            packet.extend_from_slice(&file.read(at, want).await?);
        }
        if done {
            let data = packet
                .strip_prefix(b"OpusTags")
                .or_else(|| packet.strip_prefix(b"\x03vorbis"))?;
            return comments(data, info);
        }
        at += want as u64;
    }
    None
}
