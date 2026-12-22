//! Keep one read-only status job with the open detail. Dropping a detail or
//! changing accounts cancels both the next refresh and its in-flight lookup.
use super::*;
use bluefin_contract::discovery::{RequestProgress as Report, RequestStage as Stage};
use chrono::{DateTime, Local, Utc};

#[derive(Default, PartialEq, Eq)]
enum Receipt {
    #[default]
    None,
    Existing,
    Submitted,
}

#[derive(Default)]
pub(super) struct Status {
    job: Option<instance::Job<Report>>,
    checked: bool,
    receipt: Receipt,
    stale: bool,
    last: Option<Report>,
    sample: Option<(u64, u64, f64)>,
}

fn target(id: CatalogId) -> Option<(&'static str, u64)> {
    match id {
        CatalogId::TmdbMovie(n) => Some(("movie", n)),
        CatalogId::TmdbSeries(n) => Some(("tv", n)),
        _ => None,
    }
}

impl Status {
    pub(super) fn submitted(&mut self, existing: bool) {
        *self = Self {
            receipt: if existing {
                Receipt::Existing
            } else {
                Receipt::Submitted
            },
            ..Default::default()
        };
    }

    pub(super) fn poll(&mut self, id: CatalogId, owner: &Owner, cx: &mut Context<Bluefin>) {
        let Some((kind, id)) = target(id) else { return };
        let mut delay = 0;
        if let Some(job) = self.job.as_mut() {
            job.notify_on_completion(cx);
            let Some(result) = job.poll() else { return };
            self.job = None;
            self.checked = true;
            match result {
                Ok(mut value) if value.stage != Stage::Unknown => {
                    self.stale = false;
                    self.sample_rate(&mut value, motion::now());
                    delay = match value.stage {
                        Stage::Ready | Stage::Denied | Stage::Failed => 0,
                        Stage::Downloading | Stage::Importing => 5,
                        _ => 15,
                    };
                    self.last = Some(value);
                    if delay == 0 {
                        return;
                    }
                }
                // Shared availability does not establish that this viewer
                // placed a request. Leave the catalog label alone in that case.
                Ok(_) if self.receipt != Receipt::Submitted && self.last.is_none() => return,
                _ => {
                    self.sample = None;
                    if !self.visible() {
                        return;
                    }
                    self.stale = true;
                    delay = 20;
                }
            }
        } else if self.checked {
            return;
        }
        let owner = owner.clone();
        let mut job = instance::run(async move {
            if delay != 0 {
                #[cfg(target_family = "wasm")]
                host::delay(delay * 1000).await;
                #[cfg(not(target_family = "wasm"))]
                tokio::time::sleep(std::time::Duration::from_secs(delay)).await;
            }
            let data = match owner {
                Owner::Apple => {
                    attached::request(json!({"op":"requestProgress","kind":kind,"tmdbId":id}))
                        .await?
                }
                Owner::Library(s) => {
                    protocol::request(
                        &s.base,
                        &s.token,
                        "GET",
                        &format!("Bluefin/Discovery/Requests/{kind}/{id}"),
                        &[],
                        None,
                    )
                    .await?
                }
            };
            serde_json::from_value(data).map_err(|_| "Invalid request status".into())
        });
        job.notify_on_completion(cx);
        self.job = Some(job);
    }

    // Some catalogs only publish byte counts. Estimate a rate from two
    // consistent samples, never from elapsed time since the request.
    fn sample_rate(&mut self, value: &mut Report, now: f64) {
        let previous = self.sample.take();
        if value.stage != Stage::Downloading {
            return;
        }
        let (Some(total), Some(left)) = (value.bytes_total, value.bytes_remaining) else {
            return;
        };
        if let Some((size, remaining, at)) = previous
            && total == size
            && remaining > left
            && now - at >= 1000.
            && now - at < 60000.
            && value.bytes_per_second.is_none()
        {
            value.bytes_per_second = Some(((remaining - left) as f64 * 1000. / (now - at)) as u64);
        }
        self.sample = Some((total, left, now));
        if value.seconds_remaining.is_none()
            && value.estimated_completion_time.is_none()
            && let Some(speed) = value.bytes_per_second.filter(|v| *v > 0)
        {
            value.seconds_remaining = Some(left.div_ceil(speed)).filter(|s| *s <= 604800);
        }
    }

