//! Reopen protected native account custody for one foreground Remote review.
//! The platform obtains local user verification before releasing the vault key
//! and supplies the separately protected current checkpoint and linked peer pin.
use super::*;
use mesh_connect::account::{authority::ledger::Checkpoint, vault::VaultKey};
use std::path::Path as FilePath;

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Details {
    pub current: Checkpoint,
    pub peer: Peer,
    pub role: ScreenRole,
    pub requested: Permissions,
}

/// No serialization, copying or implicit approval. Dropping cancels the review.
/// Opening this value never enrolls a member or issues a resource grant.
#[must_use]
pub struct PersonalReview {
    owner: Owner,
    details: Details,
}

impl PersonalReview {
    /// Reopen an existing ledger. A missing key, anchor or ledger requires the
    /// platform's existing recovery flow. Never infer the anchor from the file.
    #[allow(clippy::too_many_arguments)]
    pub fn reopen(
        device: DeviceIdentity,
        path: &FilePath,
        key: VaultKey,
        current: Checkpoint,
        policy: tokio::sync::watch::Receiver<Policy>,
        peer: Peer,
        role: ScreenRole,
        requested: Permissions,
    ) -> Result<Self> {
        let ledger = Arc::new(Ledger::open(path, key, current, &device)?);
        Self::from_existing(device, ledger, current, policy, peer, role, requested)
    }

    /// Reuse an existing platform custody adapter's verified ledger and
    /// independently protected checkpoint. This avoids a parallel key store
    /// or passing wrapping keys through C/Swift. The caller has already verified
    /// the foreground person and retains its normal journal/process lease.
    /// A pairing profile or NAS library session cannot produce this value.
    #[allow(clippy::too_many_arguments)]
    pub fn from_existing(
        device: DeviceIdentity,
        ledger: Arc<Ledger>,
        current: Checkpoint,
        policy: tokio::sync::watch::Receiver<Policy>,
        peer: Peer,
        role: ScreenRole,
        requested: Permissions,
    ) -> Result<Self> {
        if ledger.checkpoint() != current
            || peer.endpoint_id == [0; 32]
            || peer.certificate_sha256 == [0; 32]
            || peer.endpoint_id == device.listener_endpoint_id()?
            || peer.certificate_sha256 == device.certificate_sha256()
        {
            return Err(Error::Authentication);
        }
        let owner = Owner::personal(device, ledger, policy)?;
        Ok(Self {
            owner,
            details: Details { current, peer, role, requested },
        })
    }

    pub fn details(&self) -> Details {
        self.details
    }

    /// Called only after the foreground native UI verifies the person and
    /// confirms these exact details. Recheck policy freshness after the UI
    /// wait. The returned Owner still needs the exact live grants on its
    /// authenticated transport. Confirmation itself creates no permission.
    pub fn confirm(self, confirmed: Details) -> Result<(Owner, Details)> {
        if confirmed != self.details {
            return Err(Error::Authentication);
        }
        let Owner { device, authority } = self.owner;
        let Authority::Personal { ledger, policy, .. } = authority else {
            return Err(Error::Authentication);
        };
        let mut owner = Owner::personal(device, ledger, policy)?;
        let Authority::Personal { review, .. } = &mut owner.authority else {
            return Err(Error::Authentication);
        };
        *review = Some(self.details);
        Ok((owner, self.details))
    }
}

/// Single-use native call authority. Constructed by the protected Rust custody
/// adapter after native user verification and exact foreground review. Neither
/// a Swift login token, Connect pairing seed nor browser JavaScript can create it.
/// Keep this handle alive until the blocking native call returns.
pub struct NativeApproval(Mutex<Option<Owner>>);

impl NativeApproval {
    pub fn confirm(review: PersonalReview, confirmed: Details) -> Result<Box<Self>> {
        let (owner, _) = review.confirm(confirmed)?;
        Ok(Box::new(Self(Mutex::new(Some(owner)))))
    }

    /// Claim immediately on entering the native ABI, before parsing arguments
    /// or scheduling work. A malformed attempt consumes foreground consent too.
    /// The worker owns its authority; it never borrows the opaque Swift handle.
    pub(super) fn claim(&self) -> Result<Owner> {
        self.0.lock().map_err(|_| Error::Authentication)?
            .take().ok_or(Error::Authentication)
    }

    pub(super) fn validate(owner: Owner, peer: Peer, role: ScreenRole, rights: Permissions) -> Result<Owner> {
        if !owner.matches_review(peer, role, rights) {
            return Err(Error::Authentication);
        }
        let Authority::Personal { ledger, policy, review: Some(_) } = &owner.authority else {
            return Err(Error::Authentication);
        };
        if ledger.checkpoint() != policy.borrow().current
            || !matches!(policy.has_changed(), Ok(false)) {
            return Err(Error::Authentication);
        }
        Ok(owner)
    }

