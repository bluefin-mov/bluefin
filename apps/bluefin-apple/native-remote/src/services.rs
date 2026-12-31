//! Borrow the OS adapters for one call. No permissions are persisted here.
use super::{
    Call, Permissions,
    protocol::{self, Action, Held},
};
use mesh_connect::native::rooms::native_avc::{Pending, pending_packet};
use std::{collections::VecDeque, time::Instant};

pub struct Services<F: FnMut(i64, &[u8]) -> bool> {
    pub(super) allowed: Permissions,
    pub(super) receive: F,
    held: Held,
    uncertain: bool,
}

impl Services<fn(i64, &[u8]) -> bool> {
    pub(super) fn disabled() -> Self {
        Self::new(Permissions::default(), |_, _| false)
    }
}

impl<F: FnMut(i64, &[u8]) -> bool> Services<F> {
    /// Host receives validated input with timestamp 0. Viewer receives
    /// interleaved stereo PCM with the source's monotonic timestamp.
    pub fn new(allowed: Permissions, receive: F) -> Self {
        Self {
            allowed,
            receive,
            held: Held::default(),
            uncertain: false,
        }
    }
    pub(super) fn input(&mut self, bytes: &[u8]) -> bool {
        let Some(action) = protocol::decode(bytes) else {
            return false;
        };
        if !self.allowed.input()
            || self.uncertain
            || action == Action::Pulse
            || !self.held.apply(&action)
        {
            return false;
        }
        // An adapter may fail after applying only part of a release. Keep a
        // cleanup obligation until the callback has confirmed completion.
        self.uncertain = true;
        self.uncertain = !(self.receive)(0, bytes);
        !self.uncertain
    }

    // Also runs on cancellation of the transport future. Release only
    // this adapter's own inputs while its borrowed context is alive.
    pub(super) fn finish(&mut self) -> bool {
        if self.uncertain
            || (0..=u8::MAX).any(|i| self.held.key(i))
            || (0..=2).any(|i| self.held.button(i))
        {
            self.uncertain = !(self.receive)(0, &[1]);
            if !self.uncertain {
                self.held = Held::default();
            }
        }
        !self.uncertain
    }
}

impl<F: FnMut(i64, &[u8]) -> bool> Drop for Services<F> {
    fn drop(&mut self) {
        let _ = self.finish();
    }
}

#[derive(Default)]
pub(super) struct Realtime {
    pub allowed: Permissions,
    pub decoded: bool,
    pending: VecDeque<(Instant, Vec<u8>)>,
    partial: Vec<u8>,
    last: Option<i64>,
}

impl Realtime {
    // None means no side packet. Some(None) terminates the stream instead
    // of applying stale keyboard/button edges or silently losing releases.
    pub fn pop(&mut self) -> Option<Option<Vec<u8>>> {
        while let Some((at, bytes)) = self.pending.pop_front() {
            let age = u64::try_from(at.elapsed().as_millis()).unwrap_or(u64::MAX);
            match pending_packet(self.allowed, bytes[0], age) {
                Pending::Send => return Some(Some(bytes)),
                Pending::DiscardAudio => continue,
                Pending::Stop => return Some(None),
            }
        }
        None
    }

    fn enqueue_action(&mut self, bytes: &[u8]) -> bool {
        if !self.allowed.input()
            || !self.decoded
            || !matches!(protocol::decode(bytes), Some(a) if a != Action::Pulse)
        {
            return false;
        }
        if bytes[0] == 4
            && let Some((t, last)) = self.pending.back_mut()
            && last.starts_with(&[4, 4])
        {
            *t = Instant::now();
            last[1..].copy_from_slice(bytes);
            return true;
        }
        if self.pending.len() >= 32 {
            return false;
        }
        let mut frame = Vec::with_capacity(bytes.len() + 1);
        frame.push(4);
        frame.extend_from_slice(bytes);
        self.pending.push_back((Instant::now(), frame));
        true
    }

    fn enqueue_audio(&mut self, pts: i64, mut pcm: &[u8]) -> bool {
        if !self.allowed.audio()
            || pts < 0
            || !(4..=1920).contains(&pcm.len())
            || !pcm.len().is_multiple_of(4)
        {
            return false;
        }
        if let Some(last) = self.last {
            if last >= pts {
                return false;
            }
            if pts - last > 20_000 {
                self.partial.clear();
            }
        }
        self.last = Some(pts);
        // Aggregate arbitrary hardware callbacks into 10ms packets. This keeps
        // the 120 Hz picture stream and audio within the Connect frame budget.
        let mut timestamp = pts;
        while !pcm.is_empty() {
            if self.partial.is_empty() {
                self.partial.reserve(1929);
                self.partial.push(12);
                self.partial.extend(timestamp.to_be_bytes());
            }
            let n = pcm.len().min(1929 - self.partial.len());
            self.partial.extend_from_slice(&pcm[..n]);
            pcm = &pcm[n..];
            timestamp = timestamp.saturating_add((n / 4) as i64 * 1_000_000 / 48_000);
            if self.partial.len() == 1929 {
                if self.pending.len() >= 4 {
                    self.pending.pop_front();
                }
                self.pending
                    .push_back((Instant::now(), std::mem::take(&mut self.partial)));
            }
        }
        true
    }
}

