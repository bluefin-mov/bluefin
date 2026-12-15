//! Single-decoder TVs play one authorized MP3 mix through their existing lease.
//! No stem URL, account token, original path or output file reaches the player.
use super::{Backend, Failure, failure};
use crate::{
    AppState,
    handlers::{bluefin_karaoke::admitted, streaming::scoped_range},
    karaoke::Session,
};
use axum::{
    body::{Body, Bytes},
    extract::FromRequestParts,
    http::{Method, Request, StatusCode, header},
    response::Response,
};
use bluefin_karaoke::pcm;
use std::{process::Stdio, time::Duration};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    process::Command,
    sync::{Semaphore, SemaphorePermit},
};
use uuid::Uuid;

// A permit remains live until the lease retires. Concurrent stem reads also
// obey the independent karaoke admission limit.
static MIXES: Semaphore = Semaphore::const_new(4);
const MAX_MP3: u64 = 16 * 1024 * 1024;
const BUSY: Failure = StatusCode::SERVICE_UNAVAILABLE;
const INVALID: Failure = StatusCode::UNPROCESSABLE_ENTITY;

pub(super) struct Mix {
    session: Session,
    bytes: Bytes,
    _slot: SemaphorePermit<'static>,
}

impl Mix {
    pub(super) async fn admit(
        backend: &Backend,
        transport: &Request<()>,
        viewer: Uuid,
        item: Uuid,
        source: &str,
        level: u8,
        start_ticks: u64,
    ) -> Result<Self, Failure> {
        let state = &backend.state;
        let slot = MIXES.try_acquire().map_err(|_| BUSY)?;
        let encoder = backend
            .pins
            .audio_encoder()
            .filter(|s| !s.is_empty())
            .ok_or(BUSY)?;
        if !state.encoder_support.supports_encoder("libmp3lame") {
            return Err(BUSY);
        }
        let (mut parts, ()) = transport.clone().into_parts();
        let session = Session::from_request_parts(&mut parts, state)
            .await
            .map_err(failure)?;
        if session.user != viewer {
            return Err(StatusCode::FORBIDDEN);
        }
        let stems = admitted(
            state.clone(),
            session.clone(),
            item,
            Some(source.to_owned()),
        )
        .await
        .map_err(failure)?;
        if stems.package.media_source_id.as_deref() != Some(source) || stems.package.item_id != item
        {
            return Err(INVALID);
        }
        let (input, slot) = tokio::task::spawn_blocking(move || {
            mix_pcm(stems.accompaniment, stems.lead_vocal, level, start_ticks).map(|v| (v, slot))
        })
        .await
        .map_err(|_| BUSY)??;
        let bytes = tokio::time::timeout(Duration::from_secs(10), encode(&encoder, input))
            .await
            .map_err(|_| BUSY)??;
        session.authorize(state).await.map_err(failure)?;
        Ok(Self {
            session,
            bytes,
            _slot: slot,
        })
    }

    pub(super) async fn authorize(&self, state: &AppState) -> Result<(), Failure> {
        self.session
            .authorize(state)
            .await
            .map(|_| ())
            .map_err(failure)
    }

    pub(super) fn serve(&self, request: &Request<()>, method: Method) -> Result<Response, Failure> {
        serve(&self.bytes, request, method)
    }
}

struct Input {
    data: Vec<u8>,
    rate: u32,
    channels: u16,
    offset: usize,
}

fn mix_pcm(mut backing: Vec<u8>, lead: Vec<u8>, level: u8, ticks: u64) -> Result<Input, Failure> {
    let format @ (rate, channels, frames) = pcm(&backing).map_err(|_| INVALID)?;
    if level > 100 || format != pcm(&lead).map_err(|_| INVALID)? {
        return Err(INVALID);
    }
    let frame = ticks.checked_mul(u64::from(rate)).ok_or(INVALID)? / 10_000_000;
    if frame >= frames || frames - frame > u64::from(rate) * 900 {
        return Err(INVALID);
    }
    let offset = 44 + usize::try_from(frame).map_err(|_| INVALID)? * usize::from(channels) * 2;
    if level != 0 {
        for (a, b) in backing[offset..]
            .chunks_exact_mut(2)
            .zip(lead[offset..].chunks_exact(2))
        {
            let original = i32::from(i16::from_le_bytes([a[0], a[1]]));
            let voice = i32::from(i16::from_le_bytes([b[0], b[1]]));
            let sample = (original + voice * i32::from(level) / 100)
                .clamp(i32::from(i16::MIN), i32::from(i16::MAX));
            a.copy_from_slice(&i16::try_from(sample).map_err(|_| INVALID)?.to_le_bytes());
        }
    }
    Ok(Input {
        data: backing,
        rate,
        channels,
        offset,
    })
}

