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
    Party,
    Board,
}
#[derive(Default, Clone)]
pub(super) struct PartyState {
    pub epoch: u8,
    pub phase: u8,
    pub kind: u8,
    pub round: u8,
    pub prompt: String,
    pub options: Vec<String>,
    pub authors: Vec<usize>,
    pub texts: [String; 4],
    pub votes: [u8; 4],
    pub scores: [u16; 4],
    pub online: [bool; 4],
}
struct PartyInput {
    epoch: u8,
    text: Option<String>,
    vote: Option<u8>,
}
impl PartyInput {
    fn decode(bytes: &[u8]) -> Option<Self> {
        let value: serde_json::Value = serde_json::from_slice(bytes).ok()?;
        let object = value.as_object()?;
        if object
            .keys()
            .any(|k| !matches!(k.as_str(), "epoch" | "text" | "vote"))
        {
            return None;
        }
        let epoch = u8::try_from(value.get("epoch")?.as_u64()?).ok()?;
        let text = match value.get("text") {
            Some(v) => Some(v.as_str()?.to_owned()),
            None => None,
        };
        let vote = match value.get("vote") {
            Some(v) => Some(u8::try_from(v.as_u64()?).ok()?),
            None => None,
        };
        if text.is_some() == vote.is_some() {
            return None;
        }
        Some(Self { epoch, text, vote })
    }
}
fn clean_answer(value: &str) -> String {
    value
        .chars()
        .filter(|c| {
            !c.is_control() && !matches!(*c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
        })
        .take(60)
        .collect::<String>()
        .trim()
        .to_owned()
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
    party: PartyState,
    board: Option<Vec<u8>>,
    board_input: Option<u8>,
    board_revision: u16,
}
impl State {
    fn accept(&mut self, i: usize, frame: &[u8]) -> bool {
        if self.service == Service::Board {
            return match frame {
                [0] => true,
                [6, hi, lo, input @ 0..=67] if i == 0 => {
                    if !self.paused
                        && self.board_input.is_none()
                        && u16::from_be_bytes([*hi, *lo]) == self.board_revision
                        && self
                            .board
                            .as_ref()
                            .is_some_and(|b| b[3] == 1 && b[4] == 0 && (*input < 64 || b[5] == 1))
                    {
                        self.board_input = Some(*input);
                    }
                    true
                }
                _ => false,
            };
        }
        if self.service == Service::Party && frame.first() == Some(&5) {
            if frame.len() > 256 {
                return false;
            }
            let Some(input) = PartyInput::decode(&frame[1..]) else {
                return false;
            };
            if self.paused || input.epoch != self.party.epoch {
                return true;
            }
            if self.party.phase == 1 && self.party.kind == 0 {
                if let Some(text) = input.text {
                    if text.len() > 240 {
                        return false;
                    }
                    self.party.texts[i] = clean_answer(&text);
                }
            } else if self.party.phase == 2 {
                if let Some(vote) = input.vote {
                    let n = vote as usize;
                    if n > 0
                        && n <= self.party.options.len()
                        && (self.party.kind != 0 || self.party.authors.get(n - 1) != Some(&i))
                    {
                        self.party.votes[i] = vote;
                    }
                }
            }
            return true;
        }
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
        if self.service == Service::Board {
            let mut bytes = self.board.clone().unwrap_or_else(|| {
                let mut b = vec![6, 0, 0, 0, 0, 0, 64, 1];
                b.extend([b'.'; 64]);
                b
            });
            if self.paused {
                bytes[3] = 0;
            }
            return (bytes, 125);
        }
        if self.service == Service::Party {
            let p = &self.party;
            let mut bytes = vec![5];
            bytes.extend(serde_json::to_vec(&serde_json::json!({
                "epoch":p.epoch,"phase":p.phase,"kind":p.kind,"round":p.round,
                "prompt":p.prompt,"options":p.options,"own":p.authors.iter().position(|&a|a==i).map(|n|n+1),
                "seat":i,"score":p.scores[i],"submitted":!p.texts[i].is_empty(),"vote":p.votes[i],
                "paused":self.paused
            })).unwrap());
            return (bytes, 125);
        }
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
    state.board_input = None;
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
        if matches!(state.service, Service::Answers | Service::Party) {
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
        if state.service == Service::Board {
            return if count == 0 {
                "Scan to join as Player 2"
            } else {
                "Player 2 connected"
            }
            .into();
        }
        if state.service == Service::Party {
            return format!("{count} of 4 phones joined");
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
            state.keys = 0;
            state.board_input = None;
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
    pub(super) fn board(&self, game: &mut super::table::Table, cursor: &mut usize, is_chess: bool) {
        let mut state = self.inner.lock().unwrap();
        if state.service != Service::Board {
            return;
        }
        game.set_remote(true);
        if let Some(input) = state.board_input.take() {
            if !state.paused
                && game.remote_board().is_some_and(|(_, turn)| turn)
                && !game.finished()
            {
                if input < 64 && !game.promotion_pending() {
                    *cursor = input as usize;
                    game.key("enter", cursor);
                } else if input >= 64 && game.promotion_pending() {
                    game.key(["q", "r", "b", "n"][input as usize - 64], cursor);
                }
            }
        }
        let Some((cells, turn)) = game.remote_board() else {
            return;
        };
        let [hi, lo] = state.board_revision.to_be_bytes();
        let mut bytes = vec![
            6,
            hi,
            lo,
            u8::from(turn),
            u8::from(game.finished()),
            u8::from(game.promotion_pending()),
            game.selection().unwrap_or(64) as u8,
            u8::from(is_chess),
        ];
        bytes.extend(cells);
        if state.board.as_ref() != Some(&bytes) {
            state.board_revision = state.board_revision.wrapping_add(1);
            let [hi, lo] = state.board_revision.to_be_bytes();
            bytes[1] = hi;
            bytes[2] = lo;
            state.board = Some(bytes);
            state.wakes[0].notify_one();
        }
    }
    pub(super) fn party_snapshot(&self) -> PartyState {
        let state = self.inner.lock().unwrap();
        let mut party = state.party.clone();
        party.online = std::array::from_fn(|i| state.seats[i].online);
        party
    }
    pub(super) fn party_present(&self, party: &PartyState) {
        let mut state = self.inner.lock().unwrap();
        if state.party.epoch != party.epoch {
            state.party = party.clone();
            for wake in &state.wakes {
                wake.notify_one();
            }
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
                if frame.length() > 3
                    && !(frame.length() == 4 && frame.get_index(0) == 6 && frame.get_index(3) <= 67)
                    && !(frame.length() == 257 && frame.get_index(0) == 3)
                    && !(frame.length() <= 256 && frame.get_index(0) == 5)
                {
                    return None;
                }
                Some(frame.to_vec())
            },
            |bytes| {
                if !matches!(
                    bytes,
                    [1, 1..=4, 1..=8, 0..=4, 0..=4, 0..=8] | [3, _, _, 0..=1]
                ) && !(bytes.len() == 72
                    && bytes[0] == 6
                    && bytes[3..6].iter().all(|&v| v <= 1)
                    && bytes[6] <= 64
                    && bytes[7] <= 1
                    && bytes[8..].iter().all(|c| b".pnbrqkPNBRQKcC".contains(c)))
                    && !(bytes.len() == 257 && bytes[0] == 2)
                    && !(bytes.len() <= 2048 && bytes.first() == Some(&5))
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
    fn board_guest_moves_use_actual_chess_legality() {
        let (stop, _reg) = AbortHandle::new_pair();
        let room = Room {
            inner: Shared::default(),
            stop,
            qr: None,
        };
        room.inner.lock().unwrap().service = Service::Board;
        let mut game = super::super::table::Table::new(0, 0);
        game.set_remote(true);
        let mut cursor = 52;
        game.key("enter", &mut cursor);
        cursor = 36;
        game.key("enter", &mut cursor);
        room.board(&mut game, &mut cursor, true);
        assert!(game.remote_board().unwrap().1);
        for square in [12, 28] {
            let mut state = room.inner.lock().unwrap();
            let [hi, lo] = state.board_revision.to_be_bytes();
            assert!(state.accept(0, &[6, hi, lo, square]));
            drop(state);
            room.board(&mut game, &mut cursor, true);
        }
        let (cells, turn) = game.remote_board().unwrap();
        assert!(!turn);
        assert_eq!(cells[28], b'p');
        assert_eq!(cells[12], b'.');
        let revision = room.inner.lock().unwrap().board_revision;
        room.board(&mut game, &mut cursor, true);
        assert_eq!(room.inner.lock().unwrap().board_revision, revision);
    }
    #[test]
    fn board_commands_require_revision_turn_and_seat() {
        let mut s = State {
            service: Service::Board,
            board_revision: 3,
            ..Default::default()
        };
        let mut b = vec![6, 0, 3, 1, 0, 0, 64, 1];
        b.extend([b'.'; 64]);
        s.board = Some(b);
        assert!(s.accept(0, &[6, 0, 2, 12]));
        assert_eq!(s.board_input, None);
        assert!(!s.accept(1, &[6, 0, 3, 12]));
        assert!(!s.accept(0, &[6, 0, 3, 68]));
        assert!(s.accept(0, &[6, 0, 3, 12]));
        assert_eq!(s.board_input, Some(12));
        assert!(s.accept(0, &[6, 0, 3, 18]));
        assert_eq!(s.board_input, Some(12));
        s.board_input = None;
        s.paused = true;
        assert!(s.accept(0, &[6, 0, 3, 12]));
        assert_eq!(s.board_input, None);
        s.paused = false;
        s.board.as_mut().unwrap()[3] = 0;
        assert!(s.accept(0, &[6, 0, 3, 12]));
        assert_eq!(s.board_input, None);
        s.board.as_mut().unwrap()[3] = 1;
        assert!(s.accept(0, &[6, 0, 3, 67]));
        assert_eq!(s.board_input, None);
        s.board.as_mut().unwrap()[5] = 1;
        assert!(s.accept(0, &[6, 0, 3, 67]));
        assert_eq!(s.board_input, Some(67));
    }
    fn party_input(s: &mut State, seat: usize, value: serde_json::Value) -> bool {
        let mut bytes = vec![5];
        bytes.extend(serde_json::to_vec(&value).unwrap());
        s.accept(seat, &bytes)
    }
    #[test]
    fn party_bounds_epochs_privacy_and_voting() {
        let mut s = State {
            service: Service::Party,
            ..Default::default()
        };
        s.party.epoch = 2;
        s.party.phase = 1;
        assert!(party_input(
            &mut s,
            0,
            serde_json::json!({"epoch":1,"text":"late"})
        ));
        assert!(s.party.texts[0].is_empty());
        assert!(party_input(
            &mut s,
            0,
            serde_json::json!({"epoch":2,"text":" hello\u{202e}\nworld "})
        ));
        assert_eq!(s.party.texts[0], "helloworld");
        assert!(!party_input(
            &mut s,
            0,
            serde_json::json!({"epoch":2,"text":"a".repeat(241)})
        ));
        assert!(!party_input(
            &mut s,
            0,
            serde_json::json!({"epoch":2,"text":"ok","url":"https://example.org"})
        ));
        s.party.phase = 2;
        s.party.options = vec!["one".into(), "two".into()];
        s.party.authors = vec![0, 1];
        assert!(party_input(
            &mut s,
            0,
            serde_json::json!({"epoch":2,"vote":1})
        ));
        assert_eq!(s.party.votes[0], 0);
        assert!(party_input(
            &mut s,
            0,
            serde_json::json!({"epoch":2,"vote":2})
        ));
        assert_eq!(s.party.votes[0], 2);
        s.paused = true;
        assert!(party_input(
            &mut s,
            1,
            serde_json::json!({"epoch":2,"vote":1})
        ));
        assert_eq!(s.party.votes[1], 0);
        let bytes = s.status(0).0;
        assert!(bytes.len() <= 2048);
        let payload: serde_json::Value = serde_json::from_slice(&bytes[1..]).unwrap();
        assert!(payload.get("authors").is_none());
        assert!(payload.get("texts").is_none());
        assert_eq!(payload["own"], 1);
        s.service = Service::Keypad;
        assert!(!party_input(
            &mut s,
            0,
            serde_json::json!({"epoch":2,"text":"no"})
        ));
    }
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
