//! Playback is sampled locally every 100 ms. A duplicate position while
//! paused or buffering needs only a heartbeat. A control always flushes.
const SAMPLE_INTERVAL: u16 = 50;
const HEARTBEAT: u16 = 150;
type Sample = (u64, bool);

#[derive(Default)]
pub(super) struct Reports {
    acknowledged: Option<Sample>,
    elapsed: u16,
}

impl Reports {
    pub(super) fn tick(&mut self) {
        self.elapsed = self.elapsed.saturating_add(1);
    }

    pub(super) fn flush(&mut self) {
        self.elapsed = HEARTBEAT;
    }

    pub(super) fn retry_due(&self) -> bool {
        self.elapsed >= SAMPLE_INTERVAL
    }

    pub(super) fn due(&self, sample: Sample) -> bool {
        self.elapsed >= HEARTBEAT || (self.retry_due() && self.acknowledged != Some(sample))
    }

    pub(super) fn acknowledge(&mut self, sample: Sample) {
        self.acknowledged = Some(sample);
        self.elapsed = 0;
    }

    pub(super) fn failed(&mut self) {
        self.acknowledged = None;
        self.elapsed = 0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quiet_minute_keeps_heartbeats_while_playback_retains_progress() {
        for paused in [true, false] {
            let mut reports = Reports::default();
            reports.acknowledge((0, paused));
            let mut sent = 0;
            for time in 1..=600 {
                let sample = (if paused { 0 } else { time }, paused);
                reports.tick();
                if reports.due(sample) {
                    sent += 1;
                    reports.acknowledge(sample);
                }
            }
            assert_eq!(sent, if paused { 4 } else { 12 });
        }
    }

    #[test]
    fn seek_pause_and_unacknowledged_retries_are_never_lost() {
        let mut reports = Reports::default();
        let sample = (17, true);
        reports.acknowledge(sample);
        reports.flush();
        assert!(reports.due(sample));
        reports.failed();
        for _ in 1..SAMPLE_INTERVAL {
            reports.tick();
            assert!(!reports.due(sample));
        }
        reports.tick();
        assert!(reports.due(sample));
        reports.acknowledge(sample);
        reports.flush();
        assert!(reports.due((17, false)));
    }
}
