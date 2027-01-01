//! A system browser may answer exactly one live, installation-bound Connect
//! challenge. It never supplies an Owner key. No state survives the call.
use super::*;
use approval::{Approval, WINDOW_MS};
use ring::{
    digest,
    rand::{SecureRandom, SystemRandom},
    signature,
};
use std::time::Duration;
use tokio::sync::oneshot;

pub const REQUEST: usize = 230;
pub const ANSWER: usize = 160;

#[derive(Clone, Copy)]
pub(super) struct Scope {
    pin: [u8; 32],
    viewer: Peer,
    host: Peer,
    role: u8,
    rights: u8,
}
impl Scope {
    pub fn new(
        pin: [u8; 32],
        local: Peer,
        peer: Peer,
        role: ScreenRole,
        rights: Permissions,
    ) -> Result<Self> {
        let (viewer, host, role) = match role {
            ScreenRole::View => (local, peer, 0),
            ScreenRole::Share => (peer, local, 1),
        };
        if viewer.endpoint_id == host.endpoint_id
            || viewer.certificate_sha256 == host.certificate_sha256
            || [
                pin,
                viewer.endpoint_id,
                viewer.certificate_sha256,
                host.endpoint_id,
                host.certificate_sha256,
            ]
            .contains(&[0; 32])
        {
            return Err(Error::Authentication);
        }
        Ok(Self {
            pin,
            viewer,
            host,
            role,
            rights: rights.bits(),
        })
    }
    fn binding(&self, ctx: &[u8], direction: u8) -> Option<[u8; 32]> {
        let bytes = ctx.strip_prefix(b"Bluefin linked screen personal passkey v5\0")?;
        if bytes.len() != 97
            || bytes[0] != direction
            || bytes[1..33] != self.viewer.endpoint_id
            || bytes[33..65] != self.host.endpoint_id
        {
            return None;
        }
        let binding = bytes[65..].try_into().ok()?;
        (binding != [0; 32]).then_some(binding)
    }
    fn request(&self, binding: [u8; 32]) -> Option<[u8; REQUEST]> {
        let mut request = [0; REQUEST];
        request[..4].copy_from_slice(b"BFR1");
        request[4] = self.role;
        request[5] = self.rights;
        for (slot, value) in request[6..198].chunks_exact_mut(32).zip([
            self.pin,
            self.viewer.endpoint_id,
            self.viewer.certificate_sha256,
            self.host.endpoint_id,
            self.host.certificate_sha256,
            binding,
        ]) {
            slot.copy_from_slice(&value)
        }
        SystemRandom::new().fill(&mut request[198..]).ok()?;
        Some(request)
    }
}
type Proofs = Zeroizing<[[u8; 32]; 2]>;
#[derive(Default)]
enum Stage {
    #[default]
    New,
    Waiting {
        request: [u8; REQUEST],
        approval: Approval,
        native_confirmed: bool,
        opened: Instant,
        reply: oneshot::Sender<Proofs>,
    },
    Second {
        binding: [u8; 32],
        proof: Zeroizing<[u8; 32]>,
    },
    Answered,
    Closed,
}
#[derive(Default)]
pub(super) struct Gate(Mutex<Stage>);
impl Gate {
    pub fn cancel(&self) {
        if let Ok(mut stage) = self.0.lock() {
            *stage = Stage::Closed;
        }
    }
    pub async fn prove(&self, scope: Scope, ctx: Vec<u8>) -> Option<[u8; 32]> {
        let (binding, rx) = {
            let mut stage = self.0.lock().ok()?;
            match std::mem::replace(&mut *stage, Stage::Closed) {
                Stage::Second { binding, proof } => {
                    return (scope.binding(&ctx, 1)? == binding).then_some(*proof);
                }
                Stage::New => {
                    let binding = scope.binding(&ctx, 0)?;
                    let request = scope.request(binding)?;
                    let (reply, rx) = oneshot::channel();
                    *stage = Stage::Waiting {
                        request,
                        approval: Approval::default(),
                        native_confirmed: false,
                        opened: Instant::now(),
                        reply,
                    };
                    (binding, rx)
                }
                _ => return None,
            }
        };
        let proofs = tokio::time::timeout(Duration::from_millis(WINDOW_MS), rx)
            .await
            .ok()?
            .ok()?;
        let mut stage = self.0.lock().ok()?;
        if !matches!(*stage, Stage::Answered) {
            return None;
        }
        *stage = Stage::Second {
            binding,
            proof: Zeroizing::new(proofs[1]),
        };
        Some(proofs[0])
    }
}
fn elapsed(opened: Instant) -> u64 {
    opened.elapsed().as_millis().try_into().unwrap_or(u64::MAX)
}
impl Call {
    pub fn browser_request(&self) -> Option<[u8; REQUEST]> {
        let mut lock = self.browser.0.lock().ok()?;
        if let Stage::Waiting {
            request,
            approval,
            opened,
            ..
        } = &mut *lock
            && approval.present(elapsed(*opened), !self.ended())
        {
            return Some(*request);
        }
        None
    }
    /// Only the native foreground reviewer calls this after local owner
    /// verification. A browser signature alone can never deliver either proof.
    pub(super) fn confirm_browser(&self, reviewed: &[u8; REQUEST]) -> bool {
        let Ok(mut lock) = self.browser.0.lock() else {
            return false;
        };
        if let Stage::Waiting {
            request,
            approval: Approval::Presented,
            opened,
            native_confirmed,
            ..
        } = &mut *lock
            && !*native_confirmed
            && !self.ended()
            && elapsed(*opened) < WINDOW_MS
            && request == reviewed
        {
            *native_confirmed = true;
            return true;
        }
        *lock = Stage::Closed;
        false
    }

