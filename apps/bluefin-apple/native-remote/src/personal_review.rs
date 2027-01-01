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
        if peer.endpoint_id == [0; 32]
            || peer.certificate_sha256 == [0; 32]
            || peer.endpoint_id == device.listener_endpoint_id()?
            || peer.certificate_sha256 == device.certificate_sha256()
        {
            return Err(Error::Authentication);
        }
        let ledger = Arc::new(Ledger::open(path, key, current, &device)?);
        let owner = Owner::personal(device, ledger, policy)?;
        Ok(Self {
            owner,
            details: Details {
                current,
                peer,
                role,
                requested,
            },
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
