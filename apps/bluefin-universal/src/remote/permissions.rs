//! A single connected desktop. Times are monotonic nanoseconds from connection.
//! Keep channels, locks and clocks outside these decisions so the proof harness
//! can exercise the production transitions directly.
const FRAME_NS: u64 = 1_000_000_000;
const INPUT_NS: u64 = 100_000_000;

// An unrepresentable deadline cannot grant time. Reject a clock regression too.
fn fresh_until(start: u64, now: u64, limit: u64) -> Option<u64> {
    if now < start || start > u64::MAX - limit || now >= start + limit {
        None
    } else {
        Some(start + limit)
    }
}

pub(super) enum Gesture {
    Key { vk: u8, modifiers: u8 },
    Click { x: u16, y: u16 },
}

impl Gesture {
    fn supported(&self) -> bool {
        match *self {
            Self::Key { vk, modifiers } => {
                modifiers <= 7
                    && matches!(vk, 8 | 9 | 13 | 32 | 37..=40 | 46 | b'0'..=b'9' | b'A'..=b'Z')
            }
            Self::Click { x, y } => x < 1280 && y < 720,
        }
    }
}

struct Displayed {
    at: u64,
    until: u64,
}

// Neither a queued gesture nor its write permit can be copied or cloned.
// Both expire with the picture that authorized the gesture, even on recovery.
pub(super) struct Queued {
    session: u64,
    at: u64,
    until: u64,
    gesture: Gesture,
}
pub(super) struct Write(Queued);

impl Write {
    pub(super) fn gesture(&self) -> &Gesture {
        &self.0.gesture
    }

    pub(super) fn deadline(&self) -> u64 {
        self.0.until
    }
}

pub(super) struct Permissions {
    session: u64,
    open: bool,
    video: Option<u64>,
    displayed: Option<Displayed>,
}

impl Permissions {
    pub(super) fn new(session: u64) -> Self {
        Self {
            session,
            open: session != 0,
            video: None,
            displayed: None,
        }
    }

    pub(super) fn revoke(&mut self) {
        self.open = false;
        self.video = None;
        self.displayed = None;
    }

    // Only validated H.264 pictures, never Opus, keep the source current.
    pub(super) fn video(&mut self, now: u64) -> bool {
        if !self.open || self.video.is_some_and(|last| now < last) {
            return false;
        }
        self.video = Some(now);
        true
    }

    // mpv publishes only new pictures and fixes the desktop output to 720p.
    // A frame left in its slot during a stall cannot renew an expired source.
    pub(super) fn present(&mut self, now: u64, size: [usize; 2], bytes: usize) -> Option<()> {
        if !self.open
            || size != [1280, 720]
            || bytes != 1280 * 720 * 4
            || self.last_display().is_some_and(|at| now < at)
        {
            return None;
        }
        let until = fresh_until(self.video?, now, FRAME_NS)?;
        self.displayed = Some(Displayed { at: now, until });
        Some(())
    }

    pub(super) fn last_display(&self) -> Option<u64> {
        self.displayed.as_ref().map(|frame| frame.at)
    }

    pub(super) fn queue(&self, gesture: Gesture, now: u64) -> Option<Queued> {
        let frame = self.displayed.as_ref()?;
        if !self.open || !gesture.supported() || now < frame.at || now >= frame.until {
            return None;
        }
        Some(Queued {
            session: self.session,
            at: now,
            until: frame.until.min(now.checked_add(INPUT_NS)?),
            gesture,
        })
    }

    pub(super) fn write(&self, queued: Queued, now: u64) -> Option<Write> {
        let permit = Write(queued);
        self.may_flush(&permit, now).then_some(permit)
    }

    pub(super) fn may_flush(&self, permit: &Write, now: u64) -> bool {
        let queued = &permit.0;
        self.open && queued.session == self.session && queued.at <= now && now < queued.until
    }
}
