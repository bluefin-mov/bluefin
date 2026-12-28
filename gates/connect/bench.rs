//! Measure only the production in-memory authorization predicate. A record,
//! revocation state and authenticated principal are already available.
#[allow(dead_code)]
#[path = "../../crates/mesh-connect/src/resource_grant.rs"]
mod resource_grant;
use resource_grant::*;
use std::{hint::black_box, time::Instant};
fn main() {
    let owner = Subject {
        account: [1; 32],
        endpoint: [2; 32],
    };
    let peer = Subject {
        account: [3; 32],
        endpoint: [4; 32],
    };
    let resource = [5; 32];
    let record = Grant {
        id: [6; 32],
        issuer: owner,
        subject: peer,
        resource,
        scope: Scope::MediaRead,
        generation: 1,
        not_before_ms: 5,
        expires_ms: 60_000,
    };
    let mut times = Vec::with_capacity(100_000);
    let mut allowed = 0;
    for i in 0..100_000 {
        let state = if i % 4 == 0 {
            Liveness::Revoked
        } else {
            Liveness::Active { generation: 1 }
        };
        let start = Instant::now();
        let decision = black_box(&record).permit::<MediaRead>(
            black_box(owner),
            black_box(peer),
            black_box(resource),
            black_box(10),
            black_box(state),
        );
        allowed += usize::from(black_box(decision.is_some()));
        times.push(start.elapsed().as_nanos());
    }
    assert_eq!(allowed, 75000);
    times.sort_unstable();
    println!(
        "n={} p50={}ns p95={}ns p99={}ns",
        times.len(),
        times[49999],
        times[94999],
        times[98999]
    );
    assert!(
        times[98999] < 1_000_000,
        "in-memory authorization p99 exceeded 1 ms"
    );
}
