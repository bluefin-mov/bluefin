//! Admission for pairwise block custody. This module performs no I/O.
//!
//! Logical bytes and entries are reserved whether or not some physical bytes
//! can be reused. A peer therefore cannot query deduplication through its quota.

use crate::resource_grant::{Grant, Liveness, Scope, Subject, authorize};
use core::cmp::Reverse;

/// Bounds for custody, replicated from the local owner's committed policy.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Quota {
    pub bytes: u64,
    pub entries: u32,
}

/// The actual aggregate of the durable alias records under one grant.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Usage {
    pub bytes: u64,
    pub entries: u32,
}

/// Current space on the single filesystem that would receive the block.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct DiskSpace {
    /// Bytes available to the owner, excluding outstanding writes.
    pub free_bytes: u64,
    /// Space to protect, including the disk floor and temporary metadata.
    pub reserve_bytes: u64,
}

impl DiskSpace {
    fn usable(self) -> u64 {
        self.free_bytes.saturating_sub(self.reserve_bytes)
    }

    /// Check the full ingest even on an idempotent retry or a dedup hit.
    pub fn after_write(self, bytes: u64) -> Option<u64> {
        self.usable().checked_sub(bytes)
    }
}

impl Quota {
    /// Charge a new alias once, before touching a block file. A claim that
    /// another peer already uploaded the data cannot reduce this charge.
    pub fn admit(self, used: Usage, bytes: u64) -> Option<Usage> {
        if bytes == 0 {
            return None;
        }
        let next = Usage {
            bytes: used.bytes.checked_add(bytes)?,
            entries: used.entries.checked_add(1)?,
        };
        (next.bytes <= self.bytes && next.entries <= self.entries).then_some(next)
    }

    /// Admit one new alias and report the smaller remaining byte budget.
    /// Each subsequent alias still needs a fresh entry and space check.
    pub fn remaining_after(self, used: Usage, bytes: u64, disk: DiskSpace) -> Option<u64> {
        let next = self.admit(used, bytes)?;
        Some((self.bytes - next.bytes).min(disk.after_write(bytes)?))
    }

    /// All approved quotas must fit without depending on a future dedup hit.
    /// The free-space snapshot already excludes bytes held by this store.
    pub fn can_reserve(
        self,
        committed: Quota,
        requested: Quota,
        free_bytes: u64,
        physical_bytes: u64,
        floor_bytes: u64,
    ) -> bool {
        let usable = physical_bytes.saturating_add(free_bytes.saturating_sub(floor_bytes));
        requested.bytes != 0
            && requested.entries != 0
            && committed
                .bytes
                .checked_add(requested.bytes)
                .is_some_and(|sum| sum <= self.bytes.min(usable))
            && committed
                .entries
                .checked_add(requested.entries)
                .is_some_and(|sum| sum <= self.entries)
    }
}

/// A trusted owner snapshot for one grant. Never build this from an invitation,
/// an offer alone, or fields supplied by the requesting device.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Candidate {
    /// Current record looked up by the offered grant ID.
    pub grant: Grant,
    /// Independently verified storage owner.
    pub owner: Subject,
    /// Resource identified by the owner's store.
    pub resource: [u8; 32],
    /// Generation requested by the holder of the offer.
    pub generation: u64,
    /// Current owner lookup for this grant.
    pub live: Liveness,
    /// Committed limits for this grant.
    pub quota: Quota,
    /// Logical usage under this grant, including charged tombstones.
    pub used: Usage,
    /// Use None for offline, stale or unmeasured storage.
    pub disk: Option<DiskSpace>,
    /// Local media host preference. This confers no access.
    pub media_host: bool,
}

