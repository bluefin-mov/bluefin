use super::*;

async fn stream_fixture() -> (Fixture, DeviceIdentity, String, MeshAuthorization) {
    stream_fixture_on(Fixture::new().await).await
}

async fn stream_fixture_on(f: Fixture) -> (Fixture, DeviceIdentity, String, MeshAuthorization) {
    let user = f
        .state
        .users
        .create_signup_user("stream-owner", "Synthetic long password only")
        .await
        .unwrap();
    let user = Uuid::parse_str(&user.id).unwrap();
    seed_collection(&f.db, MOVIES, "movies").await;
    policy(&f, user, PermissionKind::EnableAllFolders, true).await;
    let device = DeviceIdentity::from_seed([37; 32]).unwrap();
    let session = hex(&[38; 32]);
    let mut tx = f.db.writer().begin().await.unwrap();
    f.service
        .insert_session(
            &mut tx,
            &session,
            user,
            &device.public_key(),
            "Stream device",
            now(),
        )
        .await
        .unwrap();
    enrollment(&mut tx, &session).await;
    tx.commit().await.unwrap();
    mesh_test_bearer(&f, &session).await;
    let auth = f
        .service
        .authorization(&f.state, &device.public_key(), &session, "test")
        .await
        .unwrap();
    f.service
        .authorize_stream_part(&device.public_key(), &session, &auth)
        .await
        .unwrap();
    (f, device, session, auth)
}

async fn policy(f: &Fixture, user: Uuid, kind: PermissionKind, value: bool) {
    sqlx::query("INSERT INTO Permissions(UserId,Kind,Value,RowVersion) VALUES(?,?,?,0) ON CONFLICT(UserId,Kind) DO UPDATE SET Value=excluded.Value")
        .bind(guid_to_db(user)).bind(i32::from(kind)).bind(value).execute(f.db.writer()).await.unwrap();
}

async fn delegated(
    f: &Fixture,
    device: &DeviceIdentity,
    session: &str,
    owner: Uuid,
    parent: Option<&str>,
) {
    let nonce = digest(session.as_bytes());
    sqlx::query("INSERT INTO BluefinDeviceAccess(Id,RegisterRequestId,RegisterRequestHash,AuthorityId,AuthorityGeneration,DevicePublicKey,DeviceLabel,ShortCode,Created,Expires,State,UserId,ApprovalRequestId,ApprovedExpires,SessionId,ResolveRequestId,ResolveRequestHash,ParentSessionId,FolderId) VALUES(?1,?2,?3,?4,1,?5,'Stream child',?14,?6,?7,'consumed',?8,?9,?7,?10,?11,?12,?13,?15)")
        .bind(nonce.to_vec()).bind(nonce.to_vec()).bind(nonce.to_vec()).bind(f.service.authority.to_vec())
        .bind(device.public_key()).bind(now()).bind(now()+SESSION_MS).bind(guid_to_db(owner))
        .bind(nonce.to_vec()).bind(session).bind(nonce.to_vec()).bind(nonce.to_vec()).bind(parent)
        .bind(hex(&nonce[..4]).to_ascii_uppercase()).bind(guid_to_db(MOVIES))
        .execute(f.db.writer()).await.unwrap();
}

#[tokio::test]
async fn media_stream_auth_checks_current_policy_without_token_or_mutation_gate() {
    let (f, device, session, auth) = stream_fixture().await;
    let gate = f.service.gate.lock().await;
    tokio::time::timeout(
        std::time::Duration::from_millis(500),
        f.service
            .authorize_stream_part(&device.public_key(), &session, &auth),
    )
    .await
    .unwrap()
    .unwrap();
    drop(gate);
    for (kind, value) in [
        (PermissionKind::EnableRemoteAccess, false),
        (PermissionKind::IsDisabled, true),
    ] {
        policy(&f, auth.library_user, kind, value).await;
        assert!(
            f.service
                .authorize_stream_part(&device.public_key(), &session, &auth)
                .await
                .is_err()
        );
        policy(&f, auth.library_user, kind, !value).await;
        f.service
            .authorize_stream_part(&device.public_key(), &session, &auth)
            .await
            .unwrap();
    }
    sqlx::query("DELETE FROM Permissions WHERE UserId=? AND Kind=?")
        .bind(guid_to_db(auth.library_user))
        .bind(i32::from(PermissionKind::EnableRemoteAccess))
        .execute(f.db.writer())
        .await
        .unwrap();
    assert!(
        f.service
            .authorize_stream_part(&device.public_key(), &session, &auth)
            .await
            .is_err()
    );
    assert_eq!(f.sessions.mint_attempts(), 0);
}

