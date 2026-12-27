//! Personal Moonlight Web 3.1.1 client. The gateway owns Sunshine pairing.
//! Session credentials, video and input are independent of library accounts.
use crate::mpv::{Decoder, Frame};
use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use std::{sync::mpsc, time::Duration};
use tokio::sync::{mpsc as queue, oneshot, watch};
use tokio::time::Instant;
use tokio_tungstenite::tungstenite::{
    Message, client::IntoClientRequest, protocol::WebSocketConfig,
};
use url::Url;
use zeroize::Zeroizing;
mod mux;
type Result<T> = std::result::Result<T, &'static str>;
// Allow a brief codec/device warm-up. Never accumulate unbounded latency.
const MEDIA_QUEUE: usize = 64;
const VIDEO_TIMEOUT: Duration = Duration::from_secs(12);
// The decoder may take longer than an input gesture to drain a burst.
// A stale tap must never be replayed once the video recovers.
const INPUT_TIMEOUT: Duration = Duration::from_millis(100);
const WRITE_TIMEOUT: Duration = Duration::from_secs(2);
const NO_VIDEO: &str =
    "No desktop video. Check the host display and the Sunshine connection to the gateway.";
const INVALID: &str = "Paste the HTTPS Desktop stream link from your paired Moonlight Web gateway.";
const LOST: &str = "Remote disconnected. Check the gateway and your network.";
const SIGN_IN: &str = "Gateway sign-in failed. Check the username, password and HTTPS certificate.";

pub struct Session {
    host: String,
    decoder: Option<Decoder>,
    prepared: Option<mpsc::Receiver<Decoder>>,
    result: mpsc::Receiver<Result<()>>,
    // Dropping the sender cancels the entire I/O task, including a pending sign-in.
    stop: Option<oneshot::Sender<()>>,
    keys: queue::Sender<Action>,
    displayed: watch::Sender<Option<Instant>>,
}

struct Action {
    queued: Instant,
    packets: Vec<Vec<u8>>,
}

impl Action {
    fn new(packets: Vec<Vec<u8>>) -> Self {
        Self {
            queued: Instant::now(),
            packets,
        }
    }
}

struct Input {
    keys: queue::Receiver<Action>,
    displayed: watch::Receiver<Option<Instant>>,
}
// Check both when queueing and when writing. Video may freeze or recover
// while an action waits for the network.
fn interactive(displayed: Option<Instant>) -> bool {
    displayed.is_some_and(|t| t.elapsed() < Duration::from_secs(1))
}

fn video_deadline(displayed: Option<Instant>) -> Result<Instant> {
    displayed
        .map(|last| last + VIDEO_TIMEOUT)
        .filter(|deadline| *deadline > Instant::now())
        .ok_or(NO_VIDEO)
}

