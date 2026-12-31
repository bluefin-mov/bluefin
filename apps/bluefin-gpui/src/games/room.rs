//! Host-authoritative game rooms. Neither direction accepts a title, path,
//! URL, application command or arbitrary key. No device-link scopes.
use super::boards::Quiz;
use crate::motion;
use bluefin_universal::connect::games as transport;
use bluefin_universal::connect::games::{Controller, Ports};
use futures_util::{
    FutureExt, StreamExt,
    future::{AbortHandle, Abortable},
    stream::FuturesUnordered,
};
use std::sync::{Arc, Mutex};

#[derive(Default)]
struct Seat {
    controller: Controller,
    echo: Option<[u8; 2]>,
    online: bool,
    vote: u8,
    score: u8,
    sequence: u8,
    numbered_frames: bool,
}
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub enum Service {
    #[default]
    Answers,
    Keypad,
    Buttons,
    SharedKeypad,
    Display,
    Party,
    Board,
    Controller(Ports),
    Picker,
    Receive,
}
impl Service {
    // Both second-phone invitations are single-use. Only SharedKeypad
    // is allowed to receive the picture from the display source.
    fn secondary(self) -> bool {
        matches!(self, Self::Buttons | Self::SharedKeypad)
    }

    fn keypad(self) -> bool {
        self == Self::Keypad || self.secondary()
    }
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
// pictures arrive before a draw, limit uploads for one second, then try
// display pacing again. Input, pause and disconnect never wait for it.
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
        // poll_game already runs on display callbacks. A second timer here
        // would drop healthy updates on fast displays, then mistake those
        // drops for congestion and trigger our own backoff.
        self.next_ms = if now < self.reduced_until_ms {
            (now + 32.).min(self.reduced_until_ms)
        } else {
            now
        };
    }
}

#[derive(Default, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum Layout {
    #[default]
    Classic = 0,
    MasterSystem = 1,
    GameGear = 2,
    Sg1000 = 3,
    PcEngine = 4,
}
#[derive(Default)]
struct State {
    layout: Layout,
    inbox: super::transfer::Inbox,
    delivery: Option<super::delivery::Delivery>,
    probe_at: Option<f64>,
    probe_rtt: Option<u32>,
    probe_requested: bool,
    terminated: bool,
    choice: Option<super::samples::System>,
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
    published: Option<u16>,
    key_frame: Option<u16>,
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
        seat.controller = Controller::default();
        seat.echo = None;
        seat.sequence = 0;
        seat.numbered_frames = false;
        seat.vote = 0;
        self.wakes[i] = Default::default();
        if let Some(writer) = self.delivery.as_mut() {
            writer.cancel();
            self.terminated = true;
        }
        self.probe_at = None;
        self.probe_rtt = None;
        self.probe_requested = false;
        self.choice = None;
        self.inbox = Default::default();
        self.keys = 0;
        self.key_frame = None;
        self.forwarded = 0;
        self.board_input = None;
        self.changed = true;
        if self.service == Service::Display || self.service.secondary() {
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
            && !self.service.keypad()
            && !matches!(self.service, Service::Display | Service::Controller(_))
        {
            self.changed = true;
            if self.service != Service::Receive || self.inbox.ready() || self.probe_requested {
                self.wakes[i].notify_one();
            }
        }
        true
    }