impl Call {
    pub fn permissions(&self) -> Permissions {
        self.state
            .lock()
            .ok()
            .filter(|_| self.connected())
            .map(|q| q.extras.allowed)
            .unwrap_or_default()
    }
    pub fn input(&self, action: &[u8]) -> bool {
        let ok = self
            .state
            .lock()
            .is_ok_and(|mut q| self.connected() && q.fps == 0 && q.extras.enqueue_action(action));
        if ok {
            self.wake.notify_one();
        }
        ok
    }
    pub fn audio(&self, pts: i64, pcm: &[u8]) -> bool {
        let ok = self
            .state
            .lock()
            .is_ok_and(|mut q| self.connected() && q.fps != 0 && q.extras.enqueue_audio(pts, pcm));
        if ok {
            self.wake.notify_one();
        }
        ok
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;
    #[test]
    fn cancellation_releases_only_the_calls_held_inputs() {
        for press in [[2, 4, 1], [3, 2, 1]] {
            for release in [None, Some(true), Some(false)] {
                let mut releases = 0;
                {
                    let mut adapter = Services::new(Permissions::new(1).unwrap(), |_, bytes| {
                        if bytes == [1] {
                            releases += 1;
                            return releases > 1 || release != Some(false);
                        }
                        bytes == press
                    });
                    assert!(adapter.input(&press));
                    assert!(!adapter.input(&press));
                    if let Some(ok) = release {
                        assert_eq!(adapter.input(&[1]), ok);
                        if !ok {
                            assert!(!adapter.input(&press));
                        }
                    }
                }
                assert_eq!(releases, if release == Some(false) { 2 } else { 1 });
            }
        }
        let mut disabled = Services::new(Permissions::default(), |_, _| panic!("no grant"));
        assert!(!disabled.input(&[2, 4, 1]));
    }
    #[test]
    fn no_motion_across_edges_and_no_stale_releases() {
        let mut q = Realtime::default();
        assert!(!q.enqueue_action(&[1]));
        q.allowed = Permissions::new(1).unwrap();
        assert!(!q.enqueue_action(&[1]));
        q.decoded = true;
        assert!(!q.enqueue_action(&[2, 70, 1]));
        for a in [[4, 1, 1, 1, 1], [4, 2, 2, 2, 2]] {
            assert!(q.enqueue_action(&a));
        }
        assert!(q.enqueue_action(&[3, 0, 1]));
        assert!(q.enqueue_action(&[4, 3, 3, 3, 3]));
        assert_eq!(q.pop(), Some(Some(vec![4, 4, 2, 2, 2, 2])));
        q.pending[0].0 -= Duration::from_secs(1);
        assert_eq!(q.pop(), Some(None));
    }
    #[test]
    fn queued_packets_cannot_outlive_their_grant() {
        let mut q = Realtime {
            allowed: Permissions::new(3).unwrap(),
            decoded: true,
            ..Default::default()
        };
        assert!(q.enqueue_audio(1, &[0; 1920]));
        q.pending[0].0 -= Duration::from_secs(1);
        assert_eq!(q.pop(), None);
        assert!(q.enqueue_action(&[2, 4, 0]));
        q.allowed = Permissions::default();
        assert_eq!(q.pop(), Some(None));
        q.allowed = Permissions::new(2).unwrap();
        assert!(q.enqueue_audio(2, &[0; 1920]));
        q.allowed = Permissions::default();
        assert_eq!(q.pop(), Some(None));
    }

    #[test]
    fn stale_or_revoked_input_cannot_trigger_a_clean_reconnect() {
        for expired in [false, true] {
            let call = Call::default();
            call.connected
                .store(true, std::sync::atomic::Ordering::Release);
            {
                let mut q = call.state.lock().unwrap();
                q.extras.allowed = Permissions::new(1).unwrap();
                q.extras.decoded = true;
                assert!(q.extras.enqueue_action(&[2, 4, 0]));
                assert!(q.extras.enqueue_action(&[2, 5, 1]));
                if expired {
                    q.extras.pending[0].0 -= Duration::from_secs(1);
                } else {
                    q.extras.allowed = Permissions::default();
                }
            }
            assert_eq!(call.next(), None);
            assert!(call.ended() && !call.connected());
            assert!(!call.permissions().input());
            assert!(call.state.lock().unwrap().extras.pending.is_empty());
            assert!(!call.input(&[2, 5, 1]));
        }
    }

    #[test]
    fn no_audio_without_grant_and_bounded_pcm() {
        let mut q = Realtime::default();
        assert!(!q.enqueue_audio(1, &[0; 1920]));
        q.allowed = Permissions::new(2).unwrap();
        assert!(!q.enqueue_audio(-1, &[0; 1920]));
        assert!(!q.enqueue_audio(0, &[0; 1921]));
        for n in 0..12 {
            assert!(q.enqueue_audio(n * 5000, &[n as u8; 960]));
        }
        assert_eq!(q.pending.len(), 4);
        let pkt = q.pop().unwrap().unwrap();
        assert_eq!(pkt.len(), 1929);
        assert_eq!(&pkt[9..969], &[4; 960]);
        assert_eq!(&pkt[969..], &[5; 960]);
        assert!(!q.enqueue_audio(0, &[0; 4]));
    }
}