pub struct Target {
    origin: String,
    host: u32,
    app: u32,
}
impl Target {
    pub fn parse(text: &str) -> Result<Self> {
        if text.len() > 512 {
            return Err(INVALID);
        }
        let u = Url::parse(text).map_err(|_| INVALID)?;
        if u.as_str() != text
            || u.scheme() != "https"
            || !u.username().is_empty()
            || u.password().is_some()
            || u.port() == Some(0)
            || u.fragment().is_some()
            || u.path() != "/stream.html"
            || u.host_str().is_none_or(|h| h.ends_with('.'))
        {
            return Err(INVALID);
        }
        let query = u.query().ok_or(INVALID)?;
        let (host, app) = query
            .strip_prefix("hostId=")
            .and_then(|s| s.split_once("&appId="))
            .ok_or(INVALID)?;
        let id = |s: &str| {
            s.parse::<u32>()
                .ok()
                .filter(|i| i.to_string() == s)
                .ok_or(INVALID)
        };
        Ok(Self {
            origin: u.origin().ascii_serialization(),
            host: id(host)?,
            app: id(app)?,
        })
    }
    pub fn origin(&self) -> &str {
        &self.origin
    }
    fn request(&self) -> Message {
        Message::Text(
            json!({"Request":{"host_id":self.host,"app_id":self.app,
            "width":1280,"height":720,"fps":60,"bitrate":10000,"hdr":false,
            "local_audio_play_mode":false,"supported_codecs":1,"preferred_codecs":1}})
            .to_string()
            .into(),
        )
    }
}
impl Session {
    pub fn connect(link: &str, name: String, password: Zeroizing<String>) -> Result<Self> {
        let target = Target::parse(link)?;
        if name.trim().is_empty() || password.is_empty() {
            return Err("Enter your gateway username and password.");
        }
        let host = target.origin.clone();
        let (media, rx) = mpsc::sync_channel(MEDIA_QUEUE);
        let (stop, cancel) = oneshot::channel();
        let (keys, actions) = queue::channel(24);
        let (displayed, progress) = watch::channel(None);
        let input = Input {
            keys: actions,
            displayed: progress,
        };
        let (done, result) = mpsc::sync_channel(1);
        let (ready, prepared) = mpsc::sync_channel(1);
        std::thread::Builder::new()
            .name("bluefin-remote".into())
            .spawn(move || {
                // Loading a graphics driver or selecting a decoder can block.
                // Keep the UI responsive and allow cancellation before login.
                let Ok(decoder) = Decoder::screen(rx) else {
                    let _ = done.send(Err(
                        "Desktop decoder unavailable. Check the installed libmpv.",
                    ));
                    return;
                };
                if ready.send(decoder).is_err() {
                    return;
                }
                let Some(runtime) = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                    .ok()
                else {
                    return;
                };
                runtime.block_on(async {
                    // The UI can cancel while the socket is opening or receiving.
                    // Keep revocation outside that future and off the UI thread.
                    let mut logout = None;
                    tokio::select! {
                        biased;
                        _ = cancel => {},
                        result = stream(target, name, password, media, input, &mut logout) => {
                            let _ = done.send(result);
                        }
                    }
                    if let Some(request) = logout {
                        let _ = request.timeout(Duration::from_secs(2)).send().await;
                    }
                });
            })
            .map_err(|_| "Could not open Remote.")?;
        Ok(Self {
            host,
            decoder: None,
            prepared: Some(prepared),
            result,
            stop: Some(stop),
            keys,
            displayed,
        })
    }
    pub fn host(&self) -> &str {
        &self.host
    }

    pub fn poll(&mut self, focused: bool) -> Result<Option<Frame>> {
        if self.stop.is_none() {
            return Err(LOST);
        }
        let next = if focused {
            self.next_frame()
        } else {
            Err("Disconnected when the Bluefin window lost focus.")
        };
        match &next {
            Ok(Some(_)) => {
                self.displayed.send_replace(Some(Instant::now()));
            }
            Ok(None) => {}
            Err(_) => {
                self.displayed.send_replace(None);
                self.stop.take();
                self.prepared.take();
                self.decoder.take();
            }
        }
        next
    }
    fn next_frame(&mut self) -> Result<Option<Frame>> {
        match self.result.try_recv() {
            Ok(Err(m)) => return Err(m),
            Ok(Ok(())) | Err(mpsc::TryRecvError::Disconnected) => return Err(LOST),
            _ => {}
        }
        if self.decoder.is_none() {
            self.decoder = self.prepared.as_ref().and_then(|rx| rx.try_recv().ok());
        }
        let Some(decoder) = &self.decoder else {
            return Ok(None);
        };
        let state = decoder.snapshot();
        if state.failed || state.eof || state.stopped {
            return Err("The desktop video could not be decoded.");
        }
        Ok(decoder.frame())
    }
    pub fn key(&self, vk: u8, modifiers: u8) {
        if interactive(*self.displayed.borrow()) {
            let _ = self.keys.try_send(Action::new(tap(vk, modifiers)));
        }
    }
    pub fn click(&self, x: u16, y: u16) {
        if x < 1280 && y < 720 && interactive(*self.displayed.borrow()) {
            let _ = self.keys.try_send(Action::new(click(x, y)));
        }
    }
}

