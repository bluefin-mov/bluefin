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
    data: Vec<Vec<u8>>,
    index: Vec<u8>,
    reject: Option<&'static str>,
}

// Real mutually authenticated, loopback-only Connect channels. No external
// library, DNS, relay or operating-system passkey is involved.
#[test]
fn signed_encrypted_round_trip_cancellation_and_revocation() {
    let _lock = mesh_connection::connection_reuse_tests::TEST_OWNER
        .lock()
        .unwrap();
    let rt = runtime().unwrap();
    let server = rt
        .block_on(PqcEndpoint::server(
            &DeviceIdentity::from_seed([37; 32]).unwrap(),
            "127.0.0.1:0".parse().unwrap(),
            vec![],
            "bluefin/connect/1",
        ))
        .unwrap();
    let config = json!({"relayAllowlist":[],"mesh":{"deviceSeed":hex(&[17;32]),
        "serverAddress":server.server_address().unwrap(),"sessionId":hex(&[3;32]),"apiOrigin":"https://library.example"}});
    let host = SessionConnection::new(&config).unwrap();
    let store = Arc::new(Mutex::new(Store::default()));
    let state = store.clone();
    let accepting = server.clone();
    let service=rt.spawn(async move {
        while let Ok(pending)=accepting.incoming().await {
            let state=state.clone();
            tokio::spawn(async move {
                let mut channel=pending.authenticate().await.unwrap();
                while let Ok(request)=channel.receive::<Value>().await {
                    let body=&request["body"];
                    assert_eq!(body["type"],"managed_storage");
                    assert_eq!(body["binding"],json!(channel.binding()));
                    assert_eq!(body["session"],hex(&[3;32]));
                    let key:Vec<u8>=serde_json::from_value(body["key"].clone()).unwrap();
                    assert_eq!(key,channel.peer_device().unwrap().public_key());
                    let sig:Vec<u8>=serde_json::from_value(body["signature"].clone()).unwrap();
                    let command=body["command"].as_str().unwrap();
                    let length=body["length"].as_u64().unwrap() as usize;
                    let message=format!("bluefin/storage/1\n{}\n{}\n{length}\n{command}",hex(&channel.binding()),hex(&[3;32]));
                    verify_device_signature(&key,message.as_bytes(),&sig).unwrap();
                    let command:Value=serde_json::from_str(command).unwrap();
                    let op=command["op"].as_str().unwrap();
                    let bytes=if length>0{channel.receive_storage_block(length).await.unwrap()}else{vec![]};
                    let (writable,reply)={
                        let mut store=state.lock().unwrap();
                        store.operations.push(op.into());
                        if store.reject==Some(op) {(false,vec![])} else {
                            let data=match op {
                                "capacity"=>{assert_eq!(command,json!({"op":"capacity"}));vec![]},
                                "start"=>vec![],
                                "append"=>{store.data.push(bytes);vec![]},
                                "finish"=>{store.index=bytes;vec![]},
                                "index"=>store.index.clone(),
                                "read"=>store.data[command["part"].as_u64().unwrap() as usize].clone(),
                                "delete"=>{store.data.clear(); store.index.clear();vec![]},
                                _=>panic!("unexpected operation")
                            };
                            (true,data)
                        }
                    };
                    channel.send(&json!({"length":reply.len(),"available":1u64<<40,"writable":writable,"populated":true})).await.unwrap();
                    if !reply.is_empty(){channel.send_storage_block(&reply).await.unwrap();}
                }
            });
        }
    });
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
    // cleanup on that exact connection before any fresh capacity probe.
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
    service.abort();
    rt.block_on(server.close());
    rt.block_on(mesh_connection::pool::close_all()).unwrap();
}
