//! Host-authoritative game rooms. Neither direction accepts a title, path,
//! URL, application command or arbitrary key. No device-link scopes.
use super::boards::Quiz;
use bluefin_universal::connect::games as transport;
use futures_util::{
    FutureExt, StreamExt,
    future::{AbortHandle, Abortable},
    stream::FuturesUnordered,
};
use std::sync::{Arc, Mutex};

#[derive(Default)]
struct Seat {
    online: bool,
    vote: u8,
    score: u8,
    sequence: u8,
}
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub enum Service {
    #[default]
    Answers,
    Keypad,
    Display,
}
#[derive(Default)]
struct State {
    service: Service,
    paused: bool,
    dirty: bool,
    code: Option<String>,
    failure: Option<&'static str>,
    seats: [Seat; 4],
    round: u8,
    answer: u8,
    screen: Option<[u8; 256]>,
    keys: u16,
    changed: bool,
    failure_displayed: bool,
    wakes: [Arc<tokio::sync::Notify>; 4],
}
impl State {
    fn accept(&mut self, i: usize, frame: &[u8]) -> bool {
        let seat = &mut self.seats[i];
        match frame {
            [0] => true,
            [1, round, option @ 1..=4] if self.service == Service::Answers => {
                if !self.paused && self.round == *round && self.answer == 0 {
                    seat.vote = *option
                }
                true
            }
            [2, seq, key @ 0..=15] if self.service == Service::Keypad && i == 0 => {
                if !self.paused && *seq != seat.sequence {
                    self.keys |= 1 << key;
                    seat.sequence = *seq;
                }
                true
            }
            [4, high, low] if self.service == Service::Keypad && i == 0 => {
                if !self.paused {
                    self.keys |= u16::from_be_bytes([*high, *low]);
                }
                true
            }
            [3, pixels @ ..]
                if self.service == Service::Display && i == 0 && pixels.len() == 256 =>
            {
                let frame = pixels.try_into().unwrap();
                if !self.paused && self.screen != Some(frame) {
                    self.screen = Some(frame);
                    self.dirty = true
                }
                true
            }
            _ => false,
        }
    }
    fn status(&mut self, i: usize) -> (Vec<u8>, u64) {
        let seat = &self.seats[i];
        if self.service == Service::Display {
            let [a, b] = std::mem::take(&mut self.keys).to_be_bytes();
            (vec![3, a, b, self.paused as u8], 25)
        } else if let Some(pixels) = self.screen {
            let mut frame = vec![2];
            frame.extend_from_slice(&pixels);
            (frame, 25)
        } else {
            (
                vec![
                    1,
                    i as u8 + 1,
                    self.round,
                    seat.vote,
                    self.answer,
                    seat.score,
                ],
                125,
            )
        }
    }
}
type Shared = Arc<Mutex<State>>;
pub struct Room {
    inner: Shared,
    stop: AbortHandle,
    pub qr: Option<Arc<gpui::RenderImage>>,
}
impl Drop for Room {
    fn drop(&mut self) {
        self.stop.abort()
    }
}

async fn peer(link: transport::Channel, inner: Shared, i: usize) {
    let wake = inner.lock().unwrap().wakes[i].clone();
    link.run_game(
        || Some(inner.lock().unwrap().status(i).0),
        |packet| {
            let mut state = inner.lock().unwrap();
            let accepted = state.accept(i, packet);
            if accepted && packet != [0] {
                state.changed = true;
                state.wakes[i].notify_one();
            }
            accepted
        },
        wake,
    )
    .await;
    let mut state = inner.lock().unwrap();
    let seat = &mut state.seats[i];
    seat.online = false;
    seat.sequence = 0;
    seat.vote = 0;
    state.keys = 0;
    state.changed = true;
    if state.service == Service::Display {
        state.screen = None;
        state.dirty = true
    }
}

