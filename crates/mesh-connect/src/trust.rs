//! Pure decisions shared with the Connect Kani harness. Cryptographic
//! validity is an input established by the pinned library verifiers.
pub(crate) const fn both_verified(classical: bool, post_quantum: bool) -> bool {
    classical && post_quantum
}

#[cfg_attr(not(feature = "mesh-protocols"), allow(dead_code))]
pub(crate) const fn fresh_release(
    installed: u64,
    build: u64,
    issued: u64,
    expires: u64,
    now: u64,
) -> bool {
    installed != 0
        && build > installed
        && issued <= now
        && now < expires
        && expires - issued <= 30 * 86400
}

/// Owner clocks are authoritative. Clock rollback, overflow and stale requests
/// must invalidate a decision, including one already signed by an administrator.
#[cfg_attr(target_arch = "wasm32", allow(dead_code))]
pub(crate) const fn current_review(issued_ms: u64, now_ms: u64) -> bool {
    now_ms >= issued_ms && now_ms - issued_ms < 120_000
}