    pub(super) fn visible(&self) -> bool {
        self.receipt != Receipt::None || self.last.is_some()
    }

    pub(super) fn view(&self, ink: u32) -> Option<gpui::Div> {
        if !self.visible() {
            return None;
        }
        let (label, mut details) = match &self.last {
            Some(report) => describe(report, self.stale),
            None if self.receipt == Receipt::Existing => ("Already requested", vec![]),
            None if self.stale => ("Request submitted", vec![]),
            None => ("Request submitted", vec!["Checking approval…".into()]),
        };
        if self.stale {
            details.push("Status unavailable · Retrying automatically".into());
        }
        let amount = self
            .last
            .as_ref()
            .and_then(|s| s.percent)
            .filter(|p| (0.0..=100.0).contains(p));
        let caption = if self.stale && self.last.is_some() {
            format!("Last update · {label}")
        } else {
            label.to_owned()
        };
        Some(
            div()
                .flex()
                .flex_col()
                .flex_none()
                .w_full()
                .gap_2()
                .p_4()
                .rounded_xl()
                .bg(rgba((PERIWINKLE << 8) | 27))
                .child(
                    div()
                        .flex()
                        .justify_between()
                        .items_center()
                        .text_xl()
                        .font_weight(FontWeight::BOLD)
                        .child(caption)
                        .when_some(amount, |d, p| d.child(format!("{p:.1}%"))),
                )
                .when_some(amount, |d, p| {
                    d.child(
                        div()
                            .w_full()
                            .h(px(6.))
                            .rounded_full()
                            .bg(rgba((ink << 8) | 32))
                            .child(
                                div()
                                    .h_full()
                                    .rounded_full()
                                    .w(gpui::relative(p as f32 / 100.))
                                    .bg(rgb(PERIWINKLE)),
                            ),
                    )
                })
                .when(!details.is_empty(), |d| {
                    d.child(div().text_base().child(details.join("   ·   ")))
                }),
        )
    }
}

