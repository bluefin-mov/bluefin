//! Durable access requests use the same authenticated key and account/session owner.
use super::*;

const PREVIEW: &str = "/Bluefin/Accounts/Mesh/DeviceAccess/Preview";
const APPROVE: &str = "/Bluefin/Accounts/Mesh/DeviceAccess/Approve";

// A new signup intentionally has no folders. Grant the sponsor access
// explicitly, without changing signup defaults or the guest's permissions.
async fn media_account(f: &Fixture, name: &str) -> Uuid {
    let user = account(f, name).await;
    if !sqlx::query_scalar::<_, bool>("SELECT EXISTS(SELECT 1 FROM BaseItems WHERE Id=?)")
        .bind(guid_to_db(MOVIES))
        .fetch_one(f.db.pool())
        .await
        .unwrap()
    {
        seed_collection(&f.db, MOVIES, "movies").await;
    }
    let empty = f.service.local_folder_choices(user).await.unwrap();
    assert_eq!(empty["libraries"], json!([]));
    sqlx::query("UPDATE Permissions SET Value=1 WHERE UserId=? AND Kind=?")
        .bind(guid_to_db(user))
        .bind(i32::from(PermissionKind::EnableAllFolders))
        .execute(f.db.writer())
        .await
        .unwrap();
    user
}

fn register_request(id: u8, label: &str) -> Value {
    json!({"version":1,"body":{
        "type":"device_access_register",
        "request_id":vec![id;32],
        "device_label":label
    }})
}

fn resolve_request(registered: &Value, id: u8) -> Value {
    json!({"version":1,"body":{
        "type":"device_access_resolve",
        "request_id":vec![id;32],
        "registration_id":registered["body"]["registration_id"]
    }})
}

fn registration_id(registered: &Value) -> Vec<u8> {
    serde_json::from_value(registered["body"]["registration_id"].clone()).unwrap()
}

fn approval_input(registered: &Value, device: &DeviceIdentity, id: u8) -> Value {
    json!({
        "registrationId":hex(&registration_id(registered)),
        "requestId":hex(&[id;32]),
        "recipientFingerprint":hex(&digest(&device.public_key()))
    })
}

async fn registered(f: &Fixture, device: &DeviceIdentity, id: u8) -> Value {
    let request = register_request(id, "Living room");
    let response = f
        .service
        .handle(&f.state, &device.public_key(), request.clone())
        .await
        .expect("a device can register over the existing pinned account route");
    assert_eq!(response["body"]["type"], "device_access_registered");
    let code = response["body"]["short_code"].as_str().unwrap();
    assert_eq!(code.len(), 9);
    assert_eq!(code.as_bytes()[4], b'-');
    assert!(
        code.bytes()
            .filter(|byte| *byte != b'-')
            .all(|byte| b"0123456789ABCDEFGHJKMNPQRSTVWXYZ".contains(&byte))
    );
    assert!(
        response["body"]["expires_at_unix_ms"].as_u64().unwrap() > u64::try_from(now()).unwrap()
    );
    assert_eq!(
        f.service
            .handle(&f.state, &device.public_key(), request)
            .await
            .unwrap(),
        response,
        "a lost registration reply must not generate another code"
    );
    response
}

async fn approved_access(
    f: &Fixture,
    device: &DeviceIdentity,
    user: Uuid,
    registered: &Value,
    approval_id: u8,
) {
    let input = approval_input(registered, device, approval_id);
    let first = post_json(
        router(f, Some(auth(f, user, false).await)),
        APPROVE,
        input.clone(),
    )
    .await;
    assert_eq!(first.0, StatusCode::OK, "{}", first.1);
    assert_eq!(first.1["state"], "approved");
    let repeated = post_json(router(f, Some(auth(f, user, false).await)), APPROVE, input).await;
    assert_eq!(repeated, first);
}

async fn reopened(f: &mut Fixture) {
    // Close both pools before reconstructing the authority and account adapter.
    f.db.pool().close().await;
    f.db.writer().close().await;
    let db = Database::connect_sized(
        &format!(
            "sqlite://{}",
            f.directory.path().join("mesh-accounts.db").display()
        ),
        Some(2),
    )
    .await
    .unwrap();
    db.run_migrations().await.unwrap();
    let mut inner = (*f.state).clone();
    inner.users = Arc::new(FerrofinUserManager::new(db.clone()));
    let sessions = Arc::new(session_fixture::Sessions::default());
    inner.sessions = sessions.clone();
    f.state = AppState::from_inner(inner);
    f.service = Service::new(db.clone(), "https://accounts.example", address())
        .await
        .unwrap();
    f.db = db;
    f.sessions = sessions;
}

#[tokio::test]
async fn mesh_device_access_registration_is_short_durable_and_bound_to_one_request() {
    let mut f = Fixture::file_backed().await;
    let device = DeviceIdentity::from_seed([201; 32]).unwrap();
    let other = DeviceIdentity::from_seed([202; 32]).unwrap();
    let first = registered(&f, &device, 203).await;
    assert!(
        f.service
            .handle(
                &f.state,
                &other.public_key(),
                register_request(203, "Living room")
            )
            .await
            .is_err()
    );
    assert!(
        f.service
            .handle(
                &f.state,
                &device.public_key(),
                register_request(203, "Changed label")
            )
            .await
            .is_err()
    );
    assert_eq!(counts(&f).await, (0, 0, 0));
    reopened(&mut f).await;
    assert_eq!(
        f.service
            .handle(
                &f.state,
                &device.public_key(),
                register_request(203, "Living room")
            )
            .await
            .unwrap(),
        first
    );
    let pending = f
        .service
        .handle(&f.state, &device.public_key(), resolve_request(&first, 203))
        .await
        .unwrap();
    assert_eq!(pending["body"]["state"], "pending");
    assert!(pending["body"].get("session").is_none());
    assert_eq!(counts(&f).await, (0, 0, 0));
}

#[tokio::test]
async fn mesh_device_access_approval_survives_both_clients_closing_and_server_restart() {
    let mut f = Fixture::file_backed().await;
    let user = media_account(&f, "durable_access_owner").await;
    let device = DeviceIdentity::from_seed([204; 32]).unwrap();
    let request = registered(&f, &device, 205).await;
    let code = request["body"]["short_code"].as_str().unwrap();
    let preview = post_json(
        router(&f, Some(auth(&f, user, false).await)),
        PREVIEW,
        json!({"shortCode":code.to_lowercase().replace('-', " ")}),
    )
    .await;
    assert_eq!(preview.0, StatusCode::OK, "{}", preview.1);
    assert_eq!(preview.1["registrationId"], hex(&registration_id(&request)));
    assert_eq!(
        preview.1["recipientFingerprint"],
        hex(&digest(&device.public_key()))
    );
    assert_eq!(preview.1["deviceLabel"], "Living room");

    // Approval is a database operation: no receiver endpoint/listener exists.
    approved_access(&f, &device, user, &request, 206).await;
    assert_eq!(counts(&f).await, (0, 0, 0));
    // Advance only the short-code deadline deterministically, as if both apps
    // slept overnight. Approved delivery retains its separate 30-day window.
    sqlx::query("UPDATE BluefinDeviceAccess SET Expires=? WHERE Id=?")
        .bind(now() - 12 * 60 * 60 * 1000)
        .bind(registration_id(&request))
        .execute(f.db.writer())
        .await
        .unwrap();
    let approved_until: i64 =
        sqlx::query_scalar("SELECT ApprovedExpires FROM BluefinDeviceAccess WHERE Id=?")
            .bind(registration_id(&request))
            .fetch_one(f.db.pool())
            .await
            .unwrap();
    assert!(approved_until > now() + 29 * 24 * 60 * 60 * 1000);
    reopened(&mut f).await;
    // The original authorizer can retry the same approval after restart too.
    approved_access(&f, &device, user, &request, 206).await;

    let resolve = resolve_request(&request, 205);
    let first = f
        .service
        .handle(&f.state, &device.public_key(), resolve.clone())
        .await
        .unwrap();
    assert_eq!(first["body"]["type"], "device_access_state");
    assert_eq!(first["body"]["state"], "approved");
    assert_eq!(
        first["body"]["session"]["userId"],
        user.simple().to_string()
    );
    assert_eq!(first["body"]["session"]["authentication"], "mldsa65-device");
    assert_eq!(
        first["body"]["session"]["server"],
        serde_json::to_value(address()).unwrap()
    );
    assert_eq!(
        f.service
            .handle(&f.state, &device.public_key(), resolve.clone())
            .await
            .unwrap(),
        first
    );
    assert_eq!(counts(&f).await, (0, 1, 1));
    reopened(&mut f).await;
    assert_eq!(
        f.service
            .handle(&f.state, &device.public_key(), resolve)
            .await
            .unwrap(),
        first,
        "a completed grant and its exact public receipt survive restart too"
    );
    assert_eq!(counts(&f).await, (0, 1, 1));
}

#[tokio::test]
async fn mesh_device_access_uses_real_pq_identity_and_rejects_a_copied_registration() {
    let wire = Wire::with_native_profile(false).await;
    let user = media_account(&wire.f, "wire_access_owner").await;
    let device = DeviceIdentity::from_seed([208; 32]).unwrap();
    let other = DeviceIdentity::from_seed([209; 32]).unwrap();
    let client = PqcEndpoint::client(&device).await.unwrap();
    let other_client = PqcEndpoint::client(&other).await.unwrap();
    let registration = wire
        .request(&client, &register_request(210, "Portable screen"))
        .await;
    assert_eq!(registration["body"]["type"], "device_access_registered");
    client.close().await;

    approved_access(&wire.f, &device, user, &registration, 211).await;
    let resolve = resolve_request(&registration, 210);
    let refused = wire.request(&other_client, &resolve).await;
    assert_eq!(refused["body"]["type"], "error");
    assert_eq!(counts(&wire.f).await, (0, 0, 0));

    let resumed = PqcEndpoint::client(&device).await.unwrap();
    let accepted = wire.request(&resumed, &resolve).await;
    assert_eq!(accepted["body"]["state"], "approved");
    assert_eq!(
        accepted["body"]["session"]["userId"],
        user.simple().to_string()
    );
    assert_eq!(wire.request(&resumed, &resolve).await, accepted);
    let changed = wire
        .request(&resumed, &resolve_request(&registration, 212))
        .await;
    assert_eq!(changed["body"]["state"], "denied");
    assert!(changed["body"].get("session").is_none());
    assert_eq!(counts(&wire.f).await, (0, 1, 1));
    resumed.close().await;
    other_client.close().await;
    wire.stop().await;
}

#[tokio::test]
async fn mesh_device_access_only_approves_the_authenticated_account_and_exact_recipient() {
    let f = Fixture::new().await;
    let user = media_account(&f, "approve_access_owner").await;
    let other_user = media_account(&f, "approve_access_other").await;
    let device = DeviceIdentity::from_seed([213; 32]).unwrap();
    let other_device = DeviceIdentity::from_seed([214; 32]).unwrap();
    let registration = registered(&f, &device, 215).await;
    let input = approval_input(&registration, &device, 216);
    assert_eq!(
        post_json(router(&f, None), APPROVE, input.clone()).await.0,
        StatusCode::UNAUTHORIZED
    );
    let mut key = auth(&f, user, true).await;
    key.is_api_key = true;
    assert_eq!(
        post_json(router(&f, Some(key)), APPROVE, input.clone())
            .await
            .0,
        StatusCode::UNAUTHORIZED
    );
    let mut substitution = input.clone();
    substitution["accountId"] = json!(other_user);
    assert!(
        post_json(
            router(&f, Some(auth(&f, user, true).await)),
            APPROVE,
            substitution
        )
        .await
        .0
        .is_client_error()
    );
    let wrong = approval_input(&registration, &other_device, 216);
    assert!(
        post_json(
            router(&f, Some(auth(&f, user, false).await)),
            APPROVE,
            wrong
        )
        .await
        .0
        .is_client_error()
    );
    approved_access(&f, &device, user, &registration, 216).await;
    assert!(
        post_json(
            router(&f, Some(auth(&f, other_user, true).await)),
            APPROVE,
            input
        )
        .await
        .0
        .is_client_error()
    );
    let result = f
        .service
        .handle(
            &f.state,
            &device.public_key(),
            resolve_request(&registration, 215),
        )
        .await
        .unwrap();
    assert_eq!(
        result["body"]["session"]["userId"],
        user.simple().to_string()
    );
    assert_eq!(counts(&f).await, (0, 1, 1));
}

#[tokio::test]
async fn mesh_device_access_expiry_policy_and_revocation_cannot_remint_a_grant() {
    let f = Fixture::new().await;
    let user = media_account(&f, "access_policy_owner").await;
    let device = DeviceIdentity::from_seed([217; 32]).unwrap();
    let expired = registered(&f, &device, 218).await;
    approved_access(&f, &device, user, &expired, 219).await;
    sqlx::query("UPDATE BluefinDeviceAccess SET ApprovedExpires=? WHERE Id=?")
        .bind(now() - 1)
        .bind(registration_id(&expired))
        .execute(f.db.writer())
        .await
        .unwrap();
    let result = f
        .service
        .handle(
            &f.state,
            &device.public_key(),
            resolve_request(&expired, 218),
        )
        .await
        .unwrap();
    assert_eq!(
        result["body"]["state"], "denied",
        "expired approved delivery is terminal"
    );
    assert!(result["body"].get("session").is_none());
    assert_eq!(counts(&f).await, (0, 0, 0));

    let pending = registered(&f, &device, 220).await;
    approved_access(&f, &device, user, &pending, 221).await;
    remote_access(&f, user, false).await;
    let denied = f
        .service
        .handle(
            &f.state,
            &device.public_key(),
            resolve_request(&pending, 220),
        )
        .await
        .unwrap();
    assert_eq!(denied["body"]["state"], "denied");
    assert_eq!(counts(&f).await, (0, 0, 0));
    remote_access(&f, user, true).await;
    let approved = f
        .service
        .handle(
            &f.state,
            &device.public_key(),
            resolve_request(&pending, 220),
        )
        .await
        .unwrap();
    assert_eq!(approved["body"]["state"], "approved");
    let session = approved["body"]["session"]["id"].as_str().unwrap();
    sqlx::query("UPDATE BluefinMeshSessions SET Revoked=1 WHERE Id=?")
        .bind(session)
        .execute(f.db.writer())
        .await
        .unwrap();
    let revoked = f
        .service
        .handle(
            &f.state,
            &device.public_key(),
            resolve_request(&pending, 220),
        )
        .await
        .unwrap();
    assert_eq!(revoked["body"]["state"], "denied");
    assert!(revoked["body"].get("session").is_none());
    assert_eq!(counts(&f).await, (0, 1, 1));
}

