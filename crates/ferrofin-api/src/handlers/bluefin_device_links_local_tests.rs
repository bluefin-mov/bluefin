//! Exercise the real Unix credential gate and bounded command reader.
use super::*;
use bluefin_mesh_connect::native::DeviceIdentity;
use ferrofin_db::Database;

async fn service() -> Arc<Service> {
    let db = Database::connect_in_memory().await.unwrap();
    db.run_migrations().await.unwrap();
    Service::open(
        db,
        DeviceIdentity::from_seed([93; 32]).unwrap(),
        ([127, 0, 0, 1], 0).into(),
        vec![],
    )
    .await
    .unwrap()
}

#[tokio::test]
async fn local_control_requires_a_private_owned_socket_and_preserves_occupied_paths() {
    let root = tempfile::tempdir().unwrap();
    fs::set_permissions(root.path(), fs::Permissions::from_mode(0o700)).unwrap();
    let path = root.path().join("device.sock");
    fs::write(&path, b"existing owner data").unwrap();
    assert!(LocalControl::bind(&path, None).is_err());
    assert_eq!(fs::read(&path).unwrap(), b"existing owner data");
    fs::remove_file(&path).unwrap();
    fs::set_permissions(root.path(), fs::Permissions::from_mode(0o770)).unwrap();
    assert!(LocalControl::bind(&path, None).is_err());
    assert!(!path.exists());
    fs::set_permissions(root.path(), fs::Permissions::from_mode(0o700)).unwrap();
    let control = LocalControl::bind(&path, None).unwrap();
    assert_eq!(fs::symlink_metadata(&path).unwrap().mode() & 0o777, 0o600);
    assert_eq!(
        fs::symlink_metadata(&path).unwrap().uid(),
        fs::symlink_metadata(root.path()).unwrap().uid()
    );
    assert!(LocalControl::bind(&path, None).is_err());
    assert!(
        path.exists(),
        "a competing bind must not remove the active socket"
    );
    drop(control);
    assert!(!path.exists());
}

#[tokio::test]
async fn local_commands_check_kernel_peer_uid_and_reject_oversized_input() {
    let root = tempfile::tempdir().unwrap();
    fs::set_permissions(root.path(), fs::Permissions::from_mode(0o700)).unwrap();
    let mut control = LocalControl::bind(&root.path().join("device.sock"), None).unwrap();
    let service = service().await;
    let state = crate::test_support::fake_state();
    let (client, server) = UnixStream::pair().unwrap();
    let actual_uid = server.peer_cred().unwrap().uid();
    // The descriptor supplies the actual kernel credential. An expected owner
    // other than that credential must be rejected before parsing or dispatch.
    control.owner = actual_uid.checked_add(1).unwrap();
    let rejected = control.handle(&service, &state, server).await.unwrap_err();
    assert_eq!(rejected.kind(), ErrorKind::PermissionDenied);
    drop(client);

    control.owner = actual_uid;
    let (mut client, server) = UnixStream::pair().unwrap();
    client
        .write_all(&vec![b' '; MAX_COMMAND_BYTES as usize + 1])
        .await
        .unwrap();
    client.shutdown().await.unwrap();
    let rejected = control.handle(&service, &state, server).await.unwrap_err();
    assert_eq!(rejected.kind(), ErrorKind::PermissionDenied);

    let (mut client, server) = UnixStream::pair().unwrap();
    client.write_all(br#"{"action":"status"}"#).await.unwrap();
    client.shutdown().await.unwrap();
    control.handle(&service, &state, server).await.unwrap();
    let mut reply = Vec::new();
    client.read_to_end(&mut reply).await.unwrap();
    let view: serde_json::Value = serde_json::from_slice(&reply).unwrap();
    assert_eq!(view["state"], "unlinked");
    assert!(view["peers"].as_array().unwrap().is_empty());
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM BluefinMeshSessions")
            .fetch_one(service.db.pool())
            .await
            .unwrap(),
        0
    );
}

