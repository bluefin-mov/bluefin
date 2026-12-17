//! Local transport test for the Apple adapter. The fixture NAS recognizes one
//! issuer and one independent recipient. No external relay, account or files.
use super::{hex, runtime};
use base64::{engine::general_purpose::STANDARD, Engine};
use bluefin_mesh_connect::native::{DeviceIdentity, PqcEndpoint};
use bluefin_mesh_connect::{
    launch::WebLaunchBase, ConnectInvite, QrAppearance, QrRenderer, QrTheme,
};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    thread,
    time::{Duration, Instant},
};

fn invoke(op: &str, fields: &Value) -> Value {
    let mut request = fields.clone();
    request["operation"] = json!(op);
    crate::call(&request).unwrap_or_else(|e| panic!("{op}: {e}"))
}

fn claim(op: &'static str, claimant: &Value, display: &Value) -> Value {
    // The durable device-link host doesn't answer until the app commits the
    // changed snapshot. Drive the same persisted callbacks as BluefinDeviceLinks.
    thread::scope(|s| {
        let work = s.spawn(|| invoke(op, claimant));
        let start = Instant::now();
        while !work.is_finished() {
            assert!(start.elapsed() < Duration::from_secs(12));
            let mut ack = display.clone();
            ack["issuerState"] = invoke("meshDeviceLinkStatus", display)["issuerState"].clone();
            invoke("meshDeviceLinkPersisted", &ack);
            thread::sleep(Duration::from_millis(15));
        }
        work.join().unwrap()
    })
}

async fn serve_nas(nas: PqcEndpoint) {
    let recipient = DeviceIdentity::from_seed([43; 32]).unwrap().public_key();
    let issuer = DeviceIdentity::from_seed([44; 32]).unwrap().public_key();
    let mut channels = Vec::new();
    for step in 0..4 {
        let mut channel = nas.accept().await.unwrap();
        let envelope: Value = channel.receive().await.unwrap();
        let body = &envelope["body"];
        let expected = if step == 1 { &issuer } else { &recipient };
        assert_eq!(channel.peer_device().unwrap().public_key(), expected);
        match step {
            0 => {
                assert_eq!(body["type"], "device_access_register");
                channel
                    .send(
                        &json!({"version":1,"body":{"type":"device_access_registered",
                    "request_id":body["request_id"],"registration_id":vec![51u8;32],
                    "short_code":"ABCD-EFGH","expires_at_unix_ms":4102444800000u64}}),
                    )
                    .await
                    .unwrap();
            }
            2 => {
                assert_eq!(body["type"], "device_access_resolve");
                assert_eq!(body["registration_id"], json!(vec![51u8; 32]));
                channel
                    .send(&json!({"version":1,"body":{"type":"device_access_state",
                    "request_id":body["request_id"],"state":"approved","session":{
                        "authentication":"mldsa65-device","kind":"session","id":hex(&[52;32]),
                        "userId":"account","server":nas.server_address().unwrap(),
                        "apiOrigin":"https://library.example"}}}))
                    .await
                    .unwrap();
            }
            _ => {
                assert_eq!(body["binding"], json!(channel.binding()));
                let input = &body["request"];
                let output = if step == 1 {
                    assert_eq!(body["session_id"], hex(&[50; 32]));
                    assert_eq!(input["path"], "/Bluefin/Accounts/Mesh/DeviceAccess/Approve");
                    let bytes: Vec<u8> = serde_json::from_value(input["body"].clone()).unwrap();
                    let approval: Value = serde_json::from_slice(&bytes).unwrap();
                    assert_eq!(approval["registrationId"], hex(&[51; 32]));
                    assert_eq!(
                        approval["recipientFingerprint"],
                        hex(&Sha256::digest(&recipient))
                    );
                    json!({"state":"approved","registrationId":approval["registrationId"],
                        "recipientFingerprint":approval["recipientFingerprint"]})
                } else {
                    assert_eq!(body["session_id"], hex(&[52; 32]));
                    assert_eq!(
                        input["path"].as_str().unwrap().trim_end_matches('?'),
                        "/Users/account/Views"
                    );
                    json!({"Items":[{"Name":"Fixture library","Id":"views"}]})
                };
                for body in [
                    json!({"type":"response_head","status":200,"headers":[["content-type","application/json"]]}),
                    json!({"type":"response_chunk","bytes":serde_json::to_vec(&output).unwrap()}),
                    json!({"type":"response_end"}),
                ] {
                    channel
                        .send(&json!({"version":1,"body":body}))
                        .await
                        .unwrap();
                }
            }
        }
        channels.push(channel);
    }
    // Let the recipient consume its last response before closing the listener.
    let _ = channels.last_mut().unwrap().receive::<Value>().await;
    nas.close().await;
}

