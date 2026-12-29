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
    Controller,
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
// The display retains only the newest picture. When multiple distinct
// pictures arrive before a draw, halve the upload budget for one second,
// then try full rate again. Input, pause and disconnect never wait for it.
#[derive(Default)]
struct FrameBudget {
    overwritten: bool,
    next_ms: f64,
    reduced_until_ms: f64,
}
impl FrameBudget {
    fn presented(&mut self, now: f64) {
        if self.reduced_until_ms > 0. && now >= self.reduced_until_ms {
            // Try full rate once, even if our own throttling skipped frames.
            self.reduced_until_ms = 0.;
        } else if self.overwritten && self.reduced_until_ms == 0. {
            self.reduced_until_ms = now + 1000.;
        }
        self.overwritten = false;
        // Allow a little clock jitter around 60 and 30 Hz display ticks.
        self.next_ms = now
            + if now < self.reduced_until_ms {
                32.
            } else {
                16.
            };
    }
}

#[derive(Default)]
struct State {
    service: Service,
    paused: bool,
    dirty: bool,
    budget: FrameBudget,
    code: Option<String>,
    failure: Option<&'static str>,
    seats: [Seat; 4],
    round: u8,
    answer: u8,
    screen: Option<[u8; 256]>,
    keys: u16,
    // Kept separate until serialization so withdrawing the controller
    // cannot erase a simultaneous key pressed on the display itself.
    forwarded: u16,
    changed: bool,
    disconnected: bool,
    failure_displayed: bool,
    wakes: [Arc<tokio::sync::Notify>; 4],
    party: PartyState,
    board: Option<Vec<u8>>,
    board_input: Option<u8>,
    board_revision: u16,
}
impl State {
    fn disconnect(&mut self, i: usize) {
        let seat = &mut self.seats[i];
        seat.online = false;
        seat.sequence = 0;
        seat.vote = 0;
        self.keys = 0;
        self.forwarded = 0;
        self.board_input = None;
        self.changed = true;
        if matches!(self.service, Service::Display | Service::Controller) {
            self.disconnected = true;
        }
        if self.service == Service::Display {
            self.screen = None;
            self.budget = FrameBudget::default();
            self.dirty = true;
        }
    }