async fn host(inner: Shared) -> Result<(), &'static str> {
    let server = transport::open(None).await?;
    let limit = {
        let mut state = inner.lock().unwrap();
        state.code = server.invitation();
        if state.service == Service::Answers {
            4
        } else {
            1
        }
    };
    let mut clients = FuturesUnordered::new();
    // Preserve one in-flight admission when another guest disconnects.
    loop {
        if clients.len() >= limit {
            clients.next().await;
            continue;
        }
        let admission = server.channel().fuse();
        futures_util::pin_mut!(admission);
        let result = loop {
            if clients.is_empty() {
                break admission.await;
            }
            futures_util::select! {
                channel=admission=>break channel,
                _=clients.next().fuse()=>{}
            }
        };
        let Ok(link) = result else {
            // Bad or incomplete handshakes don't evict other players.
            if server.is_closed() {
                return Err("Connect room closed.");
            }
            continue;
        };
        let mut state = inner.lock().unwrap();
        if let Some(i) = state.seats[..limit].iter().position(|s| !s.online) {
            state.seats[i].online = true;
            state.changed = true;
            clients.push(peer(link, inner.clone(), i));
        }
    }
}
impl Room {
    pub fn start(service: Service) -> Self {
        let inner = Shared::default();
        {
            let mut state = inner.lock().unwrap();
            state.service = service;
            state.screen = (service == Service::Keypad).then_some([0; 256]);
        }
        let (stop, reg) = AbortHandle::new_pair();
        let launch = inner.clone();
        let task = async move {
            if let Ok(Err(error)) = Abortable::new(host(launch.clone()), reg).await {
                launch.lock().unwrap().failure = Some(error);
            }
        };
        #[cfg(target_family = "wasm")]
        wasm_bindgen_futures::spawn_local(task);
        #[cfg(not(target_family = "wasm"))]
        {
            let errors = inner.clone();
            if std::thread::Builder::new()
                .name("game-room".into())
                .spawn(move || {
                    match tokio::runtime::Builder::new_current_thread()
                        .enable_all()
                        .build()
                    {
                        Ok(runtime) => runtime.block_on(task),
                        Err(_) => errors.lock().unwrap().failure = Some("Couldn’t start Connect."),
                    }
                })
                .is_err()
            {
                inner.lock().unwrap().failure = Some("Couldn’t start Connect.")
            }
        }
        Self {
            inner,
            stop,
            qr: None,
        }
    }
    pub fn pending(&self) -> bool {
        let state = self.inner.lock().unwrap();
        state.changed
            || (state.dirty && !state.paused)
            || state.keys != 0
            || state.code.is_some()
            || (state.failure.is_some() && !state.failure_displayed)
    }
    pub fn poll(&mut self) {
        {
            let mut state = self.inner.lock().unwrap();
            state.changed = false;
            state.failure_displayed = state.failure.is_some();
        }
        let Some(code) = self.inner.lock().unwrap().code.take() else {
            return;
        };
        let base = "https://bluefin.mov".to_string();
        #[cfg(target_family = "wasm")]
        let base = web_sys::window()
            .and_then(|w| w.location().origin().ok())
            .filter(|s| {
                s.starts_with("https://")
                    || s.starts_with("http://localhost:")
                    || s.starts_with("http://127.0.0.1:")
            })
            .unwrap_or(base);
        let link = format!("{base}/play.html#{code}");
        if let Some(png) = transport::qr(&link) {
            self.qr = Some(crate::decode(&png));
        } else {
            self.inner.lock().unwrap().failure = Some("Couldn’t draw the invitation.");
        }
    }
    pub fn label(&self) -> String {
        let state = self.inner.lock().unwrap();
        if let Some(e) = state.failure {
            return e.into();
        }
        if self.qr.is_none() {
            return "Opening Connect…".into();
        }
        let count = state.seats.iter().filter(|s| s.online).count();
        if state.service == Service::Display {
            return if count == 0 {
                "Scan with a phone"
            } else if state.screen.is_none() {
                "Choose a game on your phone"
            } else {
                "Playing from phone"
            }
            .into();
        }
        if state.screen.is_some() {
            return if count == 1 {
                "Phone connected"
            } else {
                "Scan to control this game"
            }
            .into();
        }
        let voted = state.seats.iter().filter(|s| s.vote != 0).count();
        format!("{count} of 4 joined  ·  {voted} answered")
    }
    pub fn pause(&self, value: bool) {
        let mut state = self.inner.lock().unwrap();
        if state.paused != value {
            state.changed = true;
            for wake in &state.wakes {
                wake.notify_one();
            }
        }
        state.paused = value;
        if value {
            state.keys = 0
        }
    }
    pub fn screen(&self) -> Option<Option<[u8; 256]>> {
        let mut state = self.inner.lock().unwrap();
        std::mem::take(&mut state.dirty).then_some(state.screen)
    }
    pub fn press(&self, key: u8) {
        let mut state = self.inner.lock().unwrap();
        state.keys |= 1 << key;
        state.wakes[0].notify_one();
    }
    pub fn present(&self, q: &Quiz) {
        let mut state = self.inner.lock().unwrap();
        if q.round != state.round
            || state.answer != if q.revealed { q.correct as u8 + 1 } else { 0 }
            || state
                .seats
                .iter()
                .zip(&q.scores[1..])
                .any(|(seat, score)| seat.score != *score)
        {
            for wake in &state.wakes {
                wake.notify_one();
            }
        }
        if q.round != state.round {
            for seat in &mut state.seats {
                seat.vote = 0
            }
        }
        state.round = q.round;
        state.answer = if q.revealed { q.correct as u8 + 1 } else { 0 };
        for (seat, &score) in state.seats.iter_mut().zip(&q.scores[1..]) {
            seat.score = score
        }
    }
    pub fn reveal(&self, q: &mut Quiz) {
        let mut state = self.inner.lock().unwrap();
        q.reveal(std::array::from_fn(|i| state.seats[i].vote));
        state.answer = q.correct as u8 + 1;
        for wake in &state.wakes {
            wake.notify_one();
        }
    }
    pub fn take_keys(&self) -> u16 {
        std::mem::take(&mut self.inner.lock().unwrap().keys)
    }
    pub fn publish(&self, pixels: [u8; 256]) {
        let mut state = self.inner.lock().unwrap();
        if state.screen != Some(pixels) {
            state.screen = Some(pixels);
            state.wakes[0].notify_one();
        }
    }
}

