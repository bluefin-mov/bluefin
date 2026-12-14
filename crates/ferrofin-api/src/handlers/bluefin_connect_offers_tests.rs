//! Short codes resolve the original peer capsule, without issuing library access.
use super::*;
use bluefin_mesh_connect::native::device_link::DeviceLinkHost;

const OFFERS: &str = "/Bluefin/Connect/Offers";

async fn peer_offer(seed: u8) -> DeviceLinkHost {
    DeviceLinkHost::issue(
        &DeviceIdentity::from_seed([seed; 32]).unwrap(),
        ([127, 0, 0, 1], 0).into(),
        vec![],
    )
    .await
    .unwrap()
}

fn publication(host: &DeviceLinkHost, id: u8) -> Value {
    json!({"requestId":hex(&[id;32]), "invitation":host.invitation().to_code().unwrap()})
}

fn lookup(code: &str, id: u8) -> Value {
    // Match the native adapter: display formatting never crosses the wire.
    let code = bluefin_mesh_connect::library_link::normalize_short_code(code).unwrap();
    json!({"version":1,"body":{"type":"connect_offer_resolve",
        "request_id":vec![id;32],"short_code":code}})
}

async fn published(f: &Fixture, host: &DeviceLinkHost, user: Uuid, id: u8) -> Value {
    let input = publication(host, id);
    let app = router(f, Some(auth(f, user, false).await));
    let result = post_json(app.clone(), OFFERS, input.clone()).await;
    assert_eq!(result.0, StatusCode::OK);
    assert_eq!(
        post_json(app, OFFERS, input).await,
        result,
        "lost publication response replays the same code"
    );
    let code = result.1["shortCode"].as_str().unwrap();
    assert_eq!(code.len(), 9);
    assert_eq!(code.as_bytes()[4], b'-');
    assert_eq!(
        counts(f).await,
        (0, 0, 0),
        "publication grants no account session"
    );
    result.1
}

#[tokio::test]
async fn connect_offer_short_code_replays_after_server_restart_with_no_live_issuer_required_for_lookup()
 {
    let f = Fixture::new().await;
    let user = account(&f, "directory_owner").await;
    let host = peer_offer(11).await;
    let original = host.invitation().to_code().unwrap();
    let offer = published(&f, &host, user, 12).await;
    // Directory lookup has no dependency on the issuing device's listener.
    host.retire().await;
    let recipient = DeviceIdentity::from_seed([13; 32]).unwrap();
    let request = lookup(offer["shortCode"].as_str().unwrap(), 14);
    let recovered = Service::new(f.db.clone(), &f.service.origin, f.service.address.clone())
        .await
        .unwrap();
    let first = recovered
        .handle(&f.state, &recipient.public_key(), request.clone())
        .await
        .unwrap();
    assert_eq!(first["body"]["type"], "connect_offer_resolved");
    assert_eq!(first["body"]["invitation"], original);
    assert_eq!(
        recovered
            .handle(&f.state, &recipient.public_key(), request.clone())
            .await
            .unwrap(),
        first
    );
    assert!(
        f.service
            .handle(&f.state, &recipient.public_key(), request)
            .await
            .is_err(),
        "retired process is fenced"
    );
    assert_eq!(
        counts(&f).await,
        (0, 0, 0),
        "lookup still grants no account session"
    );
}

#[tokio::test]
async fn connect_offer_resolution_is_one_device_and_one_exact_request() {
    let f = Fixture::new().await;
    let user = account(&f, "directory_recipient_owner").await;
    let host = peer_offer(15).await;
    let offer = published(&f, &host, user, 16).await;
    let recipient = DeviceIdentity::from_seed([17; 32]).unwrap();
    let other = DeviceIdentity::from_seed([18; 32]).unwrap();
    let request = lookup(offer["shortCode"].as_str().unwrap(), 19);
    f.service
        .handle(&f.state, &recipient.public_key(), request.clone())
        .await
        .unwrap();
    assert!(
        f.service
            .handle(&f.state, &other.public_key(), request.clone())
            .await
            .is_err()
    );
    let denied = f
        .service
        .handle(
            &f.state,
            &other.public_key(),
            lookup(offer["shortCode"].as_str().unwrap(), 20),
        )
        .await
        .unwrap();
    assert_eq!(denied["body"]["type"], "connect_offer_not_found");
    let replay = f
        .service
        .handle(&f.state, &recipient.public_key(), request.clone())
        .await
        .unwrap();
    assert_eq!(
        replay["body"]["invitation"],
        host.invitation().to_code().unwrap()
    );
    let mut changed = request;
    changed["body"]["short_code"] = json!("0000-0000");
    assert!(
        f.service
            .handle(&f.state, &recipient.public_key(), changed)
            .await
            .is_err()
    );
    host.retire().await;
}

