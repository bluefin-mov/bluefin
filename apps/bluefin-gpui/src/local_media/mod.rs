//! Metadata from an explicitly chosen file. The player retains its Blob.
//! Only bounded slices cross into Wasm. Never use a file name as metadata.
use serde_json::{Value, json};
mod mp4;
mod tags;

const LIMIT: usize = 1024 * 1024;
const TEXT: usize = 64 * 1024;
trait Source {
    fn len(&self) -> u64;
    async fn read(&self, at: u64, count: usize) -> Option<Vec<u8>>;
}

fn be(bytes: &[u8]) -> Option<u32> {
    Some(u32::from_be_bytes(bytes.first_chunk::<4>().copied()?))
}

fn sync_safe(bytes: &[u8]) -> Option<usize> {
    bytes
        .get(..4)?
        .iter()
        .try_fold(0usize, |n, &b| (b < 128).then_some((n << 7) | b as usize))
}

fn codec(b: &[u8]) -> Option<&'static str> {
    if b.starts_with(b"fLaC") {
        return Some("flac");
    }
    if b.starts_with(b"RIFF") && b.get(8..16) == Some(b"WAVEfmt ") && b.get(20..22) == Some(&[1, 0])
    {
        return Some("pcm");
    }
    if let [255, layer, freq, _, ..] = *b {
        if layer & 0xe6 == 0xe2 && layer & 24 != 8 && freq & 12 != 12 && freq < 240 {
            return Some("mp3");
        }
        if layer & 0xf6 == 0xf0 && b.len() >= 7 && (freq >> 2) & 15 < 13 {
            return Some("aac");
        }
    }
    if b.starts_with(b"OggS") {
        let packet = b.get(27 + *b.get(26)? as usize..)?;
        if packet.starts_with(b"OpusHead") {
            return Some("opus");
        }
        if packet.starts_with(b"\x01vorbis") {
            return Some("vorbis");
        }
    }
    None
}

async fn quality(file: &impl Source) -> Option<Value> {
    let mut head = file.read(0, 512).await?;
    if head.get(4..8) == Some(b"ftyp") {
        let mut info = json!({});
        mp4::scan(file, &mut info, false).await?;
        return Some(info);
    }
    if head.starts_with(b"ID3") {
        let pos = 10 + sync_safe(head.get(6..)?)?;
        head = if pos + 22 <= head.len() {
            head.split_off(pos)
        } else {
            file.read(pos as u64, 512).await?
        };
    }
    Some(json!({"audioCodec":codec(&head)?}))
}

async fn embedded(file: &impl Source, info: &mut Value) -> Option<()> {
    let header = file.read(0, 16).await?;
    if header.get(4..8) == Some(b"ftyp") {
        return mp4::scan(file, info, true).await;
    }
    if header.starts_with(b"ID3") {
        let len = sync_safe(header.get(6..)?)?.min(LIMIT - 10);
        tags::id3(&header, &file.read(10, len).await?, info)
    } else if header.starts_with(b"fLaC") {
        tags::flac(file, info).await
    } else if header.starts_with(b"OggS") {
        tags::ogg(file, info).await
    } else {
        None
    }
}

async fn lyrics<F: Source>(file: Option<&F>, sidecar: Option<&F>) -> Value {
    let mut info = json!({"lyrics":[]});
    if let Some(text) = sidecar
        && text.len() <= (2 * TEXT) as u64
        && let Some(bytes) = text.read(0, 2 * TEXT).await
        && let Some(value) = tags::decode(&bytes, 3)
    {
        tags::record(&mut info, "LYRICS", value);
    }
    if let Some(file) = file {
        let _ = embedded(file, &mut info).await;
    }
    info
}

#[cfg(target_family = "wasm")]
mod web {
    use super::*;
    use wasm_bindgen::prelude::*;
    use web_sys::Blob;
    impl Source for Blob {
        fn len(&self) -> u64 {
            self.size() as u64
        }
        async fn read(&self, at: u64, count: usize) -> Option<Vec<u8>> {
            if count > LIMIT || at > self.len() || self.len() > 9_007_199_254_740_991 {
                return None;
            }
            let end = (at + count as u64).min(self.len());
            let slice = self.slice_with_f64_and_f64(at as f64, end as f64).ok()?;
            let buffer = wasm_bindgen_futures::JsFuture::from(slice.array_buffer())
                .await
                .ok()?;
            let bytes = js_sys::Uint8Array::new(&buffer);
            if bytes.length() as u64 != end - at {
                return None;
            }
            Some(bytes.to_vec())
        }
    }

    #[wasm_bindgen(js_name = localQuality)]
    pub async fn local_quality(file: Blob) -> JsValue {
        let info = quality(&file).await.unwrap_or_else(|| json!({}));
        let out = js_sys::Object::new();
        for key in ["audioCodec", "videoCodec"] {
            if let Some(id) = info[key].as_str() {
                let _ = js_sys::Reflect::set(&out, &key.into(), &id.into());
            }
        }
        out.into()
    }

    #[wasm_bindgen(module = "/site/files.js")]
    extern "C" {
        #[wasm_bindgen(js_name = lyricFiles, catch)]
        fn lyric_files(id: &str) -> Result<js_sys::Array, JsValue>;
    }
    pub(crate) async fn credits(id: &str) -> Result<(Value, Option<Vec<u8>>), String> {
        let pair = lyric_files(id).map_err(|_| "File unavailable")?;
        let file = pair
            .get(0)
            .dyn_into::<Blob>()
            .map_err(|_| "File unavailable")?;
        let mut data = json!({});
        let _ = embedded(&file, &mut data).await;
        let art = if let (Some(at), Some(bytes)) =
            (data["imageOffset"].as_u64(), data["imageBytes"].as_u64())
        {
            file.read(at, bytes as usize).await
        } else {
            None
        };
        Ok((data, art))
    }
    pub(crate) async fn selected(id: &str) -> Result<Value, String> {
        let pair = lyric_files(id).map_err(|_| "This file’s lyrics could not be read.")?;
        let file = pair.get(0).dyn_into::<Blob>().ok();
        let sidecar = pair.get(1).dyn_into::<Blob>().ok();
        Ok(lyrics(file.as_ref(), sidecar.as_ref()).await)
    }
}
#[cfg(target_family = "wasm")]
pub(crate) use web::{credits, selected};
#[cfg(test)]
mod tests;
