//! One playback lifecycle for desktop and WASM. Mutation responses are drained
//! before scoped cleanup; browsing cancellation never kills playback reporting.
use crate::{
    playback::{self, Plan, Platform, QueueRun, Selection},
    protocol::{self, Item, Result, Session},
};
use bluefin_contract::QueueState;
use futures_util::task::AtomicWaker;
#[cfg(not(target_arch = "wasm32"))]
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, mpsc};
#[cfg(not(target_arch = "wasm32"))]
#[derive(Default)]
struct Preparation {
    generation: u64,
    cancel: Option<Arc<AtomicBool>>,
}
pub(crate) mod decision;
use decision::{Retirement, retire};

/// Identity only. No decoder, connection or other authority escapes in a snapshot.
/// Keeping the old identity alive prevents address reuse during asynchronous close.
#[derive(Clone, Default)]
pub(crate) struct OutputId(Arc<()>);
impl OutputId {
    fn matches(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}
#[derive(Clone, Default)]
pub struct Status {
    pub(crate) output: OutputId,
    /// One immutable plan per decoder. Snapshots retain metadata, never an output permit.
    pub plan: Option<Arc<Plan>>,
    pub quality: playback::Quality,
    pub position: f64,
    pub duration: f64,
    pub paused: bool,
    pub busy: bool,
    pub finished: bool,
    /// Set only after clean end-of-stream and acknowledged lease retirement.
    pub natural_completion: bool,
    pub message: String,
    pub cleanup_acknowledged: bool,
    pub revoked: bool,
}
pub enum Command {
    Play(Box<Item>, Selection, Option<(QueueState, usize)>),
    Pause(bool),
    Seek(f64),
    Volume(f64),
    #[cfg(not(target_arch = "wasm32"))]
    ReduceCenter(String, f64),
    LeadVocal(String, Option<u8>),
    Stop,
    /// Per-command receipt; a previous cleanup flag cannot acknowledge this stop.
    StopReceipt(mpsc::Sender<Result<()>>),
    /// Retire this player owner while retaining its separately saved library grant.
    ParkReceipt(mpsc::Sender<Result<()>>),
    Logout,
}
struct Request {
    command: Command,
    output: OutputId,
    edition: Option<String>,
}
pub struct Service {
    parked: std::sync::atomic::AtomicBool,
    tx: mpsc::Sender<Request>,
    wake: Arc<AtomicWaker>,
    pub status: Arc<Mutex<Status>>,
    #[cfg(not(target_arch = "wasm32"))]
    kill: Arc<Mutex<Option<Arc<crate::player::Player>>>>,
    #[cfg(not(target_arch = "wasm32"))]
    preparation: Arc<Mutex<Preparation>>,
}
impl Service {
    pub fn start(
        session: Session,
        fixture: bool,
        peer: Option<(String, std::net::SocketAddr)>,
    ) -> Self {
        Self::make(session, fixture, peer, false)
    }
    /// A canceled sign-in may still mint a token. Retire only that session,
    /// without touching the newer account's player or worker namespace.
    pub fn revoke_only(session: Session) -> Self {
        Self::make(session, false, None, true)
    }
    fn make(
        session: Session,
        fixture: bool,
        peer: Option<(String, std::net::SocketAddr)>,
        revoke_only: bool,
    ) -> Self {
        let (tx, rx) = mpsc::channel();
        let wake = Arc::new(AtomicWaker::new());
        let status = Arc::new(Mutex::new(Status::default()));
        #[cfg(not(target_arch = "wasm32"))]
        let kill = Arc::new(Mutex::new(None));
        #[cfg(not(target_arch = "wasm32"))]
        let preparation = Arc::new(Mutex::new(Preparation::default()));
        let task = run(
            session,
            fixture,
            peer,
            revoke_only,
            (rx, wake.clone()),
            status.clone(),
            #[cfg(not(target_arch = "wasm32"))]
            NativeOutputs {
                kill: kill.clone(),
                preparation: preparation.clone(),
            },
        );
        #[cfg(not(target_arch = "wasm32"))]
        {
            static RT: std::sync::OnceLock<tokio::runtime::Runtime> = std::sync::OnceLock::new();
            RT.get_or_init(|| tokio::runtime::Runtime::new().unwrap())
                .spawn(task);
        }
        #[cfg(target_arch = "wasm32")]
        wasm_bindgen_futures::spawn_local(task);
        Self {
            parked: std::sync::atomic::AtomicBool::new(false),
            tx,
            wake,
            status,
            #[cfg(not(target_arch = "wasm32"))]
            kill,
            #[cfg(not(target_arch = "wasm32"))]
            preparation,
        }
    }
    pub fn send(&self, command: Command) {
        self.dispatch(command, None);
    }
    /// Replay may have no current backend to recover the original edition from.
    pub fn play_edition(&self, item: Item, selection: Selection, edition: String) {
        self.dispatch(
            Command::Play(Box::new(item), selection, None),
            Some(edition),
        );
    }
    fn dispatch(&self, command: Command, edition: Option<String>) {
        if matches!(&command, Command::ParkReceipt(_)) {
            self.parked
                .store(true, std::sync::atomic::Ordering::Release);
        }
        if matches!(
            &command,
            Command::Play(..)
                | Command::Stop
                | Command::StopReceipt(_)
                | Command::ParkReceipt(_)
                | Command::Logout
        ) {
            #[cfg(not(target_arch = "wasm32"))]
            {
                // This gate only protects local publication/cancellation. It
                // never spans a synchronous decoder or network operation.
                let mut preparing = self.preparation.lock().unwrap();
                preparing.generation = preparing.generation.wrapping_add(1);
                if let Some(cancel) = &preparing.cancel {
                    cancel.store(true, Ordering::Release);
                }
                let player = self.kill.lock().unwrap().clone();
                if let Some(player) = player {
                    player.stop();
                }
            }
            {
                let mut status = self.status.lock().unwrap();
                status.output = OutputId::default();
                status.natural_completion = false;
                if matches!(&command, Command::Play(..)) {
                    status.busy = true;
                }
                // Track numbers belong to one edition. Capture it before the
                // worker retires the plan, even for a caption-off request.
                let edition = edition.or_else(|| match (&command, &status.plan) {
                    (Command::Play(item, selection, _), Some(plan))
                        if item.id == plan.item.id
                            && !plan.live
                            && (selection.audio.is_some() || selection.subtitle.is_some()) =>
                    {
                        Some(plan.media_source.clone())
                    }
                    _ => None,
                });
                let _ = self.tx.send(Request {
                    command,
                    output: status.output.clone(),
                    edition,
                });
            }
            self.wake.wake();
            #[cfg(target_arch = "wasm32")]
            web::interrupt_media();
            return;
        }
        let output = self.status.lock().unwrap().output.clone();
        let _ = self.tx.send(Request {
            command,
            output,
            edition,
        });
        self.wake.wake();
    }
    pub fn park(&self) -> mpsc::Receiver<Result<()>> {
        let (tx, rx) = mpsc::channel();
        self.send(Command::ParkReceipt(tx));
        rx
    }
    pub fn natural_completion(&self) -> bool {
        self.status.lock().unwrap().natural_completion
    }
    pub fn finished(&self) -> bool {
        self.status.lock().unwrap().finished
    }
    pub fn paused(&self) -> bool {
        self.status.lock().unwrap().paused
    }
    pub fn has_plan(&self) -> bool {
        self.status.lock().unwrap().plan.is_some()
    }
    pub fn snapshot(&self) -> Status {
        self.status.lock().unwrap().clone()
    }
}
impl Drop for Service {
    fn drop(&mut self) {
        if !self.finished() && !self.parked.load(std::sync::atomic::Ordering::Acquire) {
            self.send(Command::Logout);
        }
    }
}
#[derive(Default)]
struct Sample {
    quality: playback::Quality,
    position: f64,
    duration: f64,
    paused: bool,
    loaded: bool,
    eof: bool,
    failed: bool,
    error: Option<String>,
}
struct Backend {
    #[cfg(target_arch = "wasm32")]
    owner: wasm_bindgen::JsValue,
    #[cfg(not(target_arch = "wasm32"))]
    player: Arc<crate::player::Player>,
}
struct StartupFailure {
    message: String,
    retired: bool,
}
#[cfg(target_arch = "wasm32")]
impl StartupFailure {
    fn unconfirmed(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            retired: false,
        }
    }
}
impl Backend {
    async fn start(
        session: &Session,
        plan: &Arc<Plan>,
        fixture: bool,
        peer: Option<(String, std::net::SocketAddr)>,
        #[cfg(not(target_arch = "wasm32"))] cancellation: Arc<AtomicBool>,
    ) -> std::result::Result<Self, StartupFailure> {
        #[cfg(not(target_arch = "wasm32"))]
        {
            let _ = fixture;
            Ok(Self {
                player: Arc::new(
                    crate::player::Player::start_with_cancellation(
                        session.clone(),
                        plan.clone(),
                        peer,
                        cancellation,
                    )
                    .map_err(|error| StartupFailure {
                        message: error.message,
                        retired: error.retired,
                    })?,
                ),
            })
        }
        #[cfg(target_arch = "wasm32")]
        {
            let _ = peer;
            let mesh = crate::mesh::is_mesh(&session.token);
            let authorization = if mesh {
                String::new()
            } else {
                protocol::authorization(&session.token).map_err(StartupFailure::unconfirmed)?
            };
            let owner = web::start_media(
                session.base.as_str(),
                &authorization,
                &serde_json::to_string(plan.as_ref())
                    .map_err(|_| StartupFailure::unconfirmed("Invalid playback plan"))?,
                fixture,
                mesh.then(|| session.token.clone()),
                crate::mesh::payload_rate(&session.token)
                    .map(|bps| crate::playback::relay_budget(Some(bps)) as u32),
            )
            .await
            .map_err(|cause| {
                let retired =
                    js_sys::Reflect::get(&cause, &wasm_bindgen::JsValue::from_str("retired"))
                        .ok()
                        .and_then(|value| value.as_bool())
                        .unwrap_or(false);
                StartupFailure {
                    message: "Browser media preparation failed or was canceled".into(),
                    retired,
                }
            })?;
            Ok(Self { owner })
        }
    }
    fn sample(&self) -> Sample {
        #[cfg(not(target_arch = "wasm32"))]
        {
            let s = self.player.snapshot();
            Sample {
                quality: s.quality,
                position: s.position,
                duration: s.duration,
                paused: s.paused,
                loaded: s.loaded,
                eof: s.eof,
                failed: s.failed,
                error: s.error,
            }
        }
        #[cfg(target_arch = "wasm32")]
        {
            let value: serde_json::Value =
                serde_json::from_str(&web::sample_media(&self.owner)).unwrap_or_default();
            Sample {
                quality: serde_json::from_value(value["quality"].clone()).unwrap_or_default(),
                position: value["position"].as_f64().unwrap_or(0.0),
                duration: value["duration"].as_f64().unwrap_or(0.0),
                paused: value["paused"].as_bool().unwrap_or(true),
                loaded: value["loaded"].as_bool().unwrap_or(false),
                eof: value["eof"].as_bool().unwrap_or(false),
                failed: value["failed"].as_bool().unwrap_or(false),
                error: value["error"].as_str().map(str::to_owned),
            }
        }
    }
    fn control(&self, kind: &str, value: f64) -> Result<()> {
        #[cfg(not(target_arch = "wasm32"))]
        {
            use crate::mpv::Command;
            self.player.command(match kind {
                "pause" => Command::Pause(value != 0.0),
                "seek" => Command::Seek(value),
                "volume" => Command::Volume(value),
                "reduce-center" => Command::ReduceCenter(value),
                _ => return Err("Invalid player command".into()),
            });
            Ok(())
        }
        #[cfg(target_arch = "wasm32")]
        web::control_media(&self.owner, kind, value)
            .map_err(|_| "Browser media command failed".into())
    }
    async fn stop(self) -> Result<()> {
        #[cfg(not(target_arch = "wasm32"))]
        {
            self.player.stop();
            for _ in 0..120 {
                if self.player.stopped() {
                    return self.player.cleanup_receipt();
                }
                delay().await;
            }
            Err("Native decoder/bridge retirement not acknowledged".into())
        }
        #[cfg(target_arch = "wasm32")]
        {
            web::stop_media(Some(self.owner))
                .await
                .map(|_| ())
                .map_err(|_| "Media-worker cleanup was not acknowledged".into())
        }
    }
}
mod progress;

