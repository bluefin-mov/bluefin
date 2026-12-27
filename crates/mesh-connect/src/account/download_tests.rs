use super::*;
use crate::native::{DeviceIdentity, PqcEndpoint, verify_device_signature};
use std::sync::{Arc, Mutex};

#[test]
fn browser_and_native_destination_cases() {
    let cases: Vec<Value> = serde_json::from_str(include_str!("download_cases.json")).unwrap();
    for case in cases {
        let best = case["reports"].as_object().unwrap().iter().filter_map(|(id,entry)| {
            let view=json!({"available":entry[0].as_u64()? << 30,"populated":entry[1],"writable":entry[2]});
            Some((score(&view,Some(case["local"].as_u64()? << 30),12)?,id))
        }).max().unwrap();
        assert_eq!(best.1, case["expected"].as_str().unwrap());
    }
    let need = (BLOCK + 1 + 2 * OVERHEAD + INDEX) as u64;
    for (available, accepted) in [(need - 1, false), (need, true), (1 << 53, false)] {
        assert_eq!(
            score(
                &json!({"available":available,"writable":true}),
                Some(0),
                BLOCK as u64 + 1
            )
            .is_some(),
            accepted
        );
    }
    let mut view = json!({"available":1<<29,"writable":true,"populated":true});
    assert_eq!(score(&view, None, 10), None);
    assert_eq!(score(&view, Some(1 << 30), 10), None);
    view["available"] = json!(1u64 << 30);
    assert!(score(&view, None, 10).is_some());
    view["writable"] = json!("true");
    assert_eq!(score(&view, None, 10), None);
}

#[derive(Default)]
struct Store {
    operations: Vec<String>,
    session: String,
    deleted: Option<String>,
    data: Vec<Vec<u8>>,
    index: Vec<u8>,
    reject: Option<&'static str>,
}

impl Store {
    fn reply(&mut self, session: &str, command: &Value, bytes: Vec<u8>) -> (bool, Vec<u8>) {
        assert_eq!(session, self.session);
        let op = command["op"].as_str().unwrap();
        self.operations.push(op.into());
        if self.reject == Some(op) {
            return (false, vec![]);
        }
        match op {
            "capacity" => assert_eq!(*command, json!({"op":"capacity"})),
            "start" => {}
            "append" => self.data.push(bytes),
            "finish" => self.index = bytes,
            "index" => return (true, self.index.clone()),
            "read" => {
                return (
                    true,
                    self.data[command["part"].as_u64().unwrap() as usize].clone(),
                );
            }
            "delete" => {
                self.deleted = Some(command["id"].as_str().unwrap().to_owned());
                self.data.clear();
                self.index.clear();
            }
            _ => panic!("unexpected operation"),
        }
        (true, vec![])
    }
}

// Real mutually authenticated, loopback-only Connect channels. No external
// library, DNS, relay or operating-system passkey is involved.
struct Library {
    server: PqcEndpoint,
    service: tokio::task::JoinHandle<()>,
    store: Arc<Mutex<Store>>,
}

impl Library {
    fn new(seed: u8, available: u64) -> Self {
        let rt = runtime().unwrap();
        let server = rt
            .block_on(PqcEndpoint::server(
                &DeviceIdentity::from_seed([seed; 32]).unwrap(),
                "127.0.0.1:0".parse().unwrap(),
                vec![],
                "bluefin/connect/1",
            ))
            .unwrap();
        let store = Arc::new(Mutex::new(Store::default()));
        let state = store.clone();
        let accepting = server.clone();
        let service = rt.spawn(async move {
            while let Ok(pending) = accepting.incoming().await {
                let state = state.clone();
                tokio::spawn(async move {
                    let mut channel = pending.authenticate().await.unwrap();
                    while let Ok(request) = channel.receive::<Value>().await {
                        let body = &request["body"];
                        assert_eq!(body["type"], "managed_storage");
                        assert_eq!(body["binding"], json!(channel.binding()));
                        let session = body["session"].as_str().unwrap();
                        let key: Vec<u8> = serde_json::from_value(body["key"].clone()).unwrap();
                        assert_eq!(key, channel.peer_device().unwrap().public_key());
                        let sig: Vec<u8> =
                            serde_json::from_value(body["signature"].clone()).unwrap();
                        let command = body["command"].as_str().unwrap();
                        let length = body["length"].as_u64().unwrap() as usize;
                        let message = format!(
                            "bluefin/storage/1\n{}\n{session}\n{length}\n{command}",
                            hex(&channel.binding())
                        );
                        verify_device_signature(&key, message.as_bytes(), &sig).unwrap();
                        let command: Value = serde_json::from_str(command).unwrap();
                        let bytes = if length > 0 {
                            channel.receive_storage_block(length).await.unwrap()
                        } else {
                            vec![]
                        };
                        let (writable, reply) =
                            state.lock().unwrap().reply(session, &command, bytes);
                        let response = json!({"length":reply.len(),"available":available,
                            "writable":writable,"populated":true});
                        channel.send(&response).await.unwrap();
                        if !reply.is_empty() {
                            channel.send_storage_block(&reply).await.unwrap();
                        }
                    }
                });
            }
        });
        Self {
            server,
            service,
            store,
        }
    }

