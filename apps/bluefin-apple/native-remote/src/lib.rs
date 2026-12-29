//! Native, view-only Remote over a personally authenticated Connect channel.
//! No raw networking, device discovery, credential persistence or OS input.
use mesh_connect::{
    Error, Result,
    device_link::Peer,
    device_link_journal::PeerRoute,
    native::{
        DeviceIdentity,
        rooms::{
            LinkedScreen, ScreenInbox, ScreenRole,
            native_avc::{DISPLAY, MAX_IN_FLIGHT, RENDERED, Sample},
        },
    },
};
use ring::hmac;
use std::{
    collections::VecDeque,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::Instant,
};
use tokio::sync::Notify;
use zeroize::Zeroizing;

#[cfg(any(target_os = "macos", target_abi = "macabi"))]
pub use bluefin_remote_mac_capture::Encoder;

pub struct Owner {
    device: DeviceIdentity,
    // A single-purpose HMAC key derived by the personal passkey provider.
    // This is never a device seed, pairing secret or a library credential.
    remote: Zeroizing<[u8; 32]>,
}
impl Owner {
    pub fn new(device: DeviceIdentity, remote: Zeroizing<[u8; 32]>) -> Result<Self> {
        if *remote == [0; 32] {
            return Err(Error::Authentication);
        }
        Ok(Self { device, remote })
    }
    fn proof(&self, context: &[u8]) -> Option<[u8; 32]> {
        let prefix = b"Bluefin linked screen personal passkey v5\0";
        if context.len() != prefix.len() + 97
            || !context.starts_with(prefix)
            || context[prefix.len()] > 1
        {
            return None;
        }
        let key = hmac::Key::new(hmac::HMAC_SHA256, self.remote.as_slice());
        hmac::sign(&key, context).as_ref().try_into().ok()
    }
    pub fn pin(&self) -> Result<Peer> {
        Ok(Peer {
            endpoint_id: self.device.listener_endpoint_id()?,
            certificate_sha256: self.device.certificate_sha256(),
        })
    }
}

/// One outstanding credit per compressed frame. Drop raw frames when credits
/// are exhausted. Dropping an already encoded delta would corrupt the stream.
#[derive(Default)]
struct Queue {
    data: VecDeque<Vec<u8>>,
    submitted: VecDeque<Instant>,
    receipts: u8,
    min_us: Option<u64>,
    fps: u32,
    acknowledged: u64,
    last_rtt_us: u64,
}
impl Queue {
    fn available(&self) -> bool {
        let max = u64::from(MAX_IN_FLIGHT);
        let limit = self.min_us.map_or(2, |us| {
            (us.saturating_mul(self.fps as u64).div_ceil(1_000_000) + 1).clamp(2, max)
        });
        self.submitted.len() < limit as usize
    }
}

#[derive(Default)]
pub struct Call {
    claimed: AtomicBool,
    stopped: AtomicBool,
    connected: AtomicBool,
    state: Mutex<Queue>,
    wake: Arc<Notify>,
    stop: Notify,
}

#[derive(Debug, Clone, Copy)]
pub struct Path {
    pub relayed: Option<bool>,
    pub handshake_us: u64,
}

struct Retire<'a>(&'a Call);
impl Drop for Retire<'_> {
    fn drop(&mut self) {
        self.0.revoke()
    }
}

