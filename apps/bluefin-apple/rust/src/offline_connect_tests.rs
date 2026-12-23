// Exercise the native download entry points with a temporary, pinned library.
// This is the Rust adapter shared by the Apple hosts and Android JNI.
use super::*;
use bluefin_mesh_connect::native::{DeviceIdentity, PqcEndpoint};

#[test]
fn automatic_copy_round_trip_and_explicit_offline_save() {
    let _ffi = crate::tests::FFI_TEST_LOCK.lock().unwrap();
    let _serial = SERIAL.lock().unwrap();
    mesh_connection::close_resources().unwrap();
    let rt = mesh_connection::runtime().unwrap();
    let library = rt
        .block_on(PqcEndpoint::server(
            &DeviceIdentity::from_seed([71; 32]).unwrap(),
            "127.0.0.1:0".parse().unwrap(),
            vec![],
            "bluefin/connect/1",
        ))
        .unwrap();
    let storage = rt
        .block_on(PqcEndpoint::server(
            &DeviceIdentity::from_seed([73; 32]).unwrap(),
            "127.0.0.1:0".parse().unwrap(),
            vec![],
            "bluefin/connect/1",
        ))
        .unwrap();
    let path = root();
    let mut request = json!({"operation":"meshSessionAdmit","server":"https://accounts.example","deviceId":"fixture-device","userId":"u",
        "itemId":"song","cacheRoot":path,"relayAllowlist":[],"mesh":{"serverAddress":library.server_address().unwrap(),
        "deviceSeed":mesh_connection::hex(&[72;32]),"sessionId":"4".repeat(64),"apiOrigin":"https://accounts.example"}});
    request["meshOwner"] = crate::call(&request).unwrap()["owner"].clone();
    // C is looking at A's read-only library. B granted C its own storage.
    let mut direct = request.clone();
    direct["mesh"]["serverAddress"] = json!(storage.server_address().unwrap());
    direct["mesh"]["sessionId"] = json!("5".repeat(64));
    direct["meshOwner"] = crate::call(&direct).unwrap()["owner"].clone();
    direct["mesh"].as_object_mut().unwrap().remove("deviceSeed");
    request["downloadHosts"] = json!([{"mesh":direct["mesh"],"meshOwner":direct["meshOwner"]}]);
    let accepting = library.clone();
    let authorized = storage.clone();
    let readonly = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let attempts = readonly.clone();
    let operations = Arc::new(Mutex::new(Vec::<String>::new()));
    let record = operations.clone();
    const SONG: &[u8] = b"fLaCprivate native download fixture";
    let service=rt.spawn(async move{
        let blocks=Arc::new(Mutex::new((Vec::<u8>::new(),Vec::<u8>::new())));
        loop {
            let (pending,writable)=tokio::select!{
                pending=accepting.incoming()=>(pending,false),
                pending=authorized.incoming()=>(pending,true),
            };
            let Ok(pending)=pending else {break};
            let attempts=attempts.clone();
            let blocks=blocks.clone();
            let record=record.clone();
            tokio::spawn(async move {
                let mut channel=pending.authenticate().await.unwrap();
                while let Ok(envelope)=channel.receive::<Value>().await {
                    let body=&envelope["body"];
                    if body["type"]=="managed_storage"{
                        let cmd:Value=serde_json::from_str(body["command"].as_str().unwrap()).unwrap();
                        let op=cmd["op"].as_str().unwrap();
                        if !writable {
                            attempts.fetch_add(1,Ordering::SeqCst);
                            assert_eq!(op,"capacity");
                            channel.send(&json!({"length":0,"writable":false,"available":1u64<<43})).await.unwrap();
                            continue;
                        }
                        record.lock().unwrap().push(op.into());
                        let n=body["length"].as_u64().unwrap() as usize;
                        let payload=if n>0{channel.receive_storage_block(n).await.unwrap()}else{vec![]};
                        let data={
                            let mut stored=blocks.lock().unwrap();
                            match op{
                                "capacity"|"start"=>vec![],
                                "append"=>{assert!(!payload.windows(SONG.len()).any(|p|p==SONG)); stored.0=payload;vec![]},
                                "finish"=>{stored.1=payload;vec![]},
                                "index"=>stored.1.clone(),
                                "read"=>stored.0.clone(),
                                "delete"=>{*stored=Default::default();vec![]},
                                _=>panic!("unexpected storage operation")
                            }
                        };
                        channel.send(&json!({"length":data.len(),"writable":true,"populated":true,"available":1u64<<40})).await.unwrap();
                        if !data.is_empty(){channel.send_storage_block(&data).await.unwrap();}
                        continue;
                    }
                    let path=body["request"]["path"].as_str().unwrap().split('?').next().unwrap();
                    let bytes=match path{
                        "/Users/Me"=>json!({"Id":"u","Policy":{"EnableContentDownloading":true}}).to_string().into_bytes(),
                        "/Users/u/Items/song"=>json!({"Id":"song","Type":"Audio","MediaType":"Audio","Name":"Test song"}).to_string().into_bytes(),
                        "/Items/song/PlaybackInfo"=>json!({"MediaSources":[{"Id":"song","Container":"flac","Size":SONG.len(),"SupportsDirectPlay":true,"Protocol":"File","MediaStreams":[{"Type":"Audio","Codec":"flac"}]}]}).to_string().into_bytes(),
                        "/Items/song/Download"=>SONG.to_vec(),
                        _=>panic!("unexpected media path {path}")
                    };
                    let mime=if path.ends_with("Download"){"audio/flac"}else{"application/json"};
                    channel.send(&json!({"version":1,"body":{"type":"response_head","status":200,"headers":[["content-type",mime],["content-length",bytes.len().to_string()]]}})).await.unwrap();
                    channel.send(&json!({"version":1,"body":{"type":"response_chunk","bytes":bytes}})).await.unwrap();
                    channel.send(&json!({"version":1,"body":{"type":"response_end"}})).await.unwrap();
                }
            });
        }
    });
    let invoke = |input: &Value, op: &str| {
        let mut args = input.clone();
        args["operation"] = json!(op);
        crate::call(&args).unwrap()
    };
    invoke(&request, "downloadStart");
    settle();
    let linked = invoke(&request, "downloads");
    assert_eq!(linked["Items"][0]["state"], "linked", "{linked}");
    assert!(linked["Items"][0]["localUrl"].is_null());
    assert!(linked["Items"][0]["linked"].is_null());
    assert_eq!(
        *operations.lock().unwrap(),
        ["capacity", "start", "append", "finish"]
    );
    assert_eq!(readonly.load(Ordering::SeqCst), 1);
    request["destination"] = json!("local");
    invoke(&request, "downloadStart");
    settle();
    let local = invoke(&request, "downloads");
    assert_eq!(local["Items"][0]["state"], "completed", "{local}");
    let url = Url::parse(local["Items"][0]["localUrl"].as_str().unwrap()).unwrap();
    assert_eq!(std::fs::read(url.to_file_path().unwrap()).unwrap(), SONG);
    assert_eq!(local["Items"][0]["hasLinkedCopy"], true);
    invoke(&request, "downloadRemoveLinked");
    assert_eq!(invoke(&request, "downloads")["Items"], json!([]));
    assert_eq!(operations.lock().unwrap().last().unwrap(), "delete");
    operations.lock().unwrap().clear();
    invoke(&request, "downloadStart");
    settle();
    assert_eq!(
        invoke(&request, "downloads")["Items"][0]["state"],
        "completed"
    );
    assert!(operations.lock().unwrap().is_empty());
    invoke(&request, "downloadRemove");
    assert_eq!(readonly.load(Ordering::SeqCst), 1);
    // A saved record with a stale owner stamp must not be readmitted.
    request["destination"] = json!("auto");
    request["downloadHosts"][0]["meshOwner"] = json!("0".repeat(64));
    invoke(&request, "downloadStart");
    settle();
    assert_eq!(
        invoke(&request, "downloads")["Items"][0]["state"],
        "completed"
    );
    assert!(operations.lock().unwrap().is_empty());
    assert_eq!(readonly.load(Ordering::SeqCst), 2);
    invoke(&request, "downloadRemove");
    service.abort();
    rt.block_on(storage.close());
    rt.block_on(library.close());
    mesh_connection::close_resources().unwrap();
    std::fs::remove_dir_all(path).unwrap();
}