    fn config(&self, device: u8, session: u8) -> Value {
        json!({"relayAllowlist":[],"mesh":{"deviceSeed":hex(&[device;32]),
            "serverAddress":self.server.server_address().unwrap(),
            "sessionId":hex(&[session;32]),"apiOrigin":"https://library.example"}})
    }

    fn connect(&self, session: u8) -> SessionConnection {
        self.store.lock().unwrap().session = hex(&[session; 32]);
        let host = SessionConnection::new(&self.config(17, session)).unwrap();
        // Keep cold endpoint setup outside the capacity probe's short deadline.
        runtime()
            .unwrap()
            .block_on(mesh_connection::channel(&host.config, true))
            .unwrap()
            .release();
        host
    }
}

impl Drop for Library {
    fn drop(&mut self) {
        self.service.abort();
        runtime().unwrap().block_on(self.server.close());
    }
}

#[test]
fn signed_encrypted_round_trip_cancellation_and_revocation() {
    let _lock = mesh_connection::connection_reuse_tests::TEST_OWNER
        .lock()
        .unwrap();
    let library = Library::new(37, 1u64 << 40);
    let host = library.connect(3);
    let store = &library.store;
    let hosts = std::slice::from_ref(&host);
    let original = vec![73; BLOCK + 51];
    let mut transfer = automatic(hosts, "viewer/item", Some(0), original.len() as u64).unwrap();
    for slice in original.chunks(33333) {
        transfer.write_all(slice).unwrap();
    }
    let mut receipt = None;
    transfer
        .finish(|r| {
            receipt = Some(r.clone());
            Ok(())
        })
        .unwrap();
    let receipt = receipt.unwrap();
    assert_eq!(store.lock().unwrap().data.len(), 2);
    assert_ne!(&store.lock().unwrap().data[0][12..44], &original[..32]);
    let mut result = Vec::new();
    receipt
        .restore(hosts, "viewer/item", |block| {
            result.extend_from_slice(block);
            Ok(())
        })
        .unwrap();
    assert_eq!(result, original);
    assert!(receipt.restore(hosts, "other/item", |_| panic!()).is_err());
    assert!(receipt.remove(hosts, "other/item").is_err());
    store.lock().unwrap().data[0][12] ^= 1;
    assert!(receipt.restore(hosts, "viewer/item", |_| panic!()).is_err());
    receipt.remove(hosts, "viewer/item").unwrap();
    for reject in ["capacity", "start", "append", "finish", "cancel"] {
        {
            let mut s = store.lock().unwrap();
            s.reject = Some(reject);
            s.operations.clear();
        }
        let transfer = automatic(hosts, "viewer/item", Some(0), 12);
        if matches!(reject, "capacity" | "start") {
            assert!(transfer.is_none());
            assert!(
                !store
                    .lock()
                    .unwrap()
                    .operations
                    .iter()
                    .any(|op| op == "append")
            );
        } else {
            let mut upload = transfer.unwrap();
            upload.write_all(&[0; 12]).unwrap();
            if reject == "cancel" {
                drop(upload);
            } else {
                assert!(upload.finish(|_| panic!()).is_err());
            }
            let s = store.lock().unwrap();
            assert_eq!(s.operations.last().unwrap(), "delete");
            assert!(s.data.is_empty());
        }
    }

    // A failed delete keeps its original reservation. Later admission retries
    // cleanup before any fresh capacity probe.
    store.lock().unwrap().reject = Some("delete");
    let mut cancelled = automatic(hosts, "cleanup/item", Some(0), BLOCK as u64).unwrap();
    cancelled.write_all(&vec![0; BLOCK]).unwrap();
    drop(cancelled);
    assert_eq!(
        capacity::pending(&host.download_scope()),
        capacity_bytes(BLOCK as u64).unwrap()
    );
    assert_eq!(store.lock().unwrap().data.len(), 1);
    {
        let mut s = store.lock().unwrap();
        s.reject = None;
        s.operations.clear();
    }
    let retry = automatic(hosts, "cleanup/item", Some(0), 12).unwrap();
    assert_eq!(
        store.lock().unwrap().operations,
        &["delete", "capacity", "start"]
    );
    assert!(store.lock().unwrap().data.is_empty());
    assert_eq!(
        capacity::pending(&host.download_scope()),
        capacity_bytes(12).unwrap()
    );
    drop(retry);
    assert_eq!(capacity::pending(&host.download_scope()), 0);
    runtime()
        .unwrap()
        .block_on(mesh_connection::pool::close_all())
        .unwrap();
}