struct Active {
    output: OutputId,
    plan: Arc<Plan>,
    backend: Backend,
    started: bool,
    attempted_start: bool,
    position: f64,
    queue: Option<QueueRun>,
    progress: progress::Reports,
}
async fn close(session: &Session, active: Active) -> Result<()> {
    let stopped = active.backend.stop().await;
    // An attempted start can reach the server despite a lost response. Always
    // send a scoped stop report, then release resources, retaining both failures.
    let report = playback::report(session, &active.plan, "stopped", active.position, true).await;
    let release = playback::release(session, &active.plan).await;
    stopped.and(report).and(release)
}
#[cfg(not(target_arch = "wasm32"))]
struct NativeOutputs {
    kill: Arc<Mutex<Option<Arc<crate::player::Player>>>>,
    preparation: Arc<Mutex<Preparation>>,
}
async fn run(
    session: Session,
    fixture: bool,
    peer: Option<(String, std::net::SocketAddr)>,
    revoke_only: bool,
    (mut rx, wake): (mpsc::Receiver<Request>, Arc<AtomicWaker>),
    state: Arc<Mutex<Status>>,
    #[cfg(not(target_arch = "wasm32"))] outputs: NativeOutputs,
) {
    #[cfg(not(target_arch = "wasm32"))]
    let NativeOutputs { kill, preparation } = outputs;
    #[cfg(not(target_arch = "wasm32"))]
    let platform = Platform::Native;
    #[cfg(target_arch = "wasm32")]
    let platform = Platform::Browser;
    let mut incoming = None;
    let mut active: Option<Active> = None;
    let mut queued = None;
    let mut logout = revoke_only;
    let mut park = false;
    let mut receipts: Vec<mpsc::Sender<Result<()>>> = Vec::new();
    let mut cleanup_result: Result<()> = Ok(());
    loop {
        let mut stop = false;
        let mut prepared: Option<Plan> = None;
        while let Some(Request {
            command,
            output: request,
            edition,
        }) = incoming.take().or_else(|| rx.try_recv().ok())
        {
            if matches!(
                &command,
                Command::Play(..)
                    | Command::Stop
                    | Command::StopReceipt(_)
                    | Command::Logout
                    | Command::ParkReceipt(_)
            ) && let Some(retired) = prepared.take()
            {
                let _ = playback::release(&session, &retired).await;
            }
            match command {
                Command::Play(item, selection, queue) => {
                    queued = Some((
                        request,
                        *item,
                        selection,
                        edition,
                        queue.and_then(|(q, i)| {
                            QueueRun::new(q, i, uuid::Uuid::new_v4().as_u128() as u64)
                        }),
                    ));
                    stop = true;
                }
                Command::Stop => {
                    queued = None;
                    stop = true;
                }
                Command::ParkReceipt(receipt) => {
                    receipts.push(receipt);
                    queued = None;
                    stop = true;
                    park = true;
                }
                Command::StopReceipt(receipt) => {
                    receipts.push(receipt);
                    queued = None;
                    stop = true;
                }
                Command::Logout => {
                    queued = None;
                    stop = true;
                    logout = true;
                }
                Command::Pause(paused) => {
                    if let Some(a) = &mut active {
                        if let Err(e) = a.backend.control("pause", if paused { 1.0 } else { 0.0 }) {
                            state.lock().unwrap().message = e;
                        }
                        a.progress.flush();
                    }
                }
                Command::Seek(position) => {
                    if let Some(a) = &mut active {
                        if a.plan.live {
                            state.lock().unwrap().message =
                                "Live stream has no seekable archive".into();
                        } else if let Err(e) = a
                            .backend
                            .control("seek", (position - a.plan.offset).max(0.0))
                        {
                            state.lock().unwrap().message = e;
                        }
                        a.progress.flush();
                    }
                }
                #[cfg(not(target_arch = "wasm32"))]
                Command::ReduceCenter(owner, amount) => {
                    if let Some(a) = &active
                        && a.plan.play_session == owner
                        && a.plan.item.kind == "Audio"
                        && amount.is_finite()
                    {
                        let _ = a.backend.control("reduce-center", amount.clamp(0.0, 1.0));
                    }
                }
                Command::LeadVocal(owner, level) => {
                    if !stop
                        && !fixture
                        && let Some(a) = &active
                        && a.plan.play_session == owner
                        && a.plan.item.kind == "Audio"
                        && a.plan.sing.as_ref().map(|mix| mix.0) != level
                    {
                        state.lock().unwrap().busy = true;
                        let result = match level {
                            Some(level) => playback::vocal_mix(&session, &a.plan, level).await,
                            None => {
                                match playback::negotiate(
                                    &session,
                                    a.plan.item.clone(),
                                    Selection::default(),
                                    platform,
                                )
                                .await
                                {
                                    Ok(original)
                                        if original.media_source != a.plan.media_source =>
                                    {
                                        let _ = playback::release(&session, &original).await;
                                        Err("The original recording changed".into())
                                    }
                                    result => result,
                                }
                            }
                        };
                        state.lock().unwrap().busy = false;
                        match result {
                            Ok(mut plan) => {
                                let clock = a.backend.sample();
                                plan.selection.position = clock.position + a.plan.offset;
                                plan.selection.start_paused = clock.paused;
                                queued = Some((
                                    a.output.clone(),
                                    plan.item.clone(),
                                    plan.selection,
                                    None,
                                    a.queue.clone(),
                                ));
                                prepared = Some(plan);
                                stop = true;
                            }
                            Err(_) => {
                                state.lock().unwrap().message =
                                    "This mix is unavailable. The current audio is unchanged."
                                        .into()
                            }
                        }
                    }
                }
                Command::Volume(value) => {
                    if let Some(a) = &active {
                        let _ = a.backend.control("volume", value);
                    }
                }
            }
        }
        if stop && active.is_none() && queued.is_none() {
            state.lock().unwrap().busy = false;
        }
        if stop && let Some(a) = active.take() {
            state.lock().unwrap().busy = true;
            let result = close(&session, a).await;
            cleanup_result = result.clone();
            let mut s = state.lock().unwrap();
            s.plan = None;
            s.quality = Default::default();
            s.cleanup_acknowledged = result.is_ok();
            s.busy = false;
            s.message = match result {
                Ok(()) => "Playback cleanup acknowledged".into(),
                Err(e) => e,
            };
            #[cfg(not(target_arch = "wasm32"))]
            {
                *kill.lock().unwrap() = None;
            }
        }
        if logout {
            #[cfg(target_arch = "wasm32")]
            if !revoke_only && active.is_none() && web::stop_media(None).await.is_err() {
                cleanup_result = Err("Media-worker cleanup was not acknowledged".into());
                state.lock().unwrap().message = "Media-worker cleanup was not acknowledged".into();
                state.lock().unwrap().cleanup_acknowledged = false;
            }
            let revoked = protocol::request(
                &session.base,
                &session.token,
                "POST",
                "Sessions/Logout",
                &[],
                None,
            )
            .await
            .is_ok();
            let mut s = state.lock().unwrap();
            s.revoked = revoked;
            s.busy = false;
            s.finished = true;
            if !revoked {
                s.message
                    .push_str("; server session revocation was not acknowledged");
            } else {
                s.message
                    .push_str("; server session revocation acknowledged");
            }
            for receipt in receipts.drain(..) {
                let _ = receipt.send(cleanup_result.clone());
            }
            return;
        }
        if park {
            let mut status = state.lock().unwrap();
            status.finished = true;
            status.busy = false;
            status.cleanup_acknowledged = cleanup_result.is_ok();
            for receipt in receipts.drain(..) {
                let _ = receipt.send(cleanup_result.clone());
            }
            return;
        }
        if active.is_none()
            && let Some((output, item, selection, edition, queue)) = queued.take()
        {
            #[cfg(not(target_arch = "wasm32"))]
            let generation = preparation.lock().unwrap().generation;
            if !state.lock().unwrap().output.matches(&output) {
                if let Some(plan) = prepared {
                    cleanup_result = playback::release(&session, &plan).await;
                }
                continue;
            }
            {
                let mut s = state.lock().unwrap();
                s.busy = true;
                s.cleanup_acknowledged = false;
                s.natural_completion = false;
                s.message = "Negotiating PlaybackInfo".into();
            }
            #[cfg(target_arch = "wasm32")]
            let attempt = web::media_revision();
            let negotiated = match prepared {
                Some(plan) => Ok(plan),
                None => {
                    playback::negotiate_edition(
                        &session,
                        item,
                        selection,
                        platform,
                        edition.as_deref(),
                    )
                    .await
                }
            };
            match negotiated {
                Ok(plan) => {
                    #[cfg(not(target_arch = "wasm32"))]
                    let cancellation = {
                        let mut pending = preparation.lock().unwrap();
                        let cancel = Arc::new(AtomicBool::new(pending.generation != generation));
                        pending.cancel = Some(cancel.clone());
                        cancel
                    };
                    // Stop/account replacement arriving during preparation cannot
                    // publish a backend or sequence another item.
                    let commands: Vec<_> = rx.try_iter().collect();
                    let mut canceled = !state.lock().unwrap().output.matches(&output);
                    #[cfg(not(target_arch = "wasm32"))]
                    {
                        canceled |= cancellation.load(Ordering::Acquire);
                    }
                    for Request {
                        command,
                        output: request,
                        edition,
                    } in commands
                    {
                        match command {
                            Command::Logout => {
                                logout = true;
                                canceled = true;
                                queued = None;
                            }
                            Command::Stop => {
                                canceled = true;
                                queued = None;
                            }
                            Command::ParkReceipt(receipt) => {
                                receipts.push(receipt);
                                canceled = true;
                                queued = None;
                                park = true;
                            }
                            Command::StopReceipt(receipt) => {
                                receipts.push(receipt);
                                canceled = true;
                                queued = None;
                            }
                            Command::Play(i, s, q) => {
                                canceled = true;
                                queued = Some((
                                    request,
                                    *i,
                                    s,
                                    edition,
                                    q.and_then(|(q, i)| {
                                        QueueRun::new(q, i, uuid::Uuid::new_v4().as_u128() as u64)
                                    }),
                                ));
                            }
                            _ => {}
                        }
                    }
                    if canceled {
                        #[cfg(not(target_arch = "wasm32"))]
                        {
                            preparation.lock().unwrap().cancel = None;
                        }
                        let released = playback::release(&session, &plan).await;
                        cleanup_result = released.clone();
                        let mut s = state.lock().unwrap();
                        s.busy = false;
                        s.cleanup_acknowledged = released.is_ok();
                        s.message = if released.is_ok() {
                            "Canceled preparation cleanup acknowledged".into()
                        } else {
                            "Canceled preparation cleanup was not acknowledged".into()
                        };
                    } else {
                        let plan = Arc::new(plan);
                        match Backend::start(
                            &session,
                            &plan,
                            fixture,
                            peer.clone(),
                            #[cfg(not(target_arch = "wasm32"))]
                            cancellation.clone(),
                        )
                        .await
                        {
                            Ok(backend) => {
                                #[cfg(not(target_arch = "wasm32"))]
                                let admitted = {
                                    let mut pending = preparation.lock().unwrap();
                                    pending.cancel = None;
                                    let mut status = state.lock().unwrap();
                                    if status.output.matches(&output)
                                        && pending.generation == generation
                                        && !cancellation.load(Ordering::Acquire)
                                    {
                                        *kill.lock().unwrap() = Some(backend.player.clone());
                                        status.plan = Some(plan.clone());
                                        status.message = "Prepared playback".into();
                                        true
                                    } else {
                                        false
                                    }
                                };
                                #[cfg(target_arch = "wasm32")]
                                let admitted = {
                                    let mut status = state.lock().unwrap();
                                    if status.output.matches(&output) {
                                        status.plan = Some(plan.clone());
                                        status.message = "Prepared playback".into();
                                        true
                                    } else {
                                        false
                                    }
                                };
                                if admitted {
                                    active = Some(Active {
                                        output,
                                        plan,
                                        backend,
                                        started: false,
                                        attempted_start: false,
                                        position: selection.position,
                                        queue,
                                        progress: progress::Reports::default(),
                                    });
                                } else {
                                    let stopped = backend.stop().await;
                                    let released = playback::release(&session, &plan).await;
                                    let mut status = state.lock().unwrap();
                                    cleanup_result = stopped.and(released);
                                    status.cleanup_acknowledged = cleanup_result.is_ok();
                                    status.message = if status.cleanup_acknowledged {
                                        "Canceled preparation cleanup acknowledged".into()
                                    } else {
                                        "Canceled preparation cleanup was not acknowledged".into()
                                    };
                                }
                            }
                            Err(e) => {
                                #[cfg(not(target_arch = "wasm32"))]
                                {
                                    preparation.lock().unwrap().cancel = None;
                                }
                                let released = playback::release(&session, &plan).await;
                                cleanup_result = if e.retired {
                                    released.clone()
                                } else {
                                    Err(e.message.clone())
                                };
                                let mut s = state.lock().unwrap();
                                s.cleanup_acknowledged = e.retired && released.is_ok();
                                s.message = if released.is_ok() {
                                    e.message
                                } else {
                                    format!("{}; resource cleanup was not acknowledged", e.message)
                                };
                            }
                        }
                    }
                }
                Err(e) => {
                    #[cfg(target_arch = "wasm32")]
                    web::preparation_failed(attempt);
                    state.lock().unwrap().message = e;
                }
            }
            state.lock().unwrap().busy = false;
            #[cfg(target_arch = "wasm32")]
            web::playback_changed();
        }
        if let Some(a) = &mut active {
            let sample = a.backend.sample();
            a.position = sample.position + a.plan.offset;
            let progress = (playback::ticks(a.position), sample.paused);
            a.progress.tick();
            {
                let mut s = state.lock().unwrap();
                s.position = a.position;
                s.quality = sample.quality;
                s.duration = if sample.duration > 0.0 {
                    sample.duration + a.plan.offset
                } else {
                    0.0
                };
                s.paused = sample.paused;
            }
            // Metadata alone does not count as playing. Time must actually advance.
            if sample.loaded
                && sample.position > 0.0
                && !a.started
                && (!a.attempted_start || a.progress.retry_due())
            {
                a.attempted_start = true;
                match playback::report(&session, &a.plan, "started", a.position, sample.paused)
                    .await
                {
                    Ok(()) => {
                        a.started = true;
                        a.progress.acknowledge(progress);
                        state.lock().unwrap().message = "Playback start acknowledged".into();
                    }
                    Err(e) => {
                        state.lock().unwrap().message = e;
                        a.progress.failed();
                    }
                }
            } else if a.started && a.progress.due(progress) {
                match playback::report(&session, &a.plan, "progress", a.position, sample.paused).await {
                    Ok(()) => a.progress.acknowledge(progress),
                    Err(e) => {
                        a.progress.failed();
                        state.lock().unwrap().message = e;
                    }
                }
            }
            if sample.eof || sample.failed {
                let mut a = active.take().unwrap();
                #[cfg(not(target_arch = "wasm32"))]
                {
                    *kill.lock().unwrap() = None;
                }
                let output = a.output.clone();
                let next = if sample.eof && !sample.failed {
                    a.queue.take().and_then(|mut q| {
                        q.advance(uuid::Uuid::new_v4().as_u128() as u64)
                            .map(|index| (q, index))
                    })
                } else {
                    None
                };
                let result = close(&session, a).await;
                cleanup_result = result.clone();
                let acknowledged = result.is_ok();
                let outcome;
                {
                    let mut s = state.lock().unwrap();
                    s.plan = None;
                    s.quality = Default::default();
                    s.cleanup_acknowledged = acknowledged;
                    outcome = retire(
                        sample.eof,
                        sample.failed,
                        s.output.matches(&output),
                        acknowledged,
                        next.is_some(),
                    );
                    s.natural_completion = outcome == Retirement::Complete;
                    s.message = sample.error.unwrap_or_else(|| {
                        if acknowledged {
                            "Playback ended; cleanup acknowledged".into()
                        } else {
                            "Playback ended; cleanup was not acknowledged".into()
                        }
                    });
                }
                #[cfg(target_arch = "wasm32")]
                web::playback_changed();
                if outcome == Retirement::Advance
                    && let Some((q, n)) = next
                {
                    let item = Item {
                        id: q.state.item_ids[n],
                        name: "Queued track".into(),
                        kind: "Audio".into(),
                        overview: String::new(),
                        start_date: None,
                        end_date: None,
                        channel_name: None,
                        channel_id: None,
                        ..Default::default()
                    };
                    queued = Some((output, item, Selection::default(), None, Some(q)));
                }
            }
        }
        // Negotiation may have drained the final command. Finish retirement
        // before acknowledging Park or sleeping for another command.
        if logout || park {
            continue;
        }
        if !receipts.is_empty() && active.is_none() {
            let result = if queued.is_some() {
                Err("Playback changed before retirement completed".into())
            } else {
                #[cfg(target_arch = "wasm32")]
                {
                    let local = web::stop_media(None)
                        .await
                        .map(|_| ())
                        .map_err(|_| "Media-worker cleanup was not acknowledged".to_owned());
                    cleanup_result = cleanup_result.and(local);
                }
                cleanup_result.clone()
            };
            for receipt in receipts.drain(..) {
                let _ = receipt.send(result.clone());
            }
        }
        if active.is_some() {
            delay().await;
        } else if queued.is_none() {
            // No idle timer or 100 ms polling penalty on Play. A queued next
            // item goes straight to the next turn, after any newer commands.
            incoming = wait_command(&mut rx, &wake).await;
            if incoming.is_none() {
                return;
            }
        }
    }
}