    fn receive(&mut self, i: usize, packet: &[u8]) -> bool {
        if !self.accept(i, packet) {
            return false;
        }
        // Pixel and keypad rooms already signal work via dirty and keys.
        // Echoing every frame sends an empty input packet back to the VM.
        if packet != [0]
            && !matches!(
                self.service,
                Service::Display | Service::Keypad | Service::Controller
            )
        {
            self.changed = true;
            self.wakes[i].notify_one();
        }
        true
    }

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
            [2, seq, key @ 0..=15]
                if matches!(self.service, Service::Keypad | Service::Controller) && i == 0 =>
            {
                if !self.paused && *seq != seat.sequence {
                    self.keys |= 1 << key;
                    seat.sequence = *seq;
                }
                true
            }
            [4, high, low]
                if matches!(self.service, Service::Keypad | Service::Controller) && i == 0 =>
            {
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
                    self.budget.overwritten |= self.dirty && self.screen.is_some();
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
            let [a, b] = (std::mem::take(&mut self.keys) | std::mem::take(&mut self.forwarded))
                .to_be_bytes();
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
        |packet| inner.lock().unwrap().receive(i, packet),
        wake,
    )
    .await;
    inner.lock().unwrap().disconnect(i);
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
            // A controller invitation grants one connection. A replacement
            // needs a fresh invitation from the local game menu.
            if inner.lock().unwrap().service == Service::Controller {
                return Ok(());
            }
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
        let (room, reg) = Self::prepare(service);
        let launch = room.inner.clone();
        let task = async move {
            if let Ok(Err(error)) = Abortable::new(host(launch.clone()), reg).await {
                launch.lock().unwrap().failure = Some(error);
            }
        };
        #[cfg(target_family = "wasm")]
        wasm_bindgen_futures::spawn_local(task);
        #[cfg(not(target_family = "wasm"))]
        {
            let errors = room.inner.clone();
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
                room.inner.lock().unwrap().failure = Some("Couldn’t start Connect.")
            }
        }
        room
    }

    fn prepare(service: Service) -> (Self, futures_util::future::AbortRegistration) {
        let inner = Shared::default();
        {
            let mut state = inner.lock().unwrap();
            state.service = service;
            state.screen =
                matches!(service, Service::Keypad | Service::Controller).then_some([0; 256]);
        }
        let (stop, reg) = AbortHandle::new_pair();
        (
            Self {
                inner,
                stop,
                qr: None,
            },
            reg,
        )
    }
    pub(super) fn connected(&self) -> bool {
        self.inner.lock().unwrap().seats[0].online
    }
    pub fn pending(&self, now: f64) -> bool {
        let state = self.inner.lock().unwrap();
        state.changed
            || (state.dirty && !state.paused && now >= state.budget.next_ms)
            || (state.service != Service::Display && state.keys != 0)
            || state.code.is_some()
            || (state.failure.is_some() && !state.failure_displayed)
    }
    /// Return whether a display source or controller disconnected since
    /// the previous draw, including a disconnect followed by a fast rejoin.
    pub fn poll(&mut self) -> bool {
        let (code, disconnected) = {
            let mut state = self.inner.lock().unwrap();
            state.changed = false;
            state.failure_displayed = state.failure.is_some();
            (state.code.take(), std::mem::take(&mut state.disconnected))
        };
        let Some(code) = code else {
            return disconnected;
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
        disconnected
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
        if state.service == Service::Controller {
            return if count == 0 {
                "Scan to use a phone controller"
            } else {
                "Phone controller connected"
            }
            .into();
        }
        if state.service == Service::Display {
            return if count == 0 {
                "Scan on the device running the game"
            } else if state.screen.is_none() {
                "Choose a game on the other device"
            } else {
                "Playing from another device"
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
            state.forwarded = 0;
            state.board_input = None;
        }
    }
    pub fn screen(&self, now: f64) -> Option<Option<[u8; 256]>> {
        let mut state = self.inner.lock().unwrap();
        if !state.dirty || state.paused || now < state.budget.next_ms {
            return None;
        }
        state.dirty = false;
        if state.screen.is_some() {
            state.budget.presented(now);
        }
        Some(state.screen)
    }
    pub fn press(&self, key: u8) {
        self.send_keys(1 << key);
    }
    pub(super) fn revoke_controller(&self) {
        self.inner.lock().unwrap().forwarded = 0;
    }
    pub(super) fn forward_keys(&self, mask: u16) {
        self.display_input(mask, true);
    }
    pub(super) fn send_keys(&self, mask: u16) {
        self.display_input(mask, false);
    }
    fn display_input(&self, mask: u16, forwarded: bool) {
        let mut state = self.inner.lock().unwrap();
        if !state.paused
            && state.screen.is_some()
            && state.service == Service::Display
            && !state.disconnected
        {
            if forwarded {
                state.forwarded |= mask;
            } else {
                state.keys |= mask;
            }
            state.wakes[0].notify_one();
        }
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

// Reuse the same physical pad sampling, dead zone and focus checks as
// local Games. Guest input can only represent the D-pad and primary button.
#[cfg(all(target_family = "wasm", feature = "static-site"))]
#[wasm_bindgen::prelude::wasm_bindgen(js_name = gameGuestButtons)]
pub fn game_guest_buttons() -> u32 {
    super::controllers() & 31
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
    use super::super::{BEACON, BUILTINS, Games, Play, controller};
    use super::*;

    fn connected(service: Service) -> Room {
        let (room, _reg) = Room::prepare(service);
        room.inner.lock().unwrap().seats[0].online = true;
        room
    }

    fn input(room: &Room, keys: u16) {
        let [high, low] = keys.to_be_bytes();
        assert!(room.inner.lock().unwrap().receive(0, &[4, high, low]));
    }

    fn picture(room: &Room, value: u8) {
        let mut frame = [value; 257];
        frame[0] = 3;
        assert!(room.inner.lock().unwrap().receive(0, &frame));
    }

    #[test]
    fn controller_menu_is_limited_to_supported_games_and_active_displays() {
        let mut games = Games::default();
        for id in 0..BUILTINS {
            games.start(id, false);
            assert_eq!(
                games.options().contains(&"Invite controller"),
                matches!(id, 3..=6 | BEACON)
            );
        }
        games.play = Some(Play::Display);
        games.room = Some(connected(Service::Display));
        assert!(!games.options().contains(&"Invite controller"));
        picture(games.room.as_ref().unwrap(), 1);
        games.tick(1.);
        assert!(games.options().contains(&"Invite controller"));
    }

    #[test]
    fn phone_drives_arcade_games_but_cannot_operate_owner_menu() {
        for id in [3, 4, 5, 6, BEACON] {
            let mut games = Games::default();
            games.start(id, false);
            let controller = connected(Service::Controller);
            {
                let mut state = controller.inner.lock().unwrap();
                assert!(!state.receive(0, b"exit"));
                assert!(!state.receive(1, &[4, 0, 32]));
                assert!(!state.receive(0, &[3; 257]));
                assert!(!state.receive(0, &[2, 1, 16]));
                assert!(!state.receive(0, &[6, 0, 0, 1]));
            }
            games.controller = Some(controller);
            games.tick(1.);
            input(games.controller.as_ref().unwrap(), (1 << 4) | (1 << 5));
            games.tick(5001.);
            assert!(games.simulating(), "game {id}");
            if let Some(Play::Run(run)) = &games.play {
                assert_eq!(run.lane, 1);
                assert!(!run.lost);
            }
            games.pause();
            input(games.controller.as_ref().unwrap(), u16::MAX);
            games.tick(5018.);
            assert_eq!(games.pause, Some(0));
            assert_eq!(games.controller.as_ref().unwrap().take_keys(), 0);
            let close = games
                .options()
                .iter()
                .position(|&s| s == "Close controller")
                .unwrap();
            games.pause_action(close);
            assert!(games.controller.is_none() && games.active());
        }
    }

    #[test]
    fn arcade_controller_resolves_opposites_and_ignores_non_game_keys() {
        let mut games = Games::default();
        games.start(3, false);
        let pad = connected(Service::Controller);
        let legend = controller::legend(false);
        assert_ne!(legend, [0; 256]);
        pad.publish(legend);
        input(&pad, (1 << 4) | (1 << 6) | (1 << 15));
        games.controller = Some(pad);
        games.tick(1.);
        assert!(matches!(&games.play, Some(Play::Run(run)) if run.lane == 2 && !run.running));
        assert!(games.pause.is_none());
        input(games.controller.as_ref().unwrap(), 1 << 6);
        games.tick(22.);
        games.tick(42.);
        assert!(matches!(&games.play, Some(Play::Run(run)) if run.lane == 3 && !run.running));
    }

    #[test]
    fn display_bridges_only_keys_and_revokes_on_source_replacement() {
        let mut games = Games::default();
        games.play = Some(Play::Display);
        let source = connected(Service::Display);
        let controller = connected(Service::Controller);
        let legend = controller::legend(true);
        controller.publish(legend);
        let source_state = source.inner.clone();
        let pad_state = controller.inner.clone();
        picture(&source, 23);
        games.room = Some(source);
        games.controller = Some(controller);
        games.tick(1.);
        assert!(games.image.is_some());
        assert!(games.invitation_room().is_none());
        assert_eq!(&pad_state.lock().unwrap().status(0).0[1..], &legend);
        input(games.controller.as_ref().unwrap(), 0x8001);
        games.room.as_ref().unwrap().press(5);
        games.tick(2.);
        assert_eq!(source_state.lock().unwrap().status(0).0, [3, 128, 33, 0]);
        assert_eq!(source_state.lock().unwrap().status(0).0, [3, 0, 0, 0]);
        games.pause();
        input(games.controller.as_ref().unwrap(), u16::MAX);
        games.room.as_ref().unwrap().press(6);
        assert_eq!(source_state.lock().unwrap().status(0).0, [3, 0, 0, 1]);
        games.pause_action(0);
        games.tick(3.);
        input(games.controller.as_ref().unwrap(), 0x8011);
        source_state.lock().unwrap().disconnect(0);
        source_state.lock().unwrap().seats[0].online = true;
        picture(games.room.as_ref().unwrap(), 99);
        games.tick(4.);
        assert!(games.controller.is_none());
        assert_eq!(source_state.lock().unwrap().status(0).0, [3, 0, 0, 0]);
        assert_eq!(
            games.image.as_ref().unwrap().as_bytes(0).unwrap(),
            super::super::display([99; 256]).as_bytes(0).unwrap()
        );
        games.leave();
        assert!(games.room.is_none() && games.image.is_none());
    }

    #[test]
    fn controller_withdrawal_clears_only_unsent_guest_keys() {
        let mut games = Games::default();
        games.play = Some(Play::Display);
        let source = connected(Service::Display);
        picture(&source, 1);
        games.room = Some(source);
        games.controller = Some(connected(Service::Controller));
        games.tick(1.);
        let pad = games.controller.as_ref().unwrap();
        input(pad, 0xffff);
        games.tick(2.);
        games.room.as_ref().unwrap().press(5);
        games
            .controller
            .as_ref()
            .unwrap()
            .inner
            .lock()
            .unwrap()
            .disconnect(0);
        games.tick(3.);
        assert!(games.controller.is_none());
        let source = games.room.as_ref().unwrap();
        assert_eq!(source.inner.lock().unwrap().status(0).0, [3, 0, 32, 0]);
        source.forward_keys(0xffff);
        source.pause(true);
        source.pause(false);
        assert_eq!(source.inner.lock().unwrap().status(0).0, [3, 0, 0, 0]);
    }

    #[test]
    fn display_drops_redundant_work_reduces_uploads_then_recovers() {
        let source = connected(Service::Display);
        picture(&source, 1);
        assert_eq!(source.screen(1.), Some(Some([1; 256])));
        picture(&source, 1);
        assert!(!source.pending(1000.));
        // A picture does not solicit a reverse packet.
        assert!(
            source.inner.lock().unwrap().wakes[0]
                .notified()
                .now_or_never()
                .is_none()
        );
        picture(&source, 2);
        picture(&source, 3);
        assert_eq!(source.screen(17.), Some(Some([3; 256])));
        picture(&source, 4);
        assert!(!source.pending(34.));
        assert_eq!(source.screen(34.), None);
        source.send_keys(0x0123);
        assert_eq!(source.inner.lock().unwrap().status(0).0, [3, 1, 35, 0]);
        assert!(source.pending(49.));
        assert_eq!(source.screen(49.), Some(Some([4; 256])));
        picture(&source, 7);
        picture(&source, 5);
        assert_eq!(source.screen(1020.), Some(Some([5; 256])));
        picture(&source, 6);
        assert_eq!(source.screen(1036.), Some(Some([6; 256])));
        source.inner.lock().unwrap().disconnect(0);
        assert_eq!(source.screen(1037.), Some(None));
    }

    #[test]
    fn disconnect_while_paused_removes_the_display_and_the_controller_invitation() {
        let mut games = Games::default();
        games.play = Some(Play::Display);
        let source = connected(Service::Display);
        picture(&source, 22);
        games.room = Some(source);
        games.tick(1.);
        games.controller = Some(connected(Service::Controller));
        games.pause();
        games.pause = Some(1);
        games
            .room
            .as_ref()
            .unwrap()
            .inner
            .lock()
            .unwrap()
            .disconnect(0);
        games.tick(2.);
        assert!(games.image.is_none() && games.controller.is_none());
        assert_eq!(games.pause, Some(0));
        assert!(!games.options().contains(&"Invite controller"));
    }

    #[test]
    fn controller_disconnect_discards_input_and_restart_closes_the_seat() {
        let mut games = Games::default();
        games.start(3, false);
        let controller = connected(Service::Controller);
        input(&controller, 1 << 5);
        controller.inner.lock().unwrap().disconnect(0);
        games.controller = Some(controller);
        games.tick(1.);
        assert!(!games.simulating());
        assert!(games.controller.is_none());
        games.controller = Some(connected(Service::Controller));
        games.start(3, true);
        assert!(games.controller.is_none());
        games.controller = Some(connected(Service::Controller));
        games.leave();
        assert!(games.controller.is_none());
    }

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
