use super::*;
use std::{net::TcpListener, thread};
pub(super) static FFI_TEST_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
fn ffi(value: Value) -> Value {
    let input = CString::new(value.to_string()).unwrap();
    unsafe {
        let output = bluefin_call(input.as_ptr());
        let result =
            serde_json::from_str(std::ffi::CStr::from_ptr(output).to_str().unwrap()).unwrap();
        bluefin_free(output);
        result
    }
}
#[test]
fn connect_stack_covers_pairing_and_session_restoration() {
    assert!(needs_connect_stack(
        &json!({"operation":"meshIdentityCreate"})
    ));
    assert!(needs_connect_stack(&json!({"deviceSeed":"seed"})));
    assert!(needs_connect_stack(&json!({"mesh":{"deviceSeed":"seed"}})));
    assert!(needs_connect_stack(&json!({"pairingSeed":"seed"})));
    assert!(!needs_connect_stack(
        &json!({"operation":"publicLiveGuide"})
    ));
}

#[test]
fn paired_library_status_on_small_dispatch_stack() {
    let _ffi = FFI_TEST_LOCK.lock().unwrap();
    let response = thread::Builder::new()
        .stack_size(512 * 1024)
        .spawn(|| ffi(json!({"operation":"meshLibraryLinkStatus","pairingSeed":"47".repeat(32)})))
        .unwrap()
        .join()
        .unwrap();
    assert_eq!(response["ok"], true, "{response}");
    assert_eq!(response["value"]["notices"], json!([]));
    assert_eq!(response["value"]["reachable"], 0);
}

#[test]
fn cleanup_under_saturated_ffi_closes_listener() {
    use std::{
        io::Write,
        sync::{Arc, Barrier},
    };
    let _serial = stream::tests::SERIAL.lock().unwrap();
    let _ffi = FFI_TEST_LOCK.lock().unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let ready = Arc::new(Barrier::new(5));
    let release = Arc::new(Barrier::new(5));
    let r = ready.clone();
    let done = release.clone();
    let server = thread::spawn(move || {
        let mut workers = Vec::new();
        for _ in 0..4 {
            let (mut socket, _) = listener.accept().unwrap();
            let r = r.clone();
            let done = done.clone();
            workers.push(thread::spawn(move || {
                let mut bytes = [0; 16384];
                let read = socket.read(&mut bytes).unwrap();
                assert!(read > 0);
                r.wait();
                done.wait();
                socket
                    .write_all(
                        b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{}",
                    )
                    .unwrap();
            }));
        }
        for worker in workers {
            worker.join().unwrap();
        }
    });
    let clients = (0..4).map(|_| thread::spawn(move || ffi(json!({"operation":"info","server":format!("http://{address}"),"allowLocalHttp":true})))).collect::<Vec<_>>();
    let (id, local) = stream::start(
        Url::parse(&format!("http://{address}/Videos/i/file.mp4")).unwrap(),
        "/Videos/i/".into(),
        "viewer".into(),
    )
    .unwrap();
    ready.wait();
    let result = ffi(json!({"operation":"stopPlaybackProxy","proxyId":id}));
    release.wait();
    for client in clients {
        assert_eq!(client.join().unwrap()["ok"], true);
    }
    server.join().unwrap();
    let url = Url::parse(&local).unwrap();
    let closed = std::net::TcpStream::connect(("127.0.0.1", url.port().unwrap())).is_err();
    stream::stop(&id).unwrap();
    assert_eq!(
        result["ok"], true,
        "Cleanup must bypass ordinary FFI saturation"
    );
    assert!(closed);
}
#[test]
fn lossless_source_wins_regardless_of_source_order() {
    let _guard = stream::tests::SERIAL.lock().unwrap();
    for reverse in [false, true] {
        let direct = json!({"Id":"lossless","Container":"flac","SupportsDirectPlay":true,"MediaStreams":[{"Type":"Audio","Codec":"flac"}]});
        let lossy = json!({"Id":"lossy","TranscodingUrl":"Audio/i/master.m3u8","MediaStreams":[{"Type":"Audio","Codec":"wma"}]});
        let sources = if reverse {
            vec![direct, lossy]
        } else {
            vec![lossy, direct]
        };
        let (server, worker) = mock(
            "200 OK",
            &json!({"PlaySessionId":"p","MediaSources":sources}).to_string(),
        );
        let plan = call(&json!({"operation":"playback","mediaType":"Audio","server":server,"allowLocalHttp":true,"token":"viewer-token","userId":"u","itemId":"i"})).unwrap();
        worker.join().unwrap();
        stream::stop(plan["proxyId"].as_str().unwrap()).unwrap();
        assert_eq!(plan["mediaSourceId"], "lossless");
        assert_eq!(plan["playMethod"], "DirectPlay");
    }
}
#[test]
fn rejected_preparation_closes_opened_live_source() {
    use std::io::Write;
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let worker = thread::spawn(move || {
        let mut requests = Vec::new();
        for body in [
            r#"{"PlaySessionId":"p","MediaSources":[{"Id":"m","LiveStreamId":"live-one","Container":"mkv","SupportsDirectPlay":false}]}"#,
            "",
        ] {
            let (mut socket, _) = listener.accept().unwrap();
            socket
                .set_read_timeout(Some(Duration::from_secs(3)))
                .unwrap();
            let mut buffer = [0; 16384];
            let size = socket.read(&mut buffer).unwrap();
            requests.push(String::from_utf8_lossy(&buffer[..size]).into_owned());
            socket
                .write_all(
                    format!(
                        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                        body.len()
                    )
                    .as_bytes(),
                )
                .unwrap();
        }
        requests
    });
    let error = call(&json!({"operation":"playback","server":format!("http://{address}"),"allowLocalHttp":true,"token":"viewer","userId":"u","itemId":"i"})).unwrap_err();
    let requests = worker.join().unwrap();
    assert_eq!(error, "No supported native playback source");
    assert!(requests[1].starts_with("POST /LiveStreams/Close?liveStreamId=live-one "));
    assert!(requests[1].contains("Token=\"viewer\""));
}
#[test]
fn favorite_updates_are_user_scoped() {
    for (favorite, method) in [(true, "POST"), (false, "DELETE")] {
        let (server, worker) = mock("200 OK", "{}");
        call(&json!({"operation":"favorite","server":server,"allowLocalHttp":true,"token":"viewer-token","userId":"viewer","itemId":"track","favorite":favorite})).expect("favorite operation must be implemented");
        let request = worker.join().unwrap();
        assert!(request.starts_with(&format!(
            "{method} /jellyfin/Users/viewer/FavoriteItems/track "
        )));
    }
}
#[test]
fn home_assistant_filters_private_attributes_and_scopes_actions() {
    let (server, worker) = mock(
        "200 OK",
        r#"[{"entity_id":"media_player.kitchen","state":"playing","attributes":{"friendly_name":"Kitchen","media_title":"A song","media_content_id":"secret-url","access_token":"secret"}},{"entity_id":"sensor.secret","state":"password"}]"#,
    );
    let result = call(&json!({"operation":"homeAssistantStates","server":server,"allowLocalHttp":true,"token":"ha-token"})).unwrap();
    assert_eq!(result.as_array().unwrap().len(), 1);
    assert_eq!(result[0]["entityId"], "media_player.kitchen");
    assert!(!result.to_string().contains("secret"));
    let request = worker.join().unwrap();
    assert!(request.starts_with("GET /jellyfin/api/states "));
    assert!(request
        .to_ascii_lowercase()
        .contains("authorization: bearer ha-token"));
    assert!(!request.lines().next().unwrap().contains("ha-token"));
    for (entity, service) in [
        ("sensor.secret", "media_stop"),
        ("media_player.kitchen", "turn_on"),
        ("media_player.*", "media_stop"),
    ] {
        assert!(call(&json!({"operation":"homeAssistantControl","server":"https://example.com","token":"ha-token","entityId":entity,"service":service})).is_err());
    }
}
#[test]
fn lossless_audio_prefers_native_direct_stream_over_lossy_transcode() {
    let _guard = stream::tests::SERIAL.lock().unwrap();
    let (server, worker) = mock(
        "200 OK",
        r#"{"PlaySessionId":"p","MediaSources":[{"Id":"m","Container":"flac","SupportsDirectPlay":true,"TranscodingUrl":"Audio/i/master.m3u8","MediaStreams":[{"Type":"Audio","Codec":"flac","BitDepth":24,"SampleRate":192000}]}]}"#,
    );
    let plan = call(&json!({"operation":"playback","mediaType":"Audio","server":server,"allowLocalHttp":true,"token":"viewer-token","userId":"u","itemId":"i"})).unwrap();
    worker.join().unwrap();
    stream::stop(plan["proxyId"].as_str().unwrap()).unwrap();
    assert_eq!(plan["playMethod"], "DirectPlay");
    assert!(plan["remoteUrl"].as_str().unwrap().contains("stream.flac"));
}
#[test]
fn release_playback_is_session_scoped_and_idempotent_for_direct_media() {
    let (server, worker) = mock("204 No Content", "");
    call(&json!({"operation":"releasePlayback","server":server,"allowLocalHttp":true,"token":"viewer-token","deviceId":"device-one","playSessionId":"session-one","playMethod":"Transcode"})).unwrap();
    let request = worker.join().unwrap();
    assert!(request.starts_with(
        "DELETE /jellyfin/Videos/ActiveEncodings?deviceId=device-one&playSessionId=session-one "
    ));
    let (server, worker) = mock("204 No Content", "");
    call(&json!({"operation":"releasePlayback","server":server,"allowLocalHttp":true,"token":"viewer-token","playMethod":"DirectPlay","liveStreamId":"live-one"})).unwrap();
    assert!(worker
        .join()
        .unwrap()
        .starts_with("POST /jellyfin/LiveStreams/Close?liveStreamId=live-one "));
    call(&json!({"operation":"releasePlayback","server":"https://example.com","token":"viewer-token","playMethod":"DirectPlay"})).unwrap();
}
pub(crate) fn mock(status: &str, body: &str) -> (String, thread::JoinHandle<String>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let response = format!(
        "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    let h = thread::spawn(move || {
        use std::io::Write;
        let (mut s, _) = listener.accept().unwrap();
        s.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
        let mut buf = [0; 65536];
        let mut n = 0;
        loop {
            let read = s.read(&mut buf[n..]).unwrap();
            assert!(read > 0, "Incomplete request");
            n += read;
            let request = String::from_utf8_lossy(&buf[..n]);
            if let Some(end) = request.find("\r\n\r\n") {
                let length = request[..end]
                    .lines()
                    .find_map(|line| {
                        line.to_ascii_lowercase()
                            .strip_prefix("content-length: ")?
                            .parse::<usize>()
                            .ok()
                    })
                    .unwrap_or(0);
                if n >= end + 4 + length {
                    break;
                }
            }
            assert!(n < buf.len(), "Request too large for fixture");
        }
        s.write_all(response.as_bytes()).unwrap();
        String::from_utf8_lossy(&buf[..n]).into_owned()
    });
    (format!("http://{addr}/jellyfin/"), h)
}