#[test]
fn automatic_tries_the_next_ranked_host_when_the_best_is_reserved() {
    let _lock = mesh_connection::connection_reuse_tests::TEST_OWNER
        .lock()
        .unwrap();
    let need = capacity_bytes(12).unwrap();
    let smaller = Library::new(38, need);
    let larger = Library::new(39, need + 1);
    let hosts = [smaller.connect(3), larger.connect(3)];
    let first = automatic(&hosts, "first", Some(0), 12).unwrap();
    assert_eq!(first.host.download_scope(), hosts[1].download_scope());

    let second = automatic(&hosts, "second", Some(0), 12).expect("the smaller host has room");
    assert_eq!(second.host.download_scope(), hosts[0].download_scope());
    assert!(automatic(&hosts, "third", Some(0), 12).is_none());
    assert_eq!(
        larger.store.lock().unwrap().operations,
        ["capacity", "start", "capacity", "capacity"]
    );
    assert_eq!(
        smaller.store.lock().unwrap().operations,
        ["capacity", "capacity", "start", "capacity"]
    );
    drop(second);
    assert_eq!(capacity::pending(&hosts[0].download_scope()), 0);
    assert_eq!(capacity::pending(&hosts[1].download_scope()), need);
    drop(first);
    assert_eq!(capacity::pending(&hosts[1].download_scope()), 0);
    runtime()
        .unwrap()
        .block_on(mesh_connection::pool::close_all())
        .unwrap();
}

#[test]
fn cancelled_upload_after_sign_out_needs_a_current_matching_storage_grant() {
    let _lock = mesh_connection::connection_reuse_tests::TEST_OWNER
        .lock()
        .unwrap();
    let rt = runtime().unwrap();
    let need = capacity_bytes(BLOCK as u64).unwrap();
    let library = Library::new(40, need);
    let old = library.connect(3);
    let scope = old.download_scope();
    let mut cancelled =
        automatic(std::slice::from_ref(&old), "old", Some(0), BLOCK as u64).unwrap();
    cancelled.write_all(&vec![0; BLOCK]).unwrap();
    let id = cancelled.id.clone();
    rt.block_on(mesh_connection::pool::close_all()).unwrap();
    library.store.lock().unwrap().operations.clear();
    drop(cancelled);
    assert_eq!(capacity::pending(&scope), need);
    assert!(SessionConnection::new(&library.config(17, 3)).is_err());

    // Neither a retired owner, a different device nor a playback-only
    // connection can authorize removal of the cancelled upload.
    let current = library.connect(4);
    let other = SessionConnection::new(&library.config(18, 4)).unwrap();
    let mut config = library.config(17, 4);
    config["deviceId"] = json!("fixture");
    config["playSessionId"] = json!("play");
    config["playMethod"] = json!("DirectPlay");
    let playback = SessionConnection::for_playback_cleanup(&config).unwrap();
    for connection in [&old, &other, &playback] {
        capacity::reconcile(connection).unwrap();
        assert_eq!(capacity::pending(&scope), need);
    }
    assert!(library.store.lock().unwrap().operations.is_empty());

    library.store.lock().unwrap().reject = Some("delete");
    capacity::reconcile(&current).unwrap();
    assert_eq!(capacity::pending(&scope), need);
    {
        let mut store = library.store.lock().unwrap();
        assert_eq!(store.operations, ["delete"]);
        assert_eq!(store.data.len(), 1);
        store.operations.clear();
        store.reject = None;
    }
    let next = automatic(std::slice::from_ref(&current), "new", Some(0), 12)
        .expect("the acknowledged delete frees space");
    {
        let store = library.store.lock().unwrap();
        assert_eq!(store.operations, ["delete", "capacity", "start"]);
        assert_eq!(store.deleted.as_ref(), Some(&id));
        assert!(store.data.is_empty());
    }
    assert_eq!(capacity::pending(&scope), capacity_bytes(12).unwrap());
    drop(next);
    assert_eq!(capacity::pending(&scope), 0);
    rt.block_on(mesh_connection::pool::close_all()).unwrap();
}