async fn wait_command<T>(rx: &mut mpsc::Receiver<T>, wake: &AtomicWaker) -> Option<T> {
    use std::task::Poll;
    std::future::poll_fn(move |cx| {
        // Register before checking the queue to cover send during registration.
        wake.register(cx.waker());
        match rx.try_recv() {
            Ok(command) => Poll::Ready(Some(command)),
            Err(mpsc::TryRecvError::Disconnected) => Poll::Ready(None),
            Err(mpsc::TryRecvError::Empty) => Poll::Pending,
        }
    })
    .await
}

async fn delay() {
    #[cfg(not(target_arch = "wasm32"))]
    tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    #[cfg(target_arch = "wasm32")]
    web::delay(100).await;
}
#[cfg(target_arch = "wasm32")]
mod web {
    use wasm_bindgen::prelude::*;
    #[wasm_bindgen(module = "/web-player.js")]
    extern "C" {
        #[wasm_bindgen(js_name=playbackChanged)]
        pub fn playback_changed();
        #[wasm_bindgen(js_name=mediaRevision)]
        pub fn media_revision() -> u32;
        #[wasm_bindgen(js_name=preparationFailed)]
        pub fn preparation_failed(revision: u32);
        #[wasm_bindgen(catch,js_name=startMedia)]
        pub async fn start_media(
            base: &str,
            auth: &str,
            plan: &str,
            fixture: bool,
            mesh_handle: Option<String>,
            route_budget: Option<u32>,
        ) -> std::result::Result<JsValue, JsValue>;
        #[wasm_bindgen(catch,js_name=stopMedia)]
        pub async fn stop_media(owner: Option<JsValue>) -> std::result::Result<JsValue, JsValue>;
        #[wasm_bindgen(js_name=sampleMedia)]
        pub fn sample_media(owner: &JsValue) -> String;
        #[wasm_bindgen(catch,js_name=controlMedia)]
        pub fn control_media(
            owner: &JsValue,
            kind: &str,
            value: f64,
        ) -> std::result::Result<(), JsValue>;
        #[wasm_bindgen(js_name=interruptMedia)]
        pub fn interrupt_media();
        pub async fn delay(ms: u32);
    }
}

