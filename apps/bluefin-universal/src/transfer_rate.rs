//! Media-only throughput. Route replacement creates a new meter. In-flight
//! requests finish against the previous one and cannot train its successor.
use std::{cell::Cell, rc::Rc};

#[derive(Default, Clone)]
pub(crate) struct RouteRate(Rc<Cell<Option<(u64, u64)>>>);
impl RouteRate {
    pub fn current(&self, now: u64) -> Option<u64> {
        let (at, rate) = self.0.get()?;
        (now.checked_sub(at)? <= 90_000).then_some(rate)
    }

    pub fn measure(&self, start: Option<u64>, now: Option<u64>, bytes: u64) {
        let (Some(start), Some(now)) = (start, now) else {
            return;
        };
        let Some(elapsed) = now.checked_sub(start) else {
            return;
        };
        if bytes < 64 * 1024 || elapsed == 0 {
            return;
        }
        self.0
            .set(Some((now, bytes.saturating_mul(8_000) / elapsed)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn route_replacement_and_wasm_counter_boundaries() {
        let old = RouteRate::default();
        let transfer = old.clone();
        let new = RouteRate::default();
        transfer.measure(Some(0), Some(1_000), 4_294_967_296);
        assert_eq!(old.current(1_000), Some(34_359_738_368));
        assert_eq!(old.current(999), None);
        assert_eq!(old.current(91_001), None);
        assert_eq!(new.current(1_000), None);
        new.measure(Some(2), Some(1), 100_000);
        new.measure(Some(4), Some(4), 100_000);
        new.measure(Some(0), Some(5), 10);
        assert_eq!(new.current(5), None);
    }
}
