/// One live browser challenge. The enclosing call owns the reply channel.
/// Times are elapsed milliseconds on the local installation, never peer input.
#[derive(Default, PartialEq)]
pub(super) enum Approval {
    #[default]
    New,
    Presented,
    Spent,
}

pub(super) const WINDOW_MS: u64 = 65_000;

impl Approval {
    pub(super) fn present(&mut self, elapsed_ms: u64, live: bool) -> bool {
        if !live || elapsed_ms >= WINDOW_MS {
            *self = Self::Spent;
            return false;
        }
        if *self != Self::New {
            return false;
        }
        *self = Self::Presented;
        true
    }

    // This consumes even malformed, stale and unsolicited callbacks.
    pub(super) fn finish(&mut self, elapsed_ms: u64, live: bool, verified: bool) -> bool {
        let presented = *self == Self::Presented;
        *self = Self::Spent;
        presented && live && verified && elapsed_ms < WINDOW_MS
    }
}