#[tokio::test]
async fn media_stream_auth_rejects_revoked_expired_wrong_key_and_replaced_epoch() {
    for scenario in ["revoked", "expired", "epoch"] {
        let (f, device, session, auth) = stream_fixture().await;
        let wrong = DeviceIdentity::from_seed([45; 32]).unwrap();
        assert!(
            f.service
                .authorize_stream_part(&wrong.public_key(), &session, &auth)
                .await
                .is_err()
        );
        assert!(
            f.service
                .authorize_stream_part(&device.public_key(), &hex(&[46; 32]), &auth)
                .await
                .is_err()
        );
        let (query, value): (&'static str, i64) = match scenario {
            "revoked" => ("UPDATE BluefinMeshSessions SET Revoked=? WHERE Id=?", 1),
            "expired" => (
                "UPDATE BluefinMeshSessions SET Expires=? WHERE Id=?",
                now() - 1,
            ),
            _ => (
                "UPDATE BluefinMeshSessions SET Expires=? WHERE Id=?",
                now() - 1,
            ),
        };
        if scenario == "epoch" {
            sqlx::query("UPDATE BluefinMeshAuthority SET LiveEpoch=? WHERE Id=1")
                .bind(vec![47u8; 32])
                .execute(f.db.writer())
                .await
                .unwrap();
        } else {
            sqlx::query(query)
                .bind(value)
                .bind(&session)
                .execute(f.db.writer())
                .await
                .unwrap();
        }
        assert!(
            f.service
                .authorize_stream_part(&device.public_key(), &session, &auth)
                .await
                .is_err()
        );
    }
}

#[tokio::test]
async fn media_stream_auth_uses_original_owner_and_keeps_unrelated_accounts_independent() {
    let (f, device, session, auth) = stream_fixture().await;
    let other = f
        .state
        .users
        .create_signup_user("other-stream-owner", "Another synthetic password")
        .await
        .unwrap();
    let other = Uuid::parse_str(&other.id).unwrap();
    policy(&f, other, PermissionKind::IsDisabled, true).await;
    f.service
        .authorize_stream_part(&device.public_key(), &session, &auth)
        .await
        .unwrap();
    // Isolate identity binding from policy rejection: both accounts are
    // enabled when the session's owner is changed under an admitted response.
    policy(&f, other, PermissionKind::IsDisabled, false).await;
    sqlx::query("UPDATE BluefinMeshSessions SET UserId=? WHERE Id=?")
        .bind(guid_to_db(other))
        .bind(&session)
        .execute(f.db.writer())
        .await
        .unwrap();
    assert!(
        f.service
            .authorize_stream_part(&device.public_key(), &session, &auth)
            .await
            .is_err()
    );
}

#[tokio::test]
async fn media_stream_auth_checks_parent_revocation_expiry_and_account() {
    for scenario in ["revoked", "expired", "foreign", "deleted"] {
        let (f, device, session, auth) = stream_fixture().await;
        let parent = hex(&[48; 32]);
        let mut tx = f.db.writer().begin().await.unwrap();
        f.service
            .insert_session(
                &mut tx,
                &parent,
                auth.library_user,
                &DeviceIdentity::from_seed([49; 32]).unwrap().public_key(),
                "Parent",
                now(),
            )
            .await
            .unwrap();
        enrollment(&mut tx, &parent).await;
        tx.commit().await.unwrap();
        delegated(&f, &device, &session, auth.library_user, Some(&parent)).await;
        let viewer = f
            .service
            .session_viewer(&f.state, &session, auth.library_user)
            .await
            .unwrap()
            .unwrap();
        assert_ne!(viewer.user, auth.library_user);
        mesh_test_bearer(&f, &session).await;
        // A captured account session cannot be used after changing to a share.
        assert!(
            f.service
                .authorize_stream_part(&device.public_key(), &session, &auth)
                .await
                .is_err()
        );
        let auth = f
            .service
            .authorization(&f.state, &device.public_key(), &session, "test")
            .await
            .unwrap();
        f.service
            .authorize_stream_part(&device.public_key(), &session, &auth)
            .await
            .unwrap();
        match scenario {
            "revoked" => {
                sqlx::query("UPDATE BluefinMeshSessions SET Revoked=1 WHERE Id=?")
                    .bind(&parent)
                    .execute(f.db.writer())
                    .await
                    .unwrap();
            }
            "expired" => {
                sqlx::query("UPDATE BluefinMeshSessions SET Expires=? WHERE Id=?")
                    .bind(now() - 1)
                    .bind(&parent)
                    .execute(f.db.writer())
                    .await
                    .unwrap();
            }
            "foreign" => {
                let other = f
                    .state
                    .users
                    .create_signup_user("foreign-parent-owner", "Synthetic parent password")
                    .await
                    .unwrap();
                sqlx::query("UPDATE BluefinMeshSessions SET UserId=? WHERE Id=?")
                    .bind(other.id)
                    .bind(&parent)
                    .execute(f.db.writer())
                    .await
                    .unwrap();
            }
            _ => {
                sqlx::query("DELETE FROM BluefinMeshSessions WHERE Id=?")
                    .bind(&parent)
                    .execute(f.db.writer())
                    .await
                    .unwrap();
            }
        }
        assert!(
            f.service
                .authorize_stream_part(&device.public_key(), &session, &auth)
                .await
                .is_err()
        );
    }
}