async fn stream(
    target: Target,
    name: String,
    password: Zeroizing<String>,
    media: mpsc::SyncSender<Vec<u8>>,
    input: Input,
    logout: &mut Option<reqwest::RequestBuilder>,
) -> Result<()> {
    crate::prefer_hybrid_https();
    let client = reqwest::Client::builder()
        .https_only(true)
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(10))
        .build()
        .map_err(|_| SIGN_IN)?;
    let body = serde_json::to_vec(&json!({"name":name,"password":password.as_str()}))
        .map_err(|_| SIGN_IN)?;
    drop(password);
    let reply = client
        .post(format!("{}/api/login", target.origin))
        .header("Content-Type", "application/json")
        .body(body)
        .send()
        .await
        .map_err(|_| SIGN_IN)?;
    if reply.status() != reqwest::StatusCode::OK {
        return Err(SIGN_IN);
    }
    let token = reply
        .headers()
        .get_all("set-cookie")
        .iter()
        .filter_map(|h| h.to_str().ok())
        .filter_map(|s| s.split(';').next()?.strip_prefix("mlSession="))
        .find(|v| v.len() == 64 && v.bytes().all(|c| c.is_ascii_hexdigit()))
        .ok_or(SIGN_IN)?;
    let mut cookie = reqwest::header::HeaderValue::from_str(&format!("mlSession={token}"))
        .map_err(|_| SIGN_IN)?;
    cookie.set_sensitive(true);
    *logout = Some(
        client
            .post(format!("{}/api/logout", target.origin))
            .header(reqwest::header::COOKIE, cookie.clone()),
    );
    let mut request = format!("wss://{}/api/host/stream/web_socket", &target.origin[8..])
        .into_client_request()
        .map_err(|_| INVALID)?;
    request.headers_mut().insert("Cookie", cookie);
    drop(reply);
    let config = WebSocketConfig::default()
        .max_frame_size(Some(4194310))
        .max_message_size(Some(4194310));
    let (ws, _) = tokio::time::timeout(
        Duration::from_secs(10),
        tokio_tungstenite::connect_async_with_config(request, Some(config), true),
    )
    .await
    .map_err(|_| LOST)?
    .map_err(|_| "WebSocket streaming unavailable. Check the gateway role and TLS.")?;
    receive(ws, target, media, input).await
}

async fn receive<S: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin>(
    mut ws: tokio_tungstenite::WebSocketStream<S>,
    target: Target,
    media: mpsc::SyncSender<Vec<u8>>,
    mut input: Input,
) -> Result<()> {
    tokio::time::timeout(WRITE_TIMEOUT, ws.send(target.request()))
        .await
        .map_err(|_| LOST)?
        .map_err(|_| LOST)?;
    let mut mux = mux::Mux::default();
    let mut deadline = Instant::now() + Duration::from_secs(25);
    let mut started = None;
    loop {
        let packet = tokio::select! {
            _ = tokio::time::sleep_until(deadline) => {
                if mux.samples == 0 {
                    return Err("Timed out waiting for the desktop.");
                }
                // Only a decoded frame consumed by the viewer extends the
                // deadline. Check the latest timestamp once per interval.
                deadline = video_deadline(*input.displayed.borrow())?;
                continue;
            }
            keys = input.keys.recv() => {
                let Some(keys) = keys else { return Ok(()) };
                if started.is_some()
                    && keys.queued.elapsed() < INPUT_TIMEOUT
                    && interactive(*input.displayed.borrow())
                {
                    tokio::time::timeout(WRITE_TIMEOUT, async {
                        for key in keys.packets {
                            ws.feed(Message::Binary(key.into())).await?;
                        }
                        ws.flush().await
                    }).await.map_err(|_| LOST)?.map_err(|_| LOST)?;
                }
                continue;
            }
            packet = ws.next() => packet.ok_or(LOST)?.map_err(|_| LOST)?,
        };
        match packet {
            Message::Text(text) => {
                if text.len() > 8192 {
                    return Err(LOST);
                }
                let v: Value = serde_json::from_str(&text).map_err(|_| LOST)?;
                if v.get("HostError").is_some() {
                    return Err("Sunshine could not open the desktop. Check pairing and access.");
                }
                if let Some(info) = v.get("Response") {
                    if mux.samples != 0
                        || info["video_codec"] != 1
                        || info["audio_sample_rate"] != 48000
                        || info["audio_channel_count"] != 2
                    {
                        return Err("This desktop needs H.264 video and stereo Opus audio.");
                    }
                    mux.samples = info["audio_samples_per_frame"]
                        .as_u64()
                        .filter(|v| matches!(v, 120 | 240 | 480 | 960 | 1920 | 2880))
                        .ok_or(LOST)?;
                    deadline = Instant::now() + VIDEO_TIMEOUT;
                }
            }
            Message::Binary(data) => {
                if mux.samples == 0 {
                    return Err(LOST);
                }
                if let Some(packet) = mux.packet(&data)? {
                    let first = started.get_or_insert_with(|| {
                        let now = Instant::now();
                        deadline = now + VIDEO_TIMEOUT;
                        now
                    });
                    enqueue(&media, packet, first.elapsed() < Duration::from_secs(2)).await?;
                }
            }
            Message::Close(_) => return Ok(()),
            _ => {}
        }
    }
}