#[cfg(all(target_family = "wasm", feature = "static-site"))]
thread_local! {
    static GUEST_WAKE: std::cell::RefCell<Option<Arc<tokio::sync::Notify>>> = const { std::cell::RefCell::new(None) };
}
#[cfg(all(target_family = "wasm", feature = "static-site"))]
#[wasm_bindgen::prelude::wasm_bindgen(js_name = wakeGameGuest)]
pub fn wake_game_guest() {
    GUEST_WAKE.with_borrow(|wake| {
        if let Some(wake) = wake {
            wake.notify_one();
        }
    });
}

#[cfg(all(target_family = "wasm", feature = "static-site"))]
#[wasm_bindgen::prelude::wasm_bindgen(js_name = playGuest)]
pub async fn play_guest(
    code: String,
    send: js_sys::Function,
    receive: js_sys::Function,
) -> Result<(), wasm_bindgen::JsValue> {
    use wasm_bindgen::JsValue;
    let meeting = transport::open(Some(&code))
        .await
        .map_err(JsValue::from_str)?;
    let channel = meeting
        .channel()
        .await
        .map_err(|_| JsValue::from_str("Room unavailable"))?;
    let wake = Arc::new(tokio::sync::Notify::new());
    GUEST_WAKE.with_borrow_mut(|slot| *slot = Some(wake.clone()));
    channel
        .run_game(
            || {
                let value = send.call0(&JsValue::NULL).ok()?;
                if value.is_null() {
                    return None;
                }
                let frame = js_sys::Uint8Array::new(&value);
                if frame.length() > 3 && !(frame.length() == 257 && frame.get_index(0) == 3) {
                    return None;
                }
                Some(frame.to_vec())
            },
            |bytes| {
                if !matches!(
                    bytes,
                    [1, 1..=4, 1..=8, 0..=4, 0..=4, 0..=8] | [3, _, _, 0..=1]
                ) && !(bytes.len() == 257 && bytes[0] == 2)
                {
                    return false;
                }
                receive
                    .call1(&JsValue::NULL, &js_sys::Uint8Array::from(bytes))
                    .is_ok()
            },
            wake,
        )
        .await;
    GUEST_WAKE.with_borrow_mut(|slot| *slot = None);
    meeting.close().await;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn guest_can_only_answer_current_round() {
        let mut s = State {
            round: 2,
            ..Default::default()
        };
        assert!(s.accept(0, &[1, 1, 2]));
        assert_eq!(s.seats[0].vote, 0);
        assert!(s.accept(0, &[1, 2, 3]));
        assert_eq!(s.seats[0].vote, 3);
        s.answer = 4;
        assert!(s.accept(0, &[1, 2, 4]));
        assert_eq!(s.seats[0].vote, 3);
        for packet in [&[2, 1, 4][..], b"exit", &[1, 2, 5], &[1, 2, 4, 0], &[]] {
            assert!(!s.accept(0, packet))
        }
        s.service = Service::Keypad;
        s.screen = Some([0; 256]);
        assert!(!s.accept(0, &[1, 2, 3]));
        assert!(!s.accept(0, &[2, 0, 16]));
        assert!(!s.accept(1, &[2, 1, 4]));
        assert!(s.accept(0, &[2, 1, 4]));
        assert_eq!(s.keys, 16);
        s.keys = 0;
        assert!(s.accept(0, &[2, 1, 4]));
        assert_eq!(s.keys, 0);
        assert!(s.accept(0, &[4, 0x80, 1]));
        assert_eq!(s.keys, 0x8001);
        s.keys = 0;
        s.paused = true;
        assert!(s.accept(0, &[4, 0x80, 1]));
        assert_eq!(s.keys, 0);
        assert!(!s.accept(1, &[4, 0x80, 1]));
        s.paused = false;
        s.service = Service::Display;
        assert!(!s.accept(0, &[3; 256]));
        assert!(s.accept(0, &[3; 257]));
        assert_eq!(s.screen, Some([3; 256]));
        assert!(!s.accept(0, &[2, 2, 8]));
        s.keys = 0x8001;
        assert_eq!(s.status(0).0, [3, 128, 1, 0]);
        assert_eq!(s.status(0).0, [3, 0, 0, 0]);
    }
}