#[tokio::test]
async fn media_stream_auth_preserves_viewer_scope_and_current_permissions() {
    let (f, device, session, mut auth) = stream_fixture().await;
    delegated(&f, &device, &session, auth.library_user, None).await;
    let viewer = f
        .service
        .session_viewer(&f.state, &session, auth.library_user)
        .await
        .unwrap()
        .unwrap()
        .user;
    sqlx::query("UPDATE BluefinSessionViewers SET CanRequest=1,CanStore=1 WHERE SessionId=?")
        .bind(&session)
        .execute(f.db.writer())
        .await
        .unwrap();
    // A device originally admitted as the owner cannot switch profile midstream.
    assert!(
        f.service
            .authorize_stream_part(&device.public_key(), &session, &auth)
            .await
            .is_err()
    );
    // Assigning the viewer retires the original owner's internal bearer.
    let stamp = chrono::Utc::now().to_rfc3339();
    sqlx::query("INSERT INTO Devices(AccessToken,AppName,AppVersion,DateCreated,DateLastActivity,DateModified,DeviceId,DeviceName,IsActive,UserId) VALUES(?,?,?,?,?,?,?,?,1,?)")
        .bind("synthetic-viewer-stream-bearer").bind("Bluefin").bind("1")
        .bind(&stamp).bind(&stamp).bind(&stamp).bind(&auth.device_id)
        .bind("Stream viewer").bind(guid_to_db(viewer)).execute(f.db.writer()).await.unwrap();
    auth = f
        .service
        .authorization(&f.state, &device.public_key(), &session, "test")
        .await
        .unwrap();
    assert_eq!(auth.viewer.as_ref().map(|v| v.user), Some(viewer));
    f.service
        .authorize_stream_part(&device.public_key(), &session, &auth)
        .await
        .unwrap();
    for (kind, value) in [
        (PermissionKind::EnableRemoteAccess, false),
        (PermissionKind::IsDisabled, true),
    ] {
        policy(&f, viewer, kind, value).await;
        assert!(
            f.service
                .authorize_stream_part(&device.public_key(), &session, &auth)
                .await
                .is_err()
        );
        policy(&f, viewer, kind, !value).await;
    }
    policy(
        &f,
        auth.library_user,
        PermissionKind::EnableRemoteAccess,
        false,
    )
    .await;
    assert!(
        f.service
            .authorize_stream_part(&device.public_key(), &session, &auth)
            .await
            .is_err()
    );
    policy(
        &f,
        auth.library_user,
        PermissionKind::EnableRemoteAccess,
        true,
    )
    .await;
    sqlx::query("UPDATE BluefinSessionViewers SET CanStore=0 WHERE SessionId=?")
        .bind(&session)
        .execute(f.db.writer())
        .await
        .unwrap();
    assert!(
        f.service
            .authorize_stream_part(&device.public_key(), &session, &auth)
            .await
            .is_err()
    );
    sqlx::query("UPDATE BluefinSessionViewers SET CanStore=1, ViewerId=NULL WHERE SessionId=?")
        .bind(&session)
        .execute(f.db.writer())
        .await
        .unwrap();
    assert!(
        f.service
            .authorize_stream_part(&device.public_key(), &session, &auth)
            .await
            .is_err()
    );
    assert_eq!(f.sessions.mint_attempts(), 0);
}

