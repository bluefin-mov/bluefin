//! Bounded battery RAM journal. Game identity hashes the system and cartridge,
//! never a display title or path. Only RAM/clock data crosses this boundary.
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
const STORAGE: &str = "bluefin.gpui.battery.v1";
const MAX_BYTES: usize = 256 * 1024;
const MAX_JOURNAL: usize = 8 * 1024 * 1024;
#[derive(Default, Serialize, Deserialize)]
struct Journal {
    version: u8,
    entries: BTreeMap<String, History>,
}
#[derive(Default, Serialize, Deserialize)]
struct History {
    current: Option<Revision>,
    previous: Option<Revision>,
}
#[derive(Serialize, Deserialize)]
struct Revision {
    sequence: u64,
    digest: String,
    data: String,
}
fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}
fn decode(value: &str) -> Option<Vec<u8>> {
    if value.len() > MAX_BYTES * 2 || value.len() % 2 != 0 {
        return None;
    }
    value
        .as_bytes()
        .chunks_exact(2)
        .map(|p| {
            let a = (p[0] as char).to_digit(16)?;
            let b = (p[1] as char).to_digit(16)?;
            Some((a * 16 + b) as u8)
        })
        .collect()
}
pub(super) fn identity(system: &str, rom: &[u8]) -> String {
    let mut h = Sha256::new();
    h.update(system.as_bytes());
    h.update([0]);
    h.update(rom);
    hex(&h.finalize())
}
fn parse(raw: Option<&str>) -> Option<Journal> {
    let Some(raw) = raw else {
        return Some(Journal {
            version: 1,
            ..Default::default()
        });
    };
    if raw.len() > MAX_JOURNAL {
        return None;
    }
    let j: Journal = serde_json::from_str(raw).ok()?;
    (j.version == 1 && j.entries.len() <= 128).then_some(j)
}
impl Revision {
    fn bytes(&self) -> Option<Vec<u8>> {
        let data = decode(&self.data)?;
        (!data.is_empty() && hex(&Sha256::digest(&data)) == self.digest).then_some(data)
    }
}
fn read(raw: Option<&str>, key: &str) -> Option<Vec<u8>> {
    let j = parse(raw)?;
    let h = j.entries.get(key)?;
    h.current
        .as_ref()
        .and_then(Revision::bytes)
        .or_else(|| h.previous.as_ref().and_then(Revision::bytes))
}
fn update(raw: Option<&str>, key: &str, data: &[u8]) -> Option<String> {
    if key.len() != 64
        || !key.bytes().all(|c| c.is_ascii_hexdigit())
        || data.is_empty()
        || data.len() > MAX_BYTES
    {
        return None;
    }
    let mut j = parse(raw)?;
    if !j.entries.contains_key(key) && j.entries.len() == 128 {
        return None;
    }
    let h = j.entries.entry(key.to_owned()).or_default();
    let current_valid = h.current.as_ref().and_then(Revision::bytes).is_some();
    let old = if current_valid {
        h.current.take()
    } else {
        h.previous.take().filter(|r| r.bytes().is_some())
    };
    let sequence = old
        .as_ref()
        .map_or(Some(1), |r| r.sequence.checked_add(1))?;
    let same = old.as_ref().and_then(Revision::bytes).as_deref() == Some(data);
    if same {
        return raw.map(str::to_owned);
    }
    h.previous = old;
    h.current = Some(Revision {
        sequence,
        digest: hex(&Sha256::digest(data)),
        data: hex(data),
    });
    let text = serde_json::to_string(&j).ok()?;
    (text.len() <= MAX_JOURNAL).then_some(text)
}
fn prepare(
    raw: Option<&str>,
    key: &str,
    data: &[u8],
    expected: &Option<Vec<u8>>,
) -> Option<String> {
    if read(raw, key) != *expected {
        return None;
    }
    update(raw, key, data)
}
pub(super) fn load(key: &str) -> Option<Vec<u8>> {
    #[cfg(test)]
    {
        let _ = key;
        None
    }
    #[cfg(not(test))]
    {
        read(super::host::game_battery_read(STORAGE).as_deref(), key)
    }
}
pub(super) fn save(key: &str, data: &[u8], expected: &mut Option<Vec<u8>>) -> bool {
    if expected.as_deref() == Some(data) {
        return true;
    }
    #[cfg(test)]
    {
        let _ = (key, data, expected);
        true
    }
    #[cfg(not(test))]
    {
        let old = super::host::game_battery_read(STORAGE);
        let Some(new) = prepare(old.as_deref(), key, data, expected) else {
            return false;
        };
        if old.as_deref() == Some(&new) {
            return true;
        }
        if !super::host::game_battery_write(STORAGE, old.as_deref(), &new) {
            return false;
        }
        *expected = Some(data.to_vec());
        true
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn battery_history_restores_after_corruption_and_preserves_other_games() {
        let a = identity("nes", b"original-a");
        let b = identity("nes", b"original-b");
        let s = update(None, &a, &[1, 2, 3]).unwrap();
        let s = update(Some(&s), &a, &[4, 5, 6]).unwrap();
        let s = update(Some(&s), &b, &[7, 8]).unwrap();
        assert_eq!(read(Some(&s), &a), Some(vec![4, 5, 6]));
        let mut j = parse(Some(&s)).unwrap();
        j.entries
            .get_mut(&a)
            .unwrap()
            .current
            .as_mut()
            .unwrap()
            .data = "broken".into();
        let damaged = serde_json::to_string(&j).unwrap();
        assert_eq!(read(Some(&damaged), &a), Some(vec![1, 2, 3]));
        let repaired = update(Some(&damaged), &a, &[9]).unwrap();
        assert_eq!(read(Some(&repaired), &a), Some(vec![9]));
        assert_eq!(read(Some(&repaired), &b), Some(vec![7, 8]));
    }
    #[test]
    fn concurrent_writers_cannot_overwrite_newer_battery() {
        let a = identity("nes", b"original-a");
        let b = identity("nes", b"original-b");
        let first = prepare(None, &a, &[1], &None).unwrap();
        let other_game = prepare(Some(&first), &b, &[7], &None).unwrap();
        let second = prepare(Some(&other_game), &a, &[2], &Some(vec![1])).unwrap();
        assert!(prepare(Some(&second), &a, &[3], &Some(vec![1])).is_none());
        assert!(prepare(Some(&second), &a, &[3], &None).is_none());
        assert_eq!(read(Some(&second), &a), Some(vec![2]));
        assert_eq!(read(Some(&second), &b), Some(vec![7]));
    }
    #[test]
    fn cartridge_count_and_journal_bytes_stay_bounded() {
        let mut raw = None;
        for n in 0..128u8 {
            raw = Some(update(raw.as_deref(), &identity("gb", &[n]), &[n, 2]).unwrap());
        }
        assert!(update(raw.as_deref(), &identity("gb", b"new"), &[1]).is_none());
        assert!(
            update(
                Some(&" ".repeat(MAX_JOURNAL + 1)),
                &identity("gb", b"a"),
                &[1]
            )
            .is_none()
        );
    }
    #[test]
    fn malformed_full_or_future_journals_are_preserved() {
        let key = identity("gb", b"original");
        assert!(update(Some("invalid"), &key, &[1]).is_none());
        assert!(update(Some(r#"{"version":2,"entries":{}}"#), &key, &[1]).is_none());
        assert!(update(None, &key, &vec![1; MAX_BYTES + 1]).is_none());
        assert!(update(None, "path/other", &[1]).is_none());
        assert_ne!(identity("gb", b"a"), identity("nes", b"a"));
        let s = update(None, &key, &[1]).unwrap();
        assert_eq!(update(Some(&s), &key, &[1]).as_deref(), Some(s.as_str()));
        assert!(!s.contains("original"));
    }
}