#[tokio::test]
async fn connect_offer_publication_requires_own_account_and_exact_peer_protocol() {
    let f = Fixture::new().await;
    let user = account(&f, "directory_scope_owner").await;
    let other = account(&f, "directory_other_owner").await;
    let host = peer_offer(21).await;
    let input = publication(&host, 22);
    assert!(
        !post_json(router(&f, None), OFFERS, input.clone())
            .await
            .0
            .is_success()
    );
    let mut api_key = auth(&f, user, false).await;
    api_key.is_api_key = true;
    assert!(
        !post_json(router(&f, Some(api_key)), OFFERS, input.clone())
            .await
            .0
            .is_success()
    );
    assert_eq!(
        post_json(
            router(&f, Some(auth(&f, user, true).await)),
            OFFERS,
            input.clone()
        )
        .await
        .0,
        StatusCode::OK,
        "an administrator may publish for their own account"
    );
    published(&f, &host, user, 22).await;
    assert!(
        !post_json(
            router(&f, Some(auth(&f, other, false).await)),
            OFFERS,
            input
        )
        .await
        .0
        .is_success()
    );
    let mut bad = host.invitation().clone();
    bad.service = "bluefin/connect/1".into();
    bad.intent = InviteIntent::DeviceConnect;
    bad.account_hint = Some([23; 32]);
    let input = json!({"requestId":hex(&[23;32]),"invitation":bad.to_code().unwrap()});
    assert!(
        !post_json(router(&f, Some(auth(&f, user, false).await)), OFFERS, input)
            .await
            .0
            .is_success()
    );
    assert_eq!(counts(&f).await, (0, 0, 0));
    host.retire().await;
}

#[tokio::test]
async fn connect_offer_lookups_are_bounded_and_do_not_turn_a_miss_into_a_grant() {
    let f = Fixture::new().await;
    let recipient = DeviceIdentity::from_seed([24; 32]).unwrap();
    for id in 1..=12 {
        let missing = f
            .service
            .handle(&f.state, &recipient.public_key(), lookup("0000-0000", id))
            .await
            .unwrap();
        assert_eq!(missing["body"]["type"], "connect_offer_not_found");
        assert!(missing["body"].get("invitation").is_none());
    }
    assert!(
        f.service
            .handle(&f.state, &recipient.public_key(), lookup("0000-0000", 25))
            .await
            .is_err()
    );
    let other = DeviceIdentity::from_seed([25; 32]).unwrap();
    assert_eq!(
        f.service
            .handle(&f.state, &other.public_key(), lookup("0000-0000", 26))
            .await
            .unwrap()["body"]["type"],
        "connect_offer_not_found"
    );
    let global: i64 =
        sqlx::query_scalar("SELECT Attempts FROM BluefinConnectOfferLookups WHERE Bucket=?")
            .bind(vec![0u8; 32])
            .fetch_one(f.db.pool())
            .await
            .unwrap();
    assert_eq!(
        global, 13,
        "the new peer consumes capacity; a rejected per-key attempt does not"
    );
    assert_eq!(counts(&f).await, (0, 0, 0));
}

