//! Process-local capacity custody. The storage owner still enforces actual free
//! space and current grants. An unacknowledged remote delete retains its charge.
use super::{SessionConnection, unavailable};
use std::{
    collections::HashMap,
    sync::{Mutex, OnceLock},
};
type Key = (String, String);
enum State {
    Active,
    PendingDelete,
    Deleting,
}
struct Entry {
    bytes: u64,
    state: State,
}
#[derive(Default)]
struct Ledger {
    entries: HashMap<Key, Entry>,
}
// An overflowed subtotal is never a reason to overbook the host.
fn fits_capacity(pending: Option<u64>, bytes: u64, available: u64) -> bool {
    bytes != 0
        && pending
            .and_then(|n| n.checked_add(bytes))
            .is_some_and(|n| n <= available)
}

impl Ledger {
    fn reserve(&mut self, key: Key, bytes: u64, available: u64) -> bool {
        if self.entries.contains_key(&key) {
            return false;
        }
        let pending = self
            .entries
            .iter()
            .filter(|(k, _)| k.0 == key.0)
            .try_fold(0u64, |sum, (_, entry)| sum.checked_add(entry.bytes));
        if !fits_capacity(pending, bytes, available) {
            return false;
        }
        self.entries.insert(
            key,
            Entry {
                bytes,
                state: State::Active,
            },
        );
        true
    }
}
static LEDGER: OnceLock<Mutex<Ledger>> = OnceLock::new();
fn ledger() -> &'static Mutex<Ledger> {
    LEDGER.get_or_init(Mutex::default)
}
/// One admission. Moving or dropping it cannot release another operation's bytes.
#[must_use]
pub(super) struct Capacity {
    key: Key,
    retained: bool,
}
impl Capacity {
    pub(super) fn reserve(host: String, id: String, bytes: u64, available: u64) -> Option<Self> {
        let key = (host, id);
        ledger()
            .lock()
            .ok()?
            .reserve(key.clone(), bytes, available)
            .then(|| Self {
                key,
                retained: false,
            })
    }
    pub(super) fn retain(mut self) {
        // Poisoned accounting fails future admission. Never free uncertain work.
        self.retained = true;
        if let Ok(mut ledger) = ledger().lock() {
            if let Some(entry) = ledger.entries.get_mut(&self.key) {
                entry.state = State::PendingDelete;
            }
        }
    }
}
impl Drop for Capacity {
    fn drop(&mut self) {
        if !self.retained {
            if let Ok(mut ledger) = ledger().lock() {
                ledger.entries.remove(&self.key);
            }
        }
    }
}
/// Claim each pending delete once, without retaining credentials across sign-out.
/// The caller supplies a connection for the same pinned server and device.
/// Its current account and the library's write grant are checked on every delete.
pub(super) fn reconcile(host: &SessionConnection) -> Result<(), String> {
    let scope = host.download_scope();
    let jobs = {
        let mut ledger = ledger().lock().map_err(|_| unavailable())?;
        ledger
            .entries
            .iter_mut()
            .filter_map(|(key, entry)| {
                if key.0 != scope || !matches!(entry.state, State::PendingDelete) {
                    return None;
                }
                entry.state = State::Deleting;
                Some(key.clone())
            })
            .collect::<Vec<_>>()
    };
    for key in jobs {
        let deleted = host
            .operation(serde_json::json!({"op":"delete","id":key.1}), &[])
            .is_ok();
        let mut ledger = ledger().lock().map_err(|_| unavailable())?;
        if deleted {
            ledger.entries.remove(&key);
        } else if let Some(entry) = ledger.entries.get_mut(&key) {
            entry.state = State::PendingDelete;
        }
    }
    Ok(())
}
#[cfg(test)]
pub(super) fn pending(host: &str) -> u64 {
    ledger()
        .lock()
        .unwrap()
        .entries
        .iter()
        .filter(|(k, _)| k.0 == host)
        .map(|(_, e)| e.bytes)
        .sum()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn simultaneous_reservations_and_duplicate_identity_conserve_space() {
        let mut l = Ledger::default();
        let a = ("host".into(), "a".into());
        let b = ("host".into(), "b".into());
        assert!(l.reserve(a.clone(), 7, 10));
        assert!(!l.reserve(a.clone(), 1, 10));
        assert!(!l.reserve(b.clone(), 4, 10));
        assert_eq!(l.entries[&a].bytes, 7);
        assert!(l.reserve(b.clone(), 3, 10));
        l.entries.remove(&a);
        assert!(!l.reserve(a.clone(), 8, 10));
        assert!(l.reserve(a, 7, 10));
        assert!(l.reserve(("other".into(), "a".into()), 10, 10));
    }
    #[test]
    fn duplicate_guard_cannot_release_original_and_drop_is_exact() {
        let host = "capacity-guard-fixture".to_owned();
        let one = Capacity::reserve(host.clone(), "a".into(), 7, 10).unwrap();
        assert!(Capacity::reserve(host.clone(), "a".into(), 1, 10).is_none());
        assert_eq!(pending(&host), 7);
        assert!(Capacity::reserve(host.clone(), "b".into(), 4, 10).is_none());
        assert_eq!(pending(&host), 7);
        drop(one);
        assert_eq!(pending(&host), 0);
        drop(Capacity::reserve(host.clone(), "b".into(), 10, 10).unwrap());
        assert_eq!(pending(&host), 0);
    }
    #[test]
    fn concurrent_admission_cannot_spend_the_last_bytes_twice() {
        let start = std::sync::Arc::new(std::sync::Barrier::new(8));
        let finish = std::sync::Arc::new(std::sync::Barrier::new(8));
        let host = "capacity-concurrent-fixture";
        let threads = (0..8)
            .map(|i| {
                let start = start.clone();
                let finish = finish.clone();
                std::thread::spawn(move || {
                    start.wait();
                    let reserved = Capacity::reserve(host.into(), i.to_string(), 7, 10);
                    let won = reserved.is_some();
                    finish.wait();
                    drop(reserved);
                    won as usize
                })
            })
            .collect::<Vec<_>>();
        assert_eq!(
            threads
                .into_iter()
                .map(|t| t.join().unwrap())
                .sum::<usize>(),
            1
        );
        assert_eq!(pending(host), 0);
    }
    #[test]
    fn capacity_overflow_and_changed_observation_refuse_without_mutation() {
        let mut l = Ledger::default();
        let a = ("host".into(), "a".into());
        assert!(!l.reserve(a.clone(), 0, 10));
        assert!(l.reserve(a.clone(), u64::MAX, u64::MAX));
        assert!(!l.reserve(("host".into(), "b".into()), 1, u64::MAX));
        assert!(!l.reserve(("host".into(), "b".into()), 1, 0));
        assert_eq!(l.entries.len(), 1);
    }
}
