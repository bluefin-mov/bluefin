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