    fn accept(&mut self, i: usize, frame: &[u8]) -> bool {
        if self.service == Service::Receive {
            if i != 0 || !self.seats[0].online {
                return false;
            }
            if frame == [11] {
                if let Some(start) = self.probe_at.take() {
                    self.probe_rtt = Some(((motion::now() - start).max(0.) * 1000.).ceil() as u32);
                } else if self.probe_rtt.is_none() {
                    self.probe_requested = true;
                }
                return true;
            }
            return self.inbox.accept(frame);
        }
        if self.service == Service::Picker {
            if i != 0 || !self.seats[0].online {
                return false;
            }
            return match frame {
                [0] => true,
                [8, n] if (*n as usize) < super::samples::System::PHONE.len() => {
                    if !self.paused && self.choice.is_none() {
                        self.choice = Some(super::samples::System::PHONE[*n as usize]);
                    }
                    true
                }
                _ => false,
            };
        }
        if let Service::Controller(ports) = self.service {
            if ports.port(i).is_none() || !self.seats[i].online {
                return false;
            }
            if let [13, a, b, c, d, ok @ 0..=1] = frame {
                if let Some(writer) = &mut self.delivery {
                    let ack = writer.ack(u32::from_be_bytes([*a, *b, *c, *d]), *ok == 1);
                    self.wakes[i].notify_one();
                    self.changed = true;
                    return ack;
                }
                return false;
            }
            let ok = frame == [0]
                || self.seats[i]
                    .controller
                    .accept(frame, self.paused, motion::now());
            if ok
                && let [7, hi, lo, _, _] = frame
                && lo % 16 == 0
            {
                self.seats[i].echo = Some([*hi, *lo]);
                self.wakes[i].notify_one();
            }
            return ok;
        }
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
            [2, seq, key @ 0..=15] if self.service.keypad() && i == 0 => {
                if !self.paused && *seq != seat.sequence {
                    self.keys |= 1 << key;
                    seat.sequence = *seq;
                }
                true
            }
            // An empty key mask is also valid on old hosts. Until the
            // keypad asks for frame numbers, preserve its 257-byte pictures.
            [4, 0, 0] if self.service == Service::Keypad && i == 0 => {
                seat.numbered_frames = true;
                true
            }
            [14, a, b, high, low]
                if self.service == Service::Keypad && i == 0 && seat.numbered_frames =>
            {
                if !self.paused && self.published.is_some() {
                    let at = u16::from_be_bytes([*a, *b]);
                    if self.keys == 0 {
                        self.key_frame = Some(at);
                    } else if self.key_frame != Some(at) {
                        self.key_frame = None;
                    }
                    self.keys |= u16::from_be_bytes([*high, *low]);
                }
                true
            }
            [4, high, low] if self.service.keypad() && i == 0 => {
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
        let seat = &mut self.seats[i];
        if self.service == Service::Receive {
            if std::mem::take(&mut self.probe_requested) {
                self.probe_at = Some(motion::now());
                return (vec![11], 1000);
            }
            return (vec![9, self.inbox.ready() as u8], 1000);
        }
        if self.service == Service::Picker {
            return (vec![8, self.paused as u8], 1000);
        }
        if let Service::Controller(ports) = self.service {
            if let Some(packet) = self.delivery.as_mut().and_then(|w| w.packet()) {
                self.wakes[i].notify_one();
                return (packet, 0);
            }
            let port = ports.port(i).expect("admitted controller");
            let mut status = vec![7, port as u8, self.paused as u8, self.layout as u8];
            if let Some(serial) = seat.echo.take() {
                status.extend_from_slice(&serial);
            }
            return (status, 1000);
        }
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
            if seat.numbered_frames
                && let Some(id) = self.published
            {
                frame.extend(id.to_be_bytes());
            }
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
    #[cfg(all(
        target_family = "wasm",
        not(any(feature = "static-site", feature = "web-admin"))
    ))]
    let server = transport::embedded_host().await?;
    #[cfg(any(
        not(target_family = "wasm"),
        feature = "static-site",
        feature = "web-admin"
    ))]
    let server = transport::open(None).await?;
    let limit = {
        let mut state = inner.lock().unwrap();
        state.code = server.invitation();
        if let Service::Controller(ports) = state.service {
            ports.capacity()
        } else if matches!(state.service, Service::Answers | Service::Party) {
            4
        } else {
            1
        }
    };
    let mut clients = FuturesUnordered::new();
    // Preserve one in-flight admission when another guest disconnects.
    loop {
        if inner.lock().unwrap().terminated {
            return Ok(());
        }
        if clients.len() >= limit {
            clients.next().await;
            // A controller invitation grants one connection. A replacement
            // needs a fresh invitation from the local game menu.
            if inner.lock().unwrap().service.secondary() {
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
                let mut state = launch.lock().unwrap();
                state.failure = Some(error);
                for i in 0..state.seats.len() {
                    if state.seats[i].online {
                        state.disconnect(i);
                    }
                }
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
            state.screen = service.keypad().then_some([0; 256]);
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
    pub(super) fn shares_picture(&self) -> bool {
        self.inner.lock().unwrap().service == Service::SharedKeypad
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
        #[cfg(all(target_family = "wasm", feature = "static-site"))]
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
        if state.service == Service::SharedKeypad {
            return "Scan to see the game and use the keypad".into();
        }
        if state.service == Service::Buttons {
            return if count == 0 {
                "Scan to use a phone controller"
            } else {
                "Phone controller connected"
            }
            .into();
        }
        if let Service::Controller(ports) = state.service {
            return match ports {
                Ports::One => "Player 1 · Phone controller",
                Ports::Two => "Player 2 · Phone controller",
                Ports::Both if state.seats[0].online => "Player 2 · Scan to join",
                Ports::Both => "Player 1 · Scan to join",
            }
            .into();
        }
        if state.service == Service::Receive {
            return if count == 0 {
                "Scan to send one cartridge".into()
            } else {
                state.inbox.label()
            };
        }
        if state.service == Service::Picker {
            return if count == 0 {
                "Scan to choose a game"
            } else {
                "Choose a game on your phone"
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
    // Consume the single permission to choose a bundled sample. From here
    // this channel is input-only, even if another guest reconnects.
    pub fn claim_game(&self) -> Option<super::samples::System> {
        let mut state = self.inner.lock().unwrap();
        if state.service != Service::Picker || state.paused || !state.seats[0].online {
            return None;
        }
        let choice = state.choice.take()?;
        state.service = Service::Controller(Ports::One);
        state.wakes[0].notify_one();
        Some(choice)
    }
    pub fn received(&self) -> bool {
        let state = self.inner.lock().unwrap();
        state.service == Service::Receive && state.seats[0].online && state.inbox.ready()
    }
    pub(super) fn accept_cartridge(&self) -> Option<(super::transfer::Received, Service)> {
        let mut state = self.inner.lock().unwrap();
        if state.service != Service::Receive
            || state.paused
            || !state.seats[0].online
            || !state.inbox.ready()
        {
            return None;
        }
        let mut inbox = std::mem::take(&mut state.inbox);
        let rtt = state.probe_rtt;
        // Host consumes one complete approved transfer. Do not hold the
        // network lock while validating a cartridge or profiling a core.
        let owner = state.wakes[0].clone();
        drop(state);
        let received = inbox.take()?;
        use super::transfer::Source;
        let service = match (&received.source, &received.cart) {
            (Source::Adaptive(cost), super::Personal::Chip(bytes)) => {
                let placement = super::delivery::place(bytes, *cost, rtt)?;
                if placement.execution == transport::Endpoint::Peer {
                    Service::Display
                } else {
                    Service::Keypad
                }
            }
            (Source::Adaptive(_), _) => return None,
            _ => Service::Controller(Ports::One),
        };
        let mut state = self.inner.lock().unwrap();
        if state.service != Service::Receive
            || !state.seats[0].online
            || !Arc::ptr_eq(&owner, &state.wakes[0])
            || state.paused
        {
            return None;
        }
        state.service = service;
        if matches!(received.source, Source::Phone(_)) {
            state.delivery = Some(Default::default());
        }
        if service == Service::Keypad {
            state.screen = Some([0; 256]);
        }
        owner.notify_one();
        Some((received, service))
    }
    pub fn portable_checkpoint(&self, data: Option<Vec<u8>>) -> &'static str {
        let mut state = self.inner.lock().unwrap();
        if state.terminated {
            return "Phone disconnected. Reopen the game from your phone.";
        }
        let Some(writer) = &mut state.delivery else {
            return "No phone save session.";
        };
        if let Some(bytes) = data {
            writer.enqueue(bytes);
        }
        let pending = writer.pending();
        if writer.failed {
            return "Phone save failed. Your previous save is unchanged.";
        }
        if pending {
            state.wakes[0].notify_one();
            "Saving to phone… Wait before exiting."
        } else {
            "Phone storage connected"
        }
    }
    pub fn ended(&self) -> bool {
        self.inner.lock().unwrap().terminated
    }
    pub fn phone_one(&self) -> bool {
        matches!(
            self.inner.lock().unwrap().service,
            Service::Controller(Ports::One | Ports::Both)
        )
    }
    // Snapshot admission and both ports under the same lock. Don't consume a
    // short tap at 120 Hz until the 50/60 Hz console can actually sample it.
    pub fn pads(&self, now: f64, due: bool, layout: Layout) -> Option<([u32; 2], u8)> {
        let mut state = self.inner.lock().unwrap();
        if state.layout != layout {
            state.layout = layout;
            for wake in &state.wakes {
                wake.notify_one()
            }
        }
        let mut result = [0; 2];
        let mut connected = 0;
        if let Service::Controller(ports) = state.service {
            if state.failure.is_some()
                || state.paused
                || state.seats[..ports.capacity()].iter().any(|s| !s.online)
            {
                for seat in &mut state.seats {
                    seat.controller.clear();
                }
                return None;
            }
            for (i, seat) in state.seats[..ports.capacity()].iter_mut().enumerate() {
                if seat.online
                    && let Some(port) = ports.port(i)
                {
                    connected |= 1 << port;
                    if due {
                        result[port] = seat.controller.sample(now)
                    }
                }
            }
        }
        Some((result, connected))
    }
    pub fn inviting(&self) -> bool {
        let state = self.inner.lock().unwrap();
        match state.service {
            Service::Receive | Service::Keypad => !state.seats[0].online,
            Service::Controller(ports) => {
                state.failure.is_some() || state.seats[..ports.capacity()].iter().any(|s| !s.online)
            }
            _ => true,
        }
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
            state.choice = None;
            for seat in &mut state.seats {
                seat.controller.clear();
            }
            state.keys = 0;
            state.key_frame = None;
            state.forwarded = 0;
            state.board_input = None;
        }
    }
    pub fn republish(&self) {
        self.inner.lock().unwrap().dirty = true;
    }
    pub fn screen(&self, now: f64) -> Option<Option<[u8; 256]>> {
        let mut state = self.inner.lock().unwrap();
        // A replacement may arrive between poll and screen. Wait until
        // poll has revoked the previous source's secondary invitation.
        if !state.dirty
            || state.paused
            || now < state.budget.next_ms
            || (state.disconnected && state.screen.is_some())
        {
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
            && state.seats[0].online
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
    pub fn timed_keys(&self) -> (Option<u16>, u16) {
        let mut state = self.inner.lock().unwrap();
        (state.key_frame.take(), std::mem::take(&mut state.keys))
    }
    pub fn publish(&self, pixels: [u8; 256]) {
        self.publish_at(Some(pixels), None)
    }
    pub fn publish_at(&self, pixels: Option<[u8; 256]>, id: Option<u16>) {
        let mut state = self.inner.lock().unwrap();
        let changed = pixels.is_some() && pixels != state.screen;
        let timed = state.published.is_none() && id.is_some();
        state.published = id;
        if changed {
            state.screen = pixels;
        }
        if changed || timed {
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
#[wasm_bindgen::prelude::wasm_bindgen(js_name = keypadTimingVersion)]
pub fn keypad_timing_version() -> u8 {
    1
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
                    && !(frame.length() == 6 && frame.get_index(0) == 9 && frame.get_index(1) <= 5)
                    && !(frame.length() == 10
                        && frame.get_index(0) == 9
                        && matches!(frame.get_index(1), 1 | 6))
                    && !(frame.length() == 6 && frame.get_index(0) == 13 && frame.get_index(5) <= 1)
                    && !(frame.length() <= 2048 && frame.get_index(0) == 10)
                    && !(frame.length() == 5
                        && frame.get_index(0) == 7
                        && u16::from_be_bytes([frame.get_index(3), frame.get_index(4)]) & !0x1c1f
                            == 0)
                    && !(frame.length() == 4 && frame.get_index(0) == 6 && frame.get_index(3) <= 67)
                    && !(frame.length() == 5 && frame.get_index(0) == 14)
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
                    [1, 1..=4, 1..=8, 0..=4, 0..=4, 0..=8]
                        | [3, _, _, 0..=1]
                        | [7, 0..=1, 0..=1, 0..=4]
                        | [7, 0..=1, 0..=1, 0..=4, _, _]
                        | [8, 0..=1]
                        | [9, 0..=1]
                        | [11]
                ) && !((7..=2048).contains(&bytes.len()) && bytes[0] == 12 && bytes[5] <= 1)
                    && !(bytes.len() == 72
                        && bytes[0] == 6
                        && bytes[3..6].iter().all(|&v| v <= 1)
                        && bytes[6] <= 64
                        && bytes[7] <= 1
                        && bytes[8..].iter().all(|c| b".pnbrqkPNBRQKcC".contains(c)))
                    && !(matches!(bytes.len(), 257 | 259) && bytes[0] == 2)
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
        assert!(!games.options().contains(&"Invite a keypad"));
        picture(games.room.as_ref().unwrap(), 1);
        games.tick(1.);
        assert!(games.options().contains(&"Invite controller"));
        assert!(games.options().contains(&"Invite a keypad"));
        games.controller = Some(connected(Service::Buttons));
        assert!(games.options().contains(&"Close controller"));
        assert!(!games.options().contains(&"Invite a keypad"));
    }

    #[test]
    fn phone_drives_arcade_games_but_cannot_operate_owner_menu() {
        for id in [3, 4, 5, 6, BEACON] {
            let mut games = Games::default();
            games.start(id, false);
            let controller = connected(Service::Buttons);
            {
                let mut state = controller.inner.lock().unwrap();
                assert!(!state.receive(0, b"exit"));
                assert!(!state.receive(1, &[4, 0, 32]));
                assert!(!state.receive(0, &[3; 257]));
                assert!(!state.receive(0, &[2, 1, 16]));
                assert!(!state.receive(0, &[6, 0, 0, 1]));
                assert!(!state.receive(0, &[7, 0, 1, 0, 16]));
                assert!(!state.receive(0, &[8, 0]));
                assert!(!state.receive(0, &[14, 0, 1, 0, 1]));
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
        let pad = connected(Service::Buttons);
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
        let controller = connected(Service::Buttons);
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
        games.controller = Some(connected(Service::Buttons));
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
    fn display_accepts_each_changed_picture_at_the_host_cadence() {
        for hz in [24, 50, 60, 90, 120, 144, 165, 166, 240, 360] {
            let source = connected(Service::Display);
            for tick in 0..2 * hz {
                let at = 1000. * f64::from(tick) / f64::from(hz);
                let pixel = (tick % 2 + 1) as u8;
                picture(&source, pixel);
                assert!(source.pending(at), "lost tick {tick} at {hz} Hz");
                assert_eq!(source.screen(at), Some(Some([pixel; 256])));
                assert!(!source.pending(at));
            }
        }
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
        games.controller = Some(connected(Service::Buttons));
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
        let controller = connected(Service::Buttons);
        input(&controller, 1 << 5);
        controller.inner.lock().unwrap().disconnect(0);
        games.controller = Some(controller);
        games.tick(1.);
        assert!(!games.simulating());
        assert!(games.controller.is_none());
        games.controller = Some(connected(Service::Buttons));
        games.start(3, true);
        assert!(games.controller.is_none());
        games.controller = Some(connected(Service::Buttons));
        games.leave();
        assert!(games.controller.is_none());
    }

    fn fixture(service: Service) -> Room {
        Room::prepare(service).0
    }
    #[test]
    fn controller_seats_wait_and_short_taps_are_consumed_only_by_emulated_frames() {
        let room = fixture(Service::Controller(Ports::Both));
        {
            let mut s = room.inner.lock().unwrap();
            assert!(!s.accept(1, &[7, 0, 1, 0, 8]));
            s.seats[0].online = true;
        }
        assert_eq!(room.pads(motion::now(), true, Layout::Classic), None);
        assert!(room.inviting());
        {
            let mut s = room.inner.lock().unwrap();
            s.seats[1].online = true;
            assert!(!s.accept(0, &[8, 1]));
            assert!(s.accept(0, &[7, 0, 1, 0, 16]));
            assert!(s.accept(0, &[7, 0, 2, 0, 0]));
            assert!(s.accept(1, &[7, 0, 1, 0, 4]));
        }
        assert!(!room.inviting());
        assert_eq!(
            room.pads(motion::now(), false, Layout::Classic),
            Some(([0, 0], 3))
        );
        assert_eq!(
            room.pads(motion::now(), true, Layout::Classic),
            Some(([16, 4], 3))
        );
        assert_eq!(
            room.pads(motion::now(), true, Layout::Classic),
            Some(([0, 4], 3))
        );
        room.pause(true);
        assert_eq!(room.pads(motion::now(), true, Layout::Classic), None);
        room.pause(false);
        assert_eq!(
            room.pads(motion::now(), true, Layout::Classic),
            Some(([0, 0], 3))
        );
        room.inner.lock().unwrap().seats[0].online = false;
        assert_eq!(room.pads(motion::now(), true, Layout::Classic), None);
    }

    #[test]
    fn phone_choice_launches_only_a_bundled_game_then_becomes_input_only() {
        use super::super::{Games, Play};
        for (ordinal, system) in super::super::samples::System::PHONE.iter().enumerate() {
            let mut games = Games::default();
            games.play = Some(Play::Lobby);
            let room = fixture(Service::Picker);
            {
                let mut state = room.inner.lock().unwrap();
                assert!(!state.accept(0, &[8, 0]));
                state.seats[0].online = true;
                assert_eq!(state.status(0).0, [8, 0]);
                assert!(!state.accept(0, &[8, 7]));
                assert!(!state.accept(0, &[8, 0, 0]));
                assert!(!state.accept(1, &[8, 0]));
                assert!(state.accept(0, &[8, ordinal as u8]));
            }
            games.room = Some(room);
            games.tick(motion::now());
            assert_eq!(games.current_example(), system.example());
            let room = games.room.as_ref().unwrap();
            {
                let mut state = room.inner.lock().unwrap();
                assert_eq!(state.status(0).0, [7, 0, 0, 0]);
                assert!(!state.accept(0, &[8, 0]));
                assert!(state.accept(0, &[7, 0, 1, 0, 16]));
            }
            games.tick(motion::now());
            assert!(games.image.is_some());
            games.leave();
            assert!(games.room.is_none());
        }
    }

    #[test]
    #[ignore = "uses the configured Connect relay with two ephemeral identities"]
    fn live_phone_pad() {
        // No library, file names, device IDs, durable credentials or invitation in logs.
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap()
            .block_on(async {
                tokio::time::timeout(std::time::Duration::from_secs(45), async {
                    let host = transport::open(None).await.unwrap();
                    let code = host.invitation().unwrap();
                    let guest = transport::open(Some(&code)).await.unwrap();
                    let (a, b) = futures_util::future::join(host.channel(), guest.channel()).await;
                    let room = fixture(Service::Controller(Ports::Two));
                    room.inner.lock().unwrap().seats[0].online = true;
                    let serving = peer(a.unwrap(), room.inner.clone(), 0);
                    let receipt = std::cell::Cell::new(false);
                    let guest = b.unwrap().run_game(
                        || Some(vec![7, 0, 1, 0, 16]),
                        |message| {
                            receipt.set(message == [7, 1, 0, 0]);
                            receipt.get()
                        },
                        Arc::default(),
                    );
                    let check = async {
                        loop {
                            if receipt.get()
                                && room.pads(motion::now(), true, Layout::Classic)
                                    == Some(([0, 16], 2))
                            {
                                break;
                            }
                            tokio::time::sleep(std::time::Duration::from_millis(2)).await;
                        }
                    };
                    futures_util::pin_mut!(serving, guest, check);
                    futures_util::select! {
                        _=serving.fuse()=>panic!("host ended"),
                        _=guest.fuse()=>panic!("guest ended"),
                        _=check.fuse()=>{}
                    }
                })
                .await
                .unwrap();
            });
    }
    #[test]
    fn receiving_one_cartridge_requires_confirmation_and_cannot_repeat() {
        use super::super::{Games, Play};
        let mut g = Games::default();
        for _ in 0..2 {
            g.play = Some(Play::Receive);
            let room = fixture(Service::Receive);
            {
                let mut state = room.inner.lock().unwrap();
                state.seats[0].online = true;
                assert!(!state.accept(0, &[7, 0, 0, 0, 1]));
                assert!(state.accept(0, &[9, 1, 0, 0, 128, 0]));
                let mut data = vec![0; 32768];
                data[0x100..0x102].copy_from_slice(&[0x18, 0xfe]);
                for part in data.chunks(2047) {
                    let mut frame = vec![10];
                    frame.extend_from_slice(part);
                    assert!(state.accept(0, &frame));
                }
            }
            assert!(room.received());
            g.room = Some(room);
            g.tick(motion::now());
            assert!(matches!(g.play, Some(Play::Receive)));
            g.receive_cartridge();
            assert!(matches!(g.play, Some(Play::Nes(_))));
            let mut state = g.room.as_ref().unwrap().inner.lock().unwrap();
            assert!(!state.accept(0, &[9, 1, 0, 0, 128, 0]));
            assert!(state.accept(0, &[7, 0, 1, 0, 8]));
            drop(state);
            assert_eq!(g.personal.len(), 1);
            g.leave();
        }
    }

    #[test]
    #[ignore = "needs BLUEFIN_TEST_SITE and the configured Connect relay"]
    fn live_cartridge() {
        live_transfer("host");
    }
    #[test]
    #[ignore = "requires staged browser and a temporary Connect room"]
    fn live_portable() {
        live_transfer("portable");
    }
    #[test]
    #[ignore = "requires staged browser and a temporary Connect room"]
    fn live_adaptive() {
        live_transfer("adaptive");
    }

    fn live_transfer(kind: &str) {
        use super::super::{Games, Play};
        use std::{
            io::Write,
            process::{Command, Stdio},
            time::{Duration, Instant},
        };
        let mut g = Games::default();
        let room = Room::start(Service::Receive);
        let start = Instant::now();
        let code = loop {
            if let Some(code) = room.inner.lock().unwrap().code.take() {
                break code;
            }
            assert!(start.elapsed() < Duration::from_secs(25), "no invitation");
            std::thread::sleep(Duration::from_millis(10));
        };
        let mut guest = Command::new("node")
            .arg("tests/live-cartridge.mjs")
            .arg(kind)
            .stdin(Stdio::piped())
            .spawn()
            .unwrap();
        guest
            .stdin
            .take()
            .unwrap()
            .write_all(code.as_bytes())
            .unwrap();
        g.room = Some(room);
        g.play = Some(Play::Receive);
        let mut pressed = false;
        let mut released = false;
        loop {
            if start.elapsed() > Duration::from_secs(85) {
                let _ = guest.kill();
                let _ = guest.wait();
                panic!("timed out waiting for phone")
            }
            let r = g.room.as_ref().unwrap();
            if r.received() {
                g.receive_cartridge();
                if kind == "adaptive" {
                    assert!(matches!(g.play, Some(Play::Chip(_) | Play::Display)));
                } else {
                    assert!(
                        matches!(&g.play, Some(Play::Nes(c)) if c.is_portable()==(kind=="portable"))
                    );
                }
                g.tick(motion::now());
            } else if kind == "adaptive" {
                g.tick(motion::now());
                pressed |= g.image.is_some();
                released = true;
            } else if kind == "portable" && released {
                if g.pause.is_none() {
                    g.pause();
                    g.tick(motion::now());
                }
            } else if let Some(([input, _], 1)) = r.pads(motion::now(), true, Layout::Classic) {
                if input == 16 {
                    pressed = true
                }
                if pressed && input == 0 {
                    released = true
                }
            }
            if let Some(status) = guest.try_wait().unwrap() {
                assert!(status.success());
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(pressed && released);
        assert_eq!(g.personal.len(), 1);
        g.leave();
    }

    #[test]
    fn execution_display_and_controller_are_independent() {
        use super::super::{Games, Play};
        let mut g = Games::default();
        let worker = fixture(Service::Display);
        let keypad = fixture(Service::SharedKeypad);
        for room in [&worker, &keypad] {
            room.inner.lock().unwrap().seats[0].online = true;
        }
        g.play = Some(Play::Display);
        g.room = Some(worker);
        g.controller = Some(keypad);
        let mut pixels = [3; 257];
        pixels[42] = 201;
        let w = g.room.as_ref().unwrap().inner.clone();
        let k = g.controller.as_ref().unwrap().inner.clone();
        assert!(w.lock().unwrap().accept(0, &pixels));
        assert!(k.lock().unwrap().accept(0, &[4, 0, 4]));
        g.tick(1.);
        assert_eq!(w.lock().unwrap().status(0).0, [3, 0, 4, 0]);
        assert_eq!(k.lock().unwrap().status(0).0[42], 201);
        assert!(g.image.is_some());
        assert!(!k.lock().unwrap().accept(0, &pixels));
        assert!(!w.lock().unwrap().accept(0, &[4, 0, 1]));
        g.pause();
        g.tick(2.);
        assert!(k.lock().unwrap().accept(0, &[4, 0, 8]));
        g.pause_action(0);
        g.tick(3.);
        assert_eq!(w.lock().unwrap().status(0).0, [3, 0, 0, 0]);
        assert!(g.options().contains(&"Disconnect keypad"));
        assert!(!g.options().contains(&"Invite controller"));
        // A new source can arrive between polling and drawing a frame.
        w.lock().unwrap().disconnect(0);
        w.lock().unwrap().seats[0].online = true;
        picture(g.room.as_ref().unwrap(), 98);
        assert!(g.room.as_ref().unwrap().screen(30.).is_none());
        g.tick(31.);
        assert!(g.controller.is_none());
        assert_eq!(k.lock().unwrap().status(0).0[42], 201);
        g.leave();
        assert!(g.room.is_none() && g.controller.is_none());
    }

    #[test]
    fn timed_keypad_keeps_frame_ids_and_steps_the_vm_once_per_tick() {
        let mut g = Games::default();
        let mut vm = super::super::chip::Machine::new(&[0x12, 0]).unwrap();
        vm.sound = 3;
        g.play = Some(Play::Chip(Box::new(vm)));
        g.room = Some(connected(Service::Keypad));
        let state = g.room.as_ref().unwrap().inner.clone();
        // The same capability hello used by the browser keypad. A legacy
        // peer must still receive a 257-byte picture without this request.
        assert!(state.lock().unwrap().receive(0, &[4, 0, 0]));
        g.tick(1.);
        let frame = state.lock().unwrap().status(0).0;
        assert_eq!(frame.len(), 259);
        assert!(
            state
                .lock()
                .unwrap()
                .receive(0, &[14, frame[257], frame[258], 0, 4])
        );
        g.tick(18.);
        assert!(matches!(&g.play, Some(Play::Chip(vm)) if vm.sound == 2));
        let next = state.lock().unwrap().status(0).0;
        assert_eq!(&frame[..257], &next[..257]);
        assert_ne!(&frame[257..], &next[257..]);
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
    fn numbered_pictures_require_a_capable_keypad() {
        let room = fixture(Service::Keypad);
        assert!(room.inviting());
        let mut state = room.inner.lock().unwrap();
        state.screen = Some([123; 256]);
        state.published = Some(727);
        state.seats[0].online = true;
        assert_eq!(state.status(0).0.len(), 257);
        assert!(!state.accept(0, &[14, 2, 215, 0, 1]));
        assert!(!state.accept(1, &[4, 0, 0]));
        assert!(state.accept(0, &[4, 0, 0]));
        assert_eq!(&state.status(0).0[257..], &727u16.to_be_bytes());
        assert!(state.accept(0, &[14, 2, 215, 0, 1]));
        drop(state);
        assert_eq!(room.timed_keys(), (Some(727), 1));
        assert!(!room.inviting());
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
