//! A game channel grants access to one controller port. The host, never a
//! packet from the guest, selects that port. No remote desktop commands.
const BUTTONS: u16 = 0x1c1f;
const DEADLINE_MS: f64 = 500.;
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub enum Ports {
    One,
    Two,
    Both,
}
impl Ports {
    pub fn capacity(self) -> usize {
        if self == Self::Both { 2 } else { 1 }
    }
    pub fn port(self, seat: usize) -> Option<usize> {
        (seat < self.capacity()).then(|| if self == Self::Two { 1 } else { seat })
    }
}
#[derive(Default)]
pub struct Controller {
    sequence: Option<u16>,
    held: u16,
    edge: u16,
    until: f64,
}
impl Controller {
    pub fn clear(&mut self) {
        self.held = 0;
        self.edge = 0;
        self.until = 0.;
    }
    pub fn accept(&mut self, frame: &[u8], paused: bool, now: f64) -> bool {
        let &[7, a, b, c, d] = frame else {
            return false;
        };
        let serial = u16::from_be_bytes([a, b]);
        let value = u16::from_be_bytes([c, d]);
        if value & !BUTTONS != 0 || !now.is_finite() {
            return false;
        }
        if self
            .sequence
            .is_some_and(|s| !matches!(serial.wrapping_sub(s), 1..=32767))
        {
            return true; // Ignore stale snapshots without extending their lifetime.
        }
        self.sequence = Some(serial);
        if self.until <= now || paused {
            self.clear()
        }
        if !paused {
            self.edge |= value & !self.held;
            self.held = value;
            self.until = now + DEADLINE_MS;
        }
        true
    }
    pub fn sample(&mut self, now: f64) -> u32 {
        if !now.is_finite() || self.until <= now {
            self.clear()
        }
        let mut value = self.held | std::mem::take(&mut self.edge);
        if value & 3 == 3 {
            value &= !3;
        }
        if value & 12 == 12 {
            value &= !12;
        }
        u32::from(value)
    }
}
/// Bound one ordered cartridge chunk before extending the receive buffer.
pub fn accepts_chunk(total: usize, used: usize, len: usize) -> bool {
    total <= 8388608 && used <= total && len > 0 && len <= 2047 && len <= total - used
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_assigned_ports_can_receive_guest_buttons() {
        assert_eq!(Ports::Two.port(0), Some(1));
        assert_eq!(Ports::Both.port(1), Some(1));
        assert_eq!(Ports::One.port(1), None);
        assert_eq!(Ports::Both.port(2), None);
        let mut p = Controller::default();
        for f in [
            &[7, 0, 1, 0, 128][..],
            &[7, 0, 1, 2, 0],
            &[7, 0, 1, 0],
            &[5, 1, 1, 0, 0],
        ] {
            assert!(!p.accept(f, false, 10.));
        }
        assert_eq!(p.sample(11.), 0);
    }
    #[test]
    fn stale_serials_do_not_renew_a_hold_and_pause_clears_pending_edges() {
        let mut p = Controller::default();
        assert!(p.accept(&[7, 255, 255, 0, 20], false, 1.));
        assert_eq!(p.sample(2.), 20);
        assert!(p.accept(&[7, 255, 255, 0, 8], false, 400.));
        assert_eq!(p.sample(501.), 0);
        assert!(p.accept(&[7, 0, 0, 0, 8], false, 502.));
        assert!(p.accept(&[7, 0, 1, 0, 0], false, 503.));
        assert_eq!(p.sample(504.), 8);
        assert_eq!(p.sample(505.), 0);
        p.accept(&[7, 0, 2, 0, 16], false, 510.);
        p.accept(&[7, 0, 3, 0, 16], true, 511.);
        assert_eq!(p.sample(512.), 0);
    }
}

/// The authority for a session is still the admitted game channel. Numbers
/// describe candidate routes inside that session, never addresses or commands.
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub enum Endpoint {
    Screen,
    Peer,
}
#[derive(Debug, Copy, Clone)]
pub struct Offer {
    pub endpoint: Endpoint,
    pub compatible: bool,
    pub granted: bool,
    pub available: bool,
    pub core_us: u32,
    pub transport_us: u32,
}
impl Offer {
    fn cost(self) -> Option<u64> {
        if !self.compatible || !self.granted || !self.available {
            return None;
        }
        Some(u64::from(self.core_us) + u64::from(self.transport_us))
    }
}
/// A launch is consumed once. Callers cannot clone a running allocation.
#[derive(Debug)]
pub struct Placement {
    pub display: Endpoint,
    pub controller: Endpoint,
    pub storage: Endpoint,
    pub execution: Endpoint,
}
impl Placement {
    pub fn select(
        display: Endpoint,
        controller: Endpoint,
        storage: Endpoint,
        a: Offer,
        b: Offer,
    ) -> Option<Self> {
        let execution = match (a.cost(), b.cost()) {
            (None, None) => return None,
            (Some(_), None) => a.endpoint,
            (None, Some(_)) => b.endpoint,
            (Some(x), Some(y)) if y < x || (x == y && b.endpoint == display) => b.endpoint,
            _ => a.endpoint,
        };
        Some(Self {
            display,
            controller,
            storage,
            execution,
        })
    }
}

/// Each portable writer belongs to the one admitted channel that supplied the
/// cartridge. An acknowledgement commits exactly one outstanding revision.
#[derive(Debug, Default)]
pub struct SaveWriter {
    revision: u32,
    pending: bool,
    revoked: bool,
}
impl SaveWriter {
    pub fn begin(&mut self) -> Option<u32> {
        if self.revoked || self.pending {
            return None;
        }
        self.revision = self.revision.checked_add(1)?;
        self.pending = true;
        Some(self.revision)
    }
    pub fn commit(&mut self, revision: u32) -> bool {
        if self.revoked || !self.pending || self.revision != revision {
            return false;
        }
        self.pending = false;
        true
    }
    pub fn revoke(&mut self) {
        self.revoked = true;
        self.pending = false;
    }
}
