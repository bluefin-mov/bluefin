//! Read-only, viewer-scoped projection. Never use a search result's shared
//! availability flag to infer approval or enumerate somebody else's queue.
use crate::{Audience, DiscoveryService, Error, Result, Viewer};
use bluefin_contract::discovery::{RequestProgress, RequestStage as Stage};
use serde_json::Value;

impl DiscoveryService {
    pub async fn progress(
        &self,
        viewer: &Viewer,
        audience: Audience,
        kind: &str,
        id: u64,
    ) -> Result<RequestProgress> {
        if !matches!(kind, "movie" | "tv") || !(1..=i32::MAX as u64).contains(&id) {
            return Err(Error::Invalid);
        }
        let _permit = self.network.try_acquire().map_err(|_| Error::Busy)?;
        let settings = self.config.read().await.clone();
        let (config, grant) = self.grant(&settings, viewer, audience, true)?;
        self.upstream.identity(config, &grant, viewer).await?;
        // A session catalog may have a richer per-viewer transfer feed.
        // Request only the selected title. Older services return a list.
        let feed = if settings.session_catalog {
            self.upstream
                .request(
                    config,
                    &grant,
                    viewer,
                    &["library", "progress"],
                    &[("mediaType", kind.to_owned()), ("mediaId", id.to_string())],
                    None,
                )
                .await
        } else {
            Err(Error::Unavailable)
        };
        let progress = match feed {
            Ok(value) if value["items"].is_array() => from_feed(&value, kind, id)?,
            Err(Error::Forbidden) => return Err(Error::Forbidden),
            _ => {
                let detail = self
                    .upstream
                    .request(config, &grant, viewer, &[kind, &id.to_string()], &[], None)
                    .await?;
                if detail["id"].as_u64() != Some(id) {
                    return Err(Error::Upstream);
                }
                from_detail(&detail["mediaInfo"], grant.upstream_user_id, kind == "tv")
            }
        };
        if self.config.read().await.revision != settings.revision {
            return Err(Error::Conflict);
        }
        Ok(progress)
    }
}

fn count(v: &Value) -> Option<u32> {
    v.as_u64()?.try_into().ok()
}

fn from_feed(value: &Value, kind: &str, id: u64) -> Result<RequestProgress> {
    let items = value["items"].as_array().ok_or(Error::Upstream)?;
    let mut matches = items
        .iter()
        .filter(|i| i["mediaType"] == kind && i["mediaId"].as_u64() == Some(id));
    let Some(item) = matches.next() else {
        return Ok(RequestProgress::default());
    };
    if matches.next().is_some() {
        return Err(Error::Upstream);
    }
    let stage = match item["label"].as_str().unwrap_or_default() {
        "Ready to watch" => Stage::Ready,
        "Request pending" | "Waiting for approval" => Stage::Pending,
        "Request approved" => Stage::Approved,
        "Request denied" | "Request declined" => Stage::Denied,
        "Finding a release" | "Searching" => Stage::Searching,
        "No sources found" => Stage::NoSources,
        "Sources found" => Stage::SourcesFound,
        "Waiting for release" => Stage::WaitingForRelease,
        "Queued" => Stage::Queued,
        "Paused" => Stage::Paused,
        "Waiting for peers" => Stage::WaitingForPeers,
        "Importing" => Stage::Importing,
        "Download complete · import needs attention" => Stage::ImportBlocked,
        "Download needs attention" | "Request needs attention" => Stage::Failed,
        s if s.starts_with("Downloading") => Stage::Downloading,
        _ if item["state"] == "ready" => Stage::Ready,
        _ => Stage::Unknown,
    };
    let stamp = item["estimatedCompletionTime"].as_str().filter(|s| {
        (20..=32).contains(&s.len())
            && s.ends_with('Z')
            && s.as_bytes().get(10) == Some(&b'T')
            && s.bytes()
                .all(|b| b.is_ascii_digit() || b"-:.TZ".contains(&b))
    });
    // An episode count is availability, not transfer percentage.
    let percent = if item["progressBasis"] == "episodes-ready" {
        item["transferPercent"].as_f64()
    } else {
        item["percent"].as_f64()
    };
    Ok(RequestProgress {
        stage,
        percent: percent.filter(|p| (0.0..=100.0).contains(p)),
        bytes_per_second: item["downloadBytesPerSecond"].as_u64(),
        seconds_remaining: item["secondsRemaining"].as_u64().filter(|t| *t <= 604800),
        estimated_completion_time: stamp.map(str::to_owned),
        queue_ahead: count(&item["queueAhead"]),
        sources: count(&item["sources"]),
        active_downloads: count(&item["activeDownloads"]),
        queued_downloads: count(&item["queuedDownloads"]),
        episodes_ready: count(&item["episodesReady"]),
        episodes_total: count(&item["episodesTotal"]),
        ..Default::default()
    })
}