#[tokio::test]
async fn signed_native_review_of_http_changes_is_single_use_and_session_bound() {
    use crate::test_support::{FixedAuth, authenticated_user_info, fake_state};
    use axum::{
        body::{Body, to_bytes},
        http::{Request as HttpRequest, StatusCode},
    };
    use serde_json::{Value, json};
    use tower::ServiceExt;
    let service = service().await;
    let make = |session: &str| {
        let mut auth = authenticated_user_info();
        auth.token = Some(ferrofin_model::secret::Secret::new(session));
        Arc::make_mut(auth.user_policy.as_mut().unwrap()).is_administrator = true;
        let mut inner = (*fake_state()).clone();
        inner.auth_service = Arc::new(FixedAuth(auth));
        AppState::from_inner(inner).with_device_links(service.clone())
    };
    let state = make("session-one");
    let router = crate::router::create_router(state.clone());
    let send = |app: axum::Router, action: &'static str| async move {
        let result = app
            .oneshot(
                HttpRequest::builder()
                    .uri("/Bluefin/Connect/Devices")
                    .method("POST")
                    .header("content-type", "application/json")
                    .body(Body::from(json!({"action":action}).to_string()))
                    .unwrap(),
            )
            .await
            .unwrap();
        (
            result.status(),
            serde_json::from_slice::<Value>(
                &to_bytes(result.into_body(), 1_048_576).await.unwrap(),
            )
            .unwrap_or_default(),
        )
    };
    let root = tempfile::tempdir().unwrap();
    fs::set_permissions(root.path(), fs::Permissions::from_mode(0o700)).unwrap();
    let control = LocalControl::bind(&root.path().join("device.sock"), None).unwrap();
    let decide = |request: Value| {
        let control = &control;
        let state = &state;
        let service = &service;
        async move {
            let (mut client, server) = UnixStream::pair().unwrap();
            client
                .write_all(request.to_string().as_bytes())
                .await
                .unwrap();
            client.shutdown().await.unwrap();
            control.handle(service, state, server).await.unwrap();
            let mut response = Vec::new();
            client.read_to_end(&mut response).await.unwrap();
            serde_json::from_slice::<Value>(&response).unwrap()
        }
    };
    assert_eq!(send(router.clone(), "status").await.0, StatusCode::OK);
    let (status, pending) = send(router.clone(), "close").await;
    assert_eq!(status, StatusCode::PRECONDITION_REQUIRED);
    let list = decide(json!({"action":"pendingApprovals"})).await;
    assert_eq!(list[0]["id"], pending["id"]);
    assert!(!list.to_string().contains("session-one"));
    assert_eq!(
        decide(json!({"action":"approveRequest","id":pending["id"]})).await["approved"],
        true
    );
    let alt = crate::router::create_router(make("session-two"));
    assert_eq!(
        send(alt, "close").await.0,
        StatusCode::PRECONDITION_REQUIRED
    );
    assert_eq!(
        send(router.clone(), "resume").await.0,
        StatusCode::PRECONDITION_REQUIRED
    );
    let (first, second) =
        tokio::join!(send(router.clone(), "close"), send(router.clone(), "close"));
    assert!([first.0, second.0].contains(&StatusCode::OK));
    assert!([first.0, second.0].contains(&StatusCode::PRECONDITION_REQUIRED));
    let (_, retry) = send(router.clone(), "close").await;
    assert_ne!(retry["id"], pending["id"]);
    assert_eq!(
        decide(json!({"action":"denyRequest","id":retry["id"]})).await["approved"],
        false
    );
    assert_ne!(send(router.clone(), "close").await.1["id"], retry["id"]);
    // The ordinary client deletion route also accepts Connect grants. Its
    // mixed and repeated query parameters use the controller's own decoder.
    let target = "ad".repeat(32);
    let response = router
        .oneshot(
            HttpRequest::builder()
                .method("DELETE")
                .uri(format!("/Devices?id=ordinary&ID=bluefin-mesh%3A{target}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::PRECONDITION_REQUIRED);
    assert!(
        decide(json!({"action":"pendingApprovals"}))
            .await
            .as_array()
            .unwrap()
            .iter()
            .any(|entry| entry["details"]["devices"][0] == target)
    );
}

#[tokio::test]
async fn managed_passkey_review_requires_the_exact_ticket_device_and_assertion() {
    use super::super::review::pair_passkey;
    let service = service().await;
    let state = crate::test_support::fake_state().with_device_links(service.clone());
    let user = Uuid::new_v4();
    let ticket = Uuid::new_v4();
    let review = |ticket, device, assertion: &'static [u8], enroll| {
        pair_passkey(&state, user, ticket, device, assertion, enroll)
    };
    assert!(
        review(ticket, "device", b"assertion", true)
            .await
            .unwrap()
            .is_some()
    );
    let pending = service.pending_reviews().await.unwrap();
    assert!(!pending.to_string().contains("assertion"));
    let id = Uuid::parse_str(pending[0]["id"].as_str().unwrap()).unwrap();
    service.decide_review(id, true).await.unwrap();
    assert!(
        review(Uuid::new_v4(), "device", b"assertion", true)
            .await
            .unwrap()
            .is_some()
    );
    assert!(
        review(ticket, "other", b"assertion", true)
            .await
            .unwrap()
            .is_some()
    );
    assert!(
        review(ticket, "device", b"other", true)
            .await
            .unwrap()
            .is_some()
    );
    assert!(
        review(ticket, "device", b"assertion", false)
            .await
            .unwrap()
            .is_some()
    );
    assert!(
        review(ticket, "device", b"assertion", true)
            .await
            .unwrap()
            .is_none()
    );
    assert!(
        review(ticket, "device", b"assertion", true)
            .await
            .unwrap()
            .is_some()
    );
}