#[test]
fn qr_recipient_can_list_the_same_library_after_issuer_exit_in_either_direction() {
    let _serial = crate::tests::FFI_TEST_LOCK.lock().unwrap();
    run_handoff(true);
    run_handoff(false);
}

fn run_handoff(tv_shows_code: bool) {
    let runtime = runtime().unwrap();
    let (nas_seed, issue_id) = if tv_shows_code { (40, 61) } else { (45, 63) };
    let nas = runtime
        .block_on(PqcEndpoint::server(
            &DeviceIdentity::from_seed([nas_seed; 32]).unwrap(),
            "127.0.0.1:0".parse().unwrap(),
            vec![],
            "bluefin/connect/1",
        ))
        .unwrap();
    let mut account = json!({"userId":"account","deviceId":"tv","relayAllowlist":[],
        "mesh":{"deviceSeed":hex(&[44;32]),"serverAddress":nas.server_address().unwrap(),
            "sessionId":hex(&[50;32]),"apiOrigin":"https://library.example"}});
    let server = runtime.spawn(serve_nas(nas));
    account["meshOwner"] = invoke("meshSessionAdmit", &account)["owner"].clone();
    let display =
        json!({"deviceSeed":hex(&[41;32]),"requestId":hex(&[issue_id;16]),"relayAllowlist":[]});
    let issued = invoke("meshDeviceLinkIssue", &display);
    let mut durable = display.clone();
    durable["issuerState"] = issued["issuerState"].clone();
    invoke("meshDeviceLinkPersisted", &durable);
    let image = if tv_shows_code {
        let payload = issued["invitation"]["link"]
            .as_str()
            .unwrap()
            .replace('-', "");
        let qr = invoke("bluefinQr", &json!({"text":payload,"appearance":"light"}));
        STANDARD.decode(qr["pngBase64"].as_str().unwrap()).unwrap()
    } else {
        // The web renderer uses the full HTTPS fragment, including grouping.
        let invite = ConnectInvite::parse(issued["invitation"]["code"].as_str().unwrap()).unwrap();
        let link = WebLaunchBase::parse("https://bluefin.mov/")
            .unwrap()
            .invitation_url(&invite)
            .unwrap();
        let mut theme = QrTheme::scan(QrAppearance::Light);
        theme.module_pixels = 4;
        QrRenderer::new(&link).unwrap().png(&theme).unwrap()
    };
    let decoded = crate::mesh_onboarding::image(&image).unwrap();
    assert_eq!(decoded["service"], "bluefin/device-link/2");
    assert_eq!(decoded["code"], issued["invitation"]["code"]);
    let claimant = json!({"deviceSeed":hex(&[42;32]),"requestId":hex(&[62;16]),"code":decoded["code"],"relayAllowlist":[]});
    if !tv_shows_code {
        // The native mesh keeps the claimant's installation socket open.
        // This listener has no authorized peers or routes before confirmation.
        invoke(
            "meshLibraryLinkListen",
            &json!({"pairingSeed":claimant["deviceSeed"],
           "relayAllowlist":[],"peers":[],"offers":[]}),
        );
    }
    assert_eq!(
        claim("meshDeviceLinkClaimPrepare", &claimant, &display)["state"],
        "prepared"
    );
    let pending = claim("meshDeviceLinkClaimConfirm", &claimant, &display);
    assert_eq!(pending["state"], "pending");
    assert!(pending.get("peerAddress").is_none());
    let sealed = invoke("meshDeviceLinkRetire", &display);
    let mut finish = display.clone();
    finish["savedPeer"] = sealed["peer"].clone();
    let (tv, browser, tv_peer, browser_peer, address) = if tv_shows_code {
        // The NAS grant must precede the final device-link receipt.
        (
            &display,
            &claimant,
            &pending["peer"],
            &sealed["peer"],
            &pending["libraryPeerAddress"],
        )
    } else {
        // Here the fresh browser displays the QR. The TV confirms and saves
        // the browser first, then grants access before its final acknowledgement.
        invoke("meshDeviceLinkRetire", &finish);
        assert_eq!(
            claim("meshDeviceLinkClaimConfirm", &claimant, &display)["state"],
            "confirmed"
        );
        (
            &claimant,
            &display,
            &sealed["peer"],
            &pending["peer"],
            &sealed["peerAddress"],
        )
    };
    let route = invoke("meshLibraryLinkRoute", &account);
    let listener = json!({"pairingSeed":tv["deviceSeed"],"relayAllowlist":[],
        "peers":[browser_peer],"offers":[{"peer":browser_peer,"routes":[route]}]});
    invoke("meshLibraryLinkListen", &listener);
    let mut exchange = json!({"pairingSeed":browser["deviceSeed"],"peer":tv_peer,
        "peerAddress":address,"relayAllowlist":[],"deviceSeed":hex(&[43;32])});
    exchange["peerAddress"]["service"] = json!("bluefin/library-link/1");
    let result = invoke("meshLibraryLinkExchange", &exchange);
    assert_eq!(result["routes"], json!([route]));
    let mut registration = json!({"deviceSeed":exchange["deviceSeed"],"deviceLabel":"New browser",
        "requestId":hex(&[53;32]),"relayAllowlist":[],"serverAddress":result["routes"][0]["serverAddress"]});
    let registered = invoke("meshDeviceAccessRegister", &registration);
    registration["registrationId"] = registered["registrationId"].clone();
    exchange["registrations"] = json!([{"registrationId":registered["registrationId"],
        "requestId":registered["requestId"],"routeId":route["routeId"]}]);
    invoke("meshLibraryLinkExchange", &exchange);
    let inbox = invoke("meshLibraryLinkStatus", &listener);
    let notice = &inbox["notices"][0];
    assert_eq!(&notice["peer"], browser_peer);
    assert_eq!(notice["route"], route);
    assert_eq!(
        notice["recipientFingerprint"],
        registered["recipientFingerprint"]
    );
    account["registrationId"] = notice["registrationId"].clone();
    account["recipientFingerprint"] = notice["recipientFingerprint"].clone();
    account["requestId"] = json!(hex(&[54; 32]));
    let receipt = invoke("meshDeviceAccessApprove", &account);
    assert_eq!(receipt["state"], "approved");
    assert_eq!(receipt["registrationId"], registered["registrationId"]);
    assert_eq!(
        receipt["recipientFingerprint"],
        registered["recipientFingerprint"]
    );
    if tv_shows_code {
        invoke("meshDeviceLinkRetire", &finish);
        assert_eq!(
            claim("meshDeviceLinkClaimConfirm", &claimant, &display)["state"],
            "confirmed"
        );
    }
    assert_eq!(
        claim("meshDeviceLinkClaimAcknowledge", &claimant, &display)["state"],
        "confirmed"
    );
    assert_eq!(invoke("meshDeviceLinkRetire", &finish)["replaceable"], true);
    invoke("meshLibraryLinkStop", &listener);
    super::close_resources().unwrap();

    registration["session"] = invoke("meshDeviceAccessResolve", &registration)["session"].clone();
    registration["userId"] = route["userId"].clone();
    registration["revokeRequestId"] = json!(hex(&[55; 32]));
    let session = invoke("meshDeviceAccessSessionPrepare", &registration);
    assert_ne!(session["sessionId"], account["mesh"]["sessionId"]);
    assert_eq!(session["deviceSeed"], exchange["deviceSeed"]);
    let mut browser = json!({"deviceId":session["deviceId"],"userId":route["userId"],
        "mesh":session,"relayAllowlist":[]});
    browser["meshOwner"] = invoke("meshSessionAdmit", &browser)["owner"].clone();
    assert_eq!(
        invoke("libraries", &browser)["Items"][0]["Name"],
        "Fixture library"
    );
    super::close_resources().unwrap();
    runtime.block_on(async {
        tokio::time::timeout(Duration::from_secs(5), server)
            .await
            .unwrap()
            .unwrap()
    });
}