fn describe(s: &Report, stale: bool) -> (&'static str, Vec<String>) {
    let (title, detail) = match s.stage {
        Stage::Unknown => ("Request submitted", "Waiting for a status update"),
        Stage::Pending => ("Request pending", "Waiting for library approval"),
        Stage::Approved => ("Request approved", "Waiting for source information"),
        Stage::Denied => ("Request denied", "The library declined this request"),
        Stage::Searching => ("Looking for sources", "Waiting for a matching release"),
        Stage::NoSources => ("No sources found", "No matching release was found"),
        Stage::SourcesFound => ("Sources found", "Waiting for the transfer to start"),
        Stage::WaitingForRelease => ("Waiting for the release date", ""),
        Stage::Queued => ("Queued", "Waiting for a download slot"),
        Stage::Downloading => ("Downloading", ""),
        Stage::WaitingForPeers => ("Waiting for peers", "No data is arriving from the source"),
        Stage::Paused => ("Download paused", "Paused by the download service"),
        Stage::Importing => ("Importing", "Download complete · Adding to the library"),
        Stage::ImportBlocked => (
            "Import blocked",
            "Download complete · Library import needs attention",
        ),
        Stage::Failed => (
            "Request failed",
            "The library reported a problem with this request",
        ),
        Stage::Ready => ("Ready to watch", "Available in your library"),
    };
    let mut stats = Vec::new();
    if !detail.is_empty() {
        stats.push(detail.to_owned());
    }
    if let (Some(ready), Some(total)) = (s.episodes_ready, s.episodes_total)
        && total > 0
        && ready <= total
    {
        stats.push(format!("{ready} of {total} episodes ready"));
    }
    if stale {
        return (title, stats);
    }
    if let Some(n) = s.sources {
        stats.push(format!(
            "{n} source{} connected",
            if n == 1 { "" } else { "s" }
        ));
    }
    if let Some(n) = s.queued_downloads.filter(|v| *v > 0) {
        stats.push(format!("{n} queued"));
    }
    if let Some(n) = s.queue_ahead {
        stats.push(format!("{n} ahead"));
    } else if s.stage == Stage::Queued {
        stats.push("Queue position unavailable".into());
    }
    if s.stage == Stage::Downloading {
        if let Some(n) = s.active_downloads.filter(|v| *v > 1) {
            stats.push(format!("{n} transfers"));
        }
        stats.push(match s.bytes_per_second {
            Some(n) if n >= 1_000_000 => format!("{:.1} MB/s", n as f64 / 1_000_000.),
            Some(n) if n >= 1000 => format!("{:.1} kB/s", n as f64 / 1000.),
            Some(n) => format!("{n} B/s"),
            None => "Speed unavailable".into(),
        });
    }
    if matches!(
        s.stage,
        Stage::Downloading | Stage::Queued | Stage::WaitingForPeers
    ) {
        let now = Utc::now();
        let when = s
            .estimated_completion_time
            .as_deref()
            .and_then(|t| DateTime::parse_from_rfc3339(t).ok())
            .map(|v| v.with_timezone(&Utc))
            .filter(|t| *t > now)
            .or_else(|| {
                s.seconds_remaining
                    .filter(|v| (1..=604800).contains(v))
                    .map(|v| now + chrono::Duration::seconds(v as i64))
            });
        stats.push(when.map_or_else(
            || "ETA unavailable".into(),
            |end| {
                let local = end.with_timezone(&Local);
                let format = if local.date_naive() == now.with_timezone(&Local).date_naive() {
                    "%-I:%M %p"
                } else {
                    "%a %-I:%M %p"
                };
                let mins = ((end - now).num_seconds() + 59) / 60;
                format!("ETA {} · {mins} min left", local.format(format))
            },
        ));
    }
    (title, stats)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_a_new_submission_shows_a_confirmation_while_waiting() {
        let mut status = Status::default();
        assert!(!status.visible());
        status.submitted(true);
        assert!(status.visible() && status.receipt == Receipt::Existing);
        status.submitted(false);
        assert!(status.visible() && status.receipt == Receipt::Submitted);
    }

    #[test]
    fn transfer_samples_are_bounded_and_clear_on_changes() {
        let mut tracker = Status::default();
        let mut v = Report {
            stage: Stage::Downloading,
            bytes_total: Some(20_000_000),
            bytes_remaining: Some(15_000_000),
            ..Default::default()
        };
        tracker.sample_rate(&mut v, 1000.);
        assert!(v.bytes_per_second.is_none());
        v.bytes_remaining = Some(5_000_000);
        tracker.sample_rate(&mut v, 6000.);
        assert_eq!(
            (v.bytes_per_second, v.seconds_remaining),
            (Some(2_000_000), Some(3))
        );
        let (_, stats) = describe(&v, false);
        assert!(stats.iter().any(|s| s == "2.0 MB/s"));
        assert!(stats.iter().any(|s| s.starts_with("ETA ")));
        assert!(describe(&v, true).1.is_empty());
        v.bytes_total = Some(60_000_000);
        v.bytes_per_second = None;
        tracker.sample_rate(&mut v, 11000.);
        assert!(v.bytes_per_second.is_none());
    }
    #[test]
    fn queue_counts_are_distinct_from_position_and_approval() {
        let mut v = Report {
            stage: Stage::Queued,
            queued_downloads: Some(3),
            ..Default::default()
        };
        let (_, stats) = describe(&v, false);
        assert!(stats.iter().any(|s| s.contains("position unavailable")));
        v.queue_ahead = Some(6);
        assert!(describe(&v, false).1.iter().any(|s| s == "6 ahead"));
        for (stage, label) in [
            (Stage::Pending, "Request pending"),
            (Stage::Denied, "Request denied"),
            (Stage::NoSources, "No sources found"),
            (Stage::Searching, "Looking for sources"),
            (Stage::Ready, "Ready to watch"),
        ] {
            assert_eq!(
                describe(
                    &Report {
                        stage,
                        ..Default::default()
                    },
                    false
                )
                .0,
                label
            );
        }
    }
}
