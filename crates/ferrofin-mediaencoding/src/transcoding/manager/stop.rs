//! A stop owns one registration and one cleanup decision through retries.
use super::TranscodeRegistration;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Cleanup {
    pub(super) delete_files: bool,
    pub(super) close_live_stream: bool,
}

#[derive(Clone, Copy)]
pub(super) enum StopRequest {
    Explicit(Cleanup),
    Reap,
}

impl StopRequest {
    pub(super) fn explicit(delete_files: bool, close_live_stream: bool) -> Self {
        Self::Explicit(Cleanup {
            delete_files,
            close_live_stream,
        })
    }
}

#[derive(Clone, Copy)]
pub(super) enum JobPhase {
    Active,
    Stopping(Cleanup),
}

impl JobPhase {
    /// Checked under the registry lock before taking the lifecycle lock.
    /// A canceled stop is already committed to its original cleanup. A
    /// retry must not turn a seek into a file deletion or tuner release.
    pub(super) fn cleanup_for(
        self,
        registered: &TranscodeRegistration,
        selected: &TranscodeRegistration,
        request: StopRequest,
        readers: i32,
        elapsed_ms: i64,
        timeout_ms: i64,
    ) -> Option<Cleanup> {
        if registered != selected {
            return None;
        }
        match (self, request) {
            (Self::Stopping(original), _) => Some(original),
            (Self::Active, StopRequest::Explicit(cleanup)) => Some(cleanup),
            (Self::Active, StopRequest::Reap) => (readers == 0 && elapsed_ms > timeout_ms)
                .then_some(Cleanup {
                    delete_files: true,
                    close_live_stream: true,
                }),
        }
    }
}

/// Resolve a failed or canceled handoff while the registry and lifecycle are held.
#[derive(Debug, Eq, PartialEq)]
pub(super) enum StartupDisposition {
    Keep,
    FinishStop,
    Restore,
    Remove,
}

impl JobPhase {
    pub(super) fn after_start(
        self,
        published: bool,
        previous: bool,
        failed: bool,
    ) -> StartupDisposition {
        match (published, self, previous, failed) {
            (true, _, _, _) | (false, Self::Active, false, false) => StartupDisposition::Keep,
            (false, Self::Stopping(_), _, _) => StartupDisposition::FinishStop,
            (false, Self::Active, true, _) => StartupDisposition::Restore,
            (false, Self::Active, false, true) => StartupDisposition::Remove,
        }
    }
}

/// Both permission to scan and permission to forget the scheduled deletion
/// belong to the exact registration that scheduled it.
pub(super) fn owns_deletion(
    pending: Option<&TranscodeRegistration>,
    owner: &TranscodeRegistration,
) -> bool {
    pending == Some(owner)
}
