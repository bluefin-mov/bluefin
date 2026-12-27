//! One ephemeral Connect channel per guest. The host owns the transport
//! clock. Every browser decodes the media it already has permission to play.
use super::*;
use bluefin_universal::connect::watch;
use futures_util::future::{AbortHandle, Abortable};
use std::rc::Weak;
use wasm_bindgen_futures::{JsFuture, spawn_local};
pub const COUNT: usize = 5;
const VOICE: usize = 2400;
const ACTIONS: [&str; 9] = [
    "power", "dim", "bright", "color", "auto", "reserved", "next", "reverse", "match",
];
type Pose = [f32; 3];

#[derive(Default)]
struct Peer {
    pose: Cell<Option<Pose>>,
    queue: RefCell<[Vec<u8>; COUNT]>,
    echo: Cell<(f64, f64)>,
    move_until: Cell<f64>,
    last_action: Cell<f64>,
}
pub struct Party {
    scene: Weak<Scene>,
    host: bool,
    id: Cell<usize>,
    pub voice: voice::Voice,
    peers: [Peer; COUNT],
    action: Cell<u8>,
    abort: RefCell<Option<AbortHandle>>,
    pace: Cell<f64>,
    last_seek: Cell<f64>,
    latency: Cell<f64>,
    connected: Cell<bool>,
}
fn note(s: &Scene, text: &str) {
    if let Ok(Some(out)) = s.root.query_selector("aside output") {
        out.set_text_content(Some(text))
    }
}
fn input(s: &Scene) -> Option<web_sys::HtmlInputElement> {
    s.root.query_selector("input").ok()??.dyn_into().ok()
}
fn ends(v: &HtmlVideoElement) -> Option<f64> {
    let r = v.seekable();
    r.end(r.length().checked_sub(1)?)
        .ok()
        .filter(|n| n.is_finite())
}
fn clock(v: &HtmlVideoElement) -> (f64, bool) {
    let live = !v.duration().is_finite();
    let t = v.current_time();
    (if live { t - ends(v).unwrap_or(t) } else { t }, live)
}
fn encode(p: Pose, buf: &mut Vec<u8>) {
    for a in p {
        buf.extend_from_slice(&((a * 1000.) as i16).to_le_bytes())
    }
}
fn decode(b: &[u8]) -> Pose {
    let v = |i| i16::from_le_bytes([b[i], b[i + 1]]) as f32 / 1000.;
    [
        v(0).clamp(-2.4, 2.4),
        v(2).clamp(-0.81, 1.36),
        v(4).clamp(-6.3, 6.3),
    ]
}
fn number(b: &[u8]) -> f64 {
    f64::from_le_bytes(b[..8].try_into().unwrap_or_default())
}