/// Pick one destination for a new block from the authenticated peer. Prefer
/// the largest usable byte budget. Break ties by media host preference,
/// space above reserve and finally stable IDs.
/// The owner must recheck the grant and capacity under its lock at write time.
/// Retries and reads stay with the original grant.
pub fn select(
    candidates: &[Candidate],
    peer: Subject,
    now_ms: u64,
    bytes: u64,
) -> Option<&Candidate> {
    candidates
        .iter()
        .filter_map(|candidate| {
            if !permits(
                &candidate.grant,
                candidate.owner,
                peer,
                candidate.resource,
                candidate.generation,
                now_ms,
                candidate.live,
            ) {
                return None;
            }
            let disk = candidate.disk?;
            let remaining = candidate
                .quota
                .remaining_after(candidate.used, bytes, disk)?;
            let tie = Reverse((candidate.owner.endpoint, candidate.grant.id));
            Some((
                (remaining, candidate.media_host, disk.usable(), tie),
                candidate,
            ))
        })
        .max_by_key(|(rank, _)| *rank)
        .map(|(_, candidate)| candidate)
}

/// A block alias can be accessed only by the exact recipient of a currently
/// active storage grant. The transport must derive `peer` from live key proof.
/// Hold the owner transaction through access and emission so a completed
/// revocation fences delivery.
pub fn permits(
    grant: &Grant,
    owner: Subject,
    peer: Subject,
    resource: [u8; 32],
    generation: u64,
    now_ms: u64,
    live: Liveness,
) -> bool {
    generation == grant.generation
        && authorize(
            Some(grant),
            owner,
            peer,
            resource,
            Scope::StorageCapacity,
            now_ms,
            live,
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_alias_uses_quota_and_overflow_refuses() {
        let limit = Quota {
            bytes: 12,
            entries: 2,
        };
        let first = limit.admit(Usage::default(), 6).unwrap();
        let second = limit.admit(first, 6).unwrap();
        assert_eq!(
            second,
            Usage {
                bytes: 12,
                entries: 2
            }
        );
        assert!(limit.admit(second, 1).is_none());
        assert!(
            limit
                .admit(
                    Usage {
                        bytes: u64::MAX,
                        entries: 1
                    },
                    1
                )
                .is_none()
        );
        assert!(limit.admit(Usage::default(), 0).is_none());
    }

    #[test]
    fn simulated_disk_pressure_adapts_new_reservations() {
        let limit = Quota {
            bytes: 1000,
            entries: 100,
        };
        let committed = Quota {
            bytes: 400,
            entries: 40,
        };
        let requested = Quota {
            bytes: 200,
            entries: 20,
        };
        assert!(limit.can_reserve(committed, requested, 600, 100, 100));
        assert!(!limit.can_reserve(committed, requested, 500, 100, 100));
        assert!(!limit.can_reserve(committed, requested, 50, 100, 100));
    }

    const PEER: Subject = Subject {
        account: [3; 32],
        endpoint: [4; 32],
    };

    fn candidate(id: u8, free_bytes: u64, media_host: bool) -> Candidate {
        let owner = Subject {
            account: [1; 32],
            endpoint: [id; 32],
        };
        let resource = [5; 32];
        let grant = Grant {
            id: [id; 32],
            issuer: owner,
            subject: PEER,
            resource,
            scope: Scope::StorageCapacity,
            generation: 2,
            not_before_ms: 10,
            expires_ms: 30,
        };
        Candidate {
            grant,
            owner,
            resource,
            generation: 2,
            live: Liveness::Active { generation: 2 },
            quota: Quota {
                bytes: 1000,
                entries: 10,
            },
            used: Usage::default(),
            disk: Some(DiskSpace {
                free_bytes,
                reserve_bytes: 100,
            }),
            media_host,
        }
    }

    #[test]
    fn selects_largest_usable_budget_then_media_host_then_stable_id() {
        let phone = candidate(1, 400, false);
        let mut nas = candidate(3, 1 << 44, true);
        let smaller = candidate(2, 1 << 43, true);
        let other = candidate(6, 1 << 44, true);
        assert_eq!(select(&[phone, nas], PEER, 20, 100), Some(&nas));
        assert_eq!(select(&[smaller, nas], PEER, 20, 100), Some(&nas));
        assert_eq!(select(&[nas, other], PEER, 20, 100), Some(&nas));
        assert_eq!(select(&[other, nas], PEER, 20, 100), Some(&nas));

        let laptop = candidate(7, 1 << 45, false);
        assert_eq!(select(&[laptop, nas], PEER, 20, 100), Some(&nas));
        nas.used.bytes = 700;
        assert_eq!(select(&[nas, phone], PEER, 20, 100), Some(&nas));
        nas.used.bytes += 1;
        assert_eq!(select(&[nas, phone], PEER, 20, 100), Some(&phone));
        nas.used.entries = nas.quota.entries;
        assert_eq!(select(&[nas], PEER, 20, 100), None);
    }

    #[test]
    fn each_new_alias_must_fit_one_measured_disk_after_reserve() {
        let exact = candidate(1, 200, false);
        let mut nas = candidate(2, 199, true);
        assert_eq!(select(&[nas, exact], PEER, 20, 100), Some(&exact));
        assert_eq!(select(&[nas, exact], PEER, 20, 101), None);
        assert_eq!(select(&[exact], PEER, 20, 0), None);
        nas.disk = None;
        assert_eq!(select(&[nas], PEER, 20, 1), None);
        nas.disk = Some(DiskSpace {
            free_bytes: 1,
            reserve_bytes: u64::MAX,
        });
        assert_eq!(select(&[nas], PEER, 20, 1), None);
        assert_eq!(select(&[], PEER, 20, 1), None);
    }

    #[test]
    fn selection_checks_each_grant_against_the_authenticated_peer_and_owner() {
        let phone = candidate(1, 400, false);
        let nas = candidate(2, 2000, true);
        for rejected in [
            Candidate {
                live: Liveness::Revoked,
                ..nas
            },
            Candidate {
                live: Liveness::Unknown,
                ..nas
            },
            Candidate {
                live: Liveness::Active { generation: 3 },
                ..nas
            },
            Candidate {
                generation: 1,
                ..nas
            },
            Candidate {
                owner: phone.owner,
                ..nas
            },
            Candidate {
                resource: [9; 32],
                ..nas
            },
            Candidate {
                grant: Grant {
                    scope: Scope::MediaRead,
                    ..nas.grant
                },
                ..nas
            },
        ] {
            assert_eq!(select(&[rejected, phone], PEER, 20, 1), Some(&phone));
        }
        let wrong_key = Subject {
            endpoint: [8; 32],
            ..PEER
        };
        assert_eq!(select(&[nas], wrong_key, 20, 1), None);
        assert_eq!(select(&[nas], PEER, 9, 1), None);
        assert_eq!(select(&[nas], PEER, 30, 1), None);
    }

    #[test]
    fn storage_consent_is_exact_and_never_inherits_media_access() {
        let Candidate {
            grant,
            owner,
            resource,
            live,
            ..
        } = candidate(2, 200, false);
        let peer = PEER;
        assert!(permits(&grant, owner, peer, resource, 2, 20, live));
        assert!(!permits(&grant, owner, peer, resource, 1, 20, live));
        assert!(!permits(&grant, owner, peer, resource, 2, 30, live));
        assert!(!permits(
            &grant,
            owner,
            peer,
            resource,
            2,
            20,
            Liveness::Revoked
        ));
        let same_endpoint = Subject {
            account: [7; 32],
            ..peer
        };
        assert!(!permits(
            &grant,
            owner,
            same_endpoint,
            resource,
            2,
            20,
            live
        ));
        let media_grant = Grant {
            scope: Scope::MediaRead,
            ..grant
        };
        assert!(!permits(&media_grant, owner, peer, resource, 2, 20, live));
    }
}