// Backpressure reaches Moonlight Web's delay controller through the socket.
// Allow the first keyframe to initialize the driver, but bound stalls during
// playback. The outer select still cancels immediately on disconnect.
async fn enqueue(
    media: &mpsc::SyncSender<Vec<u8>>,
    mut packet: Vec<u8>,
    warming: bool,
) -> Result<()> {
    let start = Instant::now();
    // A hardware decoder can take over a second to initialize and
    // transient scheduling stalls can exceed 100 ms. Keep the same
    // bounded queue and stop promptly if the decoder cannot catch up.
    let limit = Duration::from_millis(if warming { 2500 } else { 300 });
    loop {
        match media.try_send(packet) {
            Ok(()) => return Ok(()),
            Err(mpsc::TrySendError::Disconnected(_)) => return Err(LOST),
            Err(mpsc::TrySendError::Full(p)) => packet = p,
        }
        if start.elapsed() >= limit {
            return Err("Decoder stalled. Reconnect to resume live video.");
        }
        tokio::time::sleep(Duration::from_millis(2)).await;
    }
}

// The stream control channel accepts only discrete actions from the focused
// viewer. Send down/up together so no modifier or pointer stays held on exit.
fn control(kind: u8, bytes: &[u8]) -> Vec<u8> {
    let len = (bytes.len() + 4) as u8;
    let mut msg = vec![0, 6, 2, len + 4, 0, 0, 0, 0, len, kind, 0, 0, 0];
    msg.extend_from_slice(bytes);
    msg
}
fn tap(vk: u8, mods: u8) -> Vec<Vec<u8>> {
    let key = [0, vk, 0, mods, 0, 0];
    vec![control(3, &key), control(4, &key)]
}
fn click(x: u16, y: u16) -> Vec<Vec<u8>> {
    let mut pos = [0; 10];
    pos[..2].copy_from_slice(&x.to_be_bytes());
    pos[2..4].copy_from_slice(&y.to_be_bytes());
    pos[6..8].copy_from_slice(&1280u16.to_be_bytes());
    pos[8..].copy_from_slice(&720u16.to_be_bytes());
    vec![control(5, &pos), control(8, &[1]), control(9, &[1])]
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn strict_gateway_and_input_encoding() {
        let link = "https://desk.example.org:8443/stream.html?hostId=0&appId=4294967295";
        let t = Target::parse(link).unwrap();
        assert_eq!(
            (t.origin.as_str(), t.host, t.app),
            ("https://desk.example.org:8443", 0, u32::MAX)
        );
        for invalid in [
            link.replace("https:", "http:"),
            link.replace("desk.", "other@desk."),
            link.replace("hostId=0", "hostId=+1"),
            link.replace("stream.", "login."),
            format!("{link}&session=x"),
            format!("{link}#id"),
            format!("{link}0"),
        ] {
            assert!(Target::parse(&invalid).is_err())
        }
        assert_eq!(
            tap(37, 0)[0],
            [0, 6, 2, 14, 0, 0, 0, 0, 10, 3, 0, 0, 0, 0, 37, 0, 0, 0, 0]
        );
    }
    #[test]
    fn focus_loss_cancels_even_if_the_caller_keeps_the_session() {
        let (_ready, prepared) = mpsc::sync_channel(1);
        let (_done, result) = mpsc::sync_channel(1);
        let (stop, mut cancel) = oneshot::channel();
        let (keys, mut input) = queue::channel(4);
        let (displayed, progress) = watch::channel(None);
        let mut session = Session {
            host: String::new(),
            decoder: None,
            prepared: Some(prepared),
            result,
            stop: Some(stop),
            keys,
            displayed,
        };
        assert_eq!(video_deadline(*progress.borrow()), Err(NO_VIDEO));
        session.key(13, 0);
        session
            .displayed
            .send_replace(Some(Instant::now() - VIDEO_TIMEOUT));
        assert_eq!(video_deadline(*progress.borrow()), Err(NO_VIDEO));
        session.click(10, 10);
        assert!(input.try_recv().is_err());

        let now = Instant::now();
        session.displayed.send_replace(Some(now));
        assert_eq!(video_deadline(*progress.borrow()), Ok(now + VIDEO_TIMEOUT));
        session.key(13, 0);
        assert_eq!(input.try_recv().unwrap().packets, tap(13, 0));
        assert!(session.poll(false).is_err());
        assert_eq!(cancel.try_recv(), Err(oneshot::error::TryRecvError::Closed));
        assert!(progress.borrow().is_none());
        assert!(session.poll(true).is_err());
        session.click(10, 10);
        assert!(input.try_recv().is_err());
    }

    #[tokio::test(flavor = "current_thread")]
    async fn websocket_negotiates_media_and_delivers_ordered_input() {
        use tokio_tungstenite::{WebSocketStream, tungstenite::protocol::Role};
        let (a, b) = tokio::io::duplex(8192);
        let client = WebSocketStream::from_raw_socket(a, Role::Client, None).await;
        let mut gateway = WebSocketStream::from_raw_socket(b, Role::Server, None).await;
        let target =
            Target::parse("https://desk.example.org/stream.html?hostId=3&appId=42").unwrap();
        let (media, packets) = mpsc::sync_channel(2);
        let (keys, actions) = queue::channel(2);
        let (displayed, progress) = watch::channel(None);
        let input = Input {
            keys: actions,
            displayed: progress,
        };
        let task = tokio::spawn(receive(client, target, media, input));
        let request = gateway.next().await.unwrap().unwrap().into_text().unwrap();
        let request: Value = serde_json::from_str(&request).unwrap();
        assert_eq!(request["Request"]["host_id"], 3);
        assert_eq!(request["Request"]["app_id"], 42);
        let setup = json!({"Response":{"video_codec":1,"audio_channel_count":2,
            "audio_sample_rate":48000,"audio_samples_per_frame":240}});
        gateway
            .send(Message::Text(setup.to_string().into()))
            .await
            .unwrap();
        // A valid handshake with Opus but no picture must not forward
        // keystrokes. A ping fences the media already sent by the gateway.
        gateway
            .send(Message::Binary(vec![2, 0xf8, 0xff, 0xfe].into()))
            .await
            .unwrap();
        gateway
            .send(Message::Ping(Default::default()))
            .await
            .unwrap();
        assert!(matches!(
            gateway.next().await.unwrap().unwrap(),
            Message::Pong(_)
        ));
        keys.send(Action::new(tap(13, 0))).await.unwrap();
        // Wait for the receiver to consume the tap before sending video.
        drop(keys.reserve_many(2).await.unwrap());
        gateway
            .send(Message::Ping(Default::default()))
            .await
            .unwrap();
        assert!(matches!(
            gateway.next().await.unwrap().unwrap(),
            Message::Pong(_)
        ));
        assert!(packets.try_recv().is_err());
        let idr = vec![
            1, 1, 0, 0, 0, 0, 0, 0, 1, 0x67, 100, 1, 2, 0, 0, 1, 0x68, 1, 0, 0, 1, 0x65, 1,
        ];
        gateway.send(Message::Binary(idr.into())).await.unwrap();
        gateway
            .send(Message::Binary(vec![2, 0xf8, 0xff, 0xfe].into()))
            .await
            .unwrap();
        gateway
            .send(Message::Ping(Default::default()))
            .await
            .unwrap();
        assert!(matches!(
            gateway.next().await.unwrap().unwrap(),
            Message::Pong(_)
        ));
        assert!(
            packets
                .try_recv()
                .unwrap()
                .starts_with(&[0x1a, 0x45, 0xdf, 0xa3])
        );
        assert!(packets.try_recv().unwrap().ends_with(&[0xf8, 0xff, 0xfe]));
        // A queued IDR alone is insufficient. Reject input until a frame
        // reaches the viewer, and again while it is stale.
        for last in [None, Some(Instant::now() - Duration::from_secs(2))] {
            displayed.send_replace(last);
            keys.send(Action::new(tap(13, 0))).await.unwrap();
            drop(keys.reserve_many(2).await.unwrap());
            gateway
                .send(Message::Ping(Default::default()))
                .await
                .unwrap();
            assert!(matches!(
                gateway.next().await.unwrap().unwrap(),
                Message::Pong(_)
            ));
        }
        displayed.send_replace(Some(Instant::now()));
        // Even with fresh video, a tap held behind a decoder stall is stale.
        keys.send(Action {
            queued: Instant::now() - INPUT_TIMEOUT,
            packets: tap(13, 0),
        })
        .await
        .unwrap();
        keys.send(Action::new(click(150, 260))).await.unwrap();
        for expected in click(150, 260) {
            assert_eq!(
                gateway.next().await.unwrap().unwrap().into_data().as_ref(),
                expected
            );
        }
        // A second handshake must not silently change the decoder format.
        gateway
            .send(Message::Text(setup.to_string().into()))
            .await
            .unwrap();
        assert!(task.await.unwrap().is_err());
    }

    #[tokio::test(flavor = "current_thread")]
    async fn full_media_queue_is_bounded_and_responds_to_cancellation() {
        let (tx, rx) = mpsc::sync_channel(1);
        enqueue(&tx, vec![1], false).await.unwrap();
        assert!(enqueue(&tx, vec![2], false).await.is_err());
        assert_eq!(rx.recv().unwrap(), [1]);
        drop(rx);
        assert_eq!(enqueue(&tx, vec![3], true).await, Err(LOST));
    }

    #[test]
    fn video_requires_codec_headers_and_bounded_packets() {
        let mut mux = mux::Mux::default();
        assert!(mux.packet(&[1, 1, 0, 0, 0, 0, 0, 0, 1, 0x65, 1]).is_err());
        assert!(
            mux.packet(&[1, 0, 0, 0, 0, 0, 0, 0, 1, 0x61, 1])
                .unwrap()
                .is_none()
        );
        assert!(mux.packet(&[2, 1, 2, 3]).unwrap().is_none());
        assert!(mux.packet(&[4, 0]).is_err());
        assert!(mux.packet(&[1, 1, 0]).is_err());
        assert!(mux.packet(&[0]).unwrap().is_none());
    }
    #[tokio::test(flavor = "current_thread")]
    #[ignore = "requires libmpv and FFmpeg with libx264"]
    async fn live_decoder() {
        let out = std::process::Command::new("ffmpeg")
            .args([
                "-hide_banner",
                "-loglevel",
                "error",
                "-f",
                "lavfi",
                "-i",
                "testsrc2=size=1280x720:rate=60",
                "-frames:v",
                "1",
                "-c:v",
                "libx264",
                "-tune",
                "zerolatency",
                "-f",
                "h264",
                "pipe:1",
            ])
            .output()
            .unwrap();
        assert!(out.status.success());
        let (tx, rx) = mpsc::sync_channel(MEDIA_QUEUE);
        let decoder = Decoder::screen(rx).unwrap();
        let mut mux = mux::Mux::default();
        mux.samples = 960;
        let mut frame = vec![1, 1, 0, 0, 0, 0];
        frame.extend_from_slice(&out.stdout);
        let mut shown = 0;
        let start = std::time::Instant::now();
        for i in 0u32..120 {
            frame[2..6].copy_from_slice(&(i * 16667).to_be_bytes());
            enqueue(&tx, mux.packet(&frame).unwrap().unwrap(), true)
                .await
                .unwrap();
            if i % 6 != 5 {
                enqueue(
                    &tx,
                    mux.packet(&[2, 0xf8, 0xff, 0xfe]).unwrap().unwrap(),
                    true,
                )
                .await
                .unwrap();
            }
            std::thread::sleep(Duration::from_millis(16));
            let snapshot = decoder.snapshot();
            assert!(!snapshot.failed, "{:?}", snapshot.error);
            if let Some(image) = decoder.frame() {
                assert_eq!(image.size, [1280, 720]);
                assert_eq!(image.rgba.len(), 1280 * 720 * 4);
                if shown == 0 {
                    eprintln!("First decoded frame after {:?}", start.elapsed());
                }
                shown += 1;
            }
        }
        // Retire the decoder even when the throughput assertion fails. A
        // panic before teardown can race libmpv when the test process exits.
        let video_decoded = decoder.snapshot().video_decoded;
        drop(tx);
        decoder.stop();
        // Join the media teardown before the test executable unloads libmpv.
        let limit = std::time::Instant::now() + Duration::from_secs(4);
        while !decoder.snapshot().stopped {
            assert!(
                std::time::Instant::now() < limit,
                "decoder failed to retire"
            );
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(shown > 30, "{shown} frames");
        assert!(video_decoded);
        eprintln!("{shown} live frames presented to the GPUI consumer");
    }
}
