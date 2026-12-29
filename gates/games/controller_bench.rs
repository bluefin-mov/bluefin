//! Standalone microbenchmark of the production decoder and sample path.
//! Does not time networking, an emulator, rendering or physical input.
#[path = "../../apps/bluefin-universal/src/connect/controller.rs"]
#[allow(dead_code)]
mod protocol;
use protocol::{Controller, Ports};
use std::{hint::black_box, time::Instant};

fn main() {
    const N: usize = 100_000;
    let mut samples = Vec::with_capacity(N);
    let mut pad = Controller::default();
    let ports = black_box(Ports::Two);
    for n in 0..N + 1024 {
        let [hi, lo] = (n as u16).to_be_bytes();
        let packet = black_box([7, hi, lo, 0, if n % 2 == 0 { 16 } else { 0 }]);
        let now = black_box(n as f64);
        let start = Instant::now();
        let port = ports.port(black_box(0)).unwrap();
        let accepted = pad.accept(&packet, false, now);
        let value = black_box(pad.sample(now));
        let ns = start.elapsed().as_nanos();
        assert!(accepted && port == 1 && value == u32::from(packet[4]));
        if n >= 1024 {
            samples.push(ns)
        }
    }
    samples.sort_unstable();
    println!(
        "n={N} port selection + accept + sample (ns) p50={} p95={} p99={} max={}",
        samples[N / 2 - 1],
        samples[95 * N / 100 - 1],
        samples[99 * N / 100 - 1],
        samples[N - 1]
    );
}