impl Party {
    fn current(&self) -> Option<Rc<Scene>> {
        self.scene.upgrade().filter(|s| {
            !s.closed.get()
                && s.party
                    .borrow()
                    .as_deref()
                    .is_some_and(|p| std::ptr::eq(self, p))
        })
    }
    pub fn follower(&self) -> bool {
        !self.host && self.connected.get()
    }
    pub fn figures(&self) -> [Option<Pose>; COUNT] {
        std::array::from_fn(|i| {
            if i == self.id.get() {
                None
            } else {
                self.peers[i].pose.get()
            }
        })
    }
    pub fn stop(&self) {
        self.voice.requesting.set(false);
        self.voice.stop();
        if let Some(h) = self.abort.borrow_mut().take() {
            h.abort()
        }
    }
    fn start(s: &Rc<Scene>, code: Option<String>) {
        let host = code.is_none();
        if s.party.borrow().is_some() {
            return;
        }
        let (handle, cancel) = AbortHandle::new_pair();
        let p = Rc::new(Self {
            scene: Rc::downgrade(s),
            host,
            id: Cell::new(0),
            voice: voice::Voice::new(),
            peers: Default::default(),
            action: Cell::new(0),
            abort: RefCell::new(Some(handle)),
            pace: Cell::new(s.video.playback_rate()),
            last_seek: Cell::new(-5000.),
            latency: Cell::new(0.),
            connected: Cell::new(false),
        });
        *s.party.borrow_mut() = Some(p.clone());
        let _ = s.root.set_attribute("data-connected", "");
        note(
            s,
            if host {
                "Opening a private room…"
            } else {
                "Checking the room and media…"
            },
        );
        let media = format!("{}|{}|{}", s.screen, s.media_title.borrow(),
            if s.video.duration().is_finite() { s.video.duration().round() as i64 } else { 0 });
        spawn_local(async move {
            let open = watch::open(code.as_deref(), &media);
            let Ok(result) = Abortable::new(open, cancel).await else {
                return;
            };
            let Ok(meeting) = result else {
                p.finish(result.err().unwrap_or("Couldn’t open Connect."));
                return;
            };
            let (handle, cancel) = AbortHandle::new_pair();
            p.abort.replace(Some(handle));
            let ended = Abortable::new(p.run(&meeting), cancel).await;
            if ended.is_ok() {
                p.finish(if p.connected.get() {
                    "The host left the room."
                } else {
                    "Couldn’t join. Check the code, open the same title and try again."
                })
            }
            meeting.close().await;
        });
    }
    fn finish(&self, msg: &str) {
        if let Some(s) = self.current() {
            leave(&s);
            let _ = s.root.set_attribute("data-party", "");
            note(&s, msg);
        }
    }
    async fn run(self: &Rc<Self>, meeting: &watch::Meeting) {
        if let Some(code) = meeting.invitation() {
            if let Some(s) = self.current() {
                if let Some(i) = input(&s) {
                    i.set_value(&code);
                    i.set_read_only(true)
                }
                let _ = s.root.set_attribute("data-owner", "");
                note(&s, "Share this code privately. It works until you leave.");
            }
            while self.current().is_some() {
                match meeting.channel().await {
                    Ok(channel) => {
                        let Some(slot) = (1..COUNT).find(|i| self.peers[*i].pose.get().is_none())
                        else {
                            continue;
                        };
                        self.peers[slot].pose.set(Some([0., 0., 0.]));
                        self.peers[slot].queue.replace(Default::default());
                        self.connected.set(true);
                        self.count();
                        let p = self.clone();
                        spawn_local(async move {
                            p.exchange(channel, slot).await;
                            p.peers[slot].pose.set(None);
                            p.count();
                        });
                    }
                    Err(_) => host::delay(180).await,
                }
            }
        } else if let Ok(channel) = meeting.channel().await {
            self.exchange(channel, 0).await;
        }
    }
    async fn exchange(&self, channel: watch::Channel, slot: usize) {
        channel
            .run(|| self.send(slot), |b| self.recv(slot, b))
            .await;
    }
    fn count(&self) {
        let Some(s) = self.current() else { return };
        let n = 1 + self.figures().iter().flatten().count();
        if self.host && n == 1 {
            self.voice.requesting.set(false);
            self.voice.mic.borrow_mut().take();
            let _ = s.root.remove_attribute("data-speaking");
        }
        let _ = s.root.set_attribute("data-count", &n.to_string());
        if let Some(b) = s.button("party") {
            b.set_text_content(Some(&format!("Together · {n}")))
        }
        note(
            &s,
            if self.host {
                "You control playback. Everyone can walk and adjust the room."
            } else {
                "Following the host. Tap Closer or Step back to move around."
            },
        );
        s.wake();
    }
    pub fn speak(&self, samples: &[u8]) {
        self.queue(self.id.get(), samples);
    }
    fn queue(&self, speaker: usize, samples: &[u8]) {
        for (i, p) in self.peers.iter().enumerate() {
            if i == speaker || i == self.id.get() || p.pose.get().is_none() {
                continue;
            }
            let mut v = p.queue.borrow_mut();
            let out = &mut v[speaker];
            if out.len() + samples.len() > VOICE {
                out.clear()
            }
            out.extend_from_slice(samples);
        }
    }
    fn send(&self, slot: usize) -> Option<(Vec<u8>, u64)> {
        let s = self.current()?;
        let p = &self.peers[slot];
        let mut bytes = Vec::with_capacity(96);
        let [x, _, z] = s.eye.get();
        let own = [x, z, s.look.get()[0] % std::f32::consts::TAU];
        let now = motion::now();
        if self.peers[self.id.get()].pose.replace(Some(own)) != Some(own) {
            for peer in &self.peers {
                peer.move_until.set(now + 320.)
            }
        }
        if self.host {
            let (position, live) = clock(&s.video);
            let (echo, at) = p.echo.get();
            bytes.extend([
                slot as u8,
                s.kind.get() as u8,
                s.backlight() as u8,
                s.video.paused() as u8,
                live as u8,
            ]);
            bytes.extend(s.lamp.get().map(|f| (f * 255.).round() as u8));
            bytes.extend_from_slice(&position.to_le_bytes());
            bytes.extend_from_slice(&s.video.playback_rate().to_le_bytes());
            bytes.extend_from_slice(&(if echo > 0. { echo + now - at } else { 0. }).to_le_bytes());
            for a in &self.peers {
                bytes.push(a.pose.get().is_some() as u8);
                encode(a.pose.get().unwrap_or_default(), &mut bytes)
            }
        } else {
            encode(own, &mut bytes);
            bytes.extend_from_slice(&now.to_le_bytes());
            bytes.push(self.action.take());
        }
        let mut talking = false;
        for (j, q) in p.queue.borrow_mut().iter_mut().enumerate() {
            if q.is_empty() {
                continue;
            }
            talking = true;
            bytes.push(j as u8);
            bytes.extend_from_slice(&(q.len() as u16).to_le_bytes());
            bytes.append(q);
        }
        if talking {
            p.move_until.set(now + 400.)
        }
        Some((
            bytes,
            if self.voice.mic.borrow().is_some() || talking {
                37
            } else if now < p.move_until.get() {
                53
            } else {
                180
            },
        ))
    }