#[tokio::test]
async fn media_stream_auth_rejects_delegation_by_a_guest_even_with_live_ancestors() {
    let (f, device, session, auth) = stream_fixture().await;
    let parent = hex(&[51; 32]);
    let root = hex(&[52; 32]);
    let parent_device = DeviceIdentity::from_seed([53; 32]).unwrap();
    let mut tx = f.db.writer().begin().await.unwrap();
    for (id, key) in [
        (&parent, parent_device.public_key()),
        (
            &root,
            DeviceIdentity::from_seed([54; 32]).unwrap().public_key(),
        ),
    ] {
        f.service
            .insert_session(&mut tx, id, auth.library_user, &key, "Ancestor", now())
            .await
            .unwrap();
        enrollment(&mut tx, id).await;
    }
    tx.commit().await.unwrap();
    delegated(&f, &device, &session, auth.library_user, Some(&parent)).await;
    delegated(&f, &parent_device, &parent, auth.library_user, Some(&root)).await;
    sqlx::query("INSERT INTO BluefinSessionViewers(SessionId,ViewerId) VALUES(?,?)")
        .bind(&session)
        .bind(guid_to_db(auth.library_user))
        .execute(f.db.writer())
        .await
        .unwrap();
    assert!(
        f.service
            .authorization(&f.state, &device.public_key(), &session, "test")
            .await
            .is_err()
    );
    assert!(
        f.service
            .authorize_stream_part(&device.public_key(), &session, &auth)
            .await
            .is_err()
    );
    sqlx::query("UPDATE BluefinMeshSessions SET Expires=? WHERE Id=?")
        .bind(now() - 1)
        .bind(&root)
        .execute(f.db.writer())
        .await
        .unwrap();
    assert!(
        f.service
            .authorize_stream_part(&device.public_key(), &session, &auth)
            .await
            .is_err()
    );
}

#[tokio::test]
async fn media_stream_auth_denies_clock_rollback_and_overlong_sessions_at_both_boundaries() {
    for delta in [1, -1] {
        let (f, device, session, admitted) = stream_fixture().await;
        let start = if delta > 0 {
            now() + 60_000
        } else {
            now() - 100
        };
        let end = start + SESSION_MS + i64::from(delta < 0);
        sqlx::query("UPDATE BluefinMeshSessions SET Created=?,Expires=? WHERE Id=?")
            .bind(start)
            .bind(end)
            .bind(&session)
            .execute(f.db.writer())
            .await
            .unwrap();
        assert!(
            f.service
                .authorization(&f.state, &device.public_key(), &session, "test")
                .await
                .is_err()
        );
        assert!(
            f.service
                .authorize_stream_part(&device.public_key(), &session, &admitted)
                .await
                .is_err()
        );
    }
}

#[tokio::test]
async fn media_stream_auth_requires_current_issuer_and_retains_scope_on_grant_cleanup() {
    for change in [
        "UPDATE BluefinMeshAuthority SET Generation=Generation+1 WHERE Id=1",
        "DELETE FROM BluefinDeviceAccess WHERE State='consumed'",
    ] {
        let (f, device, session, auth) = stream_fixture().await;
        delegated(&f, &device, &session, auth.library_user, None).await;
        f.service
            .session_viewer(&f.state, &session, auth.library_user)
            .await
            .unwrap()
            .unwrap();
        mesh_test_bearer(&f, &session).await;
        let mut admitted = f
            .service
            .authorization(&f.state, &device.public_key(), &session, "test")
            .await
            .unwrap();
        f.service
            .authorize_stream_part(&device.public_key(), &session, &admitted)
            .await
            .unwrap();
        let viewer = admitted.viewer.unwrap();
        admitted.viewer.as_mut().unwrap().folder = Uuid::new_v4();
        assert!(
            f.service
                .authorize_stream_part(&device.public_key(), &session, &admitted)
                .await
                .is_err()
        );
        admitted.viewer = Some(viewer);
        sqlx::query(change).execute(f.db.writer()).await.unwrap();
        assert!(
            f.service
                .authorization(&f.state, &device.public_key(), &session, "test")
                .await
                .is_err()
        );
        assert!(
            f.service
                .authorize_stream_part(&device.public_key(), &session, &admitted)
                .await
                .is_err()
        );
    }
}

