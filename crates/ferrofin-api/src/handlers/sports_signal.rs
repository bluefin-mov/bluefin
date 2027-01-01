//! Read a local, operator-configured record of successful tuner decodes. A
//! schedule, a channel label or an HTTP response alone cannot attest playback.
//! Never fetch a URL from a listing. The normal access checks still own tuning.
use std::{collections::HashMap, io::Read, path::Path};

use bluefin_contract::sports::SignalState;
use ferrofin_model::dto::BaseItemDto;
use serde::Deserialize;

const MAX_BYTES: u64 = 512 * 1024;
const FRESH_SECONDS: i64 = 180;

#[derive(Deserialize)]
#[serde(untagged)]
enum Number {
    Text(String),
    Integer(u64),
}

#[derive(Deserialize)]
struct Decode {
    channel_number: Number,
    channel_name: String,
    program_title: String,
    start: i64,
    end: i64,
    checked: i64,
    audio_video_decoded: bool,
}

#[derive(Deserialize)]
struct Snapshot {
    schema: u32,
    generated_at: i64,
    entries: Vec<Decode>,
}

#[derive(Default)]
pub(in super::super) struct Signals(HashMap<String, Vec<Decode>>);

impl Signals {
    pub(in super::super) async fn current(now: i64) -> Self {
        let Some(path) = std::env::var_os("BLUEFIN_SPORTS_SIGNAL_FILE") else {
            return Self::default();
        };
        tokio::task::spawn_blocking(move || Self::read(Path::new(&path), now))
            .await
            .ok()
            .flatten()
            .unwrap_or_default()
    }

    fn read(path: &Path, now: i64) -> Option<Self> {
        if !path.is_absolute() {
            return None;
        }
        let metadata = path.symlink_metadata().ok()?;
        if !metadata.is_file() || metadata.len() > MAX_BYTES {
            return None;
        }
        let mut data = Vec::new();
        std::fs::File::open(path)
            .ok()?
            .take(MAX_BYTES + 1)
            .read_to_end(&mut data)
            .ok()?;
        Self::parse(&data, now)
    }

    fn parse(data: &[u8], now: i64) -> Option<Self> {
        if data.len() as u64 > MAX_BYTES {
            return None;
        }
        let snapshot: Snapshot = serde_json::from_slice(data).ok()?;
        if snapshot.schema != 1
            || snapshot.entries.len() > 1024
            || !(0..FRESH_SECONDS).contains(&now.checked_sub(snapshot.generated_at)?)
        {
            return None;
        }
        let mut index = Self::default();
        for row in snapshot.entries {
            if !row.audio_video_decoded
                || row.checked > snapshot.generated_at
                || row.start > row.checked
                || now >= row.end
                || row.checked.saturating_add(FRESH_SECONDS) <= now
                || row.channel_name.trim().is_empty()
                || row.program_title.trim().is_empty()
            {
                continue;
            }
            let number = match &row.channel_number {
                Number::Integer(n) => n.to_string(),
                Number::Text(s) if !s.trim().is_empty() => s.clone(),
                Number::Text(_) => continue,
            };
            index.0.entry(number).or_default().push(row);
        }
        Some(index)
    }

    pub(in super::super) fn valid_until(&self, program: &BaseItemDto) -> Option<i64> {
        let rows = self.0.get(program.channel_number.as_ref()?)?;
        let name = program.channel_name.as_deref()?;
        let title = program.name.as_deref()?;
        let start = program.start_date?.timestamp();
        let end = program.end_date?.timestamp();
        if program.id.is_nil()
            || program.channel_id?.is_nil()
            || SignalState::from_labels(
                [Some(name), Some(title), program.episode_title.as_deref()]
                    .into_iter()
                    .flatten(),
            )
            .is_some()
        {
            return None;
        }
        rows.iter()
            .filter(|d| {
                d.start == start
                    && d.end == end
                    && d.channel_name == name
                    && d.program_title == title
            })
            .map(|d| d.checked.saturating_add(FRESH_SECONDS).min(end))
            .max()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::DateTime;
    use serde_json::json;
    use uuid::Uuid;
    fn listing() -> BaseItemDto {
        BaseItemDto {
            id: Uuid::new_v4(),
            channel_id: Some(Uuid::new_v4()),
            channel_number: Some("22".into()),
            channel_name: Some("Regional".into()),
            name: Some("Home vs Away".into()),
            start_date: DateTime::from_timestamp(100, 0),
            end_date: DateTime::from_timestamp(600, 0),
            ..Default::default()
        }
    }
    fn sample() -> serde_json::Value {
        json!({"schema":1,"generated_at":300,"entries":[{"channel_number":22,
        "channel_name":"Regional","program_title":"Home vs Away","start":100,
        "end":600,"checked":250,"audio_video_decoded":true}]})
    }
    #[test]
    fn a_decode_belongs_to_one_airing_and_expires() {
        let data = sample().to_string();
        let proof = Signals::parse(data.as_bytes(), 300).unwrap();
        let mut item = listing();
        assert_eq!(proof.valid_until(&item), Some(430));
        assert!(
            Signals::parse(data.as_bytes(), 430)
                .unwrap()
                .valid_until(&item)
                .is_none()
        );
        item.channel_number = Some("22.1".into());
        assert!(proof.valid_until(&item).is_none());
        let mut item = listing();
        item.episode_title = Some("Checking for signal".into());
        assert!(proof.valid_until(&item).is_none());
        let mut item = listing();
        item.start_date = DateTime::from_timestamp(101, 0);
        assert!(proof.valid_until(&item).is_none());
        let mut item = listing();
        item.channel_name = Some("Network".into());
        assert!(proof.valid_until(&item).is_none());
        let mut item = listing();
        item.name = Some("Different event".into());
        assert!(proof.valid_until(&item).is_none());
    }
    #[test]
    fn refuse_missing_stale_future_partial_or_pregame_evidence() {
        let mut data = sample();
        assert!(Signals::parse(data.to_string().as_bytes(), 299).is_none());
        assert!(Signals::parse(data.to_string().as_bytes(), 480).is_none());
        assert!(Signals::parse(b"{}", 300).is_none());
        assert!(Signals::parse(&vec![0; MAX_BYTES as usize + 1], 300).is_none());
        for (key, value) in [
            ("checked", json!(301)),
            ("checked", json!(99)),
            ("audio_video_decoded", json!(false)),
        ] {
            data = sample();
            data["entries"][0][key] = value;
            assert!(
                Signals::parse(data.to_string().as_bytes(), 300)
                    .unwrap()
                    .valid_until(&listing())
                    .is_none()
            );
        }
        let mut data = sample();
        data["entries"][0]["end"] = json!(310);
        let mut item = listing();
        item.end_date = DateTime::from_timestamp(310, 0);
        assert_eq!(
            Signals::parse(data.to_string().as_bytes(), 300)
                .unwrap()
                .valid_until(&item),
            Some(310)
        );
    }
}