#[tokio::test]
async fn connect_offer_owner_revocation_prevents_even_exact_lookup_replay() {
    let f = Fixture::new().await;
    let user = account(&f, "directory_revocation_owner").await;
    let host = peer_offer(27).await;
    let offer = published(&f, &host, user, 28).await;
    let recipient = DeviceIdentity::from_seed([29; 32]).unwrap();
    let request = lookup(offer["shortCode"].as_str().unwrap(), 30);
    f.service
        .handle(&f.state, &recipient.public_key(), request.clone())
        .await
        .unwrap();
    sqlx::query("UPDATE Permissions SET Value=0 WHERE UserId=? AND Kind=?")
        .bind(guid_to_db(user))
        .bind(i32::from(PermissionKind::EnableRemoteAccess))
        .execute(f.db.writer())
        .await
        .unwrap();
    let result = f
        .service
        .handle(&f.state, &recipient.public_key(), request)
        .await
        .unwrap();
    assert_eq!(result["body"]["type"], "connect_offer_not_found");
    assert!(result["body"].get("invitation").is_none());
    host.retire().await;
}

#[tokio::test]
async fn connect_offer_and_library_registration_cannot_share_a_manual_code() {
    let f = Fixture::new().await;
    let user = account(&f, "directory_namespace_owner").await;
    let host = peer_offer(31).await;
    let offer = published(&f, &host, user, 32).await;
    let recipient = DeviceIdentity::from_seed([33; 32]).unwrap();
    let registered=f.service.handle(&f.state,&recipient.public_key(),json!({"version":1,"body":{
        "type":"device_access_register","request_id":vec![34u8;32],"device_label":"Portable device"}})).await.unwrap();
    let registration_code = registered["body"]["short_code"]
        .as_str()
        .unwrap()
        .replace('-', "");
    let offer_code = offer["shortCode"].as_str().unwrap().replace('-', "");
    assert_ne!(registration_code, offer_code);
    let first=sqlx::query("INSERT INTO BluefinConnectOffers
      (Id,PublishRequestId,PublishHash,AuthorityId,AuthorityGeneration,UserId,Invitation,ShortCode,Created,Expires)
      SELECT ?,?,PublishHash,AuthorityId,AuthorityGeneration,UserId,Invitation,?,Created,Expires FROM BluefinConnectOffers LIMIT 1")
        .bind(vec![35u8;32]).bind(vec![36u8;32]).bind(&registration_code)
        .execute(f.db.writer()).await.unwrap().rows_affected();
    assert_eq!(first, 0);
    let second=sqlx::query("INSERT INTO BluefinDeviceAccess
      (Id,RegisterRequestId,RegisterRequestHash,AuthorityId,AuthorityGeneration,DevicePublicKey,DeviceLabel,ShortCode,Created,Expires,State)
      SELECT ?,?,RegisterRequestHash,AuthorityId,AuthorityGeneration,DevicePublicKey,DeviceLabel,?,Created,Expires,'pending'
      FROM BluefinDeviceAccess LIMIT 1")
        .bind(vec![37u8;32]).bind(vec![38u8;32]).bind(&offer_code)
        .execute(f.db.writer()).await.unwrap().rows_affected();
    assert_eq!(second, 0);
    host.retire().await;
}

#[tokio::test]
async fn connect_offer_expired_directory_record_returns_only_a_typed_miss() {
    let f = Fixture::new().await;
    let user = account(&f, "directory_expired_owner").await;
    let host = peer_offer(39).await;
    published(&f, &host, user, 40).await;
    let at = now();
    // A deterministic expired persisted record, independent of scheduler timing.
    sqlx::query("INSERT INTO BluefinConnectOffers
      (Id,PublishRequestId,PublishHash,AuthorityId,AuthorityGeneration,UserId,Invitation,ShortCode,Created,Expires)
      SELECT ?,?,PublishHash,AuthorityId,AuthorityGeneration,UserId,Invitation,'ZZZZZZZZ',?,? FROM BluefinConnectOffers LIMIT 1")
        .bind(vec![41u8;32]).bind(vec![42u8;32]).bind(at-1000).bind(at-1)
        .execute(f.db.writer()).await.unwrap();
    let recipient = DeviceIdentity::from_seed([43; 32]).unwrap();
    let result = f
        .service
        .handle(&f.state, &recipient.public_key(), lookup("ZZZZ-ZZZZ", 44))
        .await
        .unwrap();
    assert_eq!(result["body"]["type"], "connect_offer_not_found");
    assert!(result["body"].get("invitation").is_none());
    assert_eq!(counts(&f).await, (0, 0, 0));
    host.retire().await;
}

fn device_publication(host: &DeviceLinkHost, id: u8) -> Value {
    json!({"version":1,"body":{"type":"connect_offer_publish","request_id":vec![id;32],
        "invitation":host.invitation().to_code().unwrap()}})
}

#[tokio::test]
async fn connect_offer_fresh_devices_publish_and_resolve_without_any_account_and_replay_after_restart()
 {
    let f = Fixture::new().await;
    let users_before: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM Users")
        .fetch_one(f.db.pool())
        .await
        .unwrap();
    let publisher = DeviceIdentity::from_seed([111; 32]).unwrap();
    let receiver = DeviceIdentity::from_seed([112; 32]).unwrap();
    let other = DeviceIdentity::from_seed([113; 32]).unwrap();
    let host = peer_offer(111).await;
    let request = device_publication(&host, 114);
    let published = f
        .service
        .handle(&f.state, &publisher.public_key(), request.clone())
        .await
        .unwrap();
    assert_eq!(published["body"]["type"], "connect_offer_published");
    assert_eq!(published["body"]["short_code"].as_str().unwrap().len(), 9);
    assert_eq!(
        f.service
            .handle(&f.state, &publisher.public_key(), request.clone())
            .await
            .unwrap(),
        published
    );
    assert!(
        f.service
            .handle(&f.state, &other.public_key(), request.clone())
            .await
            .is_err()
    );
    let original = host.invitation().to_code().unwrap();
    host.retire().await;
    let recovered = Service::new(f.db.clone(), &f.service.origin, f.service.address.clone())
        .await
        .unwrap();
    assert_eq!(
        recovered
            .handle(&f.state, &publisher.public_key(), request)
            .await
            .unwrap(),
        published
    );
    let code = published["body"]["short_code"].as_str().unwrap();
    let lookup = lookup(code, 115);
    let resolved = recovered
        .handle(&f.state, &receiver.public_key(), lookup.clone())
        .await
        .unwrap();
    assert_eq!(resolved["body"]["invitation"], original);
    assert_eq!(
        recovered
            .handle(&f.state, &receiver.public_key(), lookup.clone())
            .await
            .unwrap(),
        resolved
    );
    assert!(
        recovered
            .handle(&f.state, &other.public_key(), lookup)
            .await
            .is_err()
    );
    let users_after: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM Users")
        .fetch_one(f.db.pool())
        .await
        .unwrap();
    assert_eq!(users_after, users_before);
    assert_eq!(counts(&f).await, (0, 0, 0));
}

#[tokio::test]
async fn connect_offer_device_publication_refuses_changed_invitation_and_limits_new_operations() {
    let f = Fixture::new().await;
    let publisher = DeviceIdentity::from_seed([116; 32]).unwrap();
    let host = peer_offer(116).await;
    let other = peer_offer(117).await;
    f.service
        .handle(
            &f.state,
            &publisher.public_key(),
            device_publication(&host, 118),
        )
        .await
        .unwrap();
    assert!(
        f.service
            .handle(
                &f.state,
                &publisher.public_key(),
                device_publication(&other, 118)
            )
            .await
            .is_err()
    );
    for id in 119..=121 {
        f.service
            .handle(
                &f.state,
                &publisher.public_key(),
                device_publication(&host, id),
            )
            .await
            .unwrap();
    }
    assert!(
        f.service
            .handle(
                &f.state,
                &publisher.public_key(),
                device_publication(&host, 122)
            )
            .await
            .is_err()
    );
    let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM BluefinDeviceConnectOffers")
        .fetch_one(f.db.pool())
        .await
        .unwrap();
    assert_eq!(count, 4);
    assert_eq!(counts(&f).await, (0, 0, 0));
    host.retire().await;
    other.retire().await;
}

#[tokio::test]
async fn connect_offer_device_publication_shares_the_namespace_with_accounts_and_library_requests()
{
    let f = Fixture::new().await;
    let publisher = DeviceIdentity::from_seed([123; 32]).unwrap();
    let host = peer_offer(123).await;
    let publication = f
        .service
        .handle(
            &f.state,
            &publisher.public_key(),
            device_publication(&host, 124),
        )
        .await
        .unwrap();
    let code = publication["body"]["short_code"]
        .as_str()
        .unwrap()
        .replace('-', "");
    let user = account(&f, "directory_namespace_user").await;
    let result=sqlx::query("INSERT INTO BluefinConnectOffers
        (Id,PublishRequestId,PublishHash,AuthorityId,AuthorityGeneration,UserId,Invitation,ShortCode,Created,Expires)
        SELECT ?,?,PublishHash,AuthorityId,AuthorityGeneration,?,Invitation,ShortCode,Created,Expires FROM BluefinDeviceConnectOffers LIMIT 1")
        .bind(vec![125u8;32]).bind(vec![126u8;32]).bind(guid_to_db(user)).execute(f.db.writer()).await.unwrap();
    assert_eq!(result.rows_affected(), 0);
    f.service.handle(&f.state,&publisher.public_key(),json!({"version":1,"body":{
        "type":"device_access_register","request_id":vec![127u8;32],"device_label":"Fresh receiver"}})).await.unwrap();
    let result=sqlx::query("INSERT INTO BluefinDeviceAccess
        (Id,RegisterRequestId,RegisterRequestHash,AuthorityId,AuthorityGeneration,DevicePublicKey,DeviceLabel,ShortCode,Created,Expires,State)
        SELECT ?,?,RegisterRequestHash,AuthorityId,AuthorityGeneration,DevicePublicKey,DeviceLabel,?,Created,Expires,'pending' FROM BluefinDeviceAccess LIMIT 1")
        .bind(vec![128u8;32]).bind(vec![129u8;32]).bind(code).execute(f.db.writer()).await.unwrap();
    assert_eq!(result.rows_affected(), 0);
    assert_eq!(counts(&f).await, (0, 0, 0));
    host.retire().await;
}

#[tokio::test]
async fn connect_offer_rejected_per_key_operations_do_not_consume_other_devices_capacity() {
    let f = Fixture::new().await;
    let noisy = DeviceIdentity::from_seed([131; 32]).unwrap();
    let other = DeviceIdentity::from_seed([132; 32]).unwrap();
    let host = peer_offer(131).await;
    for id in 1..=20 {
        let result = f
            .service
            .handle(&f.state, &noisy.public_key(), device_publication(&host, id))
            .await;
        assert_eq!(result.is_ok(), id <= 4);
    }
    let publications: i64 =
        sqlx::query_scalar("SELECT Attempts FROM BluefinConnectOfferPublications WHERE Bucket=?")
            .bind(vec![0u8; 32])
            .fetch_one(f.db.pool())
            .await
            .unwrap();
    assert_eq!(
        publications, 4,
        "rejected per-key publications must not drain the global bucket"
    );
    f.service
        .handle(&f.state, &other.public_key(), device_publication(&host, 21))
        .await
        .unwrap();
    for id in 30..=50 {
        let result = f
            .service
            .handle(&f.state, &noisy.public_key(), lookup("0000-0001", id))
            .await;
        assert_eq!(result.is_ok(), id < 42);
    }
    let lookups: i64 =
        sqlx::query_scalar("SELECT Attempts FROM BluefinConnectOfferLookups WHERE Bucket=?")
            .bind(vec![0u8; 32])
            .fetch_one(f.db.pool())
            .await
            .unwrap();
    assert_eq!(
        lookups, 12,
        "rejected per-key lookups must not drain the global bucket"
    );
    let result = f
        .service
        .handle(&f.state, &other.public_key(), lookup("0000-0001", 51))
        .await
        .unwrap();
    assert_eq!(result["body"]["type"], "connect_offer_not_found");
    host.retire().await;
}
