//! A lookup only locates the authority. Each read still needs a live permit.
use std::{
    collections::BTreeMap,
    sync::{Arc, Mutex, Weak},
};

pub(super) const MAX_GRANTS: usize = 1024;
pub(super) type GrantIndex<T> = Mutex<BTreeMap<[u8; 32], Weak<T>>>;

pub(super) fn lookup<T>(grants: &GrantIndex<T>, id: &[u8; 32]) -> Option<Arc<T>> {
    grants.lock().ok()?.get(id)?.upgrade()
}

#[cfg(all(test, not(target_arch = "wasm32")))]
#[path = "media_index_tests.rs"]
mod tests;
