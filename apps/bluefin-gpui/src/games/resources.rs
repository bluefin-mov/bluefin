//! Admission for one outstanding asynchronous game-library action.
//! Rust owns the task's memory. This gate owns permission to change the current UI.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[must_use]
pub(super) struct Ticket(u64);

#[derive(Debug, Default)]
pub(super) struct Gate {
    serial: u64,
    pending: Option<Ticket>,
    active: bool,
}
impl Gate {
    pub(super) fn idle(&self) -> bool {
        self.active && self.pending.is_none()
    }
    pub(super) fn activate(&mut self) {
        self.pending = None;
        self.active = true;
    }
    pub(super) fn revoke(&mut self) {
        self.active = false;
        self.pending = None;
    }
    /// A new operation supersedes the old one. Tokens never wrap or get reused.
    pub(super) fn begin(&mut self, authorized: bool) -> Option<Ticket> {
        if !self.active || !authorized {
            return None;
        }
        let serial = self.serial.checked_add(1)?;
        self.serial = serial;
        let ticket = Ticket(serial);
        self.pending = Some(ticket);
        Some(ticket)
    }
    /// Check current authority again when the asynchronous work finishes.
    pub(super) fn complete(&mut self, ticket: Ticket, authorized: bool) -> bool {
        if !self.active || !authorized || self.pending != Some(ticket) {
            return false;
        }
        self.pending = None;
        true
    }
}