#[tokio::test]
async fn mesh_device_access_grant_and_receipt_commit_atomically() {
    for refuse_insert in [
        "CREATE TRIGGER RefuseDeviceAccess BEFORE INSERT ON BluefinMeshSessions BEGIN SELECT RAISE(ABORT,'synthetic access failure'); END",
        "CREATE TRIGGER RefuseDeviceAccess BEFORE INSERT ON BluefinMeshReceipts BEGIN SELECT RAISE(ABORT,'synthetic access failure'); END",
    ] {
        let f = Fixture::new().await;
        let user = media_account(&f, "access_atomic_owner").await;
        let device = DeviceIdentity::from_seed([222; 32]).unwrap();
        let registration = registered(&f, &device, 223).await;
        approved_access(&f, &device, user, &registration, 224).await;
        sqlx::query(refuse_insert)
            .execute(f.db.writer())
            .await
            .unwrap();
        let request = resolve_request(&registration, 223);
        assert!(
            f.service
                .handle(&f.state, &device.public_key(), request.clone())
                .await
                .is_err()
        );
        assert_eq!(counts(&f).await, (0, 0, 0));
        let state: String = sqlx::query_scalar("SELECT State FROM BluefinDeviceAccess WHERE Id=?")
            .bind(registration_id(&registration))
            .fetch_one(f.db.pool())
            .await
            .unwrap();
        assert_eq!(state, "approved");
        sqlx::query("DROP TRIGGER RefuseDeviceAccess")
            .execute(f.db.writer())
            .await
            .unwrap();
        let result = f
            .service
            .handle(&f.state, &device.public_key(), request.clone())
            .await
            .unwrap();
        assert_eq!(result["body"]["state"], "approved");
        assert_eq!(
            f.service
                .handle(&f.state, &device.public_key(), request)
                .await
                .unwrap(),
            result
        );
        assert_eq!(counts(&f).await, (0, 1, 1));
    }
}

use ferrofin_db::entities::{base_items::BaseItemEntity, users::UserEntity};
use ferrofin_model::dto::BaseItemDto;
use ferrofin_traits::{dto::DtoService, library::UserViewManager, options::DtoOptions};

/// This fixture supplies one visible library and checks the actual authenticated
/// owner passed by the protected API. Transport/account/auth policy remain real.
struct AccessLibraryFixture {
    user: std::sync::OnceLock<Uuid>,
}
#[async_trait]
impl UserViewManager for AccessLibraryFixture {
    async fn get_user_views(&self, user: Uuid) -> Result<Vec<BaseItemEntity>, ServiceError> {
        assert_eq!(user, *self.user.get().unwrap());
        Ok(vec![BaseItemEntity {
            id: Uuid::from_bytes([0xab; 16]).to_string(),
            name: Some("Personal movies".into()),
            is_folder: true,
            ..Default::default()
        }])
    }
    async fn get_media_folders(&self) -> Result<Vec<BaseItemEntity>, ServiceError> {
        self.get_user_views(*self.user.get().unwrap()).await
    }
    async fn get_user_root_children(
        &self,
        user: &UserEntity,
    ) -> Result<Vec<BaseItemEntity>, ServiceError> {
        self.get_user_views(Uuid::parse_str(&user.id).unwrap())
            .await
    }
    async fn get_latest_items(
        &self,
        _: &ferrofin_traits::options::LatestItemsQuery,
        _: &DtoOptions,
    ) -> Result<Vec<(Option<BaseItemEntity>, Vec<BaseItemEntity>)>, ServiceError> {
        Ok(vec![])
    }
}
#[async_trait]
impl DtoService for AccessLibraryFixture {
    async fn get_base_item_dto(
        &self,
        item: &BaseItemEntity,
        _: &DtoOptions,
        user: Option<&UserEntity>,
        _: Option<Uuid>,
    ) -> Result<BaseItemDto, ServiceError> {
        assert_eq!(
            Uuid::parse_str(&user.expect("authenticated library viewer").id).unwrap(),
            *self.user.get().unwrap()
        );
        Ok(BaseItemDto {
            id: Uuid::parse_str(&item.id).unwrap(),
            name: item.name.clone(),
            is_folder: Some(item.is_folder),
            ..Default::default()
        })
    }
    async fn get_base_item_dtos(
        &self,
        items: &[BaseItemEntity],
        options: &DtoOptions,
        user: Option<&UserEntity>,
        owner: Option<Uuid>,
        _: bool,
    ) -> Result<Vec<BaseItemDto>, ServiceError> {
        let mut values = Vec::new();
        for item in items {
            values.push(self.get_base_item_dto(item, options, user, owner).await?);
        }
        Ok(values)
    }
}

fn paired_peer(identity: &DeviceIdentity) -> bluefin_mesh_connect::device_link::Peer {
    bluefin_mesh_connect::device_link::Peer {
        endpoint_id: identity.listener_endpoint_id().unwrap(),
        certificate_sha256: identity.certificate_sha256(),
    }
}

async fn protected_get(
    client: &PqcEndpoint,
    address: &ServerAddress,
    session: &str,
    path: &str,
) -> (u64, Value) {
    let connection = client.connect_server(address).await.unwrap();
    authorized_get(connection, session, path).await
}

async fn authorized_get(
    mut connection: bluefin_mesh_connect::native::PqcConnection,
    session: &str,
    path: &str,
) -> (u64, Value) {
    connection
        .send(&json!({"version":1,"body":{
            "type":"control","session_id":session,"binding":connection.binding(),
            "request":{"method":"GET","path":path,"headers":[],"body":[]}
        }}))
        .await
        .unwrap();
    let head: Value = connection.receive().await.unwrap();
    assert_eq!(head["body"]["type"], "response_head", "{head}");
    let status = head["body"]["status"].as_u64().unwrap();
    let mut bytes = Vec::new();
    loop {
        let frame: Value = connection.receive().await.unwrap();
        if frame["body"]["type"] == "response_end" {
            break;
        }
        assert_eq!(frame["body"]["type"], "response_chunk", "{frame}");
        bytes.extend(serde_json::from_value::<Vec<u8>>(frame["body"]["bytes"].clone()).unwrap());
    }
    connection.close().await;
    (status, serde_json::from_slice(&bytes).unwrap())
}

#[tokio::test]
async fn mesh_device_access_paired_handoff_opens_library_after_authorizer_closes() {
    use bluefin_mesh_connect::{
        library_link::{LibraryRoute, Registration},
        native::{
            RelayPolicy,
            library_link::{LibraryLinkHost, exchange},
        },
    };

    let mut f = Fixture::new().await;
    let (server, address) = configure_real_mesh_router(&mut f).await;
    let user = media_account(&f, "paired_library_owner").await;
    let library = Arc::new(AccessLibraryFixture {
        user: Default::default(),
    });
    let mut inner = (*f.state).clone();
    inner.user_views = library.clone();
    inner.dto = library.clone();
    f.state = AppState::from_inner(inner).with_mesh_accounts(f.service.clone());
    let (stop, stopping) = tokio::sync::watch::channel(false);
    let state = f.state.clone();
    let task = tokio::spawn(async move {
        let receipt = crate::mesh_transport::run(
            server,
            state.clone(),
            crate::create_router(state),
            stopping,
        )
        .await
        .unwrap();
        assert!(receipt.endpoint_closed);
    });
    let wire = Wire {
        f,
        address,
        stop,
        task,
    };

    let authorizer_pair = DeviceIdentity::from_seed([225; 32]).unwrap();
    let receiver_pair = DeviceIdentity::from_seed([226; 32]).unwrap();
    let enrollment = DeviceIdentity::from_seed([227; 32]).unwrap();
    assert_ne!(receiver_pair.public_key(), enrollment.public_key());
    let route = LibraryRoute::new(
        wire.address.clone(),
        user.simple().to_string(),
        "NAS library".into(),
    )
    .unwrap();
    let host = LibraryLinkHost::start(
        &authorizer_pair,
        "127.0.0.1:0".parse().unwrap(),
        vec![],
        vec![paired_peer(&receiver_pair)],
        vec![route.clone()],
    )
    .await
    .unwrap();

    // Only the confirmed peer route establishes the pinned NAS destination.
    let offered = exchange(
        &receiver_pair,
        &enrollment,
        RelayPolicy::direct_only(),
        paired_peer(&authorizer_pair),
        host.address().clone(),
        vec![],
    )
    .await
    .unwrap();
    assert_eq!(offered.routes.len(), 1);
    assert_eq!(offered.routes[0].route_id, route.route_id);
    assert_eq!(offered.routes[0].user_id, user.simple().to_string());
    let receiver = PqcEndpoint::client(&enrollment).await.unwrap();
    let registered = wire
        .request(&receiver, &register_request(228, "Portable library"))
        .await;
    assert_eq!(registered["body"]["type"], "device_access_registered");
    let registration = Registration {
        route_id: offered.routes[0].route_id.clone(),
        request_id: hex(&[228; 32]),
        registration_id: hex(&registration_id(&registered)),
    };
    let delivered = exchange(
        &receiver_pair,
        &enrollment,
        RelayPolicy::direct_only(),
        paired_peer(&authorizer_pair),
        host.address().clone(),
        vec![registration.clone()],
    )
    .await
    .unwrap();
    assert_eq!(
        delivered.acknowledged,
        vec![registration.registration_id.clone()]
    );
    receiver.close().await;

    let notices = host.notices().unwrap();
    assert_eq!(notices.len(), 1);
    let notice = &notices[0];
    assert_eq!(notice.peer, paired_peer(&receiver_pair));
    assert_eq!(
        notice.recipient_fingerprint,
        hex(&digest(&enrollment.public_key()))
    );
    assert_ne!(
        notice.recipient_fingerprint,
        hex(&digest(&receiver_pair.public_key()))
    );
    assert_eq!(notice.route.route_id, route.route_id);
    assert_eq!(notice.route.user_id, user.simple().to_string());
    let approved = post_json(
        router(&wire.f, Some(auth(&wire.f, user, false).await)),
        APPROVE,
        json!({"registrationId":notice.registration_id,
            "requestId":hex(&[229;32]),"recipientFingerprint":notice.recipient_fingerprint}),
    )
    .await;
    assert_eq!(approved.0, StatusCode::OK, "{}", approved.1);
    host.acknowledge(&[notice.registration_id.clone()]).unwrap();
    host.retire().await;
    assert_eq!(counts(&wire.f).await, (0, 0, 0));

    // Both pairing and authorizer endpoints are gone. The receiver obtains and
    // uses its own grant directly from the NAS with its account identity.
    let resumed = PqcEndpoint::client(&enrollment).await.unwrap();
    let resolve = resolve_request(&registered, 228);
    let accepted = wire.request(&resumed, &resolve).await;
    assert_eq!(accepted["body"]["state"], "approved", "{accepted}");
    assert_eq!(
        accepted["body"]["session"]["userId"],
        user.simple().to_string()
    );
    let session = accepted["body"]["session"]["id"].as_str().unwrap();
    // The existing fixture uses a synthetic server-only bearer; account policy,
    // PQ authentication, enrollment, and the normal API auth context are real.
    let viewer = wire.f.service.session_viewer(&wire.f.state, session, user)
        .await.unwrap().unwrap();
    assert_ne!(viewer.user, user);
    library.user.set(viewer.user).unwrap();
    assert!(wire.f.service.library_read_only(session).await.unwrap());
    mesh_test_bearer(&wire.f, session).await;
    let me = protected_get(&resumed, &wire.address, session, "/Users/Me").await;
    assert_eq!(me.0, 200, "{}", me.1);
    assert_eq!(me.1["Id"], user.simple().to_string());
    assert_ne!(me.1["Name"], "paired_library_owner");
    assert_eq!(me.1["BluefinViewerCheck"], 1);
    assert_eq!(me.1["Policy"]["IsAdministrator"], false);
    let views = protected_get(
        &resumed,
        &wire.address,
        session,
        &format!("/Users/{}/Views", user.simple()),
    )
    .await;
    assert_eq!(views.0, 200, "{}", views.1);
    assert_eq!(views.1["Items"][0]["Name"], "Personal movies");
    assert_eq!(
        views.1["Items"][0]["Id"],
        Uuid::from_bytes([0xab; 16]).simple().to_string()
    );
    assert!(
        !serde_json::to_string(&(me, views))
            .unwrap()
            .contains("synthetic-revocation-bearer-only")
    );
    assert_eq!(wire.request(&resumed, &resolve).await, accepted);
    assert_eq!(counts(&wire.f).await, (0, 1, 1));
    resumed.close().await;
    wire.stop().await;
}

#[tokio::test]
async fn mesh_device_access_only_unapproved_expiry_is_renewable() {
    let f = Fixture::new().await;
    let device = DeviceIdentity::from_seed([91; 32]).unwrap();
    let pending = registered(&f, &device, 92).await;
    sqlx::query("UPDATE BluefinDeviceAccess SET Expires=? WHERE Id=?")
        .bind(now() - 1)
        .bind(registration_id(&pending))
        .execute(f.db.writer())
        .await
        .unwrap();
    let result = f
        .service
        .handle(
            &f.state,
            &device.public_key(),
            resolve_request(&pending, 92),
        )
        .await
        .unwrap();
    assert_eq!(result["body"]["state"], "expired");
    assert!(result["body"].get("session").is_none());
    let renewed = registered(&f, &device, 93).await;
    assert_ne!(registration_id(&pending), registration_id(&renewed));
    assert_eq!(counts(&f).await, (0, 0, 0));
}

