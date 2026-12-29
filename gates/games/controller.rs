//! Check the actual game-channel decoder with the repository's pinned Kani.
#[path = "../../apps/bluefin-universal/src/connect/controller.rs"]
mod protocol;
use protocol::*;

#[kani::proof]
fn ports_have_unique_owners() {
    let seats: usize = kani::any();
    let other: usize = kani::any();
    let ports = match kani::any::<u8>() {
        0 => Ports::One,
        1 => Ports::Two,
        _ => Ports::Both,
    };
    let port = ports.port(seats);
    assert_eq!(port.is_some(), seats < ports.capacity());
    if let Some(port) = port {
        assert!(port < 2);
        if other != seats {
            assert_ne!(ports.port(other), Some(port));
        }
    }
    kani::cover!(ports == Ports::Two && port == Some(1));
    kani::cover!(ports == Ports::Both && seats == 1);
}

#[kani::proof]
fn controller_authority_expires() {
    let mut pad = Controller::default();
    let bytes: [u8; 5] = kani::any();
    let valid = pad.accept(&bytes, false, 100.);
    let mask = u16::from_be_bytes([bytes[3], bytes[4]]);
    assert_eq!(valid, bytes[0] == 7 && mask & !0x1c1f == 0);
    let v = pad.sample(101.);
    if !valid {
        assert_eq!(v, 0);
    }
    assert_eq!(v & !0x1c1f, 0);
    assert_ne!(v & 3, 3);
    assert_ne!(v & 12, 12);
    if valid {
        assert!(pad.accept(&bytes, false, 599.));
    }
    assert_eq!(pad.sample(600.), 0, "a duplicate cannot extend a hold");
    kani::cover!(v == 16);
    kani::cover!(!valid);
}

#[kani::proof]
fn pause_revokes_pending_input() {
    let mut pad = Controller::default();
    let [a, b] = kani::any::<u16>().to_be_bytes();
    let [c, d] = (kani::any::<u16>() & 0x1c1f).to_be_bytes();
    assert!(pad.accept(&[7, a, b, c, d], false, 0.));
    pad.clear();
    assert_eq!(pad.sample(1.), 0);
    let [x, y] = kani::any::<u16>().to_be_bytes();
    assert!(pad.accept(&[7, x, y, c, d], true, 2.));
    assert_eq!(pad.sample(3.), 0, "paused input stays revoked");
    kani::cover!(d == 16 && x != a);
}

#[kani::proof]
fn a_received_chunk_never_overflows_or_crosses_the_declared_size() {
    let used: usize = kani::any();
    let total: usize = kani::any();
    let length: usize = kani::any();
    if accepts_chunk(total, used, length) {
        assert!(
            length > 0 && length <= 2047,
            "payload fits the transport frame"
        );
        assert!(used + length > used);
        assert!(used + length <= total);
        assert!(total <= 8 * 1024 * 1024);
        kani::cover!(used + length == 8388608);
        kani::cover!(used == 0 && length == 2047);
    }
}

#[kani::proof]
fn only_an_authorized_compatible_worker_can_execute() {
    let candidate = |endpoint| Offer {
        endpoint,
        compatible: kani::any(),
        available: kani::any(),
        granted: kani::any(),
        core_us: kani::any(),
        transport_us: kani::any(),
    };
    let a = candidate(Endpoint::Screen);
    let b = candidate(Endpoint::Peer);
    let placement = Placement::select(Endpoint::Screen, Endpoint::Peer, Endpoint::Peer, a, b);
    let ok = |o: Offer| o.granted && o.available && o.compatible;
    assert!(placement.is_some() == (ok(a) || ok(b)), "a worker must be authorized");
    if let Some(p) = placement {
        let local = p.execution == Endpoint::Screen;
        assert!(ok(if local { a } else { b }), "a worker must be authorized");
        if ok(a) && ok(b) {
            let cost = |o: Offer| o.core_us as u64 + o.transport_us as u64;
            assert_eq!(local, cost(a) <= cost(b));
        }
        kani::cover!(local);
        kani::cover!(!local);
    }
}

#[kani::proof]
fn revoked_save_writer_cannot_commit_or_restart() {
    let mut w = SaveWriter::default();
    let rev = w.begin().unwrap();
    assert!(w.begin().is_none());
    let ack: u32 = kani::any();
    assert_eq!(w.commit(ack), ack == rev);
    assert!(!w.commit(ack));
    w.revoke();
    assert!(!w.commit(rev));
    assert!(w.begin().is_none(), "a revoked writer cannot start again");
    kani::cover!(ack == rev);
    kani::cover!(ack != rev);
}
