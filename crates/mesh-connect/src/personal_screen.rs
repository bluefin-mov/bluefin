//! Native personal screens. Both installations pin the same account head.
//! The resource owner provides a live, independently authorized ACL. Neither
//! enrollment nor the first successful connection creates a screen grant.
use super::*;
use crate::account::authority::{
    Role, SessionProof,
    ledger::{Checkpoint, Ledger},
};
use grant::{Grant, Liveness, Subject};
use tokio::sync::watch;

pub struct Policy {
    pub current: Checkpoint,
    pub grants: Vec<(Grant, Liveness)>,
}

/// Updating or dropping the policy owner ends the lease, including when an
/// old value is immediately restored. Never renew an in-flight stream.
pub(super) struct Lease {
    policy: watch::Receiver<Policy>,
    until: std::time::Instant,
    end_ms: u64,
    input: bool,
    audio: bool,
    preview: bool,
    control: bool,
    view: bool,
}

impl Lease {
    fn check(
        policy: watch::Receiver<Policy>,
        tip: Checkpoint,
        screen: &ScreenProof,
    ) -> Result<Self> {
        let start = std::time::Instant::now();
        let now = now_ms().ok_or(Error::Authentication)?;
        let state = policy.borrow();
        if state.current != tip || state.grants.is_empty() || state.grants.len() > 5 {
            return Err(Error::Authentication);
        }
        let owner = Subject {
            account: tip.account,
            endpoint: screen.host,
        };
        let viewer = Subject {
            account: tip.account,
            endpoint: screen.viewer,
        };
        let mut end_ms = now.saturating_add(4 * 60 * 60 * 1000);
        let mut input = false;
        let mut audio = false;
        let mut preview = false;
        let mut control = false;
        let mut view = false;
        for (record, live) in &state.grants {
            macro_rules! check {
                ($op:ident, $flag:ident) => {{
                    if $flag
                        || record
                            .permit::<grant::$op>(owner, viewer, screen.host, now, *live)
                            .is_none()
                    {
                        return Err(Error::Authentication);
                    }
                    $flag = true;
                }};
            }
            match record.scope {
                Scope::RemoteView => check!(RemoteView, view),
                Scope::RemoteInput => check!(RemoteInput, input),
                Scope::RemoteAudio => check!(RemoteAudio, audio),
                Scope::AppPreview => check!(AppPreview, preview),
                Scope::AppControl => check!(AppControl, control),
                _ => return Err(Error::Authentication),
            }
            end_ms = end_ms.min(record.expires_ms);
        }
        drop(state);
        if (!view && (input || audio)) || !matches!(policy.has_changed(), Ok(false)) {
            return Err(Error::Authentication);
        }
        Ok(Self {
            policy,
            until: start + Duration::from_millis(end_ms - now),
            end_ms,
            input,
            audio,
            preview,
            control,
            view,
        })
    }

    pub(super) fn native_rights(&self) -> u8 {
        u8::from(self.input) | (u8::from(self.audio) << 1)
    }

    pub(super) fn permits(&self, frame: &[u8]) -> bool {
        if !matches!(self.policy.has_changed(), Ok(false))
            || std::time::Instant::now() >= self.until
            || !now_ms().is_some_and(|t| t < self.end_ms)
        {
            return false;
        }
        // The existing signed MediaGrant state machine must also accept every
        // frame. Apply this independent ceiling before dispatch or signing.
        match frame {
            [10, 1] => self.control,
            [10, 2] => self.preview,
            [1, flags] => {
                self.view && (flags & 1 == 0 || self.input) && (flags & 2 == 0 || self.audio)
            }
            [4, ..] => self.input,
            [3, ..] | [12, ..] => self.audio,
            [2, ..] | [11, ..] => self.view,
            [9, ..] => self.preview,
            [6..=8, ..] => self.control,
            [] | [0] | [5, _] => true,
            _ => false,
        }
    }
}

impl LinkedScreen {
    /// Select this mode before dialing. No password, shared device key or
    /// provider proof. A failed personal handshake consumes the link.
    pub async fn personal_channel(
        &self,
        ledger: &Ledger,
        policy: watch::Receiver<Policy>,
    ) -> Result<ProtectedScreen> {
        if !self.purpose.claim()
            || self.endpoint.is_closed()
            || self.closed.load(std::sync::atomic::Ordering::Acquire)
            || !matches!(
                ledger.account().active_role(&ledger.device_id()?),
                Some(Role::Personal | Role::Administrator)
            )
        {
            return Err(Error::Authentication);
        }
        timeout(Duration::from_secs(20), async {
            let mut channel = self.pinned_channel().await?;
            let mut screen = ScreenProof::new(self, &channel)?;
            let lease = Lease::check(policy, ledger.checkpoint(), &screen)?;
            let local = ledger.prove(&self.endpoint.identity, &channel)?;
            if self.role == ScreenRole::View {
                channel.send(&local).await?;
            }
            let proof: SessionProof = channel.receive().await?;
            let cert = match self.role {
                ScreenRole::View => screen.host_key.as_slice(),
                ScreenRole::Share => channel
                    .peer_device()
                    .ok_or(Error::Authentication)?
                    .public_key(),
            };
            ledger.account().authenticate_personal(
                &proof,
                channel.binding(),
                self.route.peer.endpoint_id,
                cert,
            )?;
            if self.role == ScreenRole::Share {
                channel.send(&local).await?;
            }
            if !lease.permits(&[])
                || channel.is_closed()
                || self.closed.load(std::sync::atomic::Ordering::Acquire)
            {
                return Err(Error::Authentication);
            }
            screen.lease = Some(lease);
            Ok(ProtectedScreen(
                channel,
                self.role,
                self.closed.clone(),
                screen,
            ))
        })
        .await
        .map_err(|_| Error::Timeout)?
    }
}

#[test]
fn library_grants_cannot_open_or_sustain_a_personal_screen() {
    let current = Checkpoint {
        account: [1; 32],
        head: [2; 32],
        sequence: 2,
    };
    let screen = ScreenProof {
        host: [3; 32],
        viewer: [4; 32],
        binding: [5; 32],
        signer: None,
        host_key: Vec::new(),
        lease: None,
    };
    let subject = |endpoint| Subject {
        account: current.account,
        endpoint,
    };
    let now = now_ms().unwrap();
    let view = Grant {
        id: [6; 32],
        issuer: subject(screen.host),
        subject: subject(screen.viewer),
        resource: screen.host,
        scope: Scope::RemoteView,
        generation: 1,
        not_before_ms: now,
        expires_ms: now + 60_000,
    };
    let live = Liveness::Active { generation: 1 };
    let policy = |record| Policy {
        current,
        grants: vec![(record, live)],
    };
    for scope in [
        Scope::CatalogRead,
        Scope::MediaRead,
        Scope::MediaDownload,
        Scope::MediaModify,
        Scope::LibraryShare,
    ] {
        // Keep the owner, viewer, resource, generation and lifetime identical.
        let media = Grant { scope, ..view };
        assert!(grant::authorize(
            Some(&media),
            view.issuer,
            view.subject,
            screen.host,
            scope,
            now,
            live,
        ));
        let (publisher, receiver) = watch::channel(policy(view));
        let lease = Lease::check(receiver, current, &screen).unwrap();
        assert!(lease.permits(&[1, 0]));
        publisher.send_replace(policy(media));
        assert!(!lease.permits(&[1, 0]), "{scope:?}");
        assert!(
            matches!(
                Lease::check(publisher.subscribe(), current, &screen),
                Err(Error::Authentication)
            ),
            "{scope:?}"
        );
    }
}
