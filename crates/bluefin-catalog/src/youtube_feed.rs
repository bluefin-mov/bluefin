//! Public YouTube Atom uploads for guest shelves. No account, player
//! extraction, user-supplied network targets, or search terms reach the feed.
use alloc::{format, string::String, vec::Vec};
use serde::{Deserialize, Serialize};
use std::time::Duration;

const FEEDS: &[(&str, &str)] = &[
    ("Science & space", "UCLA_DiR1FfKNvjuUpBHmylQ"),
    ("Science & space", "UCHnyfMqiRRG1u-2MsSQLbXA"),
    ("Learning", "UCsooa4yRKGN_zEE8iknghZA"),
    ("Learning", "UCX6b17PVsYBQ0ip5gyeme-Q"),
    ("Technology", "UCBJycsmduvYEL83R_U4JriQ"),
    ("Technology", "UC8butISFwT-Wl7EV0hUK0BQ"),
    ("Nature & documentaries", "UCwmZiChSryoWQCZMIQezgTg"),
    ("Nature & documentaries", "UCW39zufHfsuGgpLviKh297Q"),
    ("Music", "UC4eYXhJI4-7wSWc8UNRwD4A"),
    ("Music", "UC3I2GFN_F8WudD_2jUZbojA"),
    ("Sports", "UCWJ2lWNubArHWmf3FIHbfcQ"),
    ("Sports", "UCDVYQ4Zhbm3S2dlz7P1GBDg"),
    ("Food & cooking", "UCJFp8uSYCjXOMnkUyb3CQ3Q"),
    ("Food & cooking", "UCbpMy0Fg74eXXkvxJrtEn3w"),
    ("Arts & creativity", "UCj1VqrHhDte54oLgPG4xpuQ"),
    ("Podcasts", "UCzQUP1qoWDoEbmsQxvdjxgQ"),
];

#[derive(Serialize, Clone, Debug)]
pub struct Upload {
    pub topic: &'static str,
    pub id: String,
    pub title: String,
    pub channel: String,
}

#[derive(Deserialize)]
struct Feed {
    #[serde(default)]
    entry: Vec<Entry>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Entry {
    video_id: String,
    channel_id: String,
    title: String,
    author: Author,
}

#[derive(Deserialize)]
struct Author {
    name: String,
}

const MAX_BYTES: usize = 1024 * 1024;
fn parse(topic: &'static str, expected: &str, bytes: &[u8]) -> Vec<Upload> {
    if bytes.len() > MAX_BYTES {
        return Vec::new();
    }
    let Ok(xml) = core::str::from_utf8(bytes) else {
        return Vec::new();
    };
    if xml.contains("<!DOCTYPE") || xml.contains("<!ENTITY") {
        return Vec::new();
    }
    let Ok(feed) = quick_xml::de::from_str::<Feed>(xml) else {
        return Vec::new();
    };
    let mut results = Vec::<Upload>::new();
    for entry in feed.entry.into_iter().take(15) {
        let id = entry.video_id;
        let title = entry.title.trim();
        let channel = entry.author.name.trim();
        if entry.channel_id == expected
            && id.len() == 11
            && id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
            && [title, channel]
                .iter()
                .all(|s| (1..=512).contains(&s.len()) && !s.chars().any(char::is_control))
            && !results.iter().any(|video| video.id == id)
        {
            results.push(Upload {
                topic,
                id,
                title: title.into(),
                channel: channel.into(),
            });
        }
    }
    results
}

async fn read(client: &reqwest::Client, topic: &'static str, id: &str) -> Option<Vec<Upload>> {
    let url = format!("https://www.youtube.com/feeds/videos.xml?channel_id={id}");
    let mut response = client.get(url).send().await.ok()?.error_for_status().ok()?;
    if response
        .content_length()
        .is_some_and(|n| n > MAX_BYTES as u64)
    {
        return None;
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.ok()? {
        if chunk.len() > MAX_BYTES - bytes.len() {
            return None;
        }
        bytes.extend_from_slice(&chunk);
    }
    Some(parse(topic, id, &bytes))
}

/// Only public item and channel names, topic and canonical video IDs are returned.
/// Preserve catalog ordering even when the feeds finish out of order.
pub async fn recent() -> Vec<Upload> {
    let Ok(client) = reqwest::Client::builder()
        .https_only(true)
        .timeout(Duration::from_secs(3))
        .redirect(reqwest::redirect::Policy::none())
        .build()
    else {
        return Vec::new();
    };
    let mut jobs = tokio::task::JoinSet::new();
    let mut pages: Vec<Vec<Upload>> = (0..FEEDS.len()).map(|_| Vec::new()).collect();
    let mut feeds = FEEDS.iter().copied().enumerate();
    let deadline = tokio::time::Instant::now() + Duration::from_secs(7);
    loop {
        while jobs.len() < 4 {
            let Some((index, (topic, channel))) = feeds.next() else {
                break;
            };
            let client = client.clone();
            jobs.spawn(async move {
                (
                    index,
                    read(&client, topic, channel).await.unwrap_or_default(),
                )
            });
        }
        let Ok(Some(result)) = tokio::time::timeout_at(deadline, jobs.join_next()).await else {
            break;
        };
        if let Ok((index, page)) = result {
            pages[index] = page;
        }
    }
    let mut uploads = Vec::new();
    for index in 0..15 {
        for page in &pages {
            if let Some(item) = page.get(index) {
                uploads.push(item.clone());
            }
        }
    }
    uploads
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn require_matching_channels_and_bounded_public_metadata() {
        let xml = r#"<feed xmlns:yt="http://www.youtube.com/xml/schemas/2015"><entry>
        <yt:videoId>sdqmf-ZuWJ4</yt:videoId><yt:channelId>channel</yt:channelId>
        <title>Sky &amp; Space</title><author><name>NASA</name></author>
        <link href="https://example.net/ignore" /></entry></feed>"#;
        let items = parse("Science", "channel", xml.as_bytes());
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].title, "Sky & Space");
        assert!(parse("Science", "elsewhere", xml.as_bytes()).is_empty());
        assert!(
            parse(
                "Science",
                "channel",
                xml.replace("sdqmf-ZuWJ4", "invalid/url").as_bytes()
            )
            .is_empty()
        );
        assert!(
            parse(
                "Science",
                "channel",
                format!("<!DOCTYPE feed>{xml}").as_bytes()
            )
            .is_empty()
        );
        assert!(
            FEEDS
                .iter()
                .all(|(_, key)| key.starts_with("UC") && key.len() == 24)
        );
    }

    #[tokio::test]
    #[ignore = "Requires live YouTube channel feeds"]
    async fn live_guest_shelves() {
        let videos = recent().await;
        let topics: alloc::collections::BTreeSet<_> = videos.iter().map(|v| v.topic).collect();
        std::println!("{} uploads across {} topics", videos.len(), topics.len());
        assert!(topics.len() > 1);
    }
}