#[cfg(not(target_arch = "wasm32"))]
impl Service {
    /// The UI reads the decoder's bounded latest-frame mailbox directly.
    /// Reporting stays on its independent, slower lifecycle tick.
    pub fn diagnostics(&self) -> Option<crate::mpv::Snapshot> {
        let player = self.kill.lock().unwrap().clone();
        player.map(|p| p.snapshot())
    }
    pub fn frame(&self) -> Option<crate::mpv::Frame> {
        let player = self.kill.lock().unwrap().clone();
        player.and_then(|p| p.frame())
    }
}

#[cfg(test)]
mod ownership_tests {
    use super::*;
    #[test]
    fn old_output_does_not_match_successor() {
        let mut status = Status::default();
        let previous = status.clone();
        assert!(previous.output.matches(&status.output));
        status.output = OutputId::default();
        assert!(!previous.output.matches(&status.output));
    }

    #[tokio::test]
    async fn idle_receiver_handles_commands_before_and_after_registration() {
        let wake = AtomicWaker::new();
        let (tx, mut rx) = mpsc::channel();
        tx.send(1).unwrap();
        assert_eq!(wait_command(&mut rx, &wake).await, Some(1));
        let mut waiting = std::pin::pin!(wait_command(&mut rx, &wake));
        assert!(futures_util::poll!(&mut waiting).is_pending());
        tx.send(2).unwrap();
        wake.wake();
        assert_eq!(waiting.await, Some(2));
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod negotiation_tests {
    use super::*;
    use std::time::{Duration, Instant};
    use tiny_http::{Response, Server};

    const WAIT: Duration = Duration::from_secs(5);

    fn retire_during_negotiation(park: bool) {
        let server = Server::http("127.0.0.1:0").unwrap();
        let next = || {
            server
                .recv_timeout(WAIT)
                .unwrap()
                .expect("expected playback request")
        };
        let session = Session {
            base: format!("http://{}/", server.server_addr()).parse().unwrap(),
            user: uuid::Uuid::from_u128(1),
            token: String::new(),
        };
        let service = Service::start(session, true, None);
        let id = uuid::Uuid::from_u128(2);
        let item = Item {
            id,
            kind: "Movie".into(),
            ..Default::default()
        };
        if park {
            let selection = Selection {
                audio: Some(2),
                subtitle: Some(3),
                position: 7.25,
                start_paused: true,
            };
            service.play_edition(item, selection, "alternate".into());
        } else {
            service.send(Command::Play(Box::new(item), Selection::default(), None));
        }

        // Hold PlaybackInfo until the terminal command is definitely queued.
        let mut preparation = next();
        assert_eq!(preparation.url(), format!("/Items/{id}/PlaybackInfo"));
        let body: serde_json::Value = serde_json::from_reader(preparation.as_reader()).unwrap();
        if park {
            assert_eq!(body["MediaSourceId"], "alternate");
            assert_eq!(body["AudioStreamIndex"], 2);
            assert_eq!(body["SubtitleStreamIndex"], 3);
            assert_eq!(body["StartTimeTicks"], 72_500_000);
        } else {
            assert!(body.get("MediaSourceId").is_none());
        }
        let receipt = if park {
            Some(service.park())
        } else {
            service.send(Command::Logout);
            None
        };
        let response = serde_json::json!({"PlaySessionId":"pending","MediaSources":[{
            "Id":"alternate","TranscodingUrl":format!("/Videos/{id}/master.m3u8"),
            "MediaStreams":[{"Type":"Audio","Index":2},{"Type":"Subtitle","Index":3}]
        }]});
        preparation
            .respond(Response::from_string(response.to_string()))
            .unwrap();
        let cleanup = next();
        assert!(cleanup.url().starts_with("/Videos/ActiveEncodings?"));
        assert!(cleanup.url().contains("playSessionId=pending"));
        cleanup.respond(Response::empty(204)).unwrap();
        if let Some(receipt) = receipt {
            receipt.recv_timeout(WAIT).unwrap().unwrap();
        } else {
            let logout = next();
            assert_eq!(logout.url(), "/Sessions/Logout");
            logout.respond(Response::empty(204)).unwrap();
            let until = Instant::now() + WAIT;
            while !service.finished() && Instant::now() < until {
                std::thread::sleep(Duration::from_millis(5));
            }
        }
        let status = service.snapshot();
        assert!(status.finished && !status.busy && status.plan.is_none());
        assert!(status.cleanup_acknowledged);
        assert_eq!(status.revoked, !park);
    }

    #[test]
    fn logout_during_negotiation_revokes_without_another_command() {
        retire_during_negotiation(false);
    }

    #[test]
    fn park_during_negotiation_retires_before_receipt() {
        retire_during_negotiation(true);
    }
}
