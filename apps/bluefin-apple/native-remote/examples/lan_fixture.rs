//! Opt-in disposable LAN fixture. The owner key and device seeds below are
//! generated per invocation. No installed device identity or app data is read.
use bluefin_native_remote::{Call, Owner};
use mesh_connect::{device_link_journal::PeerRoute, native::DeviceIdentity};
use ring::rand::{SecureRandom, SystemRandom};
use std::{
    fs::{File, OpenOptions},
    io::{BufWriter, Write},
    path::Path,
    time::Instant,
};
use zeroize::Zeroizing;
fn new_file(path: &str) -> File {
    let mut options = OpenOptions::new();
    options.create_new(true).write(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    options.open(path).unwrap()
}
#[tokio::main(worker_threads = 2)]
async fn main() {
    use tokio::time::{Duration, sleep, timeout};
    let host = DeviceIdentity::generate().unwrap();
    let viewer = DeviceIdentity::generate().unwrap();
    let mut key = Zeroizing::new([0; 32]);
    SystemRandom::new().fill(key.as_mut()).unwrap();
    let mut secrets = new_file("temporary.bin");
    secrets.write_all(host.export_seed().as_slice()).unwrap();
    secrets.write_all(viewer.export_seed().as_slice()).unwrap();
    secrets.write_all(key.as_slice()).unwrap();
    drop(secrets);
    let client = std::sync::Arc::new(Owner::new(viewer, key.clone()).unwrap());
    let pin = Owner::new(host, key).unwrap().pin().unwrap();
    let peer = PeerRoute {
        peer: client.pin().unwrap(),
        relay_urls: vec![],
        direct_addresses: vec![],
    };
    let reflect = std::env::args().nth(1).as_deref() == Some("reflect");
    if !reflect {
        new_file("viewer.json")
            .write_all(&serde_json::to_vec(&peer).unwrap())
            .unwrap();
    }
    if std::env::args().nth(1).as_deref() == Some("local") {
        return;
    }
    let relays = if reflect || std::env::args().nth(1).as_deref() == Some("fallback") {
        vec!["https://usw1-1.relay.n0.iroh.link./".to_string()]
    } else {
        vec![]
    };
    // Qualification only. The reverse channel terminates at the same pinned
    // sender and uses its own independent signed display grant. No other
    // address or file can supply frames to this connection.
    let reverse = std::sync::Arc::new(Call::default());
    let reverse_task = reflect.then(|| {
        let (session, owner, relays) = (reverse.clone(), client.clone(), relays.clone());
        tokio::spawn(async move {
            session
                .host(
                    &owner,
                    pin,
                    relays,
                    120,
                    |r| {
                        new_file("viewer.tmp")
                            .write_all(&serde_json::to_vec(&r).unwrap())
                            .unwrap();
                        std::fs::rename("viewer.tmp", "viewer.json").unwrap();
                    },
                    |p| println!("return_relayed={:?}", p.relayed),
                )
                .await
        })
    });
    let call = Call::default();
    let mut output = BufWriter::new(new_file("generated.h264"));
    let mut seen = 0;
    let mut paths = [0usize; 3];
    let mut arrivals = Vec::new();
    let mut start = None;
    timeout(Duration::from_secs(120), async {
        while !Path::new("host.json").is_file() || (reflect && !reverse.connected()) {
            assert!(!reverse.ended());
            sleep(Duration::from_millis(10)).await;
        }
        let route: PeerRoute =
            serde_json::from_slice(&std::fs::read("host.json").unwrap()).unwrap();
        assert!(route.peer == pin && route.relay_urls == relays);
        let launch = Instant::now();
        call.view(
            &client,
            route,
            relays.clone(),
            |p| {
                if relays.is_empty() {
                    assert_eq!(p.relayed, Some(false));
                }
                println!(
                    "relayed={:?} opening_ms={:.3}",
                    p.relayed,
                    launch.elapsed().as_secs_f64() * 1000.
                );
            },
            |s, path| {
                arrivals.push(Instant::now());
                if reflect {
                    let mut packet = vec![11, u8::from(s.parameters.is_some())];
                    packet.extend_from_slice(&s.pts_us.to_be_bytes());
                    if let Some((sps, pps)) = s.parameters {
                        for n in [sps, pps] {
                            packet.extend_from_slice(&(n.len() as u32).to_be_bytes());
                            packet.extend_from_slice(n);
                        }
                    }
                    packet.extend_from_slice(s.data);
                    let limit = Instant::now() + Duration::from_secs(2);
                    // The reverse call runs on its own executor worker.
                    while !reverse.can_encode() {
                        if reverse.ended() || Instant::now() >= limit {
                            return false;
                        }
                        std::thread::sleep(Duration::from_micros(200));
                    }
                    if !reverse.submit(packet) {
                        return false;
                    }
                }
                paths[match path() {
                    Some(false) => 0,
                    Some(true) => 1,
                    None => 2,
                }] += 1;
                if let Some((sps, pps)) = s.parameters {
                    for unit in [sps, pps] {
                        output.write_all(&[0, 0, 0, 1]).unwrap();
                        output.write_all(unit).unwrap();
                    }
                }
                let mut src = s.data;
                while !src.is_empty() {
                    let size = u32::from_be_bytes(src[..4].try_into().unwrap()) as usize;
                    output.write_all(&[0, 0, 0, 1]).unwrap();
                    output.write_all(&src[4..4 + size]).unwrap();
                    src = &src[4 + size..];
                }
                start.get_or_insert_with(Instant::now);
                seen += 1;
                seen < 10000
            },
        )
        .await
        .unwrap();
    })
    .await
    .unwrap();
    if let Some(task) = reverse_task {
        println!("return_receipts={}", reverse.receipts().0);
        reverse.revoke();
        let _ = task.await.unwrap();
    }
    output.flush().unwrap();
    println!(
        "direct={} relayed={} unknown={}",
        paths[0], paths[1], paths[2]
    );
    if arrivals.len() >= 2 {
        let elapsed = arrivals
            .last()
            .unwrap()
            .duration_since(arrivals[0])
            .as_secs_f64();
        let mut gap: Vec<_> = arrivals
            .windows(2)
            .map(|w| w[1].duration_since(w[0]).as_micros())
            .collect();
        gap.sort_unstable();
        println!(
            "arrival_fps={:.3} interval_p50_us={} interval_p95_us={} max_us={}",
            gap.len() as f64 / elapsed,
            gap[(gap.len() - 1) / 2],
            gap[(95 * gap.len()).div_ceil(100) - 1],
            gap.last().unwrap()
        );
    }
    println!(
        "received={seen} elapsed_until_close_ms={:.2}",
        start.unwrap().elapsed().as_secs_f64() * 1000.
    );
}
