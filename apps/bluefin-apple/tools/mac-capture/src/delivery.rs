//! Ordered handoff from VideoToolbox. A slot covers both hardware work and
//! a completed picture waiting for its predecessor. Never evict a reference.
use super::{AccessUnit, Error};
use std::collections::VecDeque;

pub(crate) const DEPTH: usize = 2;
type Deliver = Box<dyn FnMut(Result<AccessUnit, Error>) -> bool + Send>;

struct Slot {
    pts_us: i64,
    force: bool,
    ready: Option<AccessUnit>,
}

pub(crate) struct Delivery {
    slots: VecDeque<Slot>,
    deliver: Deliver,
    failed: bool,
}

impl Delivery {
    pub(crate) fn new(deliver: Deliver) -> Self {
        Self {
            slots: VecDeque::with_capacity(DEPTH),
            deliver,
            failed: false,
        }
    }

    pub(crate) fn pending(&self) -> Result<usize, Error> {
        if self.failed {
            Err(Error::Dropped)
        } else {
            Ok(self.slots.len())
        }
    }

    pub(crate) fn reserve(&mut self, pts_us: i64, force: bool) -> Result<bool, Error> {
        if self.pending()? >= DEPTH {
            return Ok(false);
        }
        self.slots.push_back(Slot {
            pts_us,
            force,
            ready: None,
        });
        Ok(true)
    }

    pub(crate) fn receive(&mut self, result: Result<AccessUnit, Error>) {
        if self.failed {
            return;
        }
        if let Err(error) = result.and_then(|unit| self.accept(unit)) {
            self.failed = true;
            (self.deliver)(Err(error));
        }
    }

    fn accept(&mut self, unit: AccessUnit) -> Result<(), Error> {
        let slot = self
            .slots
            .iter_mut()
            .find(|slot| slot.pts_us == unit.pts_us)
            .ok_or(Error::InvalidSample)?;
        if slot.ready.is_some() || (slot.force && !unit.keyframe) {
            return Err(Error::InvalidSample);
        }
        slot.ready = Some(unit);
        while let Some(unit) = self.slots.front_mut().and_then(|slot| slot.ready.take()) {
            self.slots.pop_front();
            if !(self.deliver)(Ok(unit)) {
                self.failed = true;
                break;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};

    fn picture(pts_us: i64, keyframe: bool) -> Result<AccessUnit, Error> {
        Ok(AccessUnit {
            pts_us,
            keyframe,
            packet: vec![0; 10],
        })
    }

    #[test]
    fn later_completion_cannot_consume_credit_or_overtake_a_reference() {
        let received = Arc::new(Mutex::new(Vec::new()));
        let out = received.clone();
        let mut q = Delivery::new(Box::new(move |r| {
            out.lock().unwrap().push(r.unwrap().pts_us);
            true
        }));
        assert_eq!(q.reserve(1, true), Ok(true));
        assert_eq!(q.reserve(2, false), Ok(true));
        q.receive(picture(2, false));
        assert_eq!(q.reserve(3, false), Ok(false));
        assert!(received.lock().unwrap().is_empty());
        q.receive(picture(1, true));
        assert_eq!(q.pending(), Ok(0));
        assert_eq!(*received.lock().unwrap(), [1, 2]);
        assert_eq!(q.reserve(3, false), Ok(true));
    }

    #[test]
    fn failed_reference_is_terminal_even_with_a_ready_successor() {
        for bad in [
            Err(Error::Dropped),
            picture(1, false),
            picture(2, false),
            picture(9, true),
        ] {
            let mut q = Delivery::new(Box::new(|r| {
                assert!(r.is_err());
                false
            }));
            q.reserve(1, true).unwrap();
            q.reserve(2, false).unwrap();
            q.receive(picture(2, false));
            q.receive(bad);
            q.receive(picture(1, true));
            assert!(q.reserve(3, false).is_err());
        }
    }

    #[test]
    fn rejection_stops_delivery_before_the_next_delta() {
        let mut q = Delivery::new(Box::new(|r| {
            assert_eq!(r.unwrap().pts_us, 1);
            false
        }));
        q.reserve(1, true).unwrap();
        q.reserve(2, false).unwrap();
        q.receive(picture(2, false));
        q.receive(picture(1, true));
        assert!(q.pending().is_err());
    }
}