    #[cfg(test)]
    fn take(&self, peer: Peer, role: ScreenRole, rights: Permissions) -> Result<Owner> {
        Self::validate(self.claim()?, peer, role, rights)
    }

}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn custody_review_requires_existing_key_anchor_installation_and_exact_confirmation() {
        let dir = std::env::temp_dir().join(format!(
            "bf-review-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir(&dir).unwrap();
        let path = dir.join("membership.redb");
        let device = DeviceIdentity::generate().unwrap();
        let peer_key = DeviceIdentity::generate().unwrap();
        let peer = Peer {
            endpoint_id: peer_key.listener_endpoint_id().unwrap(),
            certificate_sha256: peer_key.certificate_sha256(),
        };
        let key = VaultKey::generate().unwrap();
        let saved = Zeroizing::new(*key.for_storage());
        let (ledger, _) = Ledger::create(&path, key, &device).unwrap();
        let current = ledger.checkpoint();
        drop(ledger);
        let (publisher, policy) = tokio::sync::watch::channel(Policy {
            current,
            grants: vec![],
        });
        let open = |p: &FilePath, k, c, identity: DeviceIdentity| {
            PersonalReview::reopen(
                identity,
                p,
                k,
                c,
                policy.clone(),
                peer,
                ScreenRole::Share,
                Permissions::default(),
            )
        };
        assert!(
            open(
                &dir.join("absent"),
                VaultKey::from_bytes(saved.clone()).unwrap(),
                current,
                device.clone()
            )
            .is_err()
        );
        assert!(!dir.join("absent").exists());
        assert!(
            open(
                &path,
                VaultKey::generate().unwrap(),
                current,
                device.clone()
            )
            .is_err()
        );
        let mut wrong = current;
        wrong.head[0] ^= 1;
        assert!(
            open(
                &path,
                VaultKey::from_bytes(saved.clone()).unwrap(),
                wrong,
                device.clone()
            )
            .is_err()
        );
        assert!(
            open(
                &path,
                VaultKey::from_bytes(saved.clone()).unwrap(),
                current,
                DeviceIdentity::generate().unwrap()
            )
            .is_err()
        );
        for field in 0..4 {
            let review = open(
                &path,
                VaultKey::from_bytes(saved.clone()).unwrap(),
                current,
                device.clone(),
            )
            .unwrap();
            assert!(review.details().current == current);
            let mut changed = review.details();
            match field {
                0 => changed.peer.certificate_sha256[0] ^= 1,
                1 => changed.role = ScreenRole::View,
                2 => changed.requested = Permissions::new(3).unwrap(),
                _ => changed.current.head[0] ^= 1,
            }
            assert!(review.confirm(changed).is_err());
        }
        let review = open(
            &path,
            VaultKey::from_bytes(saved.clone()).unwrap(),
            current,
            device.clone(),
        )
        .unwrap();
        let details = review.details();
        let (owner, confirmed) = review.confirm(details).unwrap();
        assert!(confirmed == details);
        assert!(owner.pin().unwrap().endpoint_id == device.listener_endpoint_id().unwrap());
        assert!(owner.matches_review(peer, ScreenRole::Share, Permissions::default()));
        assert!(!owner.matches_review(peer, ScreenRole::View, Permissions::default()));
        assert!(!owner.matches_review(peer, ScreenRole::Share, Permissions::new(1).unwrap()));
        let mut wrong_peer = peer;
        wrong_peer.certificate_sha256[0] ^= 1;
        assert!(!owner.matches_review(wrong_peer, ScreenRole::Share, Permissions::default()));
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        rt.block_on(async {
            let call = Call::default();
            let result = call
                .host_with(
                    &owner,
                    wrong_peer,
                    vec![],
                    60,
                    |_| panic!("wrong peer reached listener"),
                    |_| panic!("wrong peer reached capture"),
                    Services::disabled(),
                )
                .await;
            assert!(result.is_err());
            let call = Call::default();
            let result = call
                .host_with(
                    &owner,
                    peer,
                    vec![],
                    60,
                    |_| panic!("broader rights reached listener"),
                    |_| panic!("broader rights reached capture"),
                    Services::new(Permissions::new(1).unwrap(), |_, _| false),
                )
                .await;
            assert!(result.is_err());
            let call = Call::default();
            let route = PeerRoute {
                peer,
                relay_urls: vec![],
                direct_addresses: vec![],
            };
            let result = call
                .view(
                    &owner,
                    route,
                    vec![],
                    |_| panic!("wrong role connected"),
                    |_, _| panic!("wrong role decoded"),
                )
                .await;
            assert!(result.is_err());
        });
        drop(owner);
        let review = open(
            &path,
            VaultKey::from_bytes(saved.clone()).unwrap(),
            current,
            device.clone(),
        )
        .unwrap();
        let details = review.details();
        publisher
            .send(Policy {
                current,
                grants: vec![],
            })
            .unwrap();
        assert!(review.confirm(details).is_err());
        let ledger = Ledger::open(
            &path,
            VaultKey::from_bytes(saved).unwrap(),
            current,
            &device,
        )
        .unwrap();
        assert!(ledger.checkpoint() == current);
        drop(ledger);
        std::fs::remove_dir_all(dir).unwrap();
    }
}


#[cfg(test)]
mod native_tests {
    use super::*;
    fn fixture(bits: u8) -> (Box<NativeApproval>, tokio::sync::watch::Sender<Policy>, Peer, std::path::PathBuf) {
        let dir = std::env::temp_dir().join(format!("bf-native-approval-{}-{}", std::process::id(),
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
        std::fs::create_dir(&dir).unwrap();
        let device = DeviceIdentity::generate().unwrap();
        let remote = DeviceIdentity::generate().unwrap();
        let peer = Peer { endpoint_id: remote.listener_endpoint_id().unwrap(), certificate_sha256: remote.certificate_sha256() };
        let key = VaultKey::generate().unwrap();
        let saved = Zeroizing::new(*key.for_storage());
        let path = dir.join("membership");
        let (ledger, _) = Ledger::create(&path, key, &device).unwrap();
        let current = ledger.checkpoint(); drop(ledger);
        let (publisher, policy) = tokio::sync::watch::channel(Policy { current, grants: vec![] });
        let review = PersonalReview::reopen(device, &path, VaultKey::from_bytes(saved).unwrap(), current,
            policy, peer, ScreenRole::View, Permissions::new(bits).unwrap()).unwrap();
        let details = review.details();
        let approval = NativeApproval::confirm(review, details).unwrap();
        (approval, publisher, peer, dir)
    }
    #[test]
    fn native_approval_is_exact_single_use_and_rechecks_withdrawal() {
        for case in 0..6 {
            let (approval, publisher, peer, dir) = fixture(0);
            let mut used_peer = peer;
            let mut role = ScreenRole::View;
            let mut rights = Permissions::default();
            match case {
                0 => used_peer.endpoint_id[0] ^= 1,
                1 => used_peer.certificate_sha256[0] ^= 1,
                2 => role = ScreenRole::Share,
                3 => rights = Permissions::new(1).unwrap(),
                4 => rights = Permissions::new(2).unwrap(),
                _ => { let current = publisher.borrow().current;
                    publisher.send(Policy { current, grants: vec![] }).unwrap(); }
            }
            assert!(approval.take(used_peer, role, rights).is_err());
            assert!(approval.take(peer, ScreenRole::View, Permissions::default()).is_err());
            drop(approval); drop(publisher); std::fs::remove_dir_all(dir).unwrap();
        }
        let (approval, publisher, peer, dir) = fixture(3);
        let owner = approval.take(peer, ScreenRole::View, Permissions::new(1).unwrap()).unwrap();
        assert!(owner.matches_review(peer, ScreenRole::View, Permissions::new(1).unwrap()));
        assert!(approval.take(peer, ScreenRole::View, Permissions::default()).is_err());
        drop(owner); drop(approval); drop(publisher); std::fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn native_abi_refuses_substituted_role_before_transport_or_callbacks() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        static CALLBACKS: AtomicUsize = AtomicUsize::new(0);
        extern "C" fn ready(_: *mut std::ffi::c_void, _: i32, _: u64) { CALLBACKS.fetch_add(1, Ordering::SeqCst); }
        let (approval, publisher, peer, dir) = fixture(0);
        let route = serde_json::to_vec(&PeerRoute { peer, relay_urls: vec![], direct_addresses: vec!["127.0.0.1:9".parse().unwrap()] }).unwrap();
        let relays = b"[]";
        let call = Arc::new(Call::default());
        let result = unsafe { crate::bridge::bf_native_run_personal(&call, &*approval,
            route.as_ptr(), route.len(), relays.as_ptr(), relays.len(), 60,
            std::ptr::null_mut(), None, Some(ready), None, 0, None) };
        assert!(!result);
        assert_eq!(CALLBACKS.load(Ordering::SeqCst), 0);
        assert!(approval.take(peer, ScreenRole::View, Permissions::default()).is_err());
        drop(approval); drop(publisher); std::fs::remove_dir_all(dir).unwrap();
    }
}