    /// Consume on the first answer, including malformed or mismatched data.
    pub fn browser_answer(&self, answer: &[u8]) -> bool {
        let Ok(mut lock) = self.browser.0.lock() else {
            return false;
        };
        let Stage::Waiting {
            request,
            mut approval,
            native_confirmed,
            opened,
            reply,
        } = std::mem::replace(&mut *lock, Stage::Closed)
        else {
            return false;
        };
        let verified = !(!native_confirmed
            || answer.len() != ANSWER
            || digest::digest(&digest::SHA256, &request).as_ref() != &answer[..32]
            || signature::UnparsedPublicKey::new(&signature::ED25519, &request[6..38])
                .verify(&answer[..96], &answer[96..])
                .is_err()
            || answer[32..64] == [0; 32]
            || answer[64..96] == [0; 32]
            || answer[32..64] == answer[64..96]);
        if !approval.finish(elapsed(opened), !self.ended(), verified) {
            return false;
        }
        let mut proofs = Zeroizing::new([[0; 32]; 2]);
        proofs[0].copy_from_slice(&answer[32..64]);
        proofs[1].copy_from_slice(&answer[64..96]);
        *lock = Stage::Answered;
        reply.send(proofs).is_ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ring::signature::{Ed25519KeyPair, KeyPair};
    use tokio::time::{sleep, timeout};

    fn owner(pin: [u8; 32]) -> Owner {
        Owner::browser(DeviceIdentity::generate().unwrap(), pin).unwrap()
    }

    #[tokio::test]
    async fn single_use_fresh_owner_grants_are_terminal() {
        let signer = Ed25519KeyPair::from_seed_unchecked(&[31; 32]).unwrap();
        let pin = signer.public_key().as_ref().try_into().unwrap();
        let local = owner(pin);
        let remote = owner(pin).pin().unwrap();
        assert!(local.saved_share_key(remote, false).is_err());
        let local = local.pin().unwrap();
        let scope =
            Scope::new(pin, local, remote, ScreenRole::View, Permissions::default()).unwrap();
        let context = |direction: u8, binding: u8| {
            [
                b"Bluefin linked screen personal passkey v5\0".as_slice(),
                &[direction],
                &local.endpoint_id,
                &remote.endpoint_id,
                &[binding; 32],
            ]
            .concat()
        };
        assert!(scope.binding(&context(1, 4), 0).is_none());
        assert!(scope.binding(&context(0, 0), 0).is_none());
        let mut previous = None;
        for case in 0..15 {
            let call = Call::default();
            let one = call.browser.prove(scope, context(0, 4));
            let answer = async {
                let r = call.browser_request().unwrap();
                assert!(call.browser_request().is_none());
                let mut a = [0u8; ANSWER];
                a[..32].copy_from_slice(digest::digest(&digest::SHA256, &r).as_ref());
                a[32..64].fill(51);
                a[64..96].fill(52);
                let signed = signer.sign(&a[..96]);
                a[96..].copy_from_slice(signed.as_ref());
                match case {
                    10 => {} // Correct, fresh system-browser proof without native approval.
                    11 | 12 => {
                        let mut changed = r;
                        changed[if case == 11 { 5 } else { 198 }] ^= 1;
                        assert!(!call.confirm_browser(&changed));
                        assert!(!call.confirm_browser(&r));
                    }
                    13 => {
                        assert!(call.confirm_browser(&r));
                        assert!(!call.confirm_browser(&r));
                    }
                    14 => {
                        let mut stage = call.browser.0.lock().unwrap();
                        let Stage::Waiting { opened, .. } = &mut *stage else {
                            panic!()
                        };
                        *opened -= Duration::from_millis(WINDOW_MS);
                        drop(stage);
                        assert!(!call.confirm_browser(&r));
                    }
                    _ => assert!(call.confirm_browser(&r)),
                }
                match case {
                    0 => previous = Some(a),
                    1 => a = previous.unwrap(), // same channel context, different local nonce
                    2 => a[65] ^= 1,
                    3 => a[0] ^= 1,
                    4 => a[159] ^= 1,
                    5 => call.revoke(),
                    6 => {
                        assert!(!call.browser_answer(&a[..159]));
                        assert!(!call.browser_answer(&a));
                        return;
                    }
                    9 => {
                        let mut stage = call.browser.0.lock().unwrap();
                        let Stage::Waiting { opened, .. } = &mut *stage else {
                            panic!()
                        };
                        *opened -= Duration::from_millis(WINDOW_MS);
                    }
                    _ => {}
                }
                assert_eq!(call.browser_answer(&a), matches!(case, 0 | 7 | 8));
                if case == 8 {
                    call.revoke()
                }
            };
            let (ok, ()) = tokio::join!(biased;one,answer);
            assert_eq!(ok.is_some(), case == 0 || case == 7);
            let next = call
                .browser
                .prove(scope, context(1, if case == 7 { 5 } else { 4 }))
                .await;
            assert_eq!(next.is_some(), case == 0);
            assert!(!call.browser_answer(&previous.unwrap()));
            assert!(call.browser.prove(scope, context(0, 4)).await.is_none());
        }
    }

    fn fixture(s: &str) -> Vec<u8> {
        let result = std::process::Command::new("node")
            .args(["qa/browser.mjs", s])
            .output()
            .unwrap();
        assert!(result.status.success());
        result.stdout
    }
    async fn approve(call: &Call, invalidate: bool) {
        while !call.ended() {
            if let Some(r) = call.browser_request() {
                assert!(call.confirm_browser(&r));
                let mut response =
                    fixture(&r.iter().map(|b| format!("{b:02x}")).collect::<String>());
                if invalidate {
                    response[96] ^= 1
                }
                assert_eq!(call.browser_answer(&response), !invalidate);
                return;
            }
            sleep(Duration::from_millis(5)).await;
        }
    }

    #[tokio::test]
    #[ignore = "requires Node WebCrypto and direct Connect loopback"]
    async fn browser_grant_connect_pair() {
        let pin = fixture("pin").try_into().unwrap();
        let h = owner(pin);
        let v = owner(pin);
        for case in 0..4 {
            let host = Call::default();
            let viewer = Call::default();
            let (tx, rx) = tokio::sync::oneshot::channel();
            let ok = case == 0 || case == 3;
            let right = Permissions::new(3).unwrap();
            let presented = AtomicBool::new(false);
            let hrun = host.host_with(
                &h,
                v.pin().unwrap(),
                vec![],
                60,
                |mut route| {
                    // Exercise both real endpoints without sending test data to a LAN
                    // address or depending on a routable local interface.
                    let port = route.direct_addresses[0].port();
                    route.direct_addresses = vec![([127, 0, 0, 1], port).into()];
                    let _ = tx.send(route);
                },
                |path| {
                    assert!(ok);
                    assert_eq!(path.relayed, Some(false));
                    assert_eq!(host.permissions(), right);
                    let mut idr = vec![11, 1, 0, 0, 0, 0, 0, 0, 0, 1];
                    idr.extend([
                        0, 0, 0, 2, 0x67, 1, 0, 0, 0, 2, 0x68, 1, 0, 0, 0, 2, 0x65, 1,
                    ]);
                    assert!(host.submit(idr))
                },
                Services::new(right, |_, _| true),
            );
            let vrun = async {
                viewer
                    .view_with(
                        &v,
                        rx.await.unwrap(),
                        vec![],
                        |_| assert!(ok),
                        |_, _| {
                            assert!(ok);
                            presented.store(true, Ordering::Release);
                            viewer.revoke();
                            true
                        },
                        Services::new(
                            if case == 1 {
                                Permissions::default()
                            } else {
                                right
                            },
                            |_, _| true,
                        ),
                    )
                    .await
            };
            let (a, b, (), ()) = timeout(Duration::from_secs(45), async {
                tokio::join!(
                    hrun,
                    vrun,
                    approve(&host, false),
                    approve(&viewer, case == 2)
                )
            })
            .await
            .unwrap();
            if !ok {
                assert!(a.is_err() && b.is_err())
            }
            assert_eq!(presented.load(Ordering::Acquire), ok);
            assert!(viewer.ended() && host.ended());
            println!("browser case={case} first_packet={ok} retired=true");
        }
    }
}