#[tokio::test]
async fn mesh_direct_enrollment_is_required_even_with_an_existing_internal_token() {
    for change in [
        "DELETE FROM BluefinMeshInvites",
        "UPDATE BluefinMeshInvites SET ClaimedDevice=randomblob(1952)",
        "UPDATE BluefinMeshSessions SET IssuedGeneration=NULL",
        "UPDATE BluefinMeshAuthority SET Generation=Generation+1",
        "UPDATE BluefinMeshAuthority SET AuthorityId=randomblob(32)",
    ] {
        let (f, device, session, admitted) = stream_fixture().await;
        sqlx::query(change).execute(f.db.writer()).await.unwrap();
        assert!(
            f.service
                .authorization(&f.state, &device.public_key(), &session, "test")
                .await
                .is_err()
        );
        assert!(
            f.service
                .authorize_stream_part(&device.public_key(), &session, &admitted)
                .await
                .is_err()
        );
        // The writer must independently reject an attempt to mint a second
        // token from the now unverified device and account pair.
        let stamp = chrono::Utc::now().to_rfc3339();
        let err = sqlx::query("INSERT INTO Devices(AccessToken,AppName,AppVersion,DateCreated,DateLastActivity,DateModified,DeviceId,DeviceName,IsActive,UserId) VALUES(?,?,?,?,?,?,?,?,1,?)")
            .bind("synthetic-refused-token").bind("Bluefin").bind("1")
            .bind(&stamp).bind(&stamp).bind(&stamp).bind(&admitted.device_id)
            .bind("Live issuer test").bind(guid_to_db(admitted.library_user))
            .execute(f.db.writer()).await.unwrap_err();
        assert_eq!(
            err.as_database_error().unwrap().message(),
            "mesh device grant unavailable"
        );
        assert_eq!(f.sessions.mint_attempts(), 0);
    }
}

#[tokio::test]
async fn mesh_router_binds_the_effective_principal_and_device_to_the_admitted_origin() {
    use crate::auth::AuthenticatedIdentity;
    use axum::extract::FromRequestParts;
    use ferrofin_traits::options::AuthorizationInfo;

    let (f, _, _, admitted) = stream_fixture().await;
    let user = f
        .state
        .users
        .get_user_by_id(admitted.library_user)
        .await
        .unwrap()
        .unwrap();
    let verified = AuthorizationInfo {
        user: Some(Arc::new(user)),
        device_id: Some(admitted.device_id.clone()),
        is_authenticated: true,
        ..Default::default()
    };
    for case in ["match", "device", "account", "api-key", "portable"] {
        let mut info = verified.clone();
        let (mut parts, _) = crate::mesh_transport::forwarded_test_request(
            "GET",
            "/Users/Me",
            vec![],
            &admitted,
            "test",
            false,
        )
        .unwrap()
        .into_parts();
        match case {
            "device" => info.device_id = Some("another-device".into()),
            "account" => info.user = None,
            "api-key" => info.is_api_key = true,
            "portable" => {
                parts
                    .extensions
                    .remove::<crate::mesh_transport::MeshOrigin>();
            }
            _ => {}
        }
        parts.extensions.insert(info);
        let result = AuthenticatedIdentity::from_request_parts(&mut parts, &f.state).await;
        assert_eq!(result.is_ok(), case == "match", "{case}");
    }
}

// Optional paired measurement of just the per-record policy path. Use a
// file-backed fixture, interleave the variants and exclude setup and writes.
#[tokio::test]
async fn media_stream_auth_rechecks_every_record_on_a_file_backed_pool() {
    let (f, device, session, auth) = stream_fixture_on(Fixture::file_backed().await).await;
    let key = device.public_key();
    let measure = std::env::var_os("BLUEFIN_PROFILE_RECORDS").is_some();
    let records = if measure {
        5_218_347usize.div_ceil(bluefin_mesh_connect::protocol::RESPONSE_CHUNK_BYTES)
    } else {
        2
    };
    for idle in [false, true, true, false] {
        let begin = std::time::Instant::now();
        for _ in 0..records {
            if idle {
                f.service
                    .authorize_stream_part(&key, &session, &auth)
                    .await
                    .unwrap();
            } else {
                f.service
                    .authorize_record::<false>(&key, &session, &auth)
                    .await
                    .unwrap();
            }
        }
        if measure {
            eprintln!(
                "record-policy idle_first={idle} records={records} elapsed_us={}",
                begin.elapsed().as_micros()
            );
        }
    }
    // A cached plan must still evaluate all values on every record. Exercise
    // both readers with changed bindings before the durable revocation below.
    let other = DeviceIdentity::from_seed([45; 32]).unwrap().public_key();
    let wrong_session = hex(&[46; 32]);
    for _ in 0..3 {
        assert!(
            f.service
                .authorize_stream_part(&other, &session, &auth)
                .await
                .is_err()
        );
        assert!(
            f.service
                .authorize_stream_part(&key, &wrong_session, &auth)
                .await
                .is_err()
        );
        f.service
            .authorize_stream_part(&key, &session, &auth)
            .await
            .unwrap();
    }
    policy(&f, auth.library_user, PermissionKind::IsDisabled, true).await;
    for _ in 0..3 {
        assert!(
            f.service
                .authorize_stream_part(&key, &session, &auth)
                .await
                .is_err()
        );
    }
}