    fn recv(&self, slot: usize, mut b: &[u8]) -> bool {
        let Some(s) = self.current() else {
            return false;
        };
        let mut changed = false;
        let now = motion::now();
        if self.host {
            if b.len() < 15 {
                return false;
            }
            let p = &self.peers[slot];
            let pose = Some(decode(b));
            changed = p.pose.replace(pose) != pose;
            if changed {
                for peer in &self.peers {
                    peer.move_until.set(now + 250.)
                }
            }
            let sent = number(&b[6..]);
            if !sent.is_finite() {
                return false;
            }
            p.echo.set((sent, now));
            if b[14] != 0 && now - p.last_action.get() > 150. {
                if let Some(key) = ACTIONS.get(b[14] as usize - 1) {
                    s.shared(key);
                    p.last_action.set(now);
                    changed = true
                }
            }
            b = &b[15..];
        } else {
            if b.len() < 33 + COUNT * 7
                || !(1..COUNT).contains(&(b[0] as usize))
                || b[1] as usize >= if s.screen { TELEVISIONS.len() } else { 10 }
            {
                return false;
            }
            let (pos, rate, echo) = (number(&b[9..]), number(&b[17..]), number(&b[25..]));
            if !pos.is_finite()
                || !(-86400.0..=31_536_000.).contains(&pos)
                || !(0.25..=4.).contains(&rate)
            {
                return false;
            }
            let first = !self.connected.replace(true);
            self.id.set(b[0] as usize);
            if first {
                changed = true;
                let x = [0., 0.64, -0.64, 1.21, -1.21][self.id.get()];
                s.eye.set([x, 1.278, 0.52]);
                s.look.set([(-x / 2.11).atan(), 0.]);
                let _ = s.root.remove_attribute("data-party");
                if let Some(i) = input(&s) {
                    i.set_value("")
                }
            }
            let light = [5, 6, 7, 8].map(|i| b[i] as f32 / 255.);
            changed |= s.lamp.replace(light) != light;
            // Byte 2 is reserved for older peers. Each viewer sets their own brightness.
            let selected = catalog::canonical(s.screen, b[1] as usize);
            changed |= s.kind.replace(selected) != selected;
            if echo > 0. && echo < now {
                let sample = ((now - echo) / 2000.).min(0.65);
                let old = self.latency.get();
                self.latency.set(if old == 0. {
                    sample
                } else {
                    old * 0.85 + sample * 0.15
                });
            }
            self.sync(&s, pos, rate, b[3] != 0, b[4] != 0);
            b = &b[33..];
            let mut roster = first;
            for (i, p) in self.peers.iter().enumerate() {
                let new = if i != self.id.get() && b[0] != 0 {
                    Some(decode(&b[1..]))
                } else {
                    None
                };
                if i != self.id.get() {
                    let old = p.pose.replace(new);
                    changed |= new != old;
                    roster |= old.is_some() != new.is_some();
                }
                b = &b[7..];
            }
            if roster {
                self.count()
            }
        }
        let mut seen = [false; COUNT];
        while !b.is_empty() {
            if b.len() < 3 {
                return false;
            }
            let id = b[0] as usize;
            let n = u16::from_le_bytes([b[1], b[2]]) as usize;
            if id >= COUNT
                || seen[id]
                || n == 0
                || n > VOICE
                || b.len() < 3 + n
                || id == self.id.get()
                || (self.host && slot != id)
            {
                return false;
            }
            seen[id] = true;
            let samples = &b[3..3 + n];
            self.voice.listen(id, samples);
            if self.host {
                self.queue(id, samples)
            }
            b = &b[3 + n..];
        }
        if changed {
            s.sync();
            s.wake()
        }
        true
    }
    fn sync(&self, s: &Scene, pos: f64, rate: f64, paused: bool, live: bool) {
        let v = &s.video;
        if paused != v.paused() && !v.ended() {
            host::presentation::toggle(v)
        }
        let Some(end) = ends(v) else { return };
        let target = if live {
            end + pos
        } else {
            pos + if paused {
                0.
            } else {
                rate * self.latency.get()
            }
        };
        let target = target.clamp(0., end.max(0.));
        let delta = target - v.current_time();
        let now = motion::now();
        if (paused && delta.abs() > 0.076 || delta.abs() > 0.47)
            && !v.seeking()
            && now - self.last_seek.get() > 850.
        {
            v.set_current_time(target);
            self.last_seek.set(now)
        }
        let adjust = if paused || delta.abs() < 0.065 || delta.abs() > 0.47 {
            0.
        } else {
            (delta * 0.18).clamp(-0.047, 0.047)
        };
        if (v.playback_rate() - rate - adjust).abs() > 0.004 {
            v.set_playback_rate((rate + adjust).clamp(0.25, 4.))
        }
    }
}

