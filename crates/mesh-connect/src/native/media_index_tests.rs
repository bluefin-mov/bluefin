//! Run with cargo test --release -p mesh-connect --features native --lib media_index -- --nocapture.
//! Uncontended first-request lookup and decision on preauthenticated inputs.
//! Excludes transport, receipt, deadline, storage and the second check before send.
use super::{GrantIndex, MAX_GRANTS, lookup};
use crate::resource_grant::{Grant, Liveness, MediaRead, Scope, StorageCapacity, Subject};
use std::{hint::black_box, sync::Arc, time::Instant};
use tokio::sync::Mutex;

fn id(slot: usize) -> [u8; 32] {
    let mut id = [6; 32];
    id[..8].copy_from_slice(&(slot as u64).to_be_bytes());
    id
}

#[test]
fn missing_dropped_and_poisoned_entries_deny() {
    let index = GrantIndex::default();
    let current = Arc::new(());
    index
        .lock()
        .unwrap()
        .insert(id(0), Arc::downgrade(&current));
    assert!(lookup(&index, &id(1)).is_none());
    assert!(Arc::ptr_eq(&current, &lookup(&index, &id(0)).unwrap()));
    drop(current);
    assert!(lookup(&index, &id(0)).is_none());

    let next = Arc::new(());
    index.lock().unwrap().insert(id(0), Arc::downgrade(&next));
    assert!(
        std::panic::catch_unwind(|| {
            let _guard = index.lock().unwrap();
            panic!("simulate registry failure");
        })
        .is_err()
    );
    assert!(lookup(&index, &id(0)).is_none());
}

#[test]
fn cached_media_decision() {
    tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap()
        .block_on(measure());
}

async fn measure() {
    const SAMPLES: usize = 100_000;
    let owner = Subject {
        account: [1; 32],
        endpoint: [2; 32],
    };
    let peer = Subject {
        account: [3; 32],
        endpoint: [4; 32],
    };
    let resource = [5; 32];
    let authorities: Vec<_> = (0..MAX_GRANTS)
        .map(|slot| {
            let grant = Grant {
                id: id(slot),
                issuer: owner,
                subject: peer,
                resource,
                scope: Scope::MediaRead,
                generation: 1,
                not_before_ms: 5,
                expires_ms: 60_000,
            };
            let live = if slot % 4 == 0 {
                Liveness::Revoked
            } else {
                Liveness::Active { generation: 1 }
            };
            Arc::new((grant, Mutex::new(live)))
        })
        .collect();
    let index: GrantIndex<_> = std::sync::Mutex::new(
        authorities
            .iter()
            .map(|a| (a.0.id, Arc::downgrade(a)))
            .collect(),
    );
    let mut ns = Vec::with_capacity(SAMPLES);
    let mut allowed = 0;
    for i in 0..SAMPLES {
        // Coprime stride visits every slot before repeating.
        let slot = (i * 613) % MAX_GRANTS;
        let key = id(slot);
        let start = Instant::now();
        let authority = lookup(black_box(&index), black_box(&key)).unwrap();
        let (grant, fence) = &*authority;
        let live = fence.lock().await;
        let decision = black_box(
            grant
                .permit::<MediaRead>(
                    black_box(owner),
                    black_box(peer),
                    black_box(resource),
                    black_box(10),
                    *live,
                )
                .is_some(),
        );
        ns.push(start.elapsed().as_nanos());
        assert_eq!(grant.id, key);
        assert_eq!(decision, slot % 4 != 0);
        allowed += usize::from(decision);
        // Excluded from timing. Reuse the exact same principals and resource.
        assert!(
            grant
                .permit::<StorageCapacity>(owner, peer, resource, 10, *live)
                .is_none()
        );
    }
    assert_eq!(allowed, 75_000);
    ns.sort_unstable();
    let p99 = ns[SAMPLES * 99 / 100 - 1];
    println!(
        "peer_media_lookup_and_permit arch={} n={SAMPLES} p50={}ns p95={}ns p99={p99}ns max={}ns ge_1ms={}",
        std::env::consts::ARCH,
        ns[SAMPLES / 2 - 1],
        ns[SAMPLES * 95 / 100 - 1],
        ns[SAMPLES - 1],
        ns.iter().filter(|&&t| t >= 1_000_000).count(),
    );
    assert!(
        p99 < 1_000_000,
        "cached media decision p99 must be below 1 ms"
    );
}