async fn encode(encoder: &str, input: Input) -> Result<Bytes, Failure> {
    let mut child = Command::new(encoder)
        .args([
            "-nostdin",
            "-loglevel",
            "error",
            "-f",
            "s16le",
            "-ar",
            &input.rate.to_string(),
            "-ac",
            &input.channels.to_string(),
            "-i",
            "pipe:0",
            "-map_metadata",
            "-1",
            "-ar",
            "44100",
            "-c:a",
            "libmp3lame",
            "-b:a",
            "128k",
            "-f",
            "mp3",
            "pipe:1",
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .spawn()
        .map_err(|_| BUSY)?;
    let mut stdin = child.stdin.take().ok_or(BUSY)?;
    let mut stdout = child.stdout.take().ok_or(BUSY)?.take(MAX_MP3 + 1);
    let mut bytes = Vec::new();
    let send = async move {
        stdin
            .write_all(&input.data[input.offset..])
            .await
            .map_err(|_| BUSY)?;
        drop(stdin);
        Ok(())
    };
    let receive = async {
        stdout.read_to_end(&mut bytes).await.map_err(|_| BUSY)?;
        if bytes.is_empty() || bytes.len() as u64 > MAX_MP3 {
            return Err(BUSY);
        }
        Ok(())
    };
    tokio::try_join!(send, receive)?;
    if !child.wait().await.map_err(|_| BUSY)?.success() {
        return Err(BUSY);
    }
    Ok(Bytes::from(bytes))
}

fn serve(bytes: &Bytes, request: &Request<()>, method: Method) -> Result<Response, Failure> {
    let size = bytes.len() as u64;
    let mut reply = Response::builder()
        .header(header::CONTENT_TYPE, "audio/mpeg")
        .header(header::ACCEPT_RANGES, "bytes");
    let mut data = bytes.clone();
    if let Some(range) = request.headers().get(header::RANGE) {
        let Some((a, b)) = range.to_str().ok().and_then(|s| scoped_range(s, size)) else {
            return reply
                .status(StatusCode::RANGE_NOT_SATISFIABLE)
                .header(header::CONTENT_RANGE, format!("bytes */{size}"))
                .body(Body::empty())
                .map_err(|_| BUSY);
        };
        data = data.slice(
            usize::try_from(a).map_err(|_| INVALID)?..=usize::try_from(b).map_err(|_| INVALID)?,
        );
        reply = reply
            .status(StatusCode::PARTIAL_CONTENT)
            .header(header::CONTENT_RANGE, format!("bytes {a}-{b}/{size}"));
    }
    reply
        .header(header::CONTENT_LENGTH, data.len())
        .body(if method == Method::HEAD {
            Body::empty()
        } else {
            Body::from(data)
        })
        .map_err(|_| BUSY)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wave(sample: i16) -> Vec<u8> {
        let mut out = b"RIFF".to_vec();
        out.extend(16036u32.to_le_bytes());
        out.extend(b"WAVEfmt ");
        out.extend(16u32.to_le_bytes());
        out.extend([1, 0, 1, 0]);
        out.extend(8000u32.to_le_bytes());
        out.extend(16000u32.to_le_bytes());
        out.extend([2, 0, 16, 0]);
        out.extend(b"data");
        out.extend(16000u32.to_le_bytes());
        out.extend(sample.to_le_bytes().repeat(8000));
        out
    }

    #[test]
    fn vocal_gain_clips_and_starts_at_requested_frame() {
        for (a, b, level, expected) in [
            (200, 800, 0, 200i16),
            (200, 800, 25, 400),
            (32000, 3000, 100, i16::MAX),
            (-32000, -3000, 100, i16::MIN),
        ] {
            let mixed = mix_pcm(wave(a), wave(b), level, 5_000_000).unwrap();
            assert_eq!(mixed.offset, 8044);
            assert_eq!(
                &mixed.data[mixed.offset..],
                expected.to_le_bytes().repeat(4000)
            );
        }
        assert!(mix_pcm(wave(0), wave(1), 101, 0).is_err());
        assert!(mix_pcm(wave(0), wave(1), 20, 10_000_000).is_err());
        assert!(mix_pcm(wave(0), vec![], 20, 0).is_err());
    }

    #[tokio::test]
    async fn byte_ranges_and_head_share_the_same_mix() {
        let sound = Bytes::from_static(b"012345");
        let range = |s| {
            Request::builder()
                .header(header::RANGE, s)
                .body(())
                .unwrap()
        };
        let reply = serve(&sound, &range("bytes=2-4"), Method::GET).unwrap();
        assert_eq!(reply.status(), 206);
        assert_eq!(reply.headers()[header::CONTENT_RANGE], "bytes 2-4/6");
        assert_eq!(
            &axum::body::to_bytes(reply.into_body(), 6).await.unwrap()[..],
            b"234"
        );
        let reply = serve(&sound, &range("bytes=-2"), Method::HEAD).unwrap();
        assert_eq!(reply.headers()[header::CONTENT_LENGTH], "2");
        assert!(
            axum::body::to_bytes(reply.into_body(), 6)
                .await
                .unwrap()
                .is_empty()
        );
        assert_eq!(
            serve(&sound, &range("bytes=7-"), Method::GET)
                .unwrap()
                .status(),
            416
        );
    }

    #[tokio::test]
    #[ignore = "requires an ffmpeg binary with libmp3lame"]
    async fn real_encoder_produces_mp3() {
        let mp3 = encode("ffmpeg", mix_pcm(wave(10), wave(20), 50, 0).unwrap())
            .await
            .unwrap();
        assert!(mp3.len() > 15000 && mp3.len() < 18000);
        assert!(
            mp3.windows(2)
                .any(|frame| frame[0] == 0xff && frame[1] & 0xe0 == 0xe0)
        );
    }
}
