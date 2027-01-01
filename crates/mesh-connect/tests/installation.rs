#![cfg(feature = "native")]

use mesh_connect::{
    Error,
    native::{DeviceIdentity, PqcConnection, PqcEndpoint, RelayPolicy},
};
use serde_json::{Value, json};
use std::time::Duration;

async fn connect(client: &PqcEndpoint, service: &PqcEndpoint) -> (PqcConnection, PqcConnection) {
    let address = service.server_address().unwrap();
    let accepting = service.clone();
    let accepted = tokio::spawn(async move { accepting.accept().await.unwrap() });
    let connection = client.connect_server(&address).await.unwrap();
    (connection, accepted.await.unwrap())
}

async fn exchange(client: &mut PqcConnection, server: &mut PqcConnection, value: u64) {
    client.send(&json!({ "value": value })).await.unwrap();
    assert_eq!(server.receive::<Value>().await.unwrap()["value"], value);
    server.send(&json!({ "received": value })).await.unwrap();
    assert_eq!(client.receive::<Value>().await.unwrap()["received"], value);
}

#[tokio::test]
async fn native_protocols_use_one_listener_and_retire_independently() {
    tokio::time::timeout(Duration::from_secs(20), async {
        let identity = DeviceIdentity::generate().unwrap();
        let first = PqcEndpoint::server(
            &identity,
            "127.0.0.1:0".parse().unwrap(),
            vec![],
            "bluefin/installation-first/1",
        )
        .await
        .unwrap();
        let bound = first.direct_addresses()[0];
        // The second protocol must use the socket already bound by this
        // installation, rather than opening a competing endpoint identity.
        let second = PqcEndpoint::server(&identity, bound, vec![], "bluefin/installation-second/1")
            .await
            .expect("another protocol must register on the existing installation");
        assert_eq!(first.endpoint_id(), second.endpoint_id());
        assert_eq!(first.direct_addresses(), second.direct_addresses());

        let client = PqcEndpoint::client(&DeviceIdentity::generate().unwrap())
            .await
            .unwrap();
        let (mut first_client, mut first_server) = connect(&client, &first).await;
        let (mut second_client, mut second_server) = connect(&client, &second).await;
        exchange(&mut first_client, &mut first_server, 1).await;
        exchange(&mut second_client, &mut second_server, 2).await;

        first.close().await;
        assert!(first.is_closed());
        assert!(!second.is_closed());
        assert!(first_server.is_closed());
        exchange(&mut second_client, &mut second_server, 3).await;

        // Retiring one service allows a fresh owner of that service without
        // replacing the installation or interrupting the surviving channel.
        let restarted =
            PqcEndpoint::server(&identity, bound, vec![], "bluefin/installation-first/1")
                .await
                .unwrap();
        assert_eq!(restarted.direct_addresses(), second.direct_addresses());
        let (mut restarted_client, mut restarted_server) = connect(&client, &restarted).await;
        exchange(&mut restarted_client, &mut restarted_server, 4).await;
        exchange(&mut second_client, &mut second_server, 5).await;

        first_client.close().await;
        first_server.close().await;
        restarted_client.close().await;
        restarted_server.close().await;
        second_client.close().await;
        second_server.close().await;
        restarted.close().await;
        second.close().await;
        client.close().await;
    })
    .await
    .expect("protocol retirement must not deadlock shared endpoint ownership");
}

#[tokio::test]
async fn client_leases_share_the_installation_without_closing_sibling_channels() {
    tokio::time::timeout(Duration::from_secs(20), async {
        let server = PqcEndpoint::server(
            &DeviceIdentity::generate().unwrap(),
            "127.0.0.1:0".parse().unwrap(),
            vec![],
            "bluefin/installation-client/1",
        )
        .await
        .unwrap();
        let identity = DeviceIdentity::generate().unwrap();
        let first = PqcEndpoint::client(&identity).await.unwrap();
        let second = PqcEndpoint::client(&identity).await.unwrap();
        assert_eq!(first.endpoint_id(), second.endpoint_id());
        assert_eq!(first.direct_addresses(), second.direct_addresses());
        let (mut first_client, mut first_server) = connect(&first, &server).await;
        let (mut second_client, mut second_server) = connect(&second, &server).await;
        first.close().await;
        assert!(first.is_closed());
        assert!(first_client.is_closed());
        assert!(!second.is_closed());
        exchange(&mut second_client, &mut second_server, 42).await;
        first_client.close().await;
        first_server.close().await;
        second_client.close().await;
        second_server.close().await;
        second.close().await;
        server.close().await;
    })
    .await
    .expect("closing one client lease must not interrupt another peer operation");
}