impl Call {
    pub fn revoke(&self) {
        self.stopped.store(true, Ordering::Release);
        self.stop.notify_one();
        self.wake.notify_one();
        if let Ok(mut q) = self.state.lock() {
            q.data.clear();
            q.submitted.clear();
            q.receipts = 0;
        }
    }
    pub fn ended(&self) -> bool {
        self.stopped.load(Ordering::Acquire)
    }
    pub fn connected(&self) -> bool {
        !self.ended() && self.connected.load(Ordering::Acquire)
    }
    pub fn receipts(&self) -> (u64, u64) {
        self.state
            .lock()
            .map_or((0, 0), |q| (q.acknowledged, q.last_rtt_us))
    }
    fn next(&self) -> Option<Vec<u8>> {
        if self.ended() {
            return None;
        }
        let mut q = self.state.lock().ok()?;
        if q.receipts > 0 {
            q.receipts -= 1;
            return Some(RENDERED.to_vec());
        }
        Some(q.data.pop_front().unwrap_or_default())
    }
    fn ack(&self, bytes: &[u8]) -> bool {
        if self.ended() {
            return false;
        }
        if bytes == [0] {
            return true;
        }
        if bytes != RENDERED {
            return false;
        }
        let Ok(mut q) = self.state.lock() else {
            return false;
        };
        let Some(t) = q.submitted.pop_front() else {
            return false;
        };
        let us = t.elapsed().as_micros() as u64;
        q.last_rtt_us = us;
        q.min_us = Some(q.min_us.map_or(us, |old| old.min(us)));
        q.acknowledged += 1;
        true
    }
    /// Only a live, single host-side producer can obtain a slot.
    pub fn can_encode(&self) -> bool {
        self.connected() && self.state.lock().is_ok_and(|q| q.fps != 0 && q.available())
    }
    /// The capture queue is serial. An unexpected full queue after encode
    /// retires the call instead of silently losing a required reference frame.
    pub fn submit(&self, frame: Vec<u8>) -> bool {
        if !self.connected() || Sample::parse(&frame).is_none() {
            return false;
        }
        let Ok(mut q) = self.state.lock() else {
            return false;
        };
        if self.ended() || q.fps == 0 || q.submitted.len() >= usize::from(MAX_IN_FLIGHT) {
            return false;
        }
        q.submitted.push_back(Instant::now());
        q.data.push_back(frame);
        self.wake.notify_one();
        true
    }
    fn deliver(&self, bytes: &[u8], decode: &mut impl FnMut(Sample<'_>) -> bool) -> bool {
        if self.ended() {
            return false;
        }
        if bytes == [0] || bytes == DISPLAY {
            return true;
        }
        let Some(sample) = Sample::parse(bytes) else {
            return false;
        };
        if !decode(sample) || self.ended() {
            return false;
        }
        let Ok(mut q) = self.state.lock() else {
            return false;
        };
        if q.receipts >= MAX_IN_FLIGHT {
            return false;
        }
        q.receipts += 1;
        self.wake.notify_one();
        true
    }
    async fn run(
        &self,
        owner: &Owner,
        link: LinkedScreen,
        role: ScreenRole,
        ready: impl FnOnce(Path),
        mut decode: impl FnMut(Sample<'_>, &dyn Fn() -> Option<bool>) -> bool,
    ) -> Result<()> {
        let start = Instant::now();
        let channel = link
            .channel(|ctx| {
                std::future::ready(if self.ended() {
                    None
                } else {
                    owner.proof(&ctx)
                })
            })
            .await?;
        let stream = channel
            .negotiate_native_view()
            .await
            .ok_or(Error::Authentication)?;
        if self.ended() {
            return Err(Error::Closed);
        }
        if role == ScreenRole::Share {
            self.state
                .lock()
                .map_err(|_| Error::Closed)?
                .data
                .push_back(DISPLAY.to_vec());
        }
        self.connected.store(true, Ordering::Release);
        ready(Path {
            relayed: stream.relayed(),
            handshake_us: start.elapsed().as_micros() as u64,
        });
        stream
            .run(
                || self.next(),
                |bytes, path| match role {
                    ScreenRole::View => self.deliver(bytes, &mut |s| decode(s, path)),
                    ScreenRole::Share => self.ack(bytes),
                },
                self.wake.clone(),
            )
            .await;
        link.close().await;
        Ok(())
    }
    /// The caller supplies the exact reviewed peer after local display selection.
    pub async fn host(
        &self,
        owner: &Owner,
        peer: Peer,
        relays: Vec<String>,
        fps: u32,
        listening: impl FnOnce(PeerRoute),
        ready: impl FnOnce(Path),
    ) -> Result<()> {
        if self.claimed.swap(true, Ordering::AcqRel) {
            return Err(Error::Closed);
        }
        let _retire = Retire(self);
        if self.ended() || !(1..=1000).contains(&fps) || peer == owner.pin()? {
            return Err(Error::InvalidFields);
        }
        self.state.lock().map_err(|_| Error::Closed)?.fps = fps;
        tokio::select! {
            biased;
            _=self.stop.notified()=>Err(Error::Closed),
            result=async {
                let inbox=ScreenInbox::listen(&owner.device,relays).await?;
                listening(inbox.peer_route()?);
                let (_,link)=inbox.next(&[peer]).await?;
                let result=self.run(owner,link,ScreenRole::Share,ready,|_,_|false).await;
                inbox.close().await;
                result
            }=>result,
        }
    }
    pub async fn view(
        &self,
        owner: &Owner,
        route: PeerRoute,
        relays: Vec<String>,
        ready: impl FnOnce(Path),
        decode: impl FnMut(Sample<'_>, &dyn Fn() -> Option<bool>) -> bool,
    ) -> Result<()> {
        if self.claimed.swap(true, Ordering::AcqRel) {
            return Err(Error::Closed);
        }
        let _retire = Retire(self);
        if self.ended() {
            return Err(Error::Closed);
        }
        tokio::select! {
            biased;
            _=self.stop.notified()=>Err(Error::Closed),
            result=async {
                let link=LinkedScreen::open(&owner.device,relays,route,ScreenRole::View).await?;
                self.run(owner,link,ScreenRole::View,ready,decode).await
            }=>result
        }
    }
}

mod bridge;

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::time::{Duration, timeout};

    fn owner(key: u8) -> Owner {
        Owner::new(
            DeviceIdentity::generate().unwrap(),
            Zeroizing::new([key; 32]),
        )
        .unwrap()
    }

    #[tokio::test]
    async fn direct_link_requires_matching_owner_and_releases_on_revoke() {
        for same in [false, true] {
            let host = Call::default();
            let viewer = Call::default();
            let a = owner(4);
            let b = owner(if same { 4 } else { 3 });
            let (tx, rx) = tokio::sync::oneshot::channel();
            let ready = AtomicBool::new(false);
            let received = AtomicBool::new(false);
            let host_task = host.host(
                &a,
                b.pin().unwrap(),
                vec![],
                120,
                |route| {
                    let _ = tx.send(route);
                },
                |path| {
                    assert!(same);
                    assert_eq!(path.relayed, Some(false));
                    ready.store(true, Ordering::Release);
                    assert!(host.can_encode());
                    let mut idr = vec![11, 1, 0, 0, 0, 0, 0, 0, 0, 1];
                    idr.extend([
                        0, 0, 0, 2, 0x67, 1, 0, 0, 0, 2, 0x68, 1, 0, 0, 0, 2, 0x65, 1,
                    ]);
                    assert!(host.submit(idr));
                },
            );
            let view_task = async {
                let route = rx.await.unwrap();
                viewer
                    .view(
                        &b,
                        route,
                        vec![],
                        |_| assert!(same),
                        |sample, path| {
                            assert_eq!(path(), Some(false));
                            assert_eq!(sample.pts_us, 1);
                            received.store(true, Ordering::Release);
                            viewer.revoke();
                            true
                        },
                    )
                    .await
            };
            let (x, y) = timeout(Duration::from_secs(30), async {
                tokio::join!(host_task, view_task)
            })
            .await
            .unwrap();
            if !same {
                assert!(x.is_err() && y.is_err())
            }
            assert_eq!(received.load(Ordering::Acquire), same);
            assert_eq!(ready.load(Ordering::Acquire), same);
            assert!(host.ended() && viewer.ended() && !host.can_encode());
        }
    }

    #[tokio::test]
    async fn stop_while_listening_ends_call_and_cannot_be_reused() {
        let host = Call::default();
        let a = owner(4);
        let b = owner(4);
        let pin = b.pin().unwrap();
        let outcome = host
            .host(&a, pin, vec![], 60, |_| host.revoke(), |_| panic!())
            .await;
        assert!(outcome.is_err());
        assert!(
            host.host(&a, pin, vec![], 60, |_| panic!(), |_| panic!())
                .await
                .is_err()
        );
    }
}
