#![cfg(all(feature = "update-host", not(target_arch = "wasm32")))]
use mesh_connect::{device_link::Peer, device_link_journal::Profile, native::DeviceIdentity};
use serde_json::{Value, json};
use std::{
    fs,
    io::{BufRead, BufReader, Write},
    path::Path,
    process::{Child, Command, Stdio},
    time::{SystemTime, UNIX_EPOCH},
};

const TOOL: &str = env!("CARGO_BIN_EXE_bluefin-connect-update");

fn pin(profile: &Profile) -> Peer {
    let id = DeviceIdentity::from_seed(profile.seed).unwrap();
    Peer {
        endpoint_id: id.listener_endpoint_id().unwrap(),
        certificate_sha256: id.certificate_sha256(),
    }
}

fn run(mode: &str, file: &Path, job: Value) -> Child {
    let mut child = Command::new(TOOL)
        .arg(mode)
        .arg(file)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let input = child.stdin.as_mut().unwrap();
    writeln!(input, "{job}").unwrap();
    child
}

fn unlock(
    child: &mut Child,
    output: impl BufRead + Send + 'static,
    key: u8,
) -> std::thread::JoinHandle<Option<Value>> {
    use mesh_connect::native::mesh_runtime::updates::owner_proof;
    let mut input = child.stdin.take().unwrap();
    std::thread::spawn(move || {
        for line in output.lines() {
            let msg: Value = serde_json::from_str(&line.ok()?).ok()?;
            if msg["state"] != "owner_proof" {
                return Some(msg);
            }
            let context: Vec<u8> = serde_json::from_value(msg["context"].clone()).ok()?;
            let proof = owner_proof(&[key; 32], &context)?;
            writeln!(input, "{}", json!(proof)).ok()?;
        }
        None
    })
}

#[test]
fn two_hosts_stage_privately_only_after_owner_verification() {
    let dir = tempfile::tempdir().unwrap();
    let src = dir.path().join("signed.test");
    let out = dir.path().join("received.test");
    let data = vec![0xab; 3 * 65536 + 1];
    fs::write(&src, &data).unwrap();
    let meta = Command::new(TOOL)
        .args(["describe", "ios", "12"])
        .arg(&src)
        .output()
        .unwrap();
    assert!(meta.status.success());
    let release: Value = serde_json::from_slice(&meta.stdout).unwrap();
    let publisher =
        mesh_connect::native::mesh_runtime::updates::Publisher::from_seed([3; 32]).unwrap();
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs();
    let signed = publisher
        .sign(
            serde_json::from_value(release.clone()).unwrap(),
            now,
            now + 600,
        )
        .unwrap();
    let mut host = Profile::new([1; 32]);
    let mut target = Profile::new([2; 32]);
    let hp = pin(&host);
    let tp = pin(&target);
    host.remember(tp).unwrap();
    target.remember(hp).unwrap();
    // The sender only needs a pin. It must never dial the receiver.
    let job = |profile: &Profile, peer: Peer| {
        json!({
            "profile":profile,"peer":peer,
            "allowed_relays":[],"platform":"ios","installed":11,
            "bind":"127.0.0.1:0","manifest":signed, "publisher_pin":publisher.pin().unwrap(),
            "expires":SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs()+40
        })
    };
    let mut unsigned = job(&target, hp);
    unsigned["manifest"]["proof"] = json!(vec![0; 64]);
    assert!(!run("stage", &out, unsigned).wait().unwrap().success());
    assert!(!out.exists());
    for key in [9, 8] {
        let mut server = run("offer", &src, job(&host, tp));
        let mut line = String::new();
        let mut output = BufReader::new(server.stdout.take().unwrap());
        output.read_line(&mut line).unwrap();
        let listening: Value = serde_json::from_str(&line).expect("host started");
        assert_eq!(listening["state"], "listening");
        target
            .remember_route(
                hp,
                vec![],
                serde_json::from_value(listening["route"]["direct_addresses"].clone()).unwrap(),
            )
            .unwrap();
        let server_result = unlock(&mut server, output, 8);
        let mut receiver = run("stage", &out, job(&target, hp));
        let lines = BufReader::new(receiver.stdout.take().unwrap());
        let receiver_result = unlock(&mut receiver, lines, key);
        let receiver = receiver.wait().unwrap();
        let offered = server.wait().unwrap();
        let sender_receipt = server_result.join().unwrap();
        let state = receiver_result.join().unwrap();
        if key != 8 {
            assert!(!offered.success() && !receiver.success());
            assert!(!out.exists());
            assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
        } else {
            assert!(offered.success() && receiver.success());
            assert_eq!(fs::read(&out).unwrap(), data);
            assert_eq!(sender_receipt.unwrap()["state"], "peer_verified_bytes");
            let state = state.unwrap();
            assert_eq!(state["state"], "staged");
            assert_eq!(state["release"], release);
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                assert_eq!(fs::metadata(&out).unwrap().permissions().mode() & 0o077, 0);
            }
            assert!(
                !run("stage", &out, job(&target, hp))
                    .wait()
                    .unwrap()
                    .success()
            );
            assert_eq!(fs::read(&out).unwrap(), data);
        }
    }
}

#[test]
fn offline_release_round_trip_is_platform_specific_and_monotone() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("app");
    fs::write(&file, b"candidate").unwrap();
    let mut disposable = [0; 32];
    getrandom::fill(&mut disposable).unwrap();
    let sign = |args: &[&str]| {
        let mut child = Command::new(TOOL)
            .current_dir(dir.path())
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        child.stdin.take().unwrap().write_all(&disposable).unwrap();
        let out = child.wait_with_output().unwrap();
        assert!(out.status.success());
        out.stdout
    };
    let until = (SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs()
        + 600)
        .to_string();
    fs::write(dir.path().join("pin"), sign(&["publisher-pin"])).unwrap();
    let verify = |platform, installed| {
        Command::new(TOOL)
            .current_dir(dir.path())
            .args(["verify", platform, installed, "pin", "manifest", "app"])
            .output()
            .unwrap()
            .status
            .success()
    };
    for target in [
        "ios", "tvos", "macos", "visionos", "watchos", "android", "linux", "windows", "web",
        "server", "smart_tv",
    ] {
        fs::write(
            dir.path().join("manifest"),
            sign(&["sign", target, "31", &until, "app"]),
        )
        .unwrap();
        assert!(verify(target, "30"), "{target}");
        assert!(!verify(target, "31"));
        assert!(!verify(if target == "ios" { "web" } else { "ios" }, "30"));
    }
    fs::write(&file, b"changed!!").unwrap();
    assert!(!verify("smart_tv", "30"));
}