#[tokio::test]
async fn conflicting_transport_or_listener_requests_leave_the_current_owner_intact() {
    let identity = DeviceIdentity::generate().unwrap();
    let service = "bluefin/installation-policy/1";
    let server = PqcEndpoint::server(&identity, "127.0.0.1:0".parse().unwrap(), vec![], service)
        .await
        .unwrap();
    let bind = server.direct_addresses()[0];
    assert!(matches!(
        PqcEndpoint::server(&identity, bind, vec![], service).await,
        Err(Error::ServiceInUse)
    ));
    assert!(matches!(
        PqcEndpoint::server(
            &identity,
            "127.0.0.2:0".parse().unwrap(),
            vec![],
            "bluefin/installation-other/1"
        )
        .await,
        Err(Error::TransportConflict)
    ));
    let wider = RelayPolicy::allowlist(vec!["https://unapproved.invalid/".into()]).unwrap();
    assert!(matches!(
        PqcEndpoint::client_with_policy(&identity, wider).await,
        Err(Error::TransportConflict)
    ));
    let client = PqcEndpoint::client(&DeviceIdentity::generate().unwrap())
        .await
        .unwrap();
    let (mut local, mut remote) = connect(&client, &server).await;
    exchange(&mut local, &mut remote, 101).await;
    local.close().await;
    remote.close().await;
    client.close().await;
    server.close().await;
}

#[cfg(all(feature = "native-account", feature = "update-host"))]
#[test]
fn browser_keys_cannot_authorize_native_roles_or_screen_receipts() -> mesh_connect::Result<()> {
    use mesh_connect::account::{
        authority::{Action, PublicKey, Request, Role, ledger::Ledger},
        vault::VaultKey,
    };

    let dir = tempfile::tempdir().unwrap();
    let admin = DeviceIdentity::generate()?;
    let (mut owner, _) = Ledger::create(&dir.path().join("owner"), VaultKey::generate()?, &admin)?;
    let initial = owner.checkpoint();
    let installation = DeviceIdentity::generate()?;
    let paired = PublicKey::of(&installation)?.id();
    let device = DeviceIdentity::generate()?;

    // Model changed browser code with both of its own keys. Sign each role
    // from scratch so rejection cannot be attributed to a modified signature.
    let request = |role| -> mesh_connect::Result<Request> {
        let signed = Request::prepare(initial.head, &device, &installation, role)?;
        let wire = serde_json::to_vec(&signed).unwrap();
        Ok(serde_json::from_slice(&wire).unwrap())
    };
    for role in [
        Role::Personal,
        Role::Player,
        Role::Server,
        Role::Administrator,
    ] {
        assert!(matches!(
            owner.approve_browser(request(role)?, paired),
            Err(Error::Authentication)
        ));
    }
    assert!(owner.checkpoint() == initial);
    let change = owner.approve_browser(request(Role::Browser)?, paired)?;
    let tip = owner.commit(&change)?;

    // Give the test client the entire signed public history and native APIs.
    let browser = Ledger::join(
        &dir.path().join("browser"),
        VaultKey::generate()?,
        device,
        &installation,
        tip,
        owner.public_root(),
        (1..=tip.sequence).map(|n| owner.change(n)),
    )?;
    let member = browser.device_id()?;
    let account = browser.account();
    let endpoint = installation.listener_endpoint_id()?;
    let reviewer = admin.listener_endpoint_id()?;
    assert!(account.active_role(&member) == Some(Role::Browser));
    assert!(owner.account().personal_endpoint(reviewer));
    assert!(!owner.account().personal_endpoint(endpoint));
    assert!(!account.personal_installation(member, &installation));

    let payload = b"disposable screen decision";
    let receipt = owner.sign_personal_screen_receipt(&admin, payload)?;
    account.verify_personal_receipt(reviewer, payload, &receipt)?;
    assert!(
        account
            .verify_personal_receipt(endpoint, payload, &receipt)
            .is_err()
    );
    assert!(matches!(
        browser.sign_personal_screen_receipt(&installation, payload),
        Err(Error::Authentication)
    ));

    let player = DeviceIdentity::generate()?;
    let install = DeviceIdentity::generate()?;
    let add = Request::prepare(tip.head, &player, &install, Role::Player)?;
    let enroll = Action::Enroll(Box::new(add));
    owner.approve(enroll.clone())?;
    assert!(matches!(
        browser.approve(enroll),
        Err(Error::Authentication)
    ));
    Ok(())
}