fn duration(v: &Value) -> Option<u64> {
    let mut parts = v.as_str()?.split(':');
    let h: u64 = parts.next()?.parse().ok()?;
    let m: u64 = parts.next()?.parse().ok()?;
    let s: u64 = parts.next()?.parse().ok()?;
    (parts.next().is_none() && h < 168 && m < 60 && s < 60).then(|| h * 3600 + m * 60 + s)
}

fn from_detail(info: &Value, viewer: u32, series: bool) -> RequestProgress {
    let mut status = RequestProgress::default();
    let request = info["requests"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|r| count(&r["requestedBy"]["id"]) == Some(viewer) && r["is4k"] != true)
        .max_by_key(|r| r["id"].as_i64().unwrap_or_default());
    let Some(request) = request else {
        return status;
    };
    status.stage = match request["status"].as_u64() {
        Some(1) => Stage::Pending,
        Some(2) if info["status"] == 5 => Stage::Ready,
        Some(2) => Stage::Approved,
        Some(3) => Stage::Denied,
        Some(4) => Stage::Failed,
        Some(5) => Stage::Ready,
        _ => Stage::Unknown,
    };
    if status.stage != Stage::Approved {
        return status;
    }
    let jobs: Vec<_> = info["downloadStatus"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|j| {
            !series
                || j["episode"]["seasonNumber"].as_u64().is_some_and(|n| {
                    request["seasons"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .any(|s| s["seasonNumber"] == n)
                })
        })
        .collect();
    if jobs.is_empty() {
        return status;
    }
    status.active_downloads = u32::try_from(jobs.len()).ok();
    let queued = jobs.iter().filter(|v| v["status"] == "queued").count();
    status.queued_downloads = u32::try_from(queued).ok();
    status.stage = if jobs.iter().any(|j| j["status"] == "downloading") {
        Stage::Downloading
    } else if queued == jobs.len() {
        Stage::Queued
    } else if jobs.iter().any(|j| j["status"] == "paused") {
        Stage::Paused
    } else if jobs.iter().any(|j| j["status"] == "failed") {
        Stage::Failed
    } else {
        Stage::SourcesFound
    };
    let total = jobs.iter().try_fold((0u64, 0u64), |(total, left), j| {
        let size = j["size"].as_u64()?;
        let remaining = j["sizeLeft"].as_u64()?;
        if size == 0 || remaining > size {
            return None;
        }
        Some((total.checked_add(size)?, left.checked_add(remaining)?))
    });
    if let Some((total, left)) = total {
        status.percent = Some(100. * (total - left) as f64 / total as f64);
        status.bytes_total = Some(total);
        status.bytes_remaining = Some(left);
        if left == 0 && status.stage != Stage::Failed {
            status.stage = Stage::Importing;
        }
    }
    if status.stage == Stage::Downloading {
        status.seconds_remaining = jobs
            .iter()
            .try_fold(0, |t, j| Some(t.max(duration(&j["timeLeft"])?)));
        status.bytes_per_second = jobs.iter().try_fold(0_u64, |b, j| {
            b.checked_add(j["downloadBytesPerSecond"].as_u64()?)
        });
    }
    status
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn only_the_current_viewers_approved_seasons_can_show_transfer_counters() {
        let mut info = json!({"requests":[{"requestedBy":{"id":7},"status":2,"seasons":[{"seasonNumber":2}]}],
            "downloadStatus":[{"status":"downloading","size":400,"sizeLeft":100,"timeLeft":"01:10:00","episode":{"seasonNumber":2}},
              {"size":500,"sizeLeft":300,"episode":{"seasonNumber":1}}]});
        assert_eq!(from_detail(&info, 8, true).stage, Stage::Unknown);
        let s = from_detail(&info, 7, true);
        assert_eq!(
            (s.stage, s.percent, s.seconds_remaining),
            (Stage::Downloading, Some(75.), Some(4200))
        );
        for (code, stage) in [
            (1, Stage::Pending),
            (3, Stage::Denied),
            (4, Stage::Failed),
            (5, Stage::Ready),
        ] {
            info["requests"][0]["status"] = json!(code);
            let s = from_detail(&info, 7, true);
            assert_eq!((s.stage, s.bytes_total), (stage, None));
        }
    }

    #[test]
    fn scoped_counts_do_not_invent_a_queue_position_or_report_private_fields() {
        let value = json!({"items":[{"mediaId":5,"mediaType":"tv","label":"Queued","queuedDownloads":2,"progressBasis":"episodes-ready","percent":80,"episodesReady":8,"episodesTotal":10,"path":"private","estimatedCompletionTime":"secret"}]});
        let s = from_feed(&value, "tv", 5).unwrap();
        assert_eq!(
            (s.stage, s.queued_downloads, s.percent, s.queue_ahead),
            (Stage::Queued, Some(2), None, None)
        );
        assert!(s.estimated_completion_time.is_none());
        assert_eq!(from_feed(&value, "movie", 5).unwrap().stage, Stage::Unknown);
        let encoded = serde_json::to_string(&s).unwrap();
        assert!(!encoded.contains("private") && !encoded.contains("secret"));
    }
}
