//! Opt-in check of the same unpaired directory, pagination and XMLTV path used by the apps.
#![cfg(feature = "http")]
use bluefin_catalog::{public_live_directory_http as directory, public_live_guide_http as guide};
use serde_json::json;
use std::collections::BTreeSet;

#[tokio::test]
#[ignore = "uses current public directory and programme feeds"]
async fn fresh_guide_resolves_public_channels_and_listings() {
    let mut request = json!({"operation":"publicLiveDirectoryBrowse", "providerId":"iptv-org",
        "enabled":true, "freeTVEnabled":true, "country":"unselected"});
    let mut seen = BTreeSet::new();
    let mut scheduled = BTreeSet::new();
    for page in 0..5 {
        let result = directory::dispatch(&request).await.unwrap();
        let rows = result["items"].as_array().unwrap();
        assert_eq!(rows.len(), 40);
        let mut ids = Vec::new();
        for row in rows {
            let id = row["id"].as_str().unwrap().to_owned();
            assert!(seen.insert(id.clone()));
            ids.push(id);
        }
        let schedule = guide::dispatch(&json!({"operation":"publicLiveGuide","channelIds":ids}))
            .await
            .unwrap();
        for program in schedule["programs"].as_array().unwrap() {
            let channel = program["channelId"].as_str().unwrap();
            assert!(ids.iter().any(|i| i == channel));
            scheduled.insert(channel.to_owned());
        }
        println!(
            "Page {} of {} stations, starting with {}. {} unique stations with schedules so far.",
            page + 1,
            result["total"],
            rows[0]["name"],
            scheduled.len()
        );
        request["cursor"] = result["nextCursor"].clone();
    }
    assert!(!scheduled.is_empty());
}