#[tokio::test]
async fn mesh_device_access_nas_pairing_commits_selected_account_approval_before_final_receipt() {
    use crate::handlers::bluefin_device_links;
    use bluefin_mesh_connect::{
        library_link::Registration,
        native::{
            RelayPolicy,
            device_link::{ClaimAction, ClaimState, claim},
            library_link::exchange,
        },
    };
    tokio::time::timeout(std::time::Duration::from_secs(45), async {
        let f = Fixture::new().await;
        let user = media_account(&f, "selected_nas_library_owner").await;
        let state = f.state.clone().with_mesh_accounts(f.service.clone());
        let issuer = DeviceIdentity::from_seed([101; 32]).unwrap();
        let receiver = DeviceIdentity::from_seed([102; 32]).unwrap();
        let enrollment = DeviceIdentity::from_seed([103; 32]).unwrap();
        let bind = "127.0.0.1:0".parse().unwrap();
        let links = bluefin_device_links::Service::open(f.db.clone(), issuer.clone(), bind, vec![])
            .await
            .unwrap();
        let (stop, stopping) = tokio::sync::watch::channel(false);
        let running = links.clone();
        let worker_state = state.clone();
        let worker = tokio::spawn(async move {
            running
                .run_with_library(worker_state, Some(user), stopping)
                .await;
        });
        let view = serde_json::to_value(
            links
                .clone()
                .issue_local_library(state.clone(), user, 120)
                .await
                .unwrap(),
        )
        .unwrap();
        let invitation =
            bluefin_mesh_connect::ConnectInvite::parse(view["code"].as_str().unwrap()).unwrap();
        let request = [104; 16];
        assert_eq!(
            claim(
                &invitation,
                &receiver,
                RelayPolicy::direct_only(),
                request,
                ClaimAction::Prepare
            )
            .await
            .unwrap()
            .0,
            ClaimState::Prepared
        );
        assert_eq!(
            claim(
                &invitation,
                &receiver,
                RelayPolicy::direct_only(),
                request,
                ClaimAction::Confirm
            )
            .await
            .unwrap()
            .0,
            ClaimState::Pending
        );
        let peer = paired_peer(&issuer);
        let offered = loop {
            if let Ok(Ok(offered)) = tokio::time::timeout(
                std::time::Duration::from_secs(3),
                exchange(
                    &receiver,
                    &enrollment,
                    RelayPolicy::direct_only(),
                    peer,
                    invitation.server_address(),
                    vec![],
                ),
            )
            .await
            {
                if !offered.routes.is_empty() {
                    break offered;
                }
            }
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        };
        assert_eq!(offered.routes.len(), 1);
        assert_eq!(offered.routes[0].user_id, user.simple().to_string());
        assert_eq!(
            claim(
                &invitation,
                &receiver,
                RelayPolicy::direct_only(),
                request,
                ClaimAction::Confirm
            )
            .await
            .unwrap()
            .0,
            ClaimState::Pending,
            "device pairing must not finish before the selected library is durably approved"
        );
        let registration = registered(&f, &enrollment, 105).await;
        exchange(
            &receiver,
            &enrollment,
            RelayPolicy::direct_only(),
            peer,
            invitation.server_address(),
            vec![Registration {
                route_id: offered.routes[0].route_id.clone(),
                request_id: hex(&[105; 32]),
                registration_id: hex(&registration_id(&registration)),
            }],
        )
        .await
        .unwrap();
        loop {
            if claim(
                &invitation,
                &receiver,
                RelayPolicy::direct_only(),
                request,
                ClaimAction::Confirm,
            )
            .await
            .unwrap()
            .0 == ClaimState::Confirmed
            {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        }
        let approved: String =
            sqlx::query_scalar("SELECT State FROM BluefinDeviceAccess WHERE Id=?")
                .bind(registration_id(&registration))
                .fetch_one(f.db.pool())
                .await
                .unwrap();
        assert_eq!(approved, "approved");
        assert_eq!(
            counts(&f).await,
            (0, 0, 0),
            "the authorizer has not copied or created a receiver session"
        );
        stop.send_replace(true);
        worker.await.unwrap();
        drop(links);
        let links = bluefin_device_links::Service::open(f.db.clone(), issuer, bind, vec![])
            .await
            .unwrap();
        let (stop, stopping) = tokio::sync::watch::channel(false);
        let running = links.clone();
        let worker = tokio::spawn(async move {
            running.run_with_library(state, Some(user), stopping).await;
        });
        assert_eq!(
            claim(
                &invitation,
                &receiver,
                RelayPolicy::direct_only(),
                request,
                ClaimAction::Acknowledge
            )
            .await
            .unwrap()
            .0,
            ClaimState::Confirmed
        );
        let request = resolve_request(&registration, 105);
        let result = f
            .service
            .handle(&f.state, &enrollment.public_key(), request.clone())
            .await
            .unwrap();
        assert_eq!(result["body"]["state"], "approved");
        assert_eq!(
            result["body"]["session"]["userId"],
            user.simple().to_string()
        );
        assert_eq!(
            f.service
                .handle(&f.state, &enrollment.public_key(), request)
                .await
                .unwrap(),
            result
        );
        assert_eq!(counts(&f).await, (0, 1, 1));
        stop.send_replace(true);
        worker.await.unwrap();
    })
    .await
    .expect("one NAS device pairing must finish its selected library and survive restart");
}

#[tokio::test]
async fn mesh_device_access_nas_handoff_does_not_switch_to_a_new_local_account() {
    use crate::handlers::bluefin_device_links;
    let f = Fixture::new().await;
    let original = media_account(&f, "original_local_owner").await;
    let changed = media_account(&f, "replacement_local_owner").await;
    let state = f.state.clone().with_mesh_accounts(f.service.clone());
    let issuer = DeviceIdentity::from_seed([106; 32]).unwrap();
    let links = bluefin_device_links::Service::open(
        f.db.clone(),
        issuer,
        "127.0.0.1:0".parse().unwrap(),
        vec![],
    )
    .await
    .unwrap();
    links
        .clone()
        .issue_local_library(state.clone(), original, 60)
        .await
        .unwrap();
    let (stop, stopping) = tokio::sync::watch::channel(false);
    let running = links.clone();
    let worker = tokio::spawn(async move {
        running
            .run_with_library(state, Some(changed), stopping)
            .await;
    });
    tokio::time::timeout(std::time::Duration::from_secs(5), async {
        loop {
            let saved: String =
                sqlx::query_scalar("SELECT Peers FROM BluefinDeviceLinkState WHERE Id=1")
                    .fetch_one(f.db.pool())
                    .await
                    .unwrap();
            let saved: Value = serde_json::from_str(&saved).unwrap();
            if saved["library_handoffs"][0]["removed"] == true {
                assert_eq!(
                    saved["library_handoffs"][0]["account"],
                    original.to_string()
                );
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("an original intent is removed rather than transferred to a replacement account");
    assert_eq!(counts(&f).await, (0, 0, 0));
    stop.send_replace(true);
    worker.await.unwrap();
}

#[tokio::test]
async fn mesh_device_access_withdrawal_closes_only_the_selected_viewer_and_keeps_history() {
    use ferrofin_core::{
        device_manager::FerrofinDeviceManager, user_data_manager::FerrofinUserDataManager,
    };
    use ferrofin_model::dto::UpdateUserItemDataDto;
    use ferrofin_traits::library::UserDataManager;

    let mut f = Fixture::file_backed().await;
    let mut inner = (*f.state).clone();
    inner.devices = Arc::new(FerrofinDeviceManager::new(f.db.clone()));
    f.state = AppState::from_inner(inner);
    let owner = media_account(&f, "history_sponsor").await;
    let history = FerrofinUserDataManager::new(f.db.clone(), f.state.config.clone());
    let (music, tv) = (Uuid::new_v4(), Uuid::new_v4());
    seed_collection(&f.db, music, "music").await;
    seed_collection(&f.db, tv, "tvshows").await;
    let (movie, song, episode) = (Uuid::new_v4(), Uuid::new_v4(), Uuid::new_v4());
    for (item, folder, kind) in [
        (movie, MOVIES, "Movies.Movie"),
        (song, music, "Audio.Audio"),
        (episode, tv, "TV.Episode"),
    ] {
        sqlx::query(
            "INSERT INTO BaseItems(Id,ParentId,Name,Type,RunTimeTicks,IsFolder,IsInMixedFolder,IsLocked,IsMovie,IsRepeat,IsSeries,IsVirtualItem)
             VALUES(?,?,'Synthetic',?,36000000000,0,0,0,?,0,0,0)",
        ).bind(guid_to_db(item)).bind(guid_to_db(folder))
            .bind(format!("MediaBrowser.Controller.Entities.{kind}")).bind(item == movie)
            .execute(f.db.writer()).await.unwrap();
        history.record_playback_start(owner, item).await.unwrap();
    }

    // A and C share the same movie. All three guests play the same song.
    let guests = [(); 3].map(|_| DeviceIdentity::generate().unwrap());
    let app = router(&f, Some(auth(&f, owner, false).await));
    let mut grants = Vec::new();
    let mut principals = std::collections::HashSet::from([owner]);
    for (guest, folder, item) in [
        (0, MOVIES, movie),
        (0, music, song),
        (1, music, song),
        (2, MOVIES, movie),
        (2, music, song),
        (2, tv, episode),
    ] {
        let device = &guests[guest];
        let peer = device.public_key();
        let id = 10 + 3 * u8::try_from(grants.len()).unwrap();
        let request = registered(&f, device, id).await;
        let mut input = approval_input(&request, device, id + 1);
        input["folderId"] = json!(folder);
        assert_eq!(
            post_json(app.clone(), APPROVE, input.clone()).await.0,
            StatusCode::OK
        );
        let reply = f
            .service
            .handle(&f.state, &peer, resolve_request(&request, id + 2))
            .await
            .unwrap();
        let session = reply["body"]["session"]["id"].as_str().unwrap().to_owned();
        let viewer = f
            .service
            .session_viewer(&f.state, &session, owner)
            .await
            .unwrap()
            .unwrap();
        assert_eq!((viewer.library, viewer.folder), (owner, folder));
        assert!(principals.insert(viewer.user));
        let choices = f.service.local_folder_choices(viewer.user).await.unwrap();
        assert_eq!(choices["libraries"].as_array().unwrap().len(), 1);
        assert_eq!(choices["libraries"][0]["folderId"], json!(folder));
        let stamp = chrono::Utc::now().to_rfc3339();
        sqlx::query("INSERT INTO Devices(AccessToken,AppName,AppVersion,DateCreated,DateLastActivity,DateModified,DeviceId,DeviceName,IsActive,UserId)
            VALUES(?,'Bluefin','1',?,?,?,?,'Test',1,?)")
            .bind(format!("synthetic-history-{id}")).bind(&stamp).bind(&stamp).bind(&stamp)
            .bind(format!("bluefin-mesh:{session}")).bind(guid_to_db(viewer.user))
            .execute(f.db.writer()).await.unwrap();
        let admitted = f
            .service
            .authorization(&f.state, &peer, &session, "test")
            .await
            .unwrap();
        let principal = admitted.viewer.unwrap().user;
        assert_eq!(principal, viewer.user);
        f.service
            .authorize_stream_part(&peer, &session, &admitted)
            .await
            .unwrap();
        f.sessions.add(&session, principal, &admitted.device_id);
        let count = i32::try_from(guest).unwrap() + 2;
        for _ in 0..count {
            history
                .record_playback_start(principal, item)
                .await
                .unwrap();
        }
        // Songs track plays but have no resume position. Videos keep progress.
        let ticks = if item == song {
            0
        } else {
            i64::from(count) * 3_600_000_000
        };
        if ticks > 0 {
            let progress = UpdateUserItemDataDto {
                playback_position_ticks: Some(ticks),
                ..Default::default()
            };
            history
                .save_user_data(principal, item, &progress)
                .await
                .unwrap();
        }
        grants.push((peer, session, admitted, input, item, count, ticks));
    }

    // The privileged session lookup can return another account on this device.
    let (_, target, selected, input, ..) = &grants[0];
    f.sessions.add("sponsor", owner, &selected.device_id);
    let withdraw = "/Bluefin/Accounts/Mesh/DeviceAccess/Withdraw";
    let removed = post_json(app, withdraw, input.clone()).await;
    assert_eq!(removed.0, StatusCode::OK);
    assert_eq!(removed.1["state"], "removed");
    assert_eq!(
        (f.sessions.contains("sponsor"), f.sessions.contains(target)),
        (true, false)
    );
    assert_eq!(f.sessions.close_attempts(), [target.as_str()]);
    for (peer, session, admitted, ..) in &grants {
        let live = session != target;
        assert_eq!(f.sessions.contains(session), live);
        assert_eq!(
            f.service
                .authorize_stream_part(peer, session, admitted)
                .await
                .is_ok(),
            live
        );
    }
    drop(history);
    reopened(&mut f).await;
    let history = FerrofinUserDataManager::new(f.db.clone(), f.state.config.clone());
    for (peer, session, admitted, _, item, count, ticks) in &grants {
        let live = session != target;
        let renewed = f
            .service
            .authorization(&f.state, peer, session, "test")
            .await;
        assert_eq!(renewed.is_ok(), live);
        let principal = admitted.viewer.unwrap().user;
        if let Ok(auth) = renewed {
            assert_eq!(auth.viewer.unwrap().user, principal);
        }
        let saved = history
            .get_user_data_dto(*item, principal)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(
            (saved.play_count, saved.playback_position_ticks),
            (*count, *ticks)
        );
        let sponsor = history
            .get_user_data_dto(*item, owner)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(
            (sponsor.play_count, sponsor.playback_position_ticks),
            (1, 0)
        );
    }
}

#[tokio::test]
async fn mesh_device_access_withdrawal_wins_before_approval_and_revokes_consumed_grants() {
    const WITHDRAW: &str = "/Bluefin/Accounts/Mesh/DeviceAccess/Withdraw";
    let f = Fixture::new().await;
    let owner = media_account(&f, "withdrawal_owner").await;
    let other = media_account(&f, "withdrawal_other").await;
    for (key, stage) in [(141u8, 0), (151u8, 1), (161u8, 2)] {
        let device = DeviceIdentity::from_seed([key; 32]).unwrap();
        let registered = registered(&f, &device, key).await;
        let input = approval_input(&registered, &device, key + 1);
        if stage > 0 {
            approved_access(&f, &device, owner, &registered, key + 1).await;
        }
        let resolve = resolve_request(&registered, key + 2);
        if stage == 2 {
            let granted = f
                .service
                .handle(&f.state, &device.public_key(), resolve.clone())
                .await
                .unwrap();
            assert_eq!(granted["body"]["state"], "approved");
        }
        if stage > 0 {
            let denied = post_json(
                router(&f, Some(auth(&f, other, false).await)),
                WITHDRAW,
                input.clone(),
            )
            .await;
            assert_ne!(
                denied.0,
                StatusCode::OK,
                "another account cannot withdraw this grant"
            );
        }
        let first = post_json(
            router(&f, Some(auth(&f, owner, false).await)),
            WITHDRAW,
            input.clone(),
        )
        .await;
        assert_eq!(first.0, StatusCode::OK, "{}", first.1);
        assert_eq!(first.1["state"], "removed");
        let again = post_json(
            router(&f, Some(auth(&f, owner, false).await)),
            WITHDRAW,
            input.clone(),
        )
        .await;
        assert_eq!(again, first);
        let resolved = f
            .service
            .handle(&f.state, &device.public_key(), resolve)
            .await
            .unwrap();
        assert_eq!(resolved["body"]["state"], "denied");
        assert!(resolved["body"].get("session").is_none());
        if stage < 2 {
            let late = post_json(
                router(&f, Some(auth(&f, owner, false).await)),
                APPROVE,
                input,
            )
            .await;
            assert_ne!(
                late.0,
                StatusCode::OK,
                "a late approval must not undo withdrawal"
            );
        }
    }
}

#[tokio::test]
async fn mesh_device_access_nas_first_snapshot_and_original_consent_commit_together() {
    use crate::handlers::bluefin_device_links;
    use bluefin_mesh_connect::native::device_link::DeviceLinkHost;
    for claimant in [false, true] {
        let f = Fixture::new().await;
        let user = media_account(&f, "atomic_local_consent").await;
        let state = f.state.clone().with_mesh_accounts(f.service.clone());
        let identity = DeviceIdentity::from_seed([171 + u8::from(claimant); 32]).unwrap();
        let links = bluefin_device_links::Service::open(
            f.db.clone(),
            identity,
            "127.0.0.1:0".parse().unwrap(),
            vec![],
        )
        .await
        .unwrap();
        // Reject any durable pairing revision lacking the selected account.
        // This catches the crash boundary, rather than just checking final state.
        sqlx::query(
            "CREATE TRIGGER TestPairingRequiresConsent BEFORE UPDATE OF Peers ON BluefinDeviceLinkState
             WHEN (json_type(NEW.Peers,'$.issuer_state')='object'
                OR json_type(NEW.Peers,'$.pending')='object')
              AND json_array_length(NEW.Peers,'$.library_handoffs')=0
             BEGIN SELECT RAISE(ABORT,'pairing persisted without original consent'); END",
        ).execute(f.db.writer()).await.unwrap();
        if claimant {
            let remote_identity = DeviceIdentity::from_seed([173; 32]).unwrap();
            let remote =
                DeviceLinkHost::issue(&remote_identity, "127.0.0.1:0".parse().unwrap(), vec![])
                    .await
                    .unwrap();
            links
                .clone()
                .claim_local_library(state, user, remote.invitation().to_code().unwrap())
                .await
                .unwrap();
            remote.retire().await;
        } else {
            links
                .clone()
                .issue_local_library(state, user, 60)
                .await
                .unwrap();
        }
        let encoded: String =
            sqlx::query_scalar("SELECT Peers FROM BluefinDeviceLinkState WHERE Id=1")
                .fetch_one(f.db.pool())
                .await
                .unwrap();
        let saved: Value = serde_json::from_str(&encoded).unwrap();
        assert_eq!(saved["library_handoffs"].as_array().unwrap().len(), 1);
        assert_eq!(saved["library_handoffs"][0]["account"], user.to_string());
        let (_, stopped) = tokio::sync::watch::channel(true);
        links.run(stopped).await;
    }
}

#[tokio::test]
async fn mesh_device_access_nas_restarts_with_superseded_approval_cancellation() {
    use crate::handlers::bluefin_device_links;
    use bluefin_mesh_connect::library_link::RegistrationNotice;
    let f = Fixture::new().await;
    let user = media_account(&f, "superseded_local_consent").await;
    let state = f.state.clone().with_mesh_accounts(f.service.clone());
    let identity = DeviceIdentity::from_seed([174; 32]).unwrap();
    let receiver = DeviceIdentity::from_seed([175; 32]).unwrap();
    let enrollment = DeviceIdentity::from_seed([176; 32]).unwrap();
    let previous = registered(&f, &enrollment, 177).await;
    approved_access(&f, &enrollment, user, &previous, 178).await;
    let old_resolve = resolve_request(&previous, 179);
    assert_eq!(
        f.service
            .handle(&f.state, &enrollment.public_key(), old_resolve.clone())
            .await
            .unwrap()["body"]["state"],
        "approved"
    );
    let replacement = registered(&f, &enrollment, 180).await;
    let route = f.service.local_library_route(&state, user).await.unwrap();
    let peer = paired_peer(&receiver);
    let notice = |registration: &Value, request: u8| RegistrationNotice {
        peer,
        route: route.clone(),
        registration_id: hex(&registration_id(registration)),
        request_id: hex(&[request; 32]),
        recipient_fingerprint: hex(&digest(&enrollment.public_key())),
    };
    let initial = bluefin_device_links::Service::open(
        f.db.clone(),
        identity.clone(),
        "127.0.0.1:0".parse().unwrap(),
        vec![],
    )
    .await
    .unwrap();
    drop(initial);
    // Recover after cancellation was saved, while the old approved outcome was
    // not yet retired. Neither registration identity may be discarded.
    let saved = json!({
        "issue":null,"peers":[peer],"pending":null,"library_handoffs":[{
            "operation":[181,181,181,181,181,181,181,181,181,181,181,181,181,181,181,181],
            "account":user,"route":route,"peer":peer,
            "notice":notice(&replacement,180),"approvalRequest":hex(&[182;32]),
            "approved":false,"alreadyAvailable":null,"removed":true,"withdrawn":false,
            "superseded":[{"notice":notice(&previous,177),"approvalRequest":hex(&[178;32])}]
        }]
    });
    sqlx::query("UPDATE BluefinDeviceLinkState SET Peers=?,Revision=Revision+1 WHERE Id=1")
        .bind(saved.to_string())
        .execute(f.db.writer())
        .await
        .unwrap();
    let links = bluefin_device_links::Service::open(
        f.db.clone(),
        identity,
        "127.0.0.1:0".parse().unwrap(),
        vec![],
    )
    .await
    .unwrap();
    let (stop, stopping) = tokio::sync::watch::channel(false);
    let running = links.clone();
    let worker = tokio::spawn(async move {
        running.run_with_library(state, Some(user), stopping).await;
    });
    tokio::time::timeout(std::time::Duration::from_secs(5), async {
        loop {
            let encoded: String =
                sqlx::query_scalar("SELECT Peers FROM BluefinDeviceLinkState WHERE Id=1")
                    .fetch_one(f.db.pool())
                    .await
                    .unwrap();
            let saved: Value = serde_json::from_str(&encoded).unwrap();
            if saved["library_handoffs"][0]["withdrawn"] == true {
                assert!(
                    saved["library_handoffs"][0]["superseded"]
                        .as_array()
                        .unwrap()
                        .is_empty()
                );
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("original and superseded cancellation must both resume");
    for request in [old_resolve, resolve_request(&replacement, 183)] {
        let response = f
            .service
            .handle(&f.state, &enrollment.public_key(), request)
            .await
            .unwrap();
        assert_eq!(response["body"]["state"], "denied");
        assert!(response["body"].get("session").is_none());
    }
    stop.send_replace(true);
    worker.await.unwrap();
}

#[tokio::test]
async fn mesh_device_access_closing_unconfirmed_nas_code_clears_unbound_library_work() {
    use crate::handlers::bluefin_device_links;
    let f = Fixture::new().await;
    let user = media_account(&f, "canceled_local_consent").await;
    let identity = DeviceIdentity::from_seed([184; 32]).unwrap();
    let links = bluefin_device_links::Service::open(
        f.db.clone(),
        identity,
        "127.0.0.1:0".parse().unwrap(),
        vec![],
    )
    .await
    .unwrap();
    let mut inner = (*f.state).clone();
    inner.auth_service = Arc::new(AccountAuth(auth(&f, user, true).await));
    let state = AppState::from_inner(inner)
        .with_mesh_accounts(f.service.clone())
        .with_device_links(links.clone());
    links
        .clone()
        .issue_local_library(state.clone(), user, 60)
        .await
        .unwrap();
    let closed = post_json(
        bluefin_device_links::routes().with_state(state.clone()),
        "/Bluefin/Connect/Devices",
        json!({"action":"close"}),
    )
    .await;
    assert_eq!(closed.0, StatusCode::OK);
    assert!(closed.1["code"].is_null());
    let (stop, stopping) = tokio::sync::watch::channel(false);
    let running = links.clone();
    let worker = tokio::spawn(async move {
        running.run_with_library(state, Some(user), stopping).await;
    });
    tokio::time::timeout(std::time::Duration::from_secs(5), async {
        loop {
            let encoded: String =
                sqlx::query_scalar("SELECT Peers FROM BluefinDeviceLinkState WHERE Id=1")
                    .fetch_one(f.db.pool())
                    .await
                    .unwrap();
            let saved: Value = serde_json::from_str(&encoded).unwrap();
            if saved["library_handoffs"][0]["withdrawn"] == true {
                assert_eq!(saved["library_handoffs"][0]["removed"], true);
                assert!(saved["issue"].is_null());
                assert!(saved["issuer_state"].is_null());
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("unconfirmed cancellation must not leave permanent pending library work");
    stop.send_replace(true);
    worker.await.unwrap();
    assert_eq!(counts(&f).await, (0, 0, 0));
}

#[tokio::test]
async fn mesh_device_access_onward_grant_is_read_only_and_revoked_with_parent() {
    let f = Fixture::new().await;
    let user = media_account(&f, "delegated_access_owner").await;
    let phone = DeviceIdentity::from_seed([21; 32]).unwrap();
    // An independently enrolled device can approve a share. A library
    // viewer cannot substitute a library handoff for that enrollment.
    let invitation = f.service.issue(&f.state, InviteIntent::DeviceConnect, Some(user), 120)
        .await.unwrap();
    let parent = f.service.handle(&f.state, &phone.public_key(), envelope(Request::DeviceEnroll {
        request_id: [22; 32],
        invitation: ConnectInvite::parse(invitation["code"].as_str().unwrap()).unwrap(),
        device_label: "Enrolled phone".into(),
    })).await.unwrap();
    let parent_id = parent["body"]["session"]["id"].as_str().unwrap();
    let until = now() + 120_000;
    sqlx::query("UPDATE BluefinMeshSessions SET Expires=? WHERE Id=?")
        .bind(until).bind(parent_id).execute(f.db.writer()).await.unwrap();
    let same = registered(&f, &phone, 23).await;
    let self_approval = router(&f, Some(auth(&f, user, false).await))
        .layer(axum::Extension(crate::mesh_transport::GrantParent(parent_id.into())));
    assert!(!post_json(self_approval, APPROVE, approval_input(&same, &phone, 24)).await.0.is_success());
    let browser = DeviceIdentity::from_seed([24;32]).unwrap();
    let request = registered(&f, &browser, 25).await;
    let app = router(&f, Some(auth(&f, user, false).await))
        .layer(axum::Extension(crate::mesh_transport::GrantParent(parent_id.into())));
    let grant = post_json(app, APPROVE, approval_input(&request, &browser, 26)).await;
    assert_eq!(grant.0, StatusCode::OK);
    let child = f.service.handle(&f.state, &browser.public_key(),
        resolve_request(&request, 25)).await.unwrap();
    let child_id = child["body"]["session"]["id"].as_str().unwrap();
    assert_eq!(child["body"]["session"]["expiresAtUnixMs"], until);
    let stored: i64 = sqlx::query_scalar("SELECT Expires FROM BluefinMeshSessions WHERE Id=?")
        .bind(child_id).fetch_one(f.db.pool()).await.unwrap();
    assert_eq!(stored, until);
    assert!(f.service.library_read_only(child_id).await.unwrap());
    assert!(!f.service.library_read_only(parent_id).await.unwrap());
    let other = DeviceIdentity::from_seed([27;32]).unwrap();
    let next = registered(&f, &other, 28).await;
    let second = router(&f, Some(auth(&f, user, false).await))
        .layer(axum::Extension(crate::mesh_transport::GrantParent(child_id.into())));
    assert!(!post_json(second, APPROVE, approval_input(&next, &other, 29)).await.0.is_success());
    sqlx::query("UPDATE BluefinMeshSessions SET Revoked=1 WHERE Id=?")
        .bind(parent_id).execute(f.db.writer()).await.unwrap();
    assert!(sqlx::query_scalar::<_,bool>("SELECT Revoked FROM BluefinMeshSessions WHERE Id=?")
        .bind(child_id).fetch_one(f.db.pool()).await.unwrap());
}

// The session fixture refuses to mint tokens. Provision only the same
// internal viewer record the session manager would write after authentication.
async fn provision_shared_viewer(
    f: &Fixture,
    device: &DeviceIdentity,
    owner: Uuid,
) -> (String, viewer::Viewer, Value) {
    let request = registered(f, device, 191).await;
    approved_access(f, device, owner, &request, 192).await;
    let result = f
        .service
        .handle(
            &f.state,
            &device.public_key(),
            resolve_request(&request, 191),
        )
        .await
        .unwrap();
    let session = result["body"]["session"]["id"].as_str().unwrap();
    let peer = paired_peer(device);
    let profile = json!({"peers":[peer],"library_handoffs":[{
        "peer":peer,"approved":true,"removed":false,"withdrawn":false,
        "notice":{"registrationId":hex(&registration_id(&request))}
    }]});
    sqlx::query("INSERT INTO BluefinDeviceLinkState(Id,Endpoint,Revision,Peers) VALUES(1,?,0,?)")
        .bind(vec![1u8; 32])
        .bind(profile.to_string())
        .execute(f.db.writer())
        .await
        .unwrap();
    let viewer = f
        .service
        .session_viewer(&f.state, session, owner)
        .await
        .unwrap()
        .unwrap();
    assert_ne!(viewer.user, owner);
    assert!(!viewer.requests && !viewer.storage && !viewer.friend_access);
    assert_eq!(
        f.service
            .session_viewer(&f.state, session, owner)
            .await
            .unwrap()
            .unwrap()
            .user,
        viewer.user
    );
    let stamp = chrono::Utc::now().to_rfc3339();
    for user in [owner, viewer.user] {
        let mint=sqlx::query("INSERT INTO Devices(AccessToken,AppName,AppVersion,DateCreated,DateLastActivity,DateModified,DeviceId,DeviceName,IsActive,UserId)
            VALUES('synthetic-viewer-token','Bluefin','1',?,?,?,?,'Test',1,?)")
            .bind(&stamp).bind(&stamp).bind(&stamp).bind(format!("bluefin-mesh:{session}"))
            .bind(guid_to_db(user)).execute(f.db.writer()).await;
        assert_eq!(mint.is_ok(), user == viewer.user);
    }
    (session.to_owned(), viewer, profile)
}

#[tokio::test]
async fn mesh_shared_viewer_identity_requires_proof_and_preserves_the_library_route() {
    let mut f = Fixture::new().await;
    let (server, address) = configure_real_mesh_router(&mut f).await;
    let owner = media_account(&f, "library_user").await;
    let device = DeviceIdentity::generate().unwrap();
    let (active, viewer, profile) = provision_shared_viewer(&f, &device, owner).await;
    let session = active.as_str();
    let principal = guid_to_db(viewer.user);
    let key = DeviceIdentity::from_seed([193; 32]).unwrap();
    let public = key.public_key();
    let verifier = digest(&public);
    sqlx::query(
        "INSERT INTO BluefinPasskeyLibraries(SessionId,Listener,Verifier,Sealed) VALUES(?,?,?,?)",
    )
    .bind(session)
    .bind(vec![14u8; 32])
    .bind(verifier.as_slice())
    .bind("a".repeat(100))
    .execute(f.db.writer())
    .await
    .unwrap();
    assert!(
        f.service.local_profiles(owner, None).await.unwrap()["profiles"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    let library = Arc::new(AccessLibraryFixture { user: viewer.user.into() });
    let mut inner = (*f.state).clone();
    inner.user_views = library.clone();
    inner.dto = library;
    let state = AppState::from_inner(inner).with_mesh_accounts(f.service.clone());
    let (stop, stopping) = tokio::sync::watch::channel(false);
    let task = tokio::spawn(async move {
        crate::mesh_transport::run(server, state.clone(), crate::create_router(state), stopping)
            .await
            .unwrap();
    });
    let client = PqcEndpoint::client(&device).await.unwrap();
    let me = protected_get(&client, &address, session, "/Users/Me").await;
    assert_eq!(me.0, 200);
    assert_eq!(me.1["Id"], owner.simple().to_string());
    assert_ne!(me.1["Name"], "library_user");
    assert_eq!(me.1["BluefinViewerCheck"], 1);
    assert_eq!(me.1["Policy"]["IsAdministrator"], false);
    let views = protected_get(&client, &address, session, &format!("/Users/{owner}/Views")).await;
    assert_eq!(views.0, 200);
    assert_eq!(views.1["Items"][0]["Name"], "Personal movies");
    let mut channel = client.connect_server(&address).await.unwrap();
    let command = r#"{"op":"account"}"#;
    let binding = channel.binding();
    let payload = format!(
        "bluefin/storage/1\n{}\n{session}\n0\n{command}",
        hex(&binding)
    );
    let proof = key.sign(payload.as_bytes()).unwrap();
    channel.send(&json!({"version":1,"body":{"type":"managed_storage","binding":binding,"session":session,
        "length":0,"command":command,"key":public,"signature":proof}})).await.unwrap();
    let verified: Value = channel.receive().await.unwrap();
    assert_eq!(verified["confirmed"], true);
    channel.close().await;
    let known: String =
        sqlx::query_scalar("SELECT ViewerId FROM BluefinPasskeyViewers WHERE Verifier=?")
            .bind(verifier.as_slice())
            .fetch_one(f.db.pool())
            .await
            .unwrap();
    assert_eq!(known, principal);
    let profiles = f.service.local_profiles(owner, None).await.unwrap();
    let label = profiles["profiles"][0]["account"].as_str().unwrap();
    assert!(
        f.service
            .local_profiles(owner, Some("other"))
            .await
            .is_err()
    );
    assert!(
        f.service
            .prove_viewer(session, &device.public_key(), &[55; 32])
            .await
            .is_err()
    );
    assert!(f.service.local_profiles(owner, Some(label)).await.is_err());
    let restored = f
        .service
        .session_viewer(&f.state, session, owner)
        .await
        .unwrap()
        .unwrap();
    assert_ne!(restored.user, owner);
    assert_eq!(guid_to_db(restored.user), principal);
    // A verified passkey and an introduction do not enlarge a share.
    let phone = paired_peer(&DeviceIdentity::from_seed([194; 32]).unwrap());
    let mut via_phone = profile.clone();
    via_phone["peers"] = json!([phone]);
    via_phone["library_handoffs"][0]["introducedBy"] = json!(phone);
    via_phone["library_handoffs"][0]["resources"] = json!(true);
    let db = &f.db;
    let set_profile = |value: Value| {
        async move {
            sqlx::query("UPDATE BluefinDeviceLinkState SET Peers=? WHERE Id=1")
                .bind(value.to_string()).execute(db.writer()).await.unwrap();
        }
    };
    set_profile(via_phone.clone()).await;
    assert!(f.service.library_read_only(session).await.unwrap());
    sqlx::query("UPDATE BluefinSessionViewers SET VerifiedKey=NULL WHERE SessionId=?")
        .bind(session).execute(f.db.writer()).await.unwrap();
    f.service.prove_viewer(session, &device.public_key(), &verifier).await.unwrap();
    assert!(f.service.library_read_only(session).await.unwrap());
    sqlx::query("UPDATE BluefinPasskeyViewers SET ViewerId=? WHERE Verifier=?")
        .bind(guid_to_db(owner))
        .bind(verifier.as_slice())
        .execute(f.db.writer())
        .await
        .unwrap();
    assert!(
        f.service
            .prove_viewer(session, &device.public_key(), &verifier)
            .await
            .is_err()
    );
    assert_eq!(
        f.service
            .session_viewer(&f.state, session, owner)
            .await
            .unwrap()
            .unwrap()
            .user,
        restored.user
    );
    via_phone["library_handoffs"][0]["resources"] = json!(false);
    set_profile(via_phone.clone()).await;
    assert!(f.service.library_read_only(session).await.unwrap());
    via_phone["library_handoffs"][0]["withdrawn"] = json!(true);
    set_profile(via_phone).await;
    assert!(f.service.library_read_only(session).await.is_err());
    client.close().await;
    stop.send(true).unwrap();
    task.await.unwrap();
}

async fn assert_folder_policy(f: &Fixture, viewer: Uuid, folder: Uuid) {
    let users = &f.state.users;
    let user = users.get_user_by_id(viewer).await.unwrap().unwrap();
    let policy = users
        .get_user_dto(&user, None)
        .await
        .unwrap()
        .policy
        .unwrap();
    assert_eq!(policy.enabled_folders, [folder]);
    assert!(!policy.enable_all_folders && !policy.is_administrator);
    assert!(!policy.enable_remote_control_of_other_users && !policy.enable_shared_device_control);
}

#[tokio::test]
async fn mesh_device_access_three_recipients_keep_independent_folder_sessions() {
    use ferrofin_core::device_manager::FerrofinDeviceManager;

    let mut f = Fixture::file_backed().await;
    let mut inner = (*f.state).clone();
    inner.devices = Arc::new(FerrofinDeviceManager::new(f.db.clone()));
    f.state = AppState::from_inner(inner);
    let owner = media_account(&f, "folder_sponsor").await;
    let app = router(&f, Some(auth(&f, owner, false).await));
    let [music, tv, photos, files] = std::array::from_fn(|_| Uuid::new_v4());
    for (id, kind) in [
        (music, "music"),
        (tv, "tvshows"),
        (photos, "photos"),
        (files, "files"),
    ] {
        seed_collection(&f.db, id, kind).await;
    }

    // One installation per recipient, one explicit handoff per selected collection.
    let people = [31, 32, 33].map(|seed| DeviceIdentity::from_seed([seed; 32]).unwrap());
    let selections = [
        (0, MOVIES),
        (0, music),
        (1, music),
        (2, MOVIES),
        (2, music),
        (2, tv),
    ];
    let mut sessions = Vec::new();
    let mut viewers = std::collections::HashSet::new();
    for (n, (person, folder)) in selections.into_iter().enumerate() {
        let device = &people[person];
        let peer = device.public_key();
        let id = 10 + 3 * u8::try_from(n).unwrap();
        let request = registered(&f, device, id).await;
        let mut input = approval_input(&request, device, id + 1);
        for private in [photos, files] {
            input["folderId"] = json!(private);
            assert_eq!(
                post_json(app.clone(), APPROVE, input.clone()).await.0,
                StatusCode::FORBIDDEN
            );
        }
        input["folderId"] = json!(folder);
        let (status, grant) = post_json(app.clone(), APPROVE, input.clone()).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(grant["folderId"], guid_to_db(folder));
        let result = f
            .service
            .handle(&f.state, &peer, resolve_request(&request, id + 2))
            .await
            .unwrap();
        let session = result["body"]["session"]["id"].as_str().unwrap().to_owned();
        let viewer = f
            .service
            .session_viewer(&f.state, &session, owner)
            .await
            .unwrap()
            .unwrap();
        assert!(viewer.user != owner && viewers.insert(viewer.user));
        assert_eq!(viewer.folder, folder);
        assert!(!viewer.requests && !viewer.friend_access && !viewer.storage);
        assert_folder_policy(&f, viewer.user, folder).await;
        mesh_test_bearer(&f, &session).await;
        let admitted = f
            .service
            .authorization(&f.state, &peer, &session, "test")
            .await
            .unwrap();
        f.service
            .authorize_stream_part(&peer, &session, &admitted)
            .await
            .unwrap();
        f.sessions.add(&session, viewer.user, &admitted.device_id);
        sessions.push((person, session, admitted, input));
    }

    // The first recipient loses movies only. Playback belongs to the viewer,
    // even though the sponsor authenticated the withdrawal.
    let withdraw = "/Bluefin/Accounts/Mesh/DeviceAccess/Withdraw";
    let (_, first, admitted, input) = &sessions[0];
    f.sessions
        .add("different-account", owner, &admitted.device_id);
    assert_eq!(
        post_json(app, withdraw, input.clone()).await.0,
        StatusCode::OK
    );
    assert_eq!(f.sessions.close_attempts(), [first.as_str()]);
    assert!(f.sessions.contains("different-account"));
    for (person, session, admitted, _) in &sessions {
        let live = session != first;
        assert_eq!(f.sessions.contains(session), live);
        let peer = people[*person].public_key();
        assert_eq!(
            f.service
                .authorize_stream_part(&peer, session, admitted)
                .await
                .is_ok(),
            live
        );
        for (index, device) in people.iter().enumerate() {
            let fresh = f
                .service
                .authorization(&f.state, &device.public_key(), session, "test")
                .await;
            assert_eq!(fresh.is_ok(), live && index == *person);
        }
    }
    assert_eq!(f.sessions.mint_attempts(), 0);
}

#[tokio::test]
async fn mesh_device_access_exact_collection_survives_restart_and_cannot_expand() {
    let mut f = Fixture::file_backed().await;
    let owner = media_account(&f, "collection_sponsor").await;
    let implicit =
        json!({"registrationId":"test","requestId":"test","recipientFingerprint":"test"});
    let (reviewed, frozen) = f
        .service
        .review_folder(owner, &serde_json::to_vec(&implicit).unwrap())
        .await
        .unwrap();
    assert_eq!(reviewed["folderId"], json!(MOVIES));
    assert_eq!(
        serde_json::from_slice::<Value>(&frozen).unwrap()["folderId"],
        json!(MOVIES)
    );
    let music = Uuid::from_bytes([0xac; 16]);
    let photos = Uuid::from_bytes([0xad; 16]);
    seed_collection(&f.db, music, "music").await;
    seed_collection(&f.db, photos, "photos").await;
    let device = DeviceIdentity::from_seed([171; 32]).unwrap();
    let registration = registered(&f, &device, 172).await;
    let app = router(&f, Some(auth(&f, owner, false).await));
    let (status, preview) = post_json(
        app.clone(),
        PREVIEW,
        json!({"shortCode":registration["body"]["short_code"]}),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(preview["libraries"].as_array().unwrap().len(), 2);
    let choices = app
        .clone()
        .oneshot(
            HttpRequest::builder()
                .uri("/Bluefin/Accounts/Mesh/DeviceAccess/Libraries")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(choices.status(), StatusCode::OK);
    let choices: Value =
        serde_json::from_slice(&to_bytes(choices.into_body(), 8192).await.unwrap()).unwrap();
    assert_eq!(choices["libraries"], preview["libraries"]);
    assert!(!preview.to_string().contains("photos"));
    let mut body = approval_input(&registration, &device, 173);
    for invalid in [None, Some(photos), Some(Uuid::new_v4()), Some(Uuid::nil())] {
        body["folderId"] = json!(invalid);
        assert!(
            !post_json(app.clone(), APPROVE, body.clone())
                .await
                .0
                .is_success()
        );
    }
    body["folderId"] = json!(music);
    body["friendAccess"] = json!(true);
    let (_, frozen) = f
        .service
        .review_folder(owner, &serde_json::to_vec(&body).unwrap())
        .await
        .unwrap();
    assert_eq!(
        serde_json::from_slice::<Value>(&frozen).unwrap()["friendAccess"],
        true
    );
    let granted = post_json(app.clone(), APPROVE, body.clone()).await;
    assert_eq!(granted.0, StatusCode::OK, "{}", granted.1);
    assert_eq!(granted.1["folderId"], guid_to_db(music));
    assert_eq!(granted.1["friendAccess"], true);
    assert_eq!(post_json(app.clone(), APPROVE, body.clone()).await, granted);
    body["friendAccess"] = json!(false);
    assert!(
        !post_json(app.clone(), APPROVE, body.clone())
            .await
            .0
            .is_success()
    );
    body["friendAccess"] = json!(true);
    body["folderId"] = json!(MOVIES);
    assert!(!post_json(app.clone(), APPROVE, body).await.0.is_success());
    drop(app);
    assert!(
        sqlx::query("UPDATE BluefinDeviceAccess SET FolderId=? WHERE Id=?")
            .bind(guid_to_db(MOVIES))
            .bind(registration_id(&registration))
            .execute(f.db.writer())
            .await
            .is_err()
    );
    reopened(&mut f).await;
    let peer = device.public_key();
    let resolve = resolve_request(&registration, 174);
    let result = f
        .service
        .handle(&f.state, &peer, resolve.clone())
        .await
        .unwrap();
    let session = result["body"]["session"]["id"].as_str().unwrap();
    let viewer = f
        .service
        .session_viewer(&f.state, session, owner)
        .await
        .unwrap()
        .unwrap();
    assert_ne!(viewer.user, owner);
    let user = f
        .state
        .users
        .get_user_by_id(viewer.user)
        .await
        .unwrap()
        .unwrap();
    let policy = f
        .state
        .users
        .get_user_dto(&user, None)
        .await
        .unwrap()
        .policy
        .unwrap();
    assert_eq!(policy.enabled_folders, vec![music]);
    assert!(viewer.requests && viewer.friend_access && viewer.storage);
    assert!(f.service.library_read_only(session).await.unwrap());
    assert!(
        !policy.is_administrator
            && !policy.enable_remote_control_of_other_users
            && !policy.enable_shared_device_control
            && !policy.enable_content_downloading
            && !policy.enable_media_conversion
            && !policy.enable_public_sharing
    );
    let reload = f
        .service
        .session_viewer(&f.state, session, owner)
        .await
        .unwrap()
        .unwrap();
    assert!(reload.requests && reload.friend_access && reload.storage);
    assert!(
        !policy.enable_all_folders && !policy.enable_all_channels && !policy.enable_live_tv_access
    );
    // Exercise the production visibility engine, including direct item IDs.
    let items = Arc::new(ferrofin_core::item_repository::FerrofinItemRepository::new(
        f.db.clone(),
        Arc::new(ferrofin_core::item_type_lookup::ItemTypeLookup::new()),
    ));
    let visibility = ferrofin_core::item_visibility::ItemVisibility::new(
        f.db.clone(),
        items,
        Arc::new(ferrofin_core::localization_manager::LocalizationManager::new("US")),
        f.directory.path().to_string_lossy().into_owned(),
    );
    for (parent, allowed) in [
        (Some(music), true),
        (Some(MOVIES), false),
        (Some(photos), false),
        (None, false),
    ] {
        let item = Uuid::new_v4();
        sqlx::query(
            "INSERT INTO BaseItems(Id,ParentId,Name,Type,IsFolder,IsInMixedFolder,IsLocked,IsMovie,IsRepeat,IsSeries,IsVirtualItem)
             VALUES(?,?,'Synthetic','MediaBrowser.Controller.Entities.Audio.Audio',0,0,0,0,0,0,0)",
        ).bind(guid_to_db(item)).bind(parent.map(guid_to_db))
         .execute(f.db.writer()).await.unwrap();
        assert_eq!(
            visibility
                .visible_item(item, &user)
                .await
                .unwrap()
                .is_some(),
            allowed
        );
    }
    mesh_test_bearer(&f, session).await;
    let admitted = f
        .service
        .authorization(&f.state, &peer, session, "test")
        .await
        .unwrap();
    f.service
        .authorize_stream_part(&peer, session, &admitted)
        .await
        .unwrap();
    for principal in [owner, viewer.user] {
        let broad = principal == owner;
        sqlx::query("UPDATE Permissions SET Value=? WHERE UserId=? AND Kind=16")
            .bind(!broad)
            .bind(guid_to_db(principal))
            .execute(f.db.writer())
            .await
            .unwrap();
        assert!(
            f.service
                .authorization(&f.state, &peer, session, "test")
                .await
                .is_err()
        );
        assert!(
            f.service
                .authorize_stream_part(&peer, session, &admitted)
                .await
                .is_err()
        );
        sqlx::query("UPDATE Permissions SET Value=? WHERE UserId=? AND Kind=16")
            .bind(broad)
            .bind(guid_to_db(principal))
            .execute(f.db.writer())
            .await
            .unwrap();
    }
    sqlx::query("DELETE FROM BaseItems WHERE Id=?")
        .bind(guid_to_db(music))
        .execute(f.db.writer())
        .await
        .unwrap();
    seed_collection(&f.db, music, "music").await;
    assert!(
        f.service
            .authorize_stream_part(&peer, session, &admitted)
            .await
            .is_err()
    );
    assert!(
        f.service
            .authorization(&f.state, &peer, session, "test")
            .await
            .is_err()
    );
    let replay = f.service.handle(&f.state, &peer, resolve).await.unwrap();
    assert_eq!(replay["body"]["state"], "denied");
}

#[tokio::test]
async fn mesh_signed_withdrawal_fences_restored_database_and_installation() {
    use bluefin_mesh_connect::account::{
        authority::{Action, Request as MembershipRequest, Role, ledger::Ledger},
        vault::VaultKey,
    };
    use std::{io::Write as _, time::Duration};

    let f = Fixture::file_backed().await;
    let owner = media_account(&f, "library_user").await;
    let key = || DeviceIdentity::generate().unwrap();
    let install = key();
    let peer = install.public_key();
    let (session, viewer, _) = provision_shared_viewer(&f, &install, owner).await;
    let external = tempfile::tempdir().unwrap();
    let (mut ledger, _) = Ledger::create(
        &external.path().join("owner"),
        VaultKey::generate().unwrap(),
        &key(),
    )
    .unwrap();
    let request =
        MembershipRequest::prepare(ledger.checkpoint().head, &key(), &install, Role::Player)
            .unwrap();
    let member = request.device_id();
    let enroll = ledger.approve(Action::Enroll(Box::new(request))).unwrap();
    ledger.commit(&enroll).unwrap();
    let at = now();
    let policy = |ledger: &Ledger, include_player: bool| {
        let binding = |device, id: &str| {
            json!({
                "device":device,"session":id,"library":owner,"viewer":viewer.user,"folder":viewer.folder
            })
        };
        let mut bindings = vec![binding(ledger.device_id().unwrap(), &hex(&[31; 32]))];
        if include_player {
            bindings.push(binding(member, &session));
        }
        let bytes = serde_json::to_vec(&json!({
            "server":address().identity(),"authority":f.service.authority,"generation":f.service.generation,
            "valid_from_ms":at,"valid_until_ms":at+180_000,
            "accounts":[{"checkpoint":ledger.checkpoint(),"history":ledger.history(3).unwrap(),"bindings":bindings}]
        })).unwrap();
        let head = digest(&bytes);
        for (name, data) in [
            ("members.json", bytes.as_slice()),
            ("current.sha256", head.as_slice()),
        ] {
            let mut file = tempfile::NamedTempFile::new_in(external.path()).unwrap();
            file.write_all(data).unwrap();
            file.persist(external.path().join(name)).unwrap();
        }
        head
    };
    let witness = f.directory.path().join("installation-head");
    let custody = |first_activation| ReceiverCustody {
        directory: external.path().to_owned(),
        witness: witness.clone(),
        first_activation,
    };
    let previous = policy(&ledger, true);
    let live = Service::new_signed_receiver(f.db.clone(), address(), custody(true))
        .await
        .unwrap();
    live.authorization(&f.state, &peer, &session, "test")
        .await
        .unwrap();
    let saved = f.directory.path().join("before.db");
    f.db.snapshot_to(&saved).await.unwrap();
    assert_eq!(std::fs::read(&witness).unwrap(), previous);
    live.revoke_session(&f.state, &peer, &session, [17; 32])
        .await
        .unwrap();

    // Wait for the signed withdrawal to reach the independently monitored receiver.
    let revoke = ledger.approve(Action::Revoke(member)).unwrap();
    ledger.commit(&revoke).unwrap();
    let current = policy(&ledger, false);
    tokio::time::timeout(Duration::from_secs(3), async {
        while live
            .check_membership(&peer, &session, owner, Some(viewer))
            .is_ok()
        {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();
    assert!(live.receiver_ready());
    assert_eq!(std::fs::read(&witness).unwrap(), current);
    drop(live);

    // Restore both local records. The independently held owner policy stays current.
    std::fs::write(&witness, previous).unwrap();
    let db = Database::connect_sized(&format!("sqlite://{}", saved.display()), Some(2))
        .await
        .unwrap();
    assert!(matches!(
        Service::new_signed_receiver(db.clone(), address(), custody(false)).await,
        Err(ApiError::Unauthorized(_))
    ));
    assert_eq!(std::fs::read(&witness).unwrap(), previous);

    // Only the owner supplies the reconciled head. The restored SQL grant and bearer
    // are still current, so membership must independently refuse a fresh admission.
    std::fs::write(&witness, current).unwrap();
    let restarted = Service::new_signed_receiver(db.clone(), address(), custody(false))
        .await
        .unwrap();
    let mut inner = (*f.state).clone();
    inner.users = Arc::new(FerrofinUserManager::new(db.clone()));
    let state = AppState::from_inner(inner);
    let still_in_backup = sqlx::query_scalar::<_, bool>(
        "SELECT EXISTS(SELECT 1 FROM BluefinCurrentSessions s JOIN Devices d ON d.DeviceId=s.DeviceId
         WHERE s.Id=? AND s.DevicePublicKey=? AND s.LiveEpoch=? AND s.AuthorityId=?)",
    )
    .bind(&session)
    .bind(peer.as_slice())
    .bind(restarted.epoch.as_slice())
    .bind(restarted.authority.as_slice())
    .fetch_one(db.pool()).await.unwrap();
    assert!(still_in_backup);
    assert!(
        restarted
            .check_membership(&peer, &session, owner, Some(viewer))
            .is_err()
    );
    assert!(matches!(
        restarted
            .authorization(&state, &peer, &session, "test")
            .await,
        Err(ApiError::Unauthorized(_))
    ));
    assert!(restarted.receiver_ready());
    assert_eq!(f.sessions.mint_attempts(), 0);
    db.close().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn mesh_signed_browser_reopens_only_its_approved_viewer() {
    use bluefin_mesh_connect::{
        account::{
            authority::{Action, PublicKey, ledger::Ledger},
            vault::VaultKey,
        },
        device_link_journal::Profile,
    };
    let mut f = Fixture::new().await;
    let (server, address) = configure_real_mesh_router(&mut f).await;
    let owner = media_account(&f, "library_user").await;
    let device = DeviceIdentity::generate().unwrap();
    let (active, viewer, _) = provision_shared_viewer(&f, &device, owner).await;
    let session = active.as_str();
    let root = f.directory.path();
    let fresh = || DeviceIdentity::generate().unwrap();
    let mut browser = Profile::new(*fresh().export_seed());
    let (mut ledger, _) =
        Ledger::create(&root.join("owner"), VaultKey::generate().unwrap(), &fresh()).unwrap();
    let target = address.identity();
    let request = browser
        .request_library_membership(
            target.clone(),
            ledger.checkpoint().account,
            ledger.checkpoint().head,
            &device,
        )
        .unwrap();
    let member = request.device_id();
    let approval = ledger
        .approve_browser(request, PublicKey::of(&device).unwrap().id())
        .unwrap();
    let tip = ledger.commit(&approval).unwrap();
    let strict = Service::new(f.db.clone(), "https://accounts.example", address.clone())
        .await
        .unwrap();
    let at = now();
    // Keep the owner's installation in the policy when the browser leaves.
    // Its independent binding has no SQL session.
    let mut policy = json!({
        "server":target, "authority":strict.authority,"generation":strict.generation,
        "valid_from_ms":at, "valid_until_ms":at+180_000,
        "accounts":[{"checkpoint":tip,"history":ledger.history(3).unwrap(),
            "bindings":[
                {"device":member,"session":session,"library":owner,"viewer":viewer.user,"folder":viewer.folder},
                {"device":ledger.device_id().unwrap(),"session":hex(&[97;32]),"library":owner,"viewer":viewer.user,"folder":viewer.folder}
            ]}]
    });
    let bytes = serde_json::to_vec(&policy).unwrap();
    for (name, data) in [
        ("members.json", bytes.as_slice()),
        ("current.sha256", digest(&bytes).as_slice()),
    ] {
        let mut options = std::fs::OpenOptions::new();
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        use std::io::Write as _;
        options
            .write(true)
            .create_new(true)
            .open(root.join(name))
            .unwrap()
            .write_all(data)
            .unwrap();
    }
    let strict = Service::new_signed_receiver(
        f.db.clone(),
        address.clone(),
        ReceiverCustody {
            directory: root.to_path_buf(),
            witness: root.join("last-approved"),
            first_activation: true,
        },
    )
    .await
    .unwrap();
    let library = Arc::new(AccessLibraryFixture {
        user: viewer.user.into(),
    });
    let mut inner = (*f.state).clone();
    inner.user_views = library.clone();
    inner.dto = library;
    let state = AppState::from_inner(inner).with_mesh_accounts(strict.clone());
    let (stop, stopping) = tokio::sync::watch::channel(false);
    let task = tokio::spawn(async move {
        crate::mesh_transport::run(server, state.clone(), crate::create_router(state), stopping)
            .await
            .unwrap();
    });
    let client = PqcEndpoint::client(&device).await.unwrap();

    let journal = serde_json::to_vec(&browser).unwrap();
    drop(browser);
    let views = format!("/Users/{owner}/Views");
    for path in ["/Users/Me", views.as_str()] {
        let restored: Profile = serde_json::from_slice(&journal).unwrap();
        restored.validate().unwrap();
        let mut peer = client.connect_server(&address).await.unwrap();
        restored
            .admit_browser_library(&target, &device, &mut peer)
            .await
            .unwrap();
        let (status, body) = authorized_get(peer, session, path).await;
        assert_eq!(status, 200);
        if path == "/Users/Me" {
            assert_ne!(body["Name"], "library_user");
            assert_eq!(body["Policy"]["IsAdministrator"], false);
        } else {
            assert_eq!(body["Items"].as_array().unwrap().len(), 1);
            assert_eq!(body["Items"][0]["Name"], "Personal movies");
        }
    }
    let restored: Profile = serde_json::from_slice(&journal).unwrap();
    let mut idle = client.connect_server(&address).await.unwrap();
    restored
        .admit_browser_library(&target, &device, &mut idle)
        .await
        .unwrap();
    let peer = device.public_key();
    let admitted = strict
        .authorization(&f.state, &peer, session, "test")
        .await
        .unwrap();
    strict
        .authorize_stream_part(&peer, session, &admitted)
        .await
        .unwrap();

    // Hold the sole in-memory connection. The record passes its initial
    // membership check, then waits for SQL while the signed head advances.
    let reader = f.db.pool().acquire().await.unwrap();
    let mut record = std::pin::pin!(strict.authorize_stream_part(&peer, session, &admitted));
    tokio::select! {
        biased;
        _ = &mut record => panic!("record did not wait for SQL"),
        () = std::future::ready(()) => {}
    }
    assert!(!idle.is_closed());
    let revoke = ledger.approve(Action::Revoke(member)).unwrap();
    let entry = &mut policy["accounts"][0];
    entry["checkpoint"] = json!(ledger.commit(&revoke).unwrap());
    entry["history"] = json!(ledger.history(3).unwrap());
    entry["bindings"].as_array_mut().unwrap().remove(0);
    let next = serde_json::to_vec(&policy).unwrap();
    std::fs::write(root.join("members.json"), &next).unwrap();
    let pin = root.join("current.sha256");
    let pending = root.join("next.sha256");
    std::fs::copy(&pin, &pending).unwrap();
    std::fs::write(&pending, digest(&next)).unwrap();
    std::fs::rename(pending, pin).unwrap();
    tokio::time::timeout(std::time::Duration::from_secs(5), async {
        while !idle.is_closed() {
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();
    assert!(strict.receiver_ready());
    assert_eq!(
        std::fs::read(root.join("last-approved")).unwrap(),
        digest(&next)
    );
    drop(reader);
    assert!(matches!(record.await, Err(ApiError::Unauthorized(_))));
    assert!(matches!(
        strict.authorization(&f.state, &peer, session, "test").await,
        Err(ApiError::Unauthorized(_))
    ));
    client.close().await;
    stop.send(true).unwrap();
    task.await.unwrap();
}

#[tokio::test]
async fn mesh_device_access_friend_can_only_introduce_one_read_only_level() {
    let mut f = Fixture::file_backed().await;
    let user = media_account(&f, "library_owner").await;
    let music = Uuid::new_v4();
    seed_collection(&f.db, music, "music").await;
    let b = DeviceIdentity::generate().unwrap();
    let c = DeviceIdentity::generate().unwrap();
    let request = registered(&f, &b, 11).await;
    let mut input = approval_input(&request, &b, 12);
    input["folderId"] = json!(MOVIES);
    input["friendAccess"] = json!(true);
    let a = router(&f, Some(auth(&f, user, false).await));
    assert_eq!(post_json(a, APPROVE, input.clone()).await.0, StatusCode::OK);
    let session = f
        .service
        .handle(&f.state, &b.public_key(), resolve_request(&request, 13))
        .await
        .unwrap();
    let bid = session["body"]["session"]["id"].as_str().unwrap();
    let friend = f
        .service
        .session_viewer(&f.state, bid, user)
        .await
        .unwrap()
        .unwrap();
    assert!(friend.requests && friend.storage && friend.friend_access);
    let app = router(&f, Some(auth(&f, friend.user, false).await)).layer(axum::Extension(
        crate::mesh_transport::GrantParent(bid.into()),
    ));
    let choices = app
        .clone()
        .oneshot(
            HttpRequest::builder()
                .uri("/Bluefin/Accounts/Mesh/DeviceAccess/Libraries")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(choices.status(), StatusCode::OK);
    let choices: Value =
        serde_json::from_slice(&to_bytes(choices.into_body(), 8192).await.unwrap()).unwrap();
    assert_eq!(choices["allowFriendAccess"], false);
    assert_eq!(choices["libraries"].as_array().unwrap().len(), 1);
    assert_eq!(choices["libraries"][0]["folderId"], json!(MOVIES));
    let registration = registered(&f, &c, 14).await;
    let mut onward = approval_input(&registration, &c, 15);
    onward["folderId"] = json!(music);
    assert!(
        !post_json(app.clone(), APPROVE, onward.clone())
            .await
            .0
            .is_success()
    );
    onward["folderId"] = json!(MOVIES);
    onward["friendAccess"] = json!(true);
    assert!(
        !post_json(app.clone(), APPROVE, onward.clone())
            .await
            .0
            .is_success()
    );
    onward["friendAccess"] = json!(false);
    let grant = post_json(app.clone(), APPROVE, onward.clone()).await;
    assert_eq!(grant.0, StatusCode::OK);
    assert_eq!(
        grant.1["expiresAtUnixMs"],
        session["body"]["session"]["expiresAtUnixMs"]
    );
    let resolve = resolve_request(&registration, 16);

    // B must still be an eligible sponsor on approval replay and first redemption.
    let before = counts(&f).await;
    remote_access(&f, friend.user, false).await;
    assert_eq!(
        post_json(app, APPROVE, onward).await.0,
        StatusCode::UNAUTHORIZED
    );
    let denied = f
        .service
        .handle(&f.state, &c.public_key(), resolve.clone())
        .await
        .unwrap();
    assert_eq!(denied["body"]["state"], "denied");
    assert!(denied["body"].get("session").is_none());
    assert_eq!(counts(&f).await, before);
    remote_access(&f, friend.user, true).await;
    let result = f
        .service
        .handle(&f.state, &c.public_key(), resolve.clone())
        .await
        .unwrap();
    assert_eq!(
        result["body"]["session"]["expiresAtUnixMs"],
        grant.1["expiresAtUnixMs"]
    );
    let cid = result["body"]["session"]["id"].as_str().unwrap();
    let guest = f
        .service
        .session_viewer(&f.state, cid, user)
        .await
        .unwrap()
        .unwrap();
    assert!(guest.user != user && guest.user != friend.user);
    assert_eq!(guest.folder, MOVIES);
    assert!(!guest.requests && !guest.storage && !guest.friend_access);
    assert!(f.service.library_read_only(cid).await.unwrap());

    // Model a restored journal with the same direct resource preference for
    // both registrations. Only B has a parentless grant. C stays direct-play only.
    let first = paired_peer(&b);
    let second = paired_peer(&c);
    let profile = json!({"peers":[first, second],"library_handoffs":[
        {"peer":first,"approved":true,"removed":false,"withdrawn":false,"resources":true,
         "notice":{"registrationId":hex(&registration_id(&request))}},
        {"peer":second,"approved":true,"removed":false,"withdrawn":false,"resources":true,
         "notice":{"registrationId":hex(&registration_id(&registration))}}
    ]});
    sqlx::query("INSERT INTO BluefinDeviceLinkState(Id,Endpoint,Revision,Peers) VALUES(1,?,0,?)")
        .bind(vec![1u8; 32])
        .bind(profile.to_string())
        .execute(f.db.writer())
        .await
        .unwrap();
    reopened(&mut f).await;
    assert!(!f.service.library_read_only(bid).await.unwrap());
    assert!(f.service.library_read_only(cid).await.unwrap());
    let d = DeviceIdentity::generate().unwrap();
    let attempt = registered(&f, &d, 17).await;
    let child = router(&f, Some(auth(&f, guest.user, false).await)).layer(axum::Extension(
        crate::mesh_transport::GrantParent(cid.into()),
    ));
    let mut extra = approval_input(&attempt, &d, 18);
    extra["folderId"] = json!(MOVIES);
    assert!(!post_json(child, APPROVE, extra).await.0.is_success());
    mesh_test_bearer(&f, cid).await;
    let admitted = f
        .service
        .authorization(&f.state, &c.public_key(), cid, "test")
        .await
        .unwrap();
    let restored = admitted.viewer.unwrap();
    assert_eq!(
        (restored.library, restored.user, restored.folder),
        (user, guest.user, MOVIES)
    );
    assert!(!restored.requests && !restored.storage && !restored.friend_access);
    f.service
        .authorize_stream_part(&c.public_key(), cid, &admitted)
        .await
        .unwrap();
    restored.assert_guest_routes(friend);
    // Broader flags must invalidate new and in-flight access. Restore the
    // original permissions before testing withdrawal independently.
    let peer = c.public_key();
    for (requests, storage) in [(true, false), (false, true), (true, true), (false, false)] {
        let changed = sqlx::query(
            "UPDATE BluefinSessionViewers SET CanRequest=?,CanStore=? WHERE SessionId=?",
        )
        .bind(requests)
        .bind(storage)
        .bind(cid)
        .execute(f.db.writer())
        .await
        .unwrap();
        assert_eq!(changed.rows_affected(), 1);
        let fresh = f.service.authorization(&f.state, &peer, cid, "test").await;
        let ongoing = f.service.authorize_stream_part(&peer, cid, &admitted).await;
        if requests || storage {
            assert!(matches!(fresh, Err(ApiError::Unauthorized(_))));
            assert!(matches!(ongoing, Err(ApiError::Unauthorized(_))));
        } else {
            fresh.unwrap();
            ongoing.unwrap();
        }
    }
    // The device may also have a sponsor session. Clear Now Playing only
    // for the withdrawn viewers and leave the sponsor's playback alone.
    f.sessions.add("child", guest.user, &admitted.device_id);
    f.sessions.add("owner", user, &admitted.device_id);
    f.sessions.add("other-device", guest.user, "other");
    let a = router(&f, Some(auth(&f, user, false).await));
    let withdraw = "/Bluefin/Accounts/Mesh/DeviceAccess/Withdraw";
    assert_eq!(post_json(a.clone(), withdraw, input.clone()).await.0, StatusCode::OK);
    assert!(!f.sessions.contains("child"));
    assert!(f.sessions.contains("owner"));
    assert!(f.sessions.contains("other-device"));
    assert_eq!(post_json(a, withdraw, input).await.0, StatusCode::OK);
    assert_eq!(f.sessions.close_attempts(), ["child"]);
    assert!(
        f.service
            .authorize_stream_part(&c.public_key(), cid, &admitted)
            .await
            .is_err()
    );
    let closed = f
        .service
        .handle(&f.state, &c.public_key(), resolve)
        .await
        .unwrap();
    assert_eq!(closed["body"]["state"], "denied");
}

#[tokio::test]
async fn mesh_device_access_friend_departure_closes_delegated_playback() {
    for administrator in [false, true] {
        let f = Fixture::file_backed().await;
        let owner = media_account(&f, "library_owner").await;
        let b = DeviceIdentity::generate().unwrap();
        let c = DeviceIdentity::generate().unwrap();
        let parent = registered(&f, &b, 11).await;
        let mut input = approval_input(&parent, &b, 12);
        input["folderId"] = json!(MOVIES);
        input["friendAccess"] = json!(true);
        let a = router(&f, Some(auth(&f, owner, false).await));
        assert_eq!(post_json(a, APPROVE, input).await.0, StatusCode::OK);
        let session = f
            .service
            .handle(&f.state, &b.public_key(), resolve_request(&parent, 13))
            .await
            .unwrap();
        let bid = session["body"]["session"]["id"].as_str().unwrap();
        let friend = f
            .service
            .session_viewer(&f.state, bid, owner)
            .await
            .unwrap()
            .unwrap();
        let app = router(&f, Some(auth(&f, friend.user, false).await)).layer(axum::Extension(
            crate::mesh_transport::GrantParent(bid.into()),
        ));
        let child = registered(&f, &c, 14).await;
        let mut input = approval_input(&child, &c, 15);
        input["folderId"] = json!(MOVIES);
        assert_eq!(post_json(app, APPROVE, input).await.0, StatusCode::OK);
        let session = f
            .service
            .handle(&f.state, &c.public_key(), resolve_request(&child, 16))
            .await
            .unwrap();
        let cid = session["body"]["session"]["id"].as_str().unwrap();
        let viewer = f
            .service
            .session_viewer(&f.state, cid, owner)
            .await
            .unwrap()
            .unwrap();
        assert_ne!(viewer.user, owner);
        assert_ne!(viewer.user, friend.user);
        mesh_test_bearer(&f, cid).await;
        let peer = c.public_key();
        let admitted = f
            .service
            .authorization(&f.state, &peer, cid, "test")
            .await
            .unwrap();
        let guest = admitted.viewer.unwrap();
        assert_eq!(guest.user, viewer.user);
        f.service
            .authorize_stream_part(&peer, cid, &admitted)
            .await
            .unwrap();
        f.sessions.add("child", guest.user, &admitted.device_id);
        f.sessions.add("owner", owner, &admitted.device_id);
        f.sessions.add("other-device", guest.user, "other");

        // Lose the first cleanup. The durable cascade must deny C immediately,
        // and an exact retry must still locate C after the SQL transition.
        f.sessions.fail_next_close();
        let admin = RequireAdmin(auth(&f, owner, true).await);
        let device = format!("bluefin-mesh:{bid}");
        for attempt in 0..3 {
            let result = if administrator {
                f.service
                    .revoke_devices_by_admin(&f.state, &admin, &[&device])
                    .await
            } else {
                f.service
                    .revoke_session(&f.state, &b.public_key(), bid, [17; 32])
                    .await
                    .map(drop)
            };
            assert_eq!(result.is_err(), attempt == 0);
            assert!(
                f.service
                    .authorize_stream_part(&peer, cid, &admitted)
                    .await
                    .is_err()
            );
            assert!(
                f.service
                    .authorization(&f.state, &peer, cid, "test")
                    .await
                    .is_err()
            );
            assert_eq!(f.sessions.contains("child"), attempt == 0);
            assert!(f.sessions.contains("owner"));
            assert!(f.sessions.contains("other-device"));
        }
        assert_eq!(f.sessions.close_attempts(), ["child", "child"]);
    }
}

#[tokio::test]
async fn mesh_device_access_reviewed_alias_reopens_as_a_private_viewer() {
    let mut f = Fixture::file_backed().await;
    let library = media_account(&f, "reviewed_library").await;
    let music = Uuid::new_v4();
    seed_collection(&f.db, music, "music").await;
    let device = DeviceIdentity::generate().unwrap();
    let peer = device.public_key();
    let session = hex(&[51; 32]);
    let scope = Uuid::new_v4();
    let mut tx = f.db.writer().begin().await.unwrap();
    f.service
        .insert_session(&mut tx, &session, library, &peer, "Fixture", now())
        .await
        .unwrap();
    let registration: String = sqlx::query_scalar("INSERT INTO BluefinDeviceAccess(Id,RegisterRequestId,RegisterRequestHash,AuthorityId,AuthorityGeneration,
        DevicePublicKey,DeviceLabel,ShortCode,Created,Expires,State,UserId,ApprovalRequestId,ApprovedExpires,
        SessionId,ResolveRequestId,ResolveRequestHash)
        SELECT randomblob(32),randomblob(32),zeroblob(32),IssuedBy,IssuedGeneration,DevicePublicKey,
        DeviceLabel,'ABCD1234',Created,Expires,'consumed',UserId,randomblob(32),Expires,Id,randomblob(32),zeroblob(32)
        FROM BluefinMeshSessions WHERE Id=? RETURNING lower(hex(Id))")
        .bind(&session).fetch_one(&mut *tx).await.unwrap();
    let paired = paired_peer(&device);
    let journal = json!({"peers":[paired],"library_handoffs":[{
        "peer":paired,"approved":true,"removed":false,"withdrawn":false,
        "notice":{"registrationId":registration}
    }]});
    sqlx::query("INSERT INTO BluefinDeviceLinkState(Id,Endpoint,Revision,Peers) VALUES(1,randomblob(32),0,?)")
        .bind(journal.to_string()).execute(&mut *tx).await.unwrap();
    sqlx::query(
        "INSERT INTO BluefinSessionViewers(SessionId,ViewerId,CanRequest,VerifiedKey,VerifiedAt)
        VALUES(?,?,1,zeroblob(32),?)",
    )
    .bind(&session)
    .bind(guid_to_db(library))
    .bind(now())
    .execute(&mut *tx)
    .await
    .unwrap();
    sqlx::query("INSERT INTO BluefinRetainedGrants(SessionId,Registration,ScopeId,Folders,CanRequest,CanStore)
        SELECT SessionId,Id,?,?,1,0 FROM BluefinDeviceAccess WHERE SessionId=?")
        .bind(guid_to_db(scope)).bind(format!("{},{}",guid_to_db(MOVIES),guid_to_db(music)))
        .bind(&session).execute(&mut *tx).await.unwrap();
    sqlx::query(
        "INSERT INTO BluefinPasskeyViewers(LibraryId,Verifier,ViewerId) VALUES(?1,zeroblob(32),?1)",
    )
    .bind(guid_to_db(library))
    .execute(&mut *tx)
    .await
    .unwrap();
    sqlx::query("INSERT INTO BluefinPasskeyLibraries(SessionId,Listener,Verifier,Sealed) VALUES(?,randomblob(32),zeroblob(32),?)")
        .bind(&session).bind("fixture".repeat(16)).execute(&mut *tx).await.unwrap();
    tx.commit().await.unwrap();
    // A recent verification can survive the upgrade alongside a sponsor alias.
    let pending = f.service.local_profiles(library, None).await.unwrap();
    assert_eq!(pending["profiles"], json!([]));
    let viewer = f
        .service
        .session_viewer(&f.state, &session, library)
        .await
        .unwrap()
        .unwrap();
    assert_ne!(viewer.user, library);
    assert!(viewer.requests && !viewer.friend_access && !viewer.storage);
    let user = f
        .state
        .users
        .get_user_by_id(viewer.user)
        .await
        .unwrap()
        .unwrap();
    let policy = f
        .state
        .users
        .get_user_dto(&user, None)
        .await
        .unwrap()
        .policy
        .unwrap();
    assert_eq!(policy.enabled_folders, vec![MOVIES, music]);
    assert!(
        !policy.enable_all_folders && !policy.is_administrator && !policy.enable_live_tv_access
    );
    mesh_test_bearer(&f, &session).await;
    reopened(&mut f).await;
    let auth = f
        .service
        .authorization(&f.state, &peer, &session, "fixture")
        .await
        .unwrap();
    assert_eq!(auth.library_user, library);
    assert!(auth.scope.shared());
    assert_eq!(auth.viewer.unwrap().user, viewer.user);
    f.service
        .prove_viewer(&session, &peer, &[0; 32])
        .await
        .unwrap();
    let recovered = f.service.local_profiles(library, None).await.unwrap();
    let profiles = recovered["profiles"].as_array().unwrap();
    assert_eq!(profiles.len(), 1);
    assert_eq!(profiles[0]["owner"], false);
    let label = profiles[0]["account"].as_str().unwrap();
    assert!(f.service.local_profiles(library, Some(label)).await.is_err());
    f.service
        .authorize_stream_part(&peer, &session, &auth)
        .await
        .unwrap();
    sqlx::query("DELETE FROM BaseItems WHERE Id=?")
        .bind(guid_to_db(music))
        .execute(f.db.writer())
        .await
        .unwrap();
    seed_collection(&f.db, music, "music").await;
    assert!(
        f.service
            .authorize_stream_part(&peer, &session, &auth)
            .await
            .is_err()
    );
    assert!(
        f.service
            .authorization(&f.state, &peer, &session, "fixture")
            .await
            .is_err()
    );
}

#[tokio::test]
async fn mesh_device_access_parent_withdrawal_is_checked_at_each_stage_and_isolates_other_recipients()
 {
    // A owns the library; independently approved B1/B2 may each introduce
    // one C. Retire only B1 at all three boundaries, including after restart.
    #[derive(Clone, Copy, Debug, Eq, PartialEq)]
    enum Stage {
        BeforeApproval,
        BeforeRedemption,
        DuringPlayback,
    }
    use Stage::*;
    for stage in [BeforeApproval, BeforeRedemption, DuringPlayback] {
        let mut f = Fixture::file_backed().await;
        let owner = media_account(&f, "stage_owner").await;
        let mut parents = Vec::new();
        let mut children = Vec::new();
        for index in 0..2u8 {
            let b = DeviceIdentity::generate().unwrap();
            let request = registered(&f, &b, 11 + index * 20).await;
            let mut input = approval_input(&request, &b, 12 + index * 20);
            input["folderId"] = json!(MOVIES);
            input["friendAccess"] = json!(true);
            assert_eq!(
                post_json(
                    router(&f, Some(auth(&f, owner, false).await)),
                    APPROVE,
                    input.clone()
                )
                .await
                .0,
                StatusCode::OK
            );
            let session = f
                .service
                .handle(
                    &f.state,
                    &b.public_key(),
                    resolve_request(&request, 13 + index * 20),
                )
                .await
                .unwrap();
            let bid = session["body"]["session"]["id"]
                .as_str()
                .unwrap()
                .to_owned();
            let friend = f
                .service
                .session_viewer(&f.state, &bid, owner)
                .await
                .unwrap()
                .unwrap();
            assert!(friend.friend_access);
            let app = router(&f, Some(auth(&f, friend.user, false).await)).layer(axum::Extension(
                crate::mesh_transport::GrantParent(bid.clone()),
            ));
            let c = DeviceIdentity::generate().unwrap();
            let request = registered(&f, &c, 51 + index * 20).await;
            let mut approval = approval_input(&request, &c, 52 + index * 20);
            approval["folderId"] = json!(MOVIES);
            let resolve = resolve_request(&request, 53 + index * 20);
            let consume = index == 1 || stage == DuringPlayback;
            if index == 1 || stage != BeforeApproval {
                assert_eq!(
                    post_json(app.clone(), APPROVE, approval.clone()).await.0,
                    StatusCode::OK
                );
            }
            let admitted = if consume {
                let result = f
                    .service
                    .handle(&f.state, &c.public_key(), resolve.clone())
                    .await
                    .unwrap();
                assert_eq!(result["body"]["state"], "approved");
                let cid = result["body"]["session"]["id"].as_str().unwrap().to_owned();
                let guest = f
                    .service
                    .session_viewer(&f.state, &cid, owner)
                    .await
                    .unwrap()
                    .unwrap();
                assert!(guest.user != owner && guest.user != friend.user);
                assert!(!guest.friend_access && !guest.requests && !guest.storage);
                assert_eq!(guest.folder, MOVIES);
                assert!(f.service.library_read_only(&cid).await.unwrap());
                mesh_test_bearer(&f, &cid).await;
                let admitted = f
                    .service
                    .authorization(&f.state, &c.public_key(), &cid, "test")
                    .await
                    .unwrap();
                f.service
                    .authorize_stream_part(&c.public_key(), &cid, &admitted)
                    .await
                    .unwrap();
                f.sessions.add(
                    if index == 0 {
                        "retiring-child"
                    } else {
                        "unrelated-child"
                    },
                    guest.user,
                    &admitted.device_id,
                );
                Some((cid, admitted))
            } else {
                None
            };
            parents.push((input, bid, friend.user));
            children.push((c, approval, resolve, admitted));
        }
        let [
            (withdrawal, parent, sponsor),
            (_, other_parent, other_sponsor),
        ] = parents.as_slice()
        else {
            unreachable!()
        };
        let [
            (child, approval, resolve, admission),
            (other, other_approval, other_resolve, other_admission),
        ] = children.as_slice()
        else {
            unreachable!()
        };
        let before = counts(&f).await;
        let withdraw = "/Bluefin/Accounts/Mesh/DeviceAccess/Withdraw";
        let owner_app = router(&f, Some(auth(&f, owner, false).await));
        assert_eq!(
            post_json(owner_app.clone(), withdraw, withdrawal.clone())
                .await
                .0,
            StatusCode::OK
        );
        assert_eq!(
            post_json(owner_app, withdraw, withdrawal.clone()).await.0,
            StatusCode::OK
        );
        assert!(!f.sessions.contains("retiring-child"));
        assert!(f.sessions.contains("unrelated-child"));
        if let Some((cid, admitted)) = admission {
            assert!(
                f.service
                    .authorize_stream_part(&child.public_key(), cid, admitted)
                    .await
                    .is_err()
            );
            assert!(
                f.service
                    .authorization(&f.state, &child.public_key(), cid, "test")
                    .await
                    .is_err()
            );
        }
        for restart in [false, true] {
            if restart {
                reopened(&mut f).await;
            }
            let app = router(&f, Some(auth(&f, *sponsor, false).await)).layer(axum::Extension(
                crate::mesh_transport::GrantParent(parent.clone()),
            ));
            assert_eq!(
                post_json(app, APPROVE, approval.clone()).await.0,
                StatusCode::UNAUTHORIZED,
                "stage {stage:?}, restart {restart}"
            );
            let result = f
                .service
                .handle(&f.state, &child.public_key(), resolve.clone())
                .await
                .unwrap();
            assert!(result["body"].get("session").is_none());
            assert_eq!(
                result["body"]["state"],
                if stage == BeforeApproval {
                    "pending"
                } else {
                    "denied"
                }
            );
            if let Some((cid, _)) = admission {
                assert!(
                    f.service
                        .authorization(&f.state, &child.public_key(), cid, "test")
                        .await
                        .is_err()
                );
            }
            // B2's already approved child, exact receipt and live policy survive.
            let app = router(&f, Some(auth(&f, *other_sponsor, false).await)).layer(
                axum::Extension(crate::mesh_transport::GrantParent(other_parent.clone())),
            );
            assert_eq!(
                post_json(app, APPROVE, other_approval.clone()).await.0,
                StatusCode::OK
            );
            let result = f
                .service
                .handle(&f.state, &other.public_key(), other_resolve.clone())
                .await
                .unwrap();
            let (cid, _) = other_admission.as_ref().unwrap();
            assert_eq!(result["body"]["session"]["id"], cid.as_str());
            let current = f
                .service
                .authorization(&f.state, &other.public_key(), cid, "test")
                .await
                .unwrap();
            assert_eq!(current.viewer.unwrap().folder, MOVIES);
            f.service
                .authorize_stream_part(&other.public_key(), cid, &current)
                .await
                .unwrap();
            assert_eq!(
                counts(&f).await,
                before,
                "withdrawal or replay must not mint another viewer/session"
            );
        }
    }
}
