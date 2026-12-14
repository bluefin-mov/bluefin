use super::*;

fn access_session() -> Value {
    let identity = crate::native::DeviceIdentity::from_seed([67; 32]).unwrap();
    let server = crate::ServerAddress {
        endpoint_id: [68; 32],
        server_certificate_sha256: [69; 32],
        service: "bluefin/connect/1".into(),
        relay_urls: vec![],
        direct_addresses: vec!["127.0.0.1:12345".parse().unwrap()],
    };
    json!({"deviceSeed":"43".repeat(32),"deviceId":device_id(&identity),
        "sessionId":"45".repeat(32),"userId":"fixture-owner","apiOrigin":"https://accounts.example",
        "serverAddress":server,"serverIdentity":server.identity(),"revokeRequestId":"46".repeat(32)})
}

#[test]
fn device_access_adoption_restores_exact_session_and_persists_discard_before_network() {
    let session = access_session();
    let adopted = call(
        &json!({"session":session,"requestId":"47".repeat(32),"journal":null,
        "relayAllowlist":[]}),
        "meshNativeAdoptSession",
    )
    .unwrap();
    assert_eq!(adopted["session"], session);
    let inspected = call(
        &json!({"journal":adopted["journal"],"relayAllowlist":[]}),
        "meshNativeInspect",
    )
    .unwrap();
    assert_eq!(inspected["session"], session);
    let resumed = call(
        &json!({"journal":adopted["journal"],"relayAllowlist":[],"action":"resume"}),
        "meshNativeStep",
    )
    .unwrap();
    assert_eq!(resumed["session"], session);
    let canceled = call(
        &json!({"journal":adopted["journal"],"relayAllowlist":[],"action":"discard"}),
        "meshNativeStep",
    )
    .unwrap();
    assert_eq!(canceled["journal"]["discardRequested"], true);
    assert_eq!(canceled["again"], true);
    assert!(
        canceled["session"].is_null(),
        "a disconnecting journal never authorizes adoption"
    );
    assert_eq!(canceled["journal"]["session"], session);
}

#[test]
fn device_access_adoption_rejects_changed_identity_and_never_overwrites_a_journal() {
    let session = access_session();
    let mut wrong = session.clone();
    wrong["deviceSeed"] = json!("48".repeat(32));
    assert!(
        call(
            &json!({"session":wrong,"requestId":"47".repeat(32),"relayAllowlist":[]}),
            "meshNativeAdoptSession"
        )
        .is_err()
    );
    assert!(
        call(
            &json!({"session":session,"requestId":"47".repeat(32),
        "journal":{"already":"owned"},"relayAllowlist":[]}),
            "meshNativeAdoptSession"
        )
        .is_err()
    );
}