pub fn leave(s: &Scene) {
    if let Some(p) = s.party.borrow_mut().take() {
        p.stop();
        if !p.host {
            s.video.set_playback_rate(p.pace.get());
            let _ = s.tx.unbounded_send(Command::Restore);
        }
    }
    for attr in [
        "data-connected",
        "data-owner",
        "data-count",
        "data-speaking",
    ] {
        let _ = s.root.remove_attribute(attr);
    }
    if let Some(b) = s.button("party") {
        b.set_text_content(Some("Together"))
    }
    if let Some(i) = input(s) {
        i.set_value("");
        i.set_read_only(false)
    }
    note(s, "");
    s.sync();
    s.wake();
}

pub fn action(s: &Rc<Scene>, key: &str) -> bool {
    match key {
        "party" => {
            let _ = s.root.toggle_attribute("data-party");
        }
        "host" => Party::start(s, None),
        "join" => {
            if let Some(i) = input(s) {
                Party::start(s, Some(i.value()))
            }
        }
        "copy" => {
            if let Some(i) = input(s) {
                i.select();
                if let Some(w) = web_sys::window() {
                    let weak = Rc::downgrade(s);
                    let promise = w.navigator().clipboard().write_text(&i.value());
                    spawn_local(async move {
                        if let Some(s) = weak.upgrade() {
                            note(
                                &s,
                                if JsFuture::from(promise).await.is_ok() {
                                    "Copied. Send the private code to your guests."
                                } else {
                                    "Select and copy the code above."
                                },
                            );
                        }
                    });
                }
            }
        }
        "leave" => leave(s),
        "mic" => {
            if let Some(p) = s.party.borrow().clone() {
                if p.voice.mic.borrow_mut().take().is_some() {
                    for peer in &p.peers {
                        peer.queue.borrow_mut()[p.id.get()].clear()
                    }
                    let _ = s.root.remove_attribute("data-speaking");
                    note(s, "Microphone off.");
                } else if !p.voice.requesting.replace(true) {
                    note(s, "Waiting for microphone permission…");
                    spawn_local(async move {
                        let mic = p.voice.open(Rc::downgrade(&p)).await;
                        p.voice.requesting.set(false);
                        if let Some(s) = p.current() {
                            if p.host && p.figures().iter().flatten().count() == 0 {
                                return;
                            }
                            if let Ok(m) = mic {
                                p.voice.mic.replace(Some(m));
                                let _ = s.root.set_attribute("data-speaking", "");
                                note(&s, "Microphone on. Tap Mic on to mute.");
                            } else {
                                note(&s, "Microphone unavailable. You can still listen.")
                            }
                        }
                    });
                }
            }
        }
        _ => {
            if let Some(p) = s.party.borrow().as_ref().filter(|p| p.follower()) {
                if let Some(i) = ACTIONS.iter().position(|a| *a == key) {
                    p.action.set((i + 1) as u8);
                    return true;
                }
            }
            return false;
        }
    }
    true
}
