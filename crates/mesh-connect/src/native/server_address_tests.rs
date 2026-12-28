//! Native listener readiness and route selection with offline, local fixtures.
use super::*;

#[tokio::test]
async fn server_address_retains_configured_relays_without_a_live_home() {
    let identity = DeviceIdentity::from_seed([113; 32]).unwrap();
    let mut server = PqcEndpoint::server(
        &identity,
        "127.0.0.1:0".parse().unwrap(),
        Vec::new(),
        "bluefin/connect/1",
    )
    .await
    .unwrap();
    let direct_only = server.server_address().unwrap();
    let had_live_home = server.endpoint.addr().relay_urls().next().is_some();

    // Model the moment after a home-relay connection disappears: configuration
    // remains known, but the endpoint's live address advertises no relay.
    // This changes only fixture metadata, not the endpoint's network transports.
    let primary = "https://a-relay.example/".to_owned();
    let alternate = "https://b-relay.example/".to_owned();
    server.relay_policy = RelayPolicy::allowlist(vec![alternate.clone(), primary.clone()]).unwrap();
    let advertised = server.server_address();
    server.close().await;

    assert!(!had_live_home);
    assert!(direct_only.relay_urls.is_empty());
    let advertised = advertised.unwrap();
    assert_eq!(
        advertised.relay_urls,
        vec![primary.clone(), alternate.clone()],
        "saved server addresses must retain every configured relay hint during home-relay loss"
    );
    assert_eq!(advertised.endpoint_id, direct_only.endpoint_id);
    assert_eq!(
        advertised.server_certificate_sha256,
        direct_only.server_certificate_sha256
    );
    advertised.validate().unwrap();
    let stored = serde_json::to_vec(&advertised).unwrap();
    let persisted: ServerAddress = serde_json::from_slice(&stored).unwrap();
    assert_eq!(persisted, advertised);
    persisted.validate().unwrap();

    // A server-provided fallback is still only a hint. The client must
    // independently approve it, and its broader policy cannot add new routes.
    let relay_only = ServerAddress {
        direct_addresses: Vec::new(),
        ..persisted
    };
    assert!(matches!(
        RelayPolicy::direct_only().validate_server_address(&relay_only),
        Err(Error::RelayNotAllowed)
    ));
    let restricted = RelayPolicy::allowlist(vec![alternate.clone()])
        .unwrap()
        .permitted_routes(&relay_only)
        .unwrap();
    assert_eq!(restricted.relay_urls, vec![alternate.clone()]);
    let broader = RelayPolicy::allowlist(vec![
        primary.clone(),
        alternate.clone(),
        "https://unannounced.example/".to_owned(),
    ])
    .unwrap()
    .permitted_routes(&relay_only)
    .unwrap();
    assert_eq!(broader.relay_urls, vec![primary, alternate]);
}

#[tokio::test]
async fn account_listener_and_client_stay_direct_during_approved_relay_outage() {
    // Hold a real TCP port open without completing relay registration.
    let unavailable = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let relay = format!("https://{}/", unavailable.local_addr().unwrap());
    let server = tokio::time::timeout(
        Duration::from_secs(5),
        PqcEndpoint::server(
            &DeviceIdentity::generate().unwrap(),
            "127.0.0.1:0".parse().unwrap(),
            vec![relay.clone()],
            "bluefin/connect/1",
        ),
    )
    .await
    .expect("a ready UDP listener must not wait for relay registration")
    .unwrap();
    let address = server.server_address().unwrap();
    assert_eq!(address.relay_urls, [relay.clone()]);
    assert!(!address.direct_addresses.is_empty());

    let client = PqcEndpoint::client_with_policy(
        &DeviceIdentity::generate().unwrap(),
        RelayPolicy::allowlist([relay]).unwrap(),
    )
    .await
    .unwrap();
    let (outgoing, incoming) = tokio::time::timeout(Duration::from_secs(8), async {
        tokio::join!(client.connect_server(&address), server.accept())
    })
    .await
    .expect("an approved, stalled relay must not block a direct pinned handshake");
    let mut outgoing = outgoing.unwrap();
    let mut incoming = incoming.unwrap();
    assert_eq!(outgoing.binding(), incoming.binding());
    assert!(direct_selected(&outgoing.outer));
    client.network_change().await;
    outgoing.send(&42u64).await.unwrap();
    assert_eq!(incoming.receive::<u64>().await.unwrap(), 42);
    assert!(direct_selected(&incoming.outer));
    outgoing.close().await;
    incoming.close().await;
    client.close().await;
    server.close().await;
}

#[test]
fn direct_hints_reserve_lan_and_wan_slots_in_canonical_order() {
    let candidates = [
        "[fd00::1]:4400",
        "10.0.0.1:4400",
        "10.0.0.2:4400",
        "10.0.0.3:4400",
        "10.0.0.4:4400",
        "203.0.113.12:4410",
        "[2001:db8::1]:4400",
        "[2001:db8::1]:4400",
    ]
    .map(|addr| addr.parse::<SocketAddr>().unwrap());
    let expected = [candidates[1], candidates[5], candidates[6], candidates[0]];
    assert_eq!(direct_hints(candidates), expected);
    assert_eq!(direct_hints(candidates.into_iter().rev()), expected);
    assert_eq!(
        direct_hints(candidates[1..6].iter().copied()),
        [candidates[1], candidates[2], candidates[3], candidates[5]]
    );
}

#[test]
fn unpublishable_hints_do_not_displace_a_bound_socket() {
    let inputs = [
        "0.0.0.0:4400",
        "10.0.0.1:0",
        "255.255.255.255:4400",
        "[ff02::1]:4400",
        "[fe80::1]:4400",
        "[2001:db8::1%1]:4400",
        "127.0.0.1:4400",
    ]
    .map(|addr| addr.parse::<SocketAddr>().unwrap());
    assert_eq!(direct_hints(inputs), [inputs[6]]);
}

#[tokio::test]
async fn route_reader_is_pinned_to_one_live_listener() {
    let identity = DeviceIdentity::generate().unwrap();
    let server = PqcEndpoint::server(
        &identity,
        "127.0.0.1:0".parse().unwrap(),
        Vec::new(),
        "bluefin/connect/1",
    )
    .await
    .unwrap();
    let sibling = PqcEndpoint::server(
        &identity,
        "127.0.0.1:0".parse().unwrap(),
        Vec::new(),
        "bluefin/other/1",
    )
    .await
    .unwrap();
    let mut address = server.server_address().unwrap();
    let routes = server.direct_routes(&address).unwrap();
    assert_eq!(routes.current().unwrap(), address.direct_addresses);
    // Model an external address learned after listener startup. No remote
    // peer is contacted and public discovery stays disabled.
    let external = "203.0.113.12:4410".parse().unwrap();
    let mut changes = server.endpoint.watch_addr();
    server.endpoint.add_external_addr(external).await;
    tokio::time::timeout(Duration::from_secs(5), async {
        while !routes.current().unwrap().contains(&external) {
            changes.updated().await.unwrap();
        }
    })
    .await
    .expect("a reader created at startup must observe later UDP candidates");
    assert!(sibling.direct_routes(&address).is_err());
    address.server_certificate_sha256[0] ^= 1;
    assert!(server.direct_routes(&address).is_err());
    server.close().await;
    assert!(routes.current().is_none());
    assert!(!sibling.is_closed());
    sibling.close().await;
}
