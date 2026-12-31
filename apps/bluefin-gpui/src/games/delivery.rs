//! A phone-backed save is scoped to the connection that supplied its game.
//! At most one in-flight revision plus a single coalesced checkpoint.
use super::{chip, motion};
use bluefin_universal::connect::games::{Endpoint, Offer, Placement, SaveWriter};

#[derive(Default)]
pub(super) struct Delivery {
    writer: SaveWriter,
    current: Option<(u32, Vec<u8>, usize)>,
    next: Option<Vec<u8>>,
    pub failed: bool,
}
impl Delivery {
    pub fn enqueue(&mut self, data: Vec<u8>) {
        if self.failed || data.is_empty() || data.len() > 256 * 1024 {
            return;
        }
        if self.current.is_some() {
            self.next = Some(data);
        } else if let Some(rev) = self.writer.begin() {
            self.current = Some((rev, data, 0));
        } else {
            self.cancel();
        }
    }
    pub fn packet(&mut self) -> Option<Vec<u8>> {
        let (rev, data, cursor) = self.current.as_mut()?;
        if *cursor == data.len() {
            return None;
        }
        let end = (*cursor + 2042).min(data.len());
        let mut frame = Vec::with_capacity(6 + end - *cursor);
        frame.push(12);
        frame.extend(rev.to_be_bytes());
        frame.push((end == data.len()) as u8);
        frame.extend_from_slice(&data[*cursor..end]);
        *cursor = end;
        Some(frame)
    }
    pub fn pending(&self) -> bool {
        self.current.is_some()
    }
    pub fn cancel(&mut self) {
        self.failed = true;
        self.writer.revoke();
        self.current = None;
        self.next = None;
    }
    pub fn ack(&mut self, rev: u32, ok: bool) -> bool {
        if !matches!(&self.current,Some((n,d,i)) if *n == rev && *i == d.len())
            || !self.writer.commit(rev)
        {
            return false;
        }
        self.current = None;
        if !ok {
            self.cancel();
        } else if let Some(data) = self.next.take() {
            self.enqueue(data);
        }
        true
    }
}

// Measure the same bounded, sacrificial interpreter workload on both ends.
// It has no filesystem, audio, network, or host callbacks. The game starts
// with a fresh interpreter on the selected device only.
pub(super) fn place(bytes: &[u8], guest_us: u32, rtt_us: Option<u32>) -> Option<Placement> {
    let mut machine = chip::Machine::new(bytes)?;
    let mut timings = [0u32; 21];
    for us in &mut timings {
        let start = motion::now();
        machine.tick(16.667);
        std::hint::black_box(machine.frame());
        *us = ((motion::now() - start) * 1000.).ceil() as u32;
    }
    timings.sort_unstable();
    let host = Offer {
        endpoint: Endpoint::Screen,
        compatible: true,
        granted: true,
        available: true,
        core_us: timings[19],
        transport_us: 0,
    };
    let phone = Offer {
        endpoint: Endpoint::Peer,
        compatible: guest_us != u32::MAX,
        granted: true,
        available: rtt_us.is_some(),
        core_us: guest_us,
        // A remote screen key pays a return trip for the resulting pixels.
        transport_us: rtt_us.unwrap_or(u32::MAX),
    };
    Placement::select(
        Endpoint::Screen,
        Endpoint::Peer,
        Endpoint::Screen,
        host,
        phone,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn battery_delivery_is_bounded_and_revoked() {
        let mut d = Delivery::default();
        d.enqueue(vec![9; 256 * 1024]);
        assert!(!d.ack(1, true));
        d.enqueue(vec![10; 10]);
        d.enqueue(vec![11; 1]);
        let mut bytes = 0;
        while let Some(p) = d.packet() {
            assert!(p.len() <= 2048);
            bytes += p.len() - 6;
        }
        assert_eq!(bytes, 256 * 1024);
        assert!(!d.ack(2, true));
        assert!(d.ack(1, true));
        assert_eq!(d.packet().unwrap(), [12, 0, 0, 0, 2, 1, 11]);
        assert!(!d.ack(1, true));
        assert!(d.ack(2, false));
        d.enqueue(vec![1]);
        assert!(d.failed && !d.pending() && d.packet().is_none());
    }
    #[test]
    fn no_measurement_or_slow_network_keeps_the_core_on_the_display() {
        for rtt in [None, Some(1000000)] {
            let p = place(&[0x12, 0], 0, rtt).unwrap();
            assert_eq!(p.execution, Endpoint::Screen);
        }
    }
}