#[test]
fn automatic_playback_accounts_for_the_current_interface() {
    for (network, quality, expected) in [
        ("cellular", "automatic", 900_000),
        ("constrained", "automatic", 640_000),
        ("wifi", "automatic", 200_000_000),
        ("cellular", "original", 200_000_000),
        ("constrained", "balanced", 12_000_000),
        ("cellular", "dataSaver", 3_000_000),
    ] {
        let request = json!({"networkClass": network, "quality": quality});
        assert_eq!(playback_bitrate(&request).unwrap(), expected);
    }
}

#[test]
fn premium_playback_source_and_quality_reach_the_planner() {
    let _guard = stream::tests::SERIAL.lock().unwrap();
    for (quality, expected) in [
        ("automatic", 200_000_000u64),
        ("original", 200_000_000),
        ("balanced", 12_000_000),
        ("dataSaver", 3_000_000),
    ] {
        let (server, worker) = mock(
            "200 OK",
            &json!({"PlaySessionId":"p","MediaSources":[
                {"Id":"other","TranscodingUrl":"Videos/i/other.m3u8"},
                {"Id":"selected","TranscodingUrl":"Videos/i/selected.m3u8"}
            ]})
            .to_string(),
        );
        let plan = call(&json!({"operation":"playback","server":server,"allowLocalHttp":true,"token":"viewer","userId":"u","itemId":"i","mediaSourceId":"selected","quality":quality,"audioStreamIndex":1,"subtitleStreamIndex":-1})).unwrap();
        stream::stop(plan["proxyId"].as_str().unwrap()).unwrap();
        let request = worker.join().unwrap();
        let body: Value = serde_json::from_str(request.split("\r\n\r\n").nth(1).unwrap()).unwrap();
        assert_eq!(plan["mediaSourceId"], "selected");
        assert_eq!(body["MediaSourceId"], "selected");
        assert_eq!(body["DeviceProfile"]["MaxStreamingBitrate"], expected);
        assert_eq!(body["MaxStreamingBitrate"], expected);
        assert_eq!(
            body["EnableDirectPlay"], false,
            "An explicit audio track must not be ignored by static direct play"
        );
        assert_eq!(body["SubtitleStreamIndex"], -1);
    }
}
#[test]
fn url_security() {
    for u in [
        "https://user:secret@example.com",
        "https://example.com?api_key=secret",
        "https://example.com/#x",
        "http://example.com",
        "file:///tmp",
        "https://example.com/%2f/",
    ] {
        assert!(
            server(&json!({"server":u,"allowLocalHttp":true})).is_err(),
            "{u}"
        );
    }
    assert!(server(&json!({"server":"http://127.0.0.1"})).is_err());
    assert!(server(&json!({"server":"http://127.0.0.1","allowLocalHttp":true})).is_ok());
    let base = Url::parse("https://example.com/jellyfin/").unwrap();
    for raw in [
        "https://evil.test/v?api_key=secret",
        "//evil.test/v",
        "http://example.com/v",
        "https://user:secret@example.com/v",
        "\\\\evil.test/v",
    ] {
        assert!(playback_url(&base, raw).is_err());
    }
    assert_eq!(
        playback_url(&base, "Videos/x/master.m3u8").unwrap().path(),
        "/jellyfin/Videos/x/master.m3u8"
    );
}
#[test]
fn identifiers_and_escaping() {
    let v = json!({"server":"https://example.com/base","token":"secret"});
    let a = Api::new(&v).unwrap();
    assert_eq!(
        a.url(&["Users", "name space"]).unwrap().as_str(),
        "https://example.com/base/Users/name%20space"
    );
    for id in ["..", "a/b", "a%2fb", "x?api_key=secret"] {
        assert!(a.url(&["Items", id]).is_err());
    }
}
#[test]
fn token_header_and_search_query() {
    let (server, h) = mock("200 OK", r#"{"Items":[],"TotalRecordCount":0}"#);
    let r=call(&json!({"operation":"items","server":server,"allowLocalHttp":true,"token":"secret-token","userId":"u","searchTerm":"a&api_key=oops # /"})).unwrap();
    assert_eq!(r["TotalRecordCount"], 0);
    let req = h.join().unwrap();
    let first = req.lines().next().unwrap();
    assert!(first.starts_with("GET /jellyfin/Users/u/Items?"));
    assert!(!first.contains("secret-token"));
    assert!(first.contains("a%26api_key%3Doops"));
    assert!(req.contains("Token=\"secret-token\""));
}
#[test]
fn ordinary_mesh_invites_issue_short_lived_device_key_capabilities() {
    assert_eq!(
        mesh_account_invite_body(&json!({})).unwrap(),
        json!({"intent":"device_connect","lifetimeSeconds":1800,"includeImages":false})
    );
    let fingerprint = "a".repeat(64);
    assert_eq!(
        mesh_account_invite_body(&json!({"deviceFingerprint":fingerprint})).unwrap(),
        json!({"intent":"device_approval","deviceFingerprint":fingerprint,
            "lifetimeSeconds":1800,"includeImages":false})
    );
    assert!(mesh_account_invite_body(&json!({"deviceFingerprint":"0".repeat(64)})).is_err());
    assert!(mesh_account_invite_body(
        &json!({"deviceRequest":"request","deviceFingerprint":fingerprint})
    )
    .is_err());
}

#[test]
fn mesh_invite_only_recognizes_the_documented_legacy_passkey_conflict() {
    let required = r#"{"error":"conflict: Add a passkey before creating a connection code."}"#;
    for (operation, status, body, expected) in [
        (
            "meshAccountInvite",
            "409 Conflict",
            required,
            MESH_PASSKEY_REQUIRED,
        ),
        (
            "meshAccountInvite",
            "409 Conflict",
            r#"{"error":"conflict: Another invitation is active."}"#,
            "Server returned HTTP 409",
        ),
        (
            "meshAccountInvite",
            "403 Forbidden",
            required,
            "Server returned HTTP 403",
        ),
        ("info", "409 Conflict", required, "Server returned HTTP 409"),
    ] {
        let (server, worker) = mock(status, body);
        let result = call(&json!({"operation":operation,"server":server,
            "allowLocalHttp":true,"token":"fixture-token","userId":"fixture"}));
        let request = worker.join().unwrap();
        assert_eq!(result.unwrap_err(), expected);
        if operation == "meshAccountInvite" {
            assert!(request.starts_with("POST /jellyfin/Bluefin/Accounts/Mesh/Invite "));
        }
    }
    assert!(!mesh_passkey_required(409, &vec![b' '; 4097]));
    assert!(!mesh_passkey_required(409, b"not JSON"));
    assert!(!mesh_passkey_required(409, br#"{"error":"unexpected","detail":"conflict: Add a passkey before creating a connection code."}"#));
}

#[test]
fn server_errors_are_safe_and_session_failure_propagates() {
    for op in ["info", "started", "progress", "stopped", "logout"] {
        let (server, h) = mock("401 Unauthorized", "secret password token");
        let e=call(&json!({"operation":op,"server":server,"allowLocalHttp":true,"token":"secret","itemId":"i","mediaSourceId":"m","playSessionId":"p","playMethod":"Transcode"})).unwrap_err();
        assert_eq!(e, "Server returned HTTP 401");
        let req = h.join().unwrap();
        let path = match op {
            "started" => "/Sessions/Playing",
            "progress" => "/Sessions/Playing/Progress",
            "stopped" => "/Sessions/Playing/Stopped",
            "logout" => "/Sessions/Logout",
            _ => "/System/Info/Public",
        };
        assert!(req.lines().next().unwrap().contains(path));
    }
}
#[test]
fn redirects_and_foreign_transcode_rejected() {
    let (server, h) = mock("302 Found", "");
    assert!(
        call(&json!({"operation":"info","server":server,"allowLocalHttp":true}))
            .unwrap_err()
            .contains("302")
    );
    h.join().unwrap();
    let (server, h) = mock(
        "200 OK",
        r#"{"PlaySessionId":"p","MediaSources":[{"Id":"m","TranscodingUrl":"https://evil.test/master.m3u8?api_key=secret"}]}"#,
    );
    assert!(call(&json!({"operation":"playback","server":server,"allowLocalHttp":true,"token":"secret","userId":"u","itemId":"i"})).unwrap_err().contains("server origin"));
    h.join().unwrap();
}
#[test]
fn playback_preserves_metadata_and_removes_query_credentials() {
    let _guard = stream::tests::SERIAL.lock().unwrap();
    let (server, h) = mock(
        "200 OK",
        r#"{"PlaySessionId":"p","MediaSources":[{"Id":"m","TranscodingUrl":"Videos/i/master.m3u8?api_key=secret&x=1&StartTimeTicks=123"}]}"#,
    );
    let r=call(&json!({"operation":"playback","server":server,"allowLocalHttp":true,"token":"secret","userId":"u","itemId":"i","startTicks":123})).unwrap();
    assert!(r["remoteUrl"]
        .as_str()
        .unwrap()
        .ends_with("/jellyfin/Videos/i/master.m3u8?x=1&StartTimeTicks=123"));
    assert!(r["url"].as_str().unwrap().starts_with("http://127.0.0.1:"));
    assert_eq!(r["startOffsetTicks"], 123);
    call(&json!({"operation":"stopPlaybackProxy","proxyId":r["proxyId"]})).unwrap();
    assert_eq!(r["startTicks"], 123);
    assert_eq!(r["playSessionId"], "p");
    h.join().unwrap();
}

#[test]
fn playback_accepts_ferrofin_hls_for_compact_item_id() {
    let _guard = stream::tests::SERIAL.lock().unwrap();
    let item = "0000000000000000000000000000beef";
    let (server, fixture) = mock(
        "200 OK",
        r#"{"PlaySessionId":"p","MediaSources":[{"Id":"m","TranscodingUrl":"videos/00000000-0000-0000-0000-00000000beef/master.m3u8"}]}"#,
    );
    let plan = call(&json!({
        "operation": "playback", "server": server, "allowLocalHttp": true,
        "token": "fixture", "userId": "u", "itemId": item, "mediaType": "Video",
    }))
    .unwrap();
    assert_eq!(plan["playMethod"], "Transcode");
    assert!(plan["url"]
        .as_str()
        .unwrap()
        .starts_with("http://127.0.0.1:"));
    call(&json!({"operation":"stopPlaybackProxy","proxyId":plan["proxyId"]})).unwrap();
    assert!(fixture
        .join()
        .unwrap()
        .starts_with(&format!("POST /jellyfin/Items/{item}/PlaybackInfo")));
}

#[test]
fn limits_and_ffi() {
    let _ffi = FFI_TEST_LOCK.lock().unwrap();
    assert!(count(&json!({"limit":201}), "limit", 50, 200).is_err());
    assert!(index(&json!({"audioStreamIndex":-2}), "audioStreamIndex").is_err());
    let s = CString::new("{bad").unwrap();
    unsafe {
        let p = bluefin_call(s.as_ptr());
        let v: Value = serde_json::from_slice(std::ffi::CStr::from_ptr(p).to_bytes()).unwrap();
        assert_eq!(v["ok"], false);
        bluefin_free(p);
        let p = bluefin_call(std::ptr::null());
        bluefin_free(p);
        bluefin_free(std::ptr::null_mut());
    }
}

#[test]
fn auth_injection_and_oversized_input_rejected() {
    let _ffi = FFI_TEST_LOCK.lock().unwrap();
    for extra in [
        json!({"token":"secret\"Injected"}),
        json!({"deviceId":"device\"Injected","token":"valid"}),
    ] {
        let mut v = json!({"server":"https://example.test","token":"valid"});
        for (k, x) in extra.as_object().unwrap() {
            v[k] = x.clone();
        }
        assert!(Api::new(&v).unwrap().auth(true).is_err());
    }
    let input = CString::new(vec![b' '; INPUT_MAX + 1]).unwrap();
    unsafe {
        let p = bluefin_call(input.as_ptr());
        let s = std::ffi::CStr::from_ptr(p).to_str().unwrap();
        assert!(s.contains("Input too large"));
        bluefin_free(p);
    }
}
#[test]
fn oversized_response_is_rejected_before_reading() {
    use std::io::Write;
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = l.local_addr().unwrap();
    let h = thread::spawn(move || {
        let (mut s, _) = l.accept().unwrap();
        let mut b = [0; 8192];
        assert!(s.read(&mut b).unwrap() > 0);
        s.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 999999999\r\n\r\n")
            .unwrap();
    });
    assert_eq!(
        call(&json!({"operation":"info","server":format!("http://{addr}"),"allowLocalHttp":true}))
            .unwrap_err(),
        "Server response too large"
    );
    h.join().unwrap();
}
#[test]
fn home_fails_if_any_component_fails() {
    let (server, h) = mock("503 Service Unavailable", "private server detail");
    assert_eq!(call(&json!({"operation":"home","server":server,"allowLocalHttp":true,"token":"valid","userId":"u"})).unwrap_err(),"Server returned HTTP 503");
    h.join().unwrap();
}
#[test]
fn unsupported_source_fails_closed() {
    let (server, h) = mock(
        "200 OK",
        r#"{"PlaySessionId":"p","MediaSources":[{"Id":"m","SupportsDirectPlay":true,"Container":"mkv","MediaStreams":[{"Type":"Video","Codec":"hevc"}]}]}"#,
    );
    assert_eq!(call(&json!({"operation":"playback","server":server,"allowLocalHttp":true,"token":"valid","userId":"u","itemId":"i"})).unwrap_err(),"No supported native playback source");
    h.join().unwrap();
}

#[test]
fn standalone_audio_plan() {
    let _guard = stream::tests::SERIAL.lock().unwrap();
    let (server, h) = mock(
        "200 OK",
        r#"{"PlaySessionId":"p","MediaSources":[{"Id":"m","TranscodingUrl":"Audio/song/master.m3u8?AudioCodec=aac","MediaStreams":[{"Type":"Audio","Codec":"flac"}]}]}"#,
    );
    let r=call(&json!({"operation":"playback","server":server,"allowLocalHttp":true,"token":"secret","userId":"u","itemId":"song","mediaType":"Audio","startTicks":987})).unwrap();
    assert!(r["remoteUrl"]
        .as_str()
        .unwrap()
        .contains("/Audio/song/master.m3u8?"));
    assert!(r["remoteUrl"].as_str().unwrap().contains("AudioCodec=aac"));
    assert_eq!(r["startOffsetTicks"], 0);
    assert_eq!(r["startTicks"], 987);
    call(&json!({"operation":"stopPlaybackProxy","proxyId":r["proxyId"]})).unwrap();
    let request = h.join().unwrap();
    assert!(request.contains("PlaybackInfo"));
}
#[test]
fn premium_music_relationships_and_projection() {
    let (server, h) = mock(
        "200 OK",
        r#"{"Items":[{"Id":"song","AlbumId":"album","ArtistItems":[{"Id":"artist","Name":"Artist"}],"Path":"/private","Chapters":[{"Name":"Part","StartPositionTicks":20,"ImageTag":"tag"}],"MediaStreams":[{"Type":"Audio","Codec":"flac","Path":"secret"}]}],"TotalRecordCount":12}"#,
    );
    let r=call(&json!({"operation":"musicItems","server":server,"allowLocalHttp":true,"token":"secret","userId":"u","kind":"songs","artistId":"artist","albumId":"album","sortBy":"IndexNumber","isFavorite":true,"startIndex":4,"limit":2})).unwrap();
    let request = h.join().unwrap();
    let u = Url::parse(&format!(
        "http://localhost{}",
        request
            .lines()
            .next()
            .unwrap()
            .split_whitespace()
            .nth(1)
            .unwrap()
    ))
    .unwrap();
    let q = u.query_pairs().collect::<std::collections::HashMap<_, _>>();
    assert_eq!(q["artistIds"], "artist");
    assert_eq!(q["parentId"], "album");
    assert_eq!(q["isFavorite"], "true");
    assert_eq!(r["TotalRecordCount"], 12);
    assert_eq!(r["Items"][0]["AlbumId"], "album");
    assert!(r["Items"][0].get("Path").is_none());
    assert!(r["Items"][0]["MediaStreams"][0].get("Path").is_none());
}
#[test]
fn premium_music_retries_only_missing_viewer_route_with_original_authority() {
    use std::io::Write;

    let viewer = "synthetic-viewer";
    let token = "synthetic-token";
    for (status, expects_retry) in [("404 Not Found", true), ("403 Forbidden", false)] {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let server = format!("http://{}", listener.local_addr().unwrap());
        let worker = thread::spawn(move || {
            let mut observed = Vec::new();
            for (response_status, body) in
                std::iter::once((status, "{}")).chain(expects_retry.then_some((
                    "200 OK",
                    r#"{"Items":[{"Id":"album"}],"TotalRecordCount":1}"#,
                )))
            {
                let (mut stream, _) = listener.accept().unwrap();
                stream
                    .set_read_timeout(Some(Duration::from_secs(4)))
                    .unwrap();
                let mut request = Vec::new();
                while !request.ends_with(b"\r\n\r\n") {
                    let mut byte = [0];
                    stream.read_exact(&mut byte).unwrap();
                    request.push(byte[0]);
                    assert!(request.len() < 16_384);
                }
                observed.push(String::from_utf8(request).unwrap());
                write!(stream, "HTTP/1.1 {response_status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).unwrap();
            }
            observed
        });
        let result = call(&json!({
            "operation":"musicItems", "server":server, "allowLocalHttp":true,
            "userId":viewer, "token":token, "kind":"albums", "sortBy":"DateCreated", "limit":12
        }));
        if expects_retry {
            assert_eq!(result.unwrap()["Items"][0]["Id"], "album");
        } else {
            assert_eq!(result.unwrap_err(), "Server returned HTTP 403");
        }
        let requests = worker.join().unwrap();
        let first = requests[0].lines().next().unwrap();
        assert!(first.starts_with("GET /Users/synthetic-viewer/Items?"));
        assert!(requests[0].contains(token));
        if expects_retry {
            assert!(requests[1].contains(token));
            let second = requests[1].lines().next().unwrap();
            assert_eq!(
                second,
                first.replace("/Users/synthetic-viewer/Items?", "/Items?")
            );
            assert!(second.contains("includeItemTypes=MusicAlbum"));
        }
    }
}

#[test]
fn premium_playlist_checked_semantics() {
    for (op, key, path, method) in [
        (
            "addPlaylistItems",
            "itemIds",
            "/jellyfin/Playlists/p/Items",
            "POST",
        ),
        (
            "removePlaylistItems",
            "entryIds",
            "/jellyfin/Playlists/p/Items",
            "DELETE",
        ),
        ("renamePlaylist", "name", "/jellyfin/Playlists/p", "POST"),
    ] {
        let (server, h) = mock("204 No Content", "");
        let mut v = json!({"operation":op,"server":server,"allowLocalHttp":true,"token":"secret","userId":"u","playlistId":"p"});
        v[key] = if key == "name" {
            json!("New name")
        } else {
            json!(["entry"])
        };
        assert_eq!(call(&v).unwrap()["updated"], true);
        let req = h.join().unwrap();
        assert!(req.starts_with(&format!("{method} {path}")));
        if key == "entryIds" {
            assert!(req.contains("entryIds=entry"));
            assert!(!req.contains("?ids="));
        }
    }
    let (server, h) = mock("403 Forbidden", "");
    assert_eq!(call(&json!({"operation":"renamePlaylist","server":server,"allowLocalHttp":true,"token":"secret","userId":"u","playlistId":"p","name":"N"})).unwrap_err(),"Server returned HTTP 403");
    h.join().unwrap();
    let (server, h) = mock("200 OK", r#"{"Type":"Audio"}"#);
    assert!(call(&json!({"operation":"deletePlaylist","server":server,"allowLocalHttp":true,"token":"secret","userId":"u","playlistId":"song"})).unwrap_err().contains("non-playlist"));
    h.join().unwrap();
}
#[test]
fn premium_lyrics_and_live_contract() {
    let (server, h) = mock(
        "200 OK",
        r#"{"Metadata":{"IsSynced":true,"Offset":50},"Lyrics":[{"Text":"line","Start":100}]}"#,
    );
    let r=call(&json!({"operation":"lyrics","server":server,"allowLocalHttp":true,"token":"secret","userId":"u","itemId":"song"})).unwrap();
    assert_eq!(r["Lyrics"][0]["Start"], 100);
    assert!(h
        .join()
        .unwrap()
        .starts_with("GET /jellyfin/Audio/song/Lyrics "));
    let (server, h) = mock(
        "200 OK",
        r#"{"Items":[{"Id":"p","StartDate":"2026-11-08T12:00:00Z","ChannelId":"c"}],"TotalRecordCount":1}"#,
    );
    let r=call(&json!({"operation":"livePrograms","server":server,"allowLocalHttp":true,"token":"secret","userId":"u","channelIds":["c"],"minEndDate":"2026-11-08T12:00:00Z"})).unwrap();
    assert_eq!(r["Items"][0]["ChannelId"], "c");
    let req = h.join().unwrap();
    assert!(req.contains("channelIds=c"));
    assert!(!req.contains("isSports"));
}

#[test]
fn individual_home_shelves_reuse_connection_with_current_request_auth() {
    use std::io::{BufRead, BufReader, Write};
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let serve = thread::spawn(move || {
        let (mut socket, _) = listener.accept().unwrap();
        socket
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        let mut reader = BufReader::new(socket.try_clone().unwrap());
        for (endpoint, token) in [("Resume", "first-viewer"), ("Latest", "second-viewer")] {
            let mut request = String::new();
            loop {
                let mut line = String::new();
                assert_ne!(
                    reader.read_line(&mut line).unwrap(),
                    0,
                    "client closed pooled connection"
                );
                if line == "\r\n" {
                    break;
                }
                request.push_str(&line);
            }
            assert!(request.starts_with(&format!("GET /Users/viewer/Items/{endpoint}?")));
            assert!(request.contains(&format!("Token=\"{token}\"")));
            let body = format!("{{\"Items\":[{{\"Id\":\"{endpoint}\"}}]}}");
            write!(socket, "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}", body.len()).unwrap();
        }
    });
    let server = format!("http://{address}");
    for (operation, token, expected) in [
        ("homeResume", "first-viewer", "Resume"),
        ("homeLatest", "second-viewer", "Latest"),
    ] {
        let response = call(
            &json!({"operation":operation, "server":server, "userId":"viewer",
            "token":token, "allowLocalHttp":true}),
        )
        .unwrap();
        assert_eq!(response["Items"][0]["Id"], expected);
    }
    serve.join().unwrap();
}

#[test]
fn full_video_timeline_keeps_native_resume_position() {
    let (server, request) = mock(
        "200 OK",
        r#"{"PlaySessionId":"session","MediaSources":[{"Id":"source","TranscodingUrl":"/jellyfin/Videos/video/master.m3u8"}]}"#,
    );
    let planned = call(
        &json!({"operation":"playback", "server":server, "token":"viewer", "userId":"u",
        "itemId":"video", "mediaType":"Video", "startTicks":123_000_000, "fullVideoTimeline":true,
        "allowLocalHttp":true}),
    )
    .unwrap();
    let request = request.join().unwrap();
    let posted: Value = serde_json::from_str(request.split("\r\n\r\n").nth(1).unwrap()).unwrap();
    assert_eq!(posted["StartTimeTicks"], 0);
    assert_eq!(posted["DeviceProfile"]["TranscodingProfiles"][0]["Container"], "mp4");
    assert_eq!(posted["DeviceProfile"]["TranscodingProfiles"][1]["Container"], "ts");
    assert_eq!(planned["startOffsetTicks"], 0);
    assert_eq!(planned["startTicks"], 123_000_000);
    stream::stop(planned["proxyId"].as_str().unwrap()).unwrap();
}

#[test]
fn catalog_library_lookup_uses_authenticated_provider_filter_before_paging() {
    for (identity, item_type, expected) in [
        (
            json!({"kind":"movie","ids":[{"source":"tmdb","id":"movie/603"},{"source":"imdb","id":"tt0133093"}]}),
            "Movie",
            "Tmdb.603,Imdb.tt0133093",
        ),
        (
            json!({"kind":"series","ids":[{"source":"tmdb","id":"tv/1396"}]}),
            "Series",
            "Tmdb.1396",
        ),
        (
            json!({"kind":"recording","ids":[{"source":"musicbrainz","id":"9235e22e-afbd-48f7-b329-21dae6da2810"}]}),
            "Audio",
            "MusicBrainzRecording.9235e22e-afbd-48f7-b329-21dae6da2810",
        ),
        (
            json!({"kind":"release","ids":[{"source":"musicbrainz","id":"9235e22e-afbd-48f7-b329-21dae6da2810"}]}),
            "MusicAlbum",
            "MusicBrainzAlbum.9235e22e-afbd-48f7-b329-21dae6da2810",
        ),
        (
            json!({"kind":"releaseGroup","ids":[{"source":"musicbrainz","id":"9235e22e-afbd-48f7-b329-21dae6da2810"}]}),
            "MusicAlbum",
            "MusicBrainzReleaseGroup.9235e22e-afbd-48f7-b329-21dae6da2810",
        ),
        (
            json!({"kind":"artist","ids":[{"source":"musicbrainz","id":"9235e22e-afbd-48f7-b329-21dae6da2810"}]}),
            "MusicArtist",
            "MusicBrainzArtist.9235e22e-afbd-48f7-b329-21dae6da2810",
        ),
    ] {
        let (server, worker) = mock("200 OK", r#"{"Items":[],"TotalRecordCount":0}"#);
        call(
            &json!({"operation":"items","server":server,"allowLocalHttp":true,
            "token":"viewer-token","userId":"viewer","startIndex":60,"limit":60,
            "catalogIdentity":identity}),
        )
        .unwrap();
        let request = worker.join().unwrap();
        let target = request
            .lines()
            .next()
            .unwrap()
            .split_whitespace()
            .nth(1)
            .unwrap();
        let url = Url::parse(&format!("http://fixture{target}")).unwrap();
        let query: std::collections::HashMap<_, _> = url.query_pairs().into_owned().collect();
        assert_eq!(url.path(), "/jellyfin/Users/viewer/Items");
        assert_eq!(
            query.get("AnyProviderIdEquals").map(String::as_str),
            Some(expected)
        );
        assert_eq!(
            query.get("IncludeItemTypes").map(String::as_str),
            Some(item_type)
        );
        assert_eq!(
            query.get("CollapseBoxSetItems").map(String::as_str),
            Some("false")
        );
        assert_eq!(query.get("StartIndex").map(String::as_str), Some("60"));
        assert_eq!(query.get("Limit").map(String::as_str), Some("60"));
        assert!(query
            .get("Fields")
            .unwrap()
            .split(',')
            .any(|field| field == "ProviderIds"));
        assert!(
            !query.contains_key("SearchTerm"),
            "catalog joins never fall back to title search"
        );
        assert!(request.contains("Token=\"viewer-token\""));
        assert!(!target.contains("viewer-token"));
    }
}

#[test]
fn catalog_library_item_detail_keeps_valid_provider_identity() {
    let (server, worker) = mock("200 OK", &json!({
        "Id":"movie", "Name":"The Matrix", "Type":"Movie",
        "ProviderIds":{
            "Tmdb":"603", "Imdb":"tt0133093",
            "MusicBrainzRecording":"9235e22e-afbd-48f7-b329-21dae6da2810",
            "PrivateSource":"https://private.invalid/path?token=secret",
            "Tvdb":"https://private.invalid/path?token=secret"
        },
        "Path":"/private/media", "MediaSources":[{"Path":"https://private.invalid/path?token=secret"}]
    }).to_string());
    let result = call(
        &json!({"operation":"item","server":server,"allowLocalHttp":true,
        "token":"viewer-token","userId":"viewer","itemId":"movie"}),
    )
    .unwrap();
    let request = worker.join().unwrap();
    let target = request
        .lines()
        .next()
        .unwrap()
        .split_whitespace()
        .nth(1)
        .unwrap();
    let url = Url::parse(&format!("http://fixture{target}")).unwrap();
    let fields = url
        .query_pairs()
        .find(|(key, _)| key.eq_ignore_ascii_case("fields"))
        .unwrap()
        .1;
    assert!(fields.split(',').any(|field| field == "ProviderIds"));
    assert_eq!(
        result["ProviderIds"],
        json!({
            "Tmdb":"603","Imdb":"tt0133093",
            "MusicBrainzRecording":"9235e22e-afbd-48f7-b329-21dae6da2810"
        })
    );
    assert!(!result.to_string().contains("secret"));
    assert!(!result.to_string().contains("/private/media"));
}

#[test]
fn music_projection_requests_typed_ids_without_broadening_music_kinds() {
    for operation in ["items", "musicItems"] {
        let (server, worker) = mock(
            "200 OK",
            r#"{"Items":[{"Id":"track","Type":"Audio","ProviderIds":{"MusicBrainzRecording":"9235e22e-afbd-48f7-b329-21dae6da2810"}}],"TotalRecordCount":1}"#,
        );
        let result = call(
            &json!({"operation":operation,"server":server,"allowLocalHttp":true,
            "token":"viewer-token","userId":"viewer","kind":"songs","includeItemTypes":"Audio",
            "musicLibraryFields":true}),
        )
        .unwrap();
        let request = worker.join().unwrap();
        let target = request
            .lines()
            .next()
            .unwrap()
            .split_whitespace()
            .nth(1)
            .unwrap();
        let url = Url::parse(&format!("http://fixture{target}")).unwrap();
        let query: std::collections::HashMap<_, _> = url
            .query_pairs()
            .map(|(k, v)| (k.to_ascii_lowercase(), v.into_owned()))
            .collect();
        assert_eq!(query["includeitemtypes"], "Audio");
        assert!(query["fields"]
            .split(',')
            .any(|field| field == "ProviderIds"));
        assert_eq!(
            result["Items"][0]["ProviderIds"]["MusicBrainzRecording"],
            "9235e22e-afbd-48f7-b329-21dae6da2810"
        );
    }
}

#[test]
fn device_approval_invite_uses_one_canonical_bounded_request() {
    use bluefin_mesh_connect::DeviceApprovalRequest;
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis() as u64;
    let request = DeviceApprovalRequest::new([17; 32], "Living room TV".into(), now).unwrap();
    let code = request.to_code().unwrap();
    let body =
        mesh_account_invite_body(&json!({"deviceRequest":format!("bluefin://connect/{code}")}))
            .unwrap();
    let lifetime = body["lifetimeSeconds"].as_u64().unwrap();
    assert!((1_790..=1_800).contains(&lifetime));
    assert_eq!(
        body,
        json!({"intent":"device_approval","deviceRequest":code,
        "lifetimeSeconds":lifetime,"includeImages":false})
    );
    assert!(body.get("deviceFingerprint").is_none());
    assert!(mesh_account_invite_body(
        &json!({"deviceRequest":code,"deviceFingerprint":"a".repeat(64)})
    )
    .is_err());
    let expired = DeviceApprovalRequest::new_with_lifetime(
        [17; 32],
        "Expired device".into(),
        now - 300_001,
        300,
    )
    .unwrap();
    assert!(
        mesh_account_invite_body(&json!({"deviceRequest":expired.to_code().unwrap()})).is_err()
    );
    for invalid in [
        json!(null),
        json!("https://untrusted.invalid"),
        json!("BR1-invalid"),
    ] {
        assert!(mesh_account_invite_body(&json!({"deviceRequest":invalid})).is_err());
    }
}

#[test]
fn approved_device_self_upgrade_keeps_internal_binding_and_primary_key_intent() {
    assert_eq!(
        mesh_account_invite_body(&json!({"deviceFingerprint":"a".repeat(64)})).unwrap(),
        json!({"intent":"device_approval","deviceFingerprint":"a".repeat(64),"lifetimeSeconds":1800,"includeImages":false})
    );
    for invalid in [
        json!(null),
        json!("0".repeat(64)),
        json!("A".repeat(64)),
        json!("a".repeat(63)),
    ] {
        assert!(mesh_account_invite_body(&json!({"deviceFingerprint":invalid})).is_err());
    }
    assert_eq!(
        mesh_account_invite_body(&json!({})).unwrap(),
        json!({"intent":"device_connect","lifetimeSeconds":1800,"includeImages":false})
    );
}


#[test]
fn recording_checks_the_program_and_posts_only_its_timer() {
    use std::io::Write;
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let server = format!("http://{}/", listener.local_addr().unwrap());
    let worker = thread::spawn(move || {
        let defaults = r#"{"Id":"template","ProgramId":"p","ChannelId":"c","StartDate":"2026-12-18T17:00:00Z","EndDate":"2026-12-18T18:00:00Z","PrePaddingSeconds":60}"#;
        for (route, body) in [("GET /LiveTv/Timers/Defaults?programId=p", defaults), ("POST /LiveTv/Timers ", "")] {
            let (mut socket, _) = listener.accept().unwrap();
            socket.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
            let mut request = String::new();
            loop {
                let mut bytes = [0; 4096];
                let n = socket.read(&mut bytes).unwrap();
                assert!(n > 0);
                request.push_str(std::str::from_utf8(&bytes[..n]).unwrap());
                if request.contains("\r\n\r\n") && (!body.is_empty() || request.ends_with('}')) {
                    break;
                }
            }
            assert!(request.starts_with(route));
            if body.is_empty() {
                let timer: Value = serde_json::from_str(request.split_once("\r\n\r\n").unwrap().1).unwrap();
                assert_eq!(timer["ProgramId"], "p");
                assert_eq!(timer["Type"], "Timer");
                assert_eq!(timer["PrePaddingSeconds"], 60);
                assert!(timer.get("Id").is_none());
            }
            let status = if body.is_empty() { "204 No Content" } else { "200 OK" };
            write!(socket, "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).unwrap();
        }
    });
    let mut request = json!({"operation":"recordProgram","server":server,"allowLocalHttp":true,"token":"secret","userId":"u","channelId":"c","programId":"p"});
    assert_eq!(call(&request).unwrap()["scheduled"], true);
    worker.join().unwrap();
    let (server, worker) = mock("200 OK", r#"{"ProgramId":"p","ChannelId":"other"}"#);
    request["server"] = json!(server);
    assert!(call(&request).unwrap_err().contains("schedule changed"));
    worker.join().unwrap();
}

#[test]
fn video_prioritizes_playable_versions_but_respects_track_and_source_choices() {
    let _guard = stream::tests::SERIAL.lock().unwrap();
    let mut request = json!({"operation":"playback","server":"https://example.com","token":"token","deviceId":"fixture",
        "userId":"u","itemId":"i","mediaType":"Video","startTicks":123});
    let mut info = json!({"PlaySessionId":"p","MediaSources":[
        {"Id":"converted","TranscodingUrl":"Videos/i/master.m3u8?TranscodeReasons=AudioCodecNotSupported"},
        {"Id":"native","Path":"/fixture/library/movie.mp4","Container":"mp4","SupportsDirectPlay":true,
         "MediaStreams":[{"Type":"Video","Codec":"h264","Level":41,"BitDepth":8,"Width":1920,"Height":1080,
            "VideoRangeType":"SDR","Profile":"High"},{"Type":"Audio","Channels":2,"Codec":"aac"}]}
    ]});
    let check = |request:&Value,info:&Value, expected:&str| {
        let plan = plan_playback(&Api::new(request).unwrap(), info).unwrap();
        stream::stop(plan["proxyId"].as_str().unwrap()).unwrap();
        assert_eq!(plan["mediaSourceId"],expected);
        if expected == "converted" { assert_eq!(plan["conversionReasons"],"AudioCodecNotSupported"); }
        plan
    };
    assert_eq!(check(&request,&info,"native")["fileName"],"movie.mp4");
    request["mediaSourceId"]=json!("converted");
    check(&request,&info,"converted");
    request["mediaSourceId"]=Value::Null;
    request["compatibilityPlayback"]=json!(true);
    check(&request,&info,"converted");
    request["compatibilityPlayback"]=json!(false);
    request["subtitleStreamIndex"]=json!(1);
    check(&request,&info,"converted");
    request["subtitleStreamIndex"]=json!(-1);
    info["MediaSources"][1]["Container"]=json!("mkv");
    check(&request,&info,"converted");
    request["videoCapabilities"]=json!({"schemaVersion":1,"nativeProbeSupported":true,"localMatroska":true});
    let remux = check(&request,&info,"native");
    assert_eq!(remux["localRemux"],true);
    assert_eq!(remux["nativeProbeRequired"],true);
    request["clientPlatform"]=json!("android");
    request["androidCapabilities"]=json!({"schemaVersion":1,"decoderMimeTypes":["video/avc","audio/mp4a-latm"],"nativeProbeSupported":false,"hdrQualified":false,"passthroughQualified":false});
    assert!(check(&request,&info,"native")["remoteUrl"].as_str().unwrap().contains("stream.mkv"));
    info["MediaSources"][1]["MediaStreams"][1]["IsExternal"]=json!(true);
    check(&request,&info,"converted");
}

#[test]
fn adaptive_quality_keeps_explicit_limits_and_low_data_mode() {
    let mut request = json!({"quality":"automatic","networkClass":"cellular","adaptivePlayback":true});
    assert_eq!(playback_bitrate(&request).unwrap(), 200_000_000);
    request["compatibilityPlayback"] = json!(true);
    request["recoveryBitrate"] = json!(4_500_000);
    assert_eq!(playback_bitrate(&request).unwrap(), 4_500_000);
    request["networkClass"] = json!("constrained");
    assert_eq!(playback_bitrate(&request).unwrap(), 640_000);
    request["quality"] = json!("original");
    assert_eq!(playback_bitrate(&request).unwrap(), 200_000_000);
}

#[test]
fn local_surround_and_profile7_are_scoped_to_matroska() {
    let request = json!({"videoCapabilities":{"schemaVersion":1,"nativeProbeSupported":true,"localMatroska":true,
        "hevcHardwareDecode":true,"maximumWidth":3840,"maximumHeight":2160,"outputChannels":8,
        "hdrPlaybackEligible":true,"hdrModes":["dolby_vision","hdr10"]}});
    let caps = client_platform::VideoCapabilities::read(&request).unwrap();
    let profile = caps.profile();
    assert_eq!(profile["TranscodingProfiles"][0]["MaxAudioChannels"], "8");
    for entry in profile["DirectPlayProfiles"].as_array().unwrap() {
        assert_eq!(entry["AudioCodec"].as_str().unwrap().contains("truehd"),entry["Container"] == "mkv");
    }
    let mut source = json!({"SupportsDirectPlay":true,"Container":"mkv","Bitrate":56_000_000,
        "MediaStreams":[{"Type":"Video","Codec":"hevc","Width":3840,"Height":2160,"Profile":"Main 10","BitDepth":10,
        "VideoRangeType":"DOVIWithEL","DvProfile":7,"ElPresentFlag":1,"DvBlSignalCompatibilityId":6},
        {"Type":"Audio","Channels":8,"Codec":"truehd"}]});
    for codec in ["truehd","dts","eac3","ac3","flac","opus"] {
        source["MediaStreams"][1]["Codec"] = json!(codec);
        assert!(native_video_source(&source,&caps,200_000_000),"{codec}");
    }
    assert!(!native_video_source(&source,&caps,12_000_000));
    source["Container"]=json!("mp4");
    assert!(!native_video_source(&source,&caps,200_000_000));
    source["Container"]=json!("mkv");
    source["MediaStreams"][0]["BlPresentFlag"]=json!(0);
    assert!(!native_video_source(&source,&caps,200_000_000));
    source["MediaStreams"][0]["VideoRangeType"]=json!("HDR10");
    source["MediaStreams"][1]["IsExternal"]=json!(true);
    assert!(!native_video_source(&source,&caps,200_000_000));
}

#[test]
fn movie_version_selection_respects_display_and_bandwidth() {
    let mut request=json!({"videoCapabilities":{"schemaVersion":1,"nativeProbeSupported":true,"hevcHardwareDecode":true,
        "hdrPlaybackEligible":true,"hdrModes":["hdr10"],"maximumWidth":3840,"maximumHeight":2160}});
    let mut sdr=json!({"SupportsDirectPlay":true,"Container":"mp4","Bitrate":16_000_000,
        "MediaStreams":[{"Type":"Video","Codec":"hevc","Width":3840,"Height":2160,"Profile":"main 10","BitDepth":10,
        "VideoRangeType":"SDR"},{"Type":"Audio","Codec":"eac3"}]});
    let mut hdr=sdr.clone();
    hdr["MediaStreams"][0]["VideoRangeType"]=json!("HDR10Plus");
    hdr["Bitrate"]=json!(15_000_000);
    let caps=client_platform::VideoCapabilities::read(&request).unwrap();
    assert!(source_quality(&hdr,&caps,200_000_000) > source_quality(&sdr,&caps,200_000_000));
    request["videoCapabilities"]["hdrPlaybackEligible"]=json!(false);
    let caps=client_platform::VideoCapabilities::read(&request).unwrap();
    assert!(source_quality(&hdr,&caps,200_000_000) < source_quality(&sdr,&caps,200_000_000));
    sdr["Bitrate"]=json!(10_000_000);
    sdr["MediaStreams"][0]["Width"]=json!(1920);
    assert!(source_quality(&hdr,&caps,12_000_000) < source_quality(&sdr,&caps,12_000_000));
}

#[test]
fn browse_music_requests_exclude_player_payloads_and_preserve_selection_metadata() {
    let row = json!({
        "Id":"song", "Name":"Fixture song", "Type":"Audio", "AlbumId":"album", "Album":"Fixture album",
        "Artists":["Fixture artist"], "RunTimeTicks":1230000000_i64,
        "NormalizationGain":-4.0, "AlbumNormalizationGain":-2.0, "PlaylistItemId":"entry-7", "HasLyrics":true,
        "ImageTags":{"Primary":"cover-v1"}, "AlbumPrimaryImageTag":"album-v2",
        "ParentPrimaryImageItemId":"album", "ParentPrimaryImageTag":"album-v2",
        "UserData":{"IsFavorite":true,"PlaybackPositionTicks":1234},
        "ProviderIds":{"MusicBrainzRecording":"9235e22e-afbd-48f7-b329-21dae6da2810"},
        "MediaStreams":[{"Type":"Audio","Codec":"flac","SampleRate":96000}],
        "Chapters":[{"Name":"First","StartPositionTicks":0}],
        "MediaSources":[{"Path":"/private/fixture.flac"}], "Path":"/private/fixture.flac"
    });
    for (operation, kind) in [
        ("musicItems", "songs"),
        ("musicItems", "playlistItems"),
        ("items", "songs"),
    ] {
        let (server, worker) = mock(
            "200 OK",
            &json!({"Items":[row],"TotalRecordCount":121}).to_string(),
        );
        let result = call(
            &json!({"operation":operation,"kind":kind,"playlistId":"playlist",
            "server":server,"allowLocalHttp":true,"token":"fixture-token","userId":"viewer",
            "startIndex":60,"limit":60,"musicLibraryFields":true,"includeItemTypes":"Audio"}),
        )
        .unwrap();
        let request = worker.join().unwrap();
        let target = request
            .lines()
            .next()
            .unwrap()
            .split_whitespace()
            .nth(1)
            .unwrap();
        let url = Url::parse(&format!("http://fixture{target}")).unwrap();
        let query: std::collections::HashMap<_, _> = url
            .query_pairs()
            .map(|(k, v)| (k.to_ascii_lowercase(), v.into_owned()))
            .collect();
        let fields: std::collections::HashSet<_> = query["fields"].split(',').collect();
        for field in ["MediaStreams", "MediaSources", "Chapters"] {
            assert!(!fields.contains(field), "{operation} requested {field}");
        }
        for field in [
            "ProviderIds",
            "AlbumNormalizationGain",
            "Genres",
            "PrimaryImageAspectRatio",
        ] {
            assert!(fields.contains(field));
        }
        assert_eq!(query["startindex"], "60");
        assert_eq!(query["limit"], "60");
        assert_eq!(result["TotalRecordCount"], 121);
        let selected = &result["Items"][0];
        for field in [
            "Id",
            "Name",
            "Type",
            "AlbumId",
            "Artists",
            "RunTimeTicks",
            "NormalizationGain",
            "AlbumNormalizationGain",
            "PlaylistItemId",
            "HasLyrics",
            "ImageTags",
            "AlbumPrimaryImageTag",
            "ParentPrimaryImageItemId",
            "ParentPrimaryImageTag",
            "UserData",
            "ProviderIds",
        ] {
            assert_eq!(selected[field], row[field], "{operation} lost {field}");
        }
        for field in ["MediaStreams", "MediaSources", "Chapters", "Path"] {
            assert!(selected.get(field).is_none());
        }
    }
    // The exact selected item's player-details request still returns decoder and chapter metadata.
    let (server, worker) = mock("200 OK", &row.to_string());
    let detailed = call(
        &json!({"operation":"item","itemId":"song","playerDetails":true,
        "server":server,"allowLocalHttp":true,"token":"fixture-token","userId":"viewer"}),
    )
    .unwrap();
    let request = worker.join().unwrap();
    assert!(request.contains("MediaStreams"));
    assert!(request.contains("Chapters"));
    assert_eq!(detailed["MediaStreams"][0]["Codec"], "flac");
    assert_eq!(detailed["Chapters"][0]["Name"], "First");
}

#[test]
fn browse_projection_avoids_serializing_unsolicited_player_arrays() {
    let row = json!({"Id":"song","Type":"Audio","Name":"Fixture", "AlbumId":"album",
        "AlbumPrimaryImageTag":"cover", "NormalizationGain":-4.0, "AlbumNormalizationGain":-2.0,
        "MediaStreams":(0..64).map(|n|json!({"Index":n,"Type":"Audio","Codec":"flac","Language":"und","DisplayTitle":"Stereo lossless fixture"})).collect::<Vec<_>>(),
        "Chapters":(0..128).map(|n|json!({"Name":format!("Chapter {n}"),"StartPositionTicks":n*10000000,"ImageTag":"chapter-art"})).collect::<Vec<_>>()});
    let detailed = premium::project(&row).to_string();
    let browse = premium::browse_project(&row).to_string();
    assert!(browse.len() * 10 < detailed.len());
    for field in [
        "Id",
        "AlbumId",
        "AlbumPrimaryImageTag",
        "NormalizationGain",
        "AlbumNormalizationGain",
    ] {
        assert_eq!(premium::browse_project(&row)[field], row[field]);
    }
    eprintln!(
        "Synthetic metadata projection bytes: detail={}, browse={}",
        detailed.len(),
        browse.len()
    );
}
