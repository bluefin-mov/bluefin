//! A v71 mobile/TV family with a dependent viewer. Never exercise real devices.
use ferrofin_db::{
    Database,
    bluefin_upgrade::{Review, review},
};
use sqlx::{Connection, SqliteConnection, migrate::Migrator, sqlite::SqliteConnectOptions};
use std::borrow::Cow;

static MIGRATOR: Migrator = sqlx::migrate!("./migrations");
const LIBRARY: &str = "10000000-0000-0000-0000-000000000001";
const VIEWER: &str = "20000000-0000-0000-0000-000000000002";
const FILM: &str = "30000000-0000-0000-0000-000000000003";
const MUSIC: &str = "40000000-0000-0000-0000-000000000004";
const ROOT: &str = "1111111111111111111111111111111111111111111111111111111111111111";

fn schema_71() -> Migrator {
    Migrator {
        migrations: Cow::Owned(
            MIGRATOR
                .iter()
                .filter(|m| m.version <= 71)
                .cloned()
                .collect(),
        ),
        ..Migrator::DEFAULT
    }
}

async fn seed() -> (tempfile::TempDir, String, SqliteConnection) {
    ferrofin_db::init_sqlite();
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("shares.db");
    let mut c = SqliteConnection::connect_with(
        &SqliteConnectOptions::new()
            .filename(&path)
            .create_if_missing(true)
            .foreign_keys(false),
    )
    .await
    .unwrap();
    schema_71().run(&mut c).await.unwrap();
    sqlx::query("INSERT INTO BluefinMeshAuthority VALUES(1,zeroblob(32),randomblob(32),1)")
        .execute(&mut c)
        .await
        .unwrap();
    for (id, kind) in [
        (FILM, "movies"),
        (MUSIC, "music"),
        ("50000000-0000-0000-0000-000000000005", "photos"),
    ] {
        sqlx::query("INSERT INTO BaseItems(Id,Type,Data,IsFolder,IsInMixedFolder,IsLocked,IsMovie,IsRepeat,IsSeries,IsVirtualItem)
           VALUES(?,'MediaBrowser.Controller.Entities.CollectionFolder',json_object('CollectionType',?),1,0,0,0,0,0,0)")
            .bind(id).bind(kind).execute(&mut c).await.unwrap();
    }
    let now = chrono::Utc::now().timestamp_millis();
    for (i, user) in [(1, LIBRARY), (2, VIEWER)] {
        sqlx::query("INSERT INTO Users(Id,AuthenticationProviderId,DisplayCollectionsView,DisplayMissingEpisodes,EnableAutoLogin,
            EnableLocalPassword,EnableNextEpisodeAutoPlay,EnableUserPreferenceAccess,HidePlayedInLatest,InternalId,
            InvalidLoginAttemptCount,MaxActiveSessions,MustUpdatePassword,PasswordResetProviderId,PlayDefaultAudioTrack,
            RememberAudioSelections,RememberSubtitleSelections,RowVersion,SubtitleMode,SyncPlayAccess,Username,NormalizedUsername)
            VALUES(?1,'test',0,0,0,0,0,0,0,?2,0,0,0,'test',0,0,0,0,0,0,?1,?1)")
            .bind(user).bind(i).execute(&mut c).await.unwrap();
        sqlx::query("INSERT INTO Preferences(Kind,RowVersion,UserId,Value) VALUES(5,0,?,?)")
            .bind(user)
            .bind(format!(
                "{MUSIC},{FILM},50000000-0000-0000-0000-000000000005"
            ))
            .execute(&mut c)
            .await
            .unwrap();
        for kind in [1, 4, 6, 7, 15] {
            sqlx::query("INSERT INTO Permissions(Kind,RowVersion,UserId,Value) VALUES(?,0,?,1)")
                .bind(kind)
                .bind(user)
                .execute(&mut c)
                .await
                .unwrap();
        }
        let id = i.to_string().repeat(64);
        sqlx::query("INSERT INTO BluefinMeshSessions(Id,UserId,DevicePublicKey,DeviceLabel,DeviceId,Created,Expires)
          VALUES(?1,?2,randomblob(1952),'fixture','bluefin-mesh:'||?1,?3,?3+600000)")
            .bind(&id).bind(LIBRARY).bind(now).execute(&mut c).await.unwrap();
        sqlx::query("INSERT INTO BluefinDeviceAccess(Id,RegisterRequestId,RegisterRequestHash,AuthorityId,AuthorityGeneration,
            DevicePublicKey,DeviceLabel,ShortCode,Created,Expires,State,UserId,ApprovalRequestId,ApprovedExpires,
            SessionId,ResolveRequestId,ResolveRequestHash,ParentSessionId)
            SELECT randomblob(32),randomblob(32),zeroblob(32),zeroblob(32),1,DevicePublicKey,DeviceLabel,
            ?,Created,Expires,'consumed',UserId,randomblob(32),Expires,Id,randomblob(32),zeroblob(32),?
            FROM BluefinMeshSessions WHERE Id=?").bind(format!("{i:08}")).bind((i==2).then_some(ROOT))
            .bind(&id).execute(&mut c).await.unwrap();
        sqlx::query(
            "INSERT INTO BluefinSessionViewers(SessionId,ViewerId,VerifiedKey,CanRequest)
             VALUES(?,?,?,?)",
        )
        .bind(&id)
        .bind(user)
        .bind((i == 1).then_some(vec![1u8; 32]))
        .bind(i == 1)
        .execute(&mut c)
        .await
        .unwrap();
    }
    sqlx::query("INSERT INTO BluefinPasskeyViewers SELECT ViewerId,VerifiedKey,ViewerId FROM BluefinSessionViewers WHERE SessionId=?")
        .bind(ROOT).execute(&mut c).await.unwrap();
    sqlx::query(
        "INSERT INTO BluefinPasskeyLibraries SELECT SessionId,randomblob(32),VerifiedKey,?
          FROM BluefinSessionViewers WHERE SessionId=?",
    )
    .bind("sealed".repeat(24))
    .bind(ROOT)
    .execute(&mut c)
    .await
    .unwrap();
    sqlx::query("INSERT INTO BluefinDeviceLinkState SELECT 1,zeroblob(32),1,
        json_object('peers',json_array('peer'),'automatic_library',UserId,'library_handoffs',json_array(
        json_object('approved',1,'automatic',1,'account',UserId,'peer','peer','approvalRequest',lower(hex(ApprovalRequestId)),
        'notice',json_object('peer','peer','registrationId',lower(hex(Id)),'requestId',lower(hex(RegisterRequestId))))))
        FROM BluefinDeviceAccess WHERE SessionId=?").bind(ROOT).execute(&mut c).await.unwrap();
    (root, format!("sqlite://{}", path.display()), c)
}

#[tokio::test]
async fn reviewed_roster_retains_scopes_and_recovery_without_broadening() {
    let (_temp, url, mut c) = seed().await;
    assert!(review(&mut c, Review::Prepare(1)).await.is_err());
    let summary = review(&mut c, Review::Prepare(2)).await.unwrap();
    assert_eq!(
        (
            summary.shares,
            summary.aliases,
            summary.children,
            summary.saved
        ),
        (2, 1, 1, 1)
    );
    c.close().await.unwrap();
    for _ in 0..2 {
        let db = Database::connect(&url).await.unwrap();
        let count: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM BluefinCurrentSessions s JOIN BluefinRetainedGrants g
             ON g.SessionId=s.Id WHERE s.Shared=1 AND s.FolderId=g.ScopeId AND g.Folders=?",
        )
        .bind(format!("{FILM},{MUSIC}"))
        .fetch_one(db.pool())
        .await
        .unwrap();
        assert_eq!(count, 2);
        let flags:(i64,i64,i64,i64)=sqlx::query_as("SELECT (SELECT count(*) FROM BluefinFriendSponsors),
           (SELECT count(*) FROM BluefinScopedViewers),(SELECT count(*) FROM BluefinPasskeyLibraries),
           (SELECT coalesce(json_extract(Peers,'$.library_handoffs[0].automatic'),0) FROM BluefinDeviceLinkState)")
          .fetch_one(db.pool()).await.unwrap();
        assert_eq!(flags, (0, 1, 1, 0));
        let journal: String = sqlx::query_scalar("SELECT Peers FROM BluefinDeviceLinkState")
            .fetch_one(db.pool())
            .await
            .unwrap();
        let journal: serde_json::Value = serde_json::from_str(&journal).unwrap();
        assert!(journal.get("automatic_library").is_none());
        assert_eq!(journal["library_handoffs"][0]["approved"], 1);
        assert_eq!(journal["library_handoffs"][0]["peer"], "peer");
        assert!(journal["library_handoffs"][0].get("automatic").is_none());
        db.close().await;
    }
    let db = Database::connect(&url).await.unwrap();
    sqlx::query("UPDATE BluefinMeshSessions SET Revoked=1 WHERE Id=?")
        .bind(ROOT)
        .execute(db.writer())
        .await
        .unwrap();
    let remaining: (i64, i64) = sqlx::query_as(
        "SELECT (SELECT count(*) FROM BluefinCurrentSessions),
        (SELECT count(*) FROM BluefinPasskeyLibraries)",
    )
    .fetch_one(db.pool())
    .await
    .unwrap();
    assert_eq!(remaining, (0, 0));
}

#[tokio::test]
async fn changed_review_rolls_back_and_never_restores_a_revocation() {
    let (_temp, url, mut c) = seed().await;
    review(&mut c, Review::Prepare(2)).await.unwrap();
    sqlx::query("UPDATE BluefinMeshSessions SET Revoked=1 WHERE Id=?")
        .bind(ROOT)
        .execute(&mut c)
        .await
        .unwrap();
    assert!(Database::connect(&url).await.is_err());
    let status: (i64, i64) = sqlx::query_as(
        "SELECT (SELECT max(version) FROM _sqlx_migrations),sum(Revoked) FROM BluefinMeshSessions",
    )
    .fetch_one(&mut c)
    .await
    .unwrap();
    assert_eq!(status, (71, 2));
    review(&mut c, Review::Cancel).await.unwrap();
    c.close().await.unwrap();
    let db = Database::connect(&url).await.unwrap();
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM BluefinCurrentSessions")
            .fetch_one(db.pool())
            .await
            .unwrap(),
        0
    );
}

#[tokio::test]
async fn an_unrelated_unproven_login_aborts_the_entire_cutover() {
    let (_temp, url, mut c) = seed().await;
    review(&mut c, Review::Prepare(2)).await.unwrap();
    sqlx::query("INSERT INTO BluefinMeshSessions(Id,UserId,DevicePublicKey,DeviceLabel,DeviceId,Created,Expires)
       SELECT ?1,UserId,randomblob(1952),'fixture','bluefin-mesh:'||?1,Created,Expires FROM BluefinMeshSessions LIMIT 1")
       .bind("3".repeat(64)).execute(&mut c).await.unwrap();
    assert!(Database::connect(&url).await.is_err());
    let status: (i64, i64, i64, i64) = sqlx::query_as(
        "SELECT (SELECT max(version) FROM _sqlx_migrations),
       (SELECT count(*) FROM BluefinDeviceAccess),(SELECT count(*) FROM BluefinPasskeyLibraries),
       (SELECT count(*) FROM BluefinMeshSessions WHERE Revoked=1)",
    )
    .fetch_one(&mut c)
    .await
    .unwrap();
    assert_eq!(status, (71, 2, 1, 0));
}

#[tokio::test]
async fn a_changed_collection_at_the_same_id_needs_a_new_review() {
    let (_temp, url, mut c) = seed().await;
    review(&mut c, Review::Prepare(2)).await.unwrap();
    sqlx::query("UPDATE BaseItems SET Path='replacement' WHERE Id=?")
        .bind(FILM)
        .execute(&mut c)
        .await
        .unwrap();
    assert!(!review(&mut c, Review::Check).await.unwrap().prepared);
    assert!(Database::connect(&url).await.is_err());
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT max(version) FROM _sqlx_migrations")
            .fetch_one(&mut c)
            .await
            .unwrap(),
        71
    );
}

#[tokio::test]
async fn an_unreviewed_automatic_share_is_not_grandfathered() {
    let (_temp, url, mut c) = seed().await;
    assert!(!review(&mut c, Review::Check).await.unwrap().prepared);
    assert!(Database::connect(&url).await.is_err());
    let preserved: (i64, i64, i64, i64) = sqlx::query_as(
        "SELECT (SELECT max(version) FROM _sqlx_migrations),
        (SELECT count(*) FROM BluefinDeviceAccess),
        (SELECT count(*) FROM BluefinPasskeyLibraries),
        (SELECT count(*) FROM sqlite_schema WHERE name='BluefinRetainedGrants')",
    )
    .fetch_one(&mut c)
    .await
    .unwrap();
    assert_eq!(preserved, (71, 2, 1, 0));
    assert!(!review(&mut c, Review::Check).await.unwrap().prepared);
}

// Compare the durable v71 fields, including opaque receipt and recovery bytes.
// Do not include the new per-cutover scope IDs or the retired automatic flag.
async fn migration_records(c: &mut SqliteConnection) -> Vec<Vec<String>> {
    let mut records = Vec::new();
    for query in [
        "SELECT json_array(Id,Username,InternalId) FROM Users ORDER BY Id",
        "SELECT json_array(hex(CredentialId),UserId,Credential,NativeAccountBinding,NativeServerIdentity)
         FROM BluefinPasskeys ORDER BY CredentialId",
        "SELECT json_array(hex(AuthorityId),Generation,hex(LiveEpoch)) FROM BluefinMeshAuthority",
        "SELECT json_array(hex(Endpoint),json_extract(Peers,'$.peers'),
            json_remove(Peers,'$.automatic_library','$.library_handoffs[0].automatic'))
         FROM BluefinDeviceLinkState",
        "SELECT json_array(Id,UserId,DeviceId,hex(DevicePublicKey),Created,Expires,Revoked)
         FROM BluefinMeshSessions ORDER BY Id",
        "SELECT json_array(hex(Id),Intent,UserId,State,OutcomeId,hex(ClaimedDevice),ClaimAuthorityGeneration,
             ClaimChallengeId,ClaimServerIdentity,hex(ClaimRequestId),hex(ClaimRequestHash),ClaimExpires)
         FROM BluefinMeshInvites ORDER BY Id",
        "SELECT json_array(Id,hex(InvitationId),State,UserId,SessionId,hex(DevicePublicKey),hex(CredentialId))
         FROM BluefinMeshSignups ORDER BY Id",
        "SELECT json_array(hex(RequestId),hex(DevicePublicKey),hex(RequestHash),Response)
         FROM BluefinMeshReceipts ORDER BY RequestId",
        "SELECT json_array(SessionId,hex(RequestId),hex(DevicePublicKey),hex(RequestHash),Response)
         FROM BluefinMeshSessionRevocations ORDER BY SessionId",
        "SELECT json_array(hex(Id),hex(RegisterRequestId),hex(RegisterRequestHash),hex(AuthorityId),
            AuthorityGeneration,hex(DevicePublicKey),ShortCode,Created,Expires,State,UserId,
            hex(ApprovalRequestId),ApprovedExpires,SessionId,hex(ResolveRequestId),hex(ResolveRequestHash),
            ParentSessionId) FROM BluefinDeviceAccess ORDER BY Id",
        "SELECT json_array(SessionId,ViewerId,hex(VerifiedKey),CanRequest,CanStore)
         FROM BluefinSessionViewers ORDER BY SessionId",
        "SELECT json_array(SessionId,hex(Listener),hex(Verifier),Sealed)
         FROM BluefinPasskeyLibraries ORDER BY SessionId",
        "SELECT json_array(LibraryId,hex(Verifier),ViewerId) FROM BluefinPasskeyViewers ORDER BY LibraryId,Verifier",
    ] {
        records.push(sqlx::query_scalar(query).fetch_all(&mut *c).await.unwrap());
    }
    records
}

async fn review_fixture() -> (
    tempfile::TempDir,
    String,
    SqliteConnection,
    Vec<Vec<String>>,
) {
    let (root, url, mut c) = seed().await;
    // A proven login, a withdrawn login and an unapproved signup alongside the two handoffs.
    sqlx::raw_sql(
        "INSERT INTO BluefinPasskeys(CredentialId,UserId,Credential,NativeAccountBinding,NativeServerIdentity)
         SELECT randomblob(32),UserId,'{}',UserId,lower(hex(randomblob(32))) FROM BluefinMeshSessions LIMIT 1;
         INSERT INTO BluefinMeshSessions(Id,UserId,DevicePublicKey,DeviceLabel,DeviceId,Created,Expires,Revoked)
         SELECT k,UserId,randomblob(1952),'fixture','bluefin-mesh:'||k,Created,Expires,withdrawn
         FROM (SELECT * FROM BluefinMeshSessions LIMIT 1)
         CROSS JOIN (SELECT printf('%064d',3) k,0 withdrawn UNION ALL SELECT printf('%064d',4),1);
         INSERT INTO BluefinMeshInvites(Id,Epoch,CapsuleHash,Intent,UserId,Expires,State,OutcomeId,
             ClaimedDevice,ClaimAuthorityGeneration)
         SELECT randomblob(32),LiveEpoch,randomblob(32),'login',s.UserId,s.Expires,'consumed',s.Id,
             s.DevicePublicKey,t.Generation FROM BluefinMeshSessions s CROSS JOIN BluefinMeshAuthority t
             WHERE s.Id IN (printf('%064d',3),printf('%064d',4));
         INSERT INTO BluefinMeshSessionRevocations(SessionId,RequestId,DevicePublicKey,RequestHash,Response)
         SELECT Id,randomblob(32),DevicePublicKey,randomblob(32),
             json_object('revoked',Id) FROM BluefinMeshSessions WHERE Revoked=1;
         INSERT INTO BluefinMeshInvites(Id,Epoch,CapsuleHash,Intent,Expires,State,OutcomeId,ClaimedDevice,
             ClaimAuthorityGeneration,ClaimChallengeId,ClaimServerIdentity,ClaimRequestId,ClaimRequestHash,
             ClaimExpires) SELECT randomblob(32),LiveEpoch,randomblob(32),'signup',
             (SELECT max(Expires) FROM BluefinMeshSessions),'consumed',lower(hex(randomblob(32))),
             randomblob(1952),Generation,lower(hex(randomblob(32))),lower(hex(randomblob(32))),
             randomblob(32),randomblob(32),(SELECT max(Expires) FROM BluefinMeshSessions)
             FROM BluefinMeshAuthority;
         INSERT INTO BluefinMeshSignups(Id,InvitationId,DevicePublicKey,DeviceLabel,Username,CredentialId,
             Credential,Created,State) SELECT OutcomeId,Id,ClaimedDevice,'fixture','pending',randomblob(32),
             '{}',Expires-600000,'pending' FROM BluefinMeshInvites WHERE Intent='signup';
         INSERT INTO BluefinMeshReceipts(RequestId,DevicePublicKey,RequestHash,Response)
         SELECT randomblob(32),DevicePublicKey,randomblob(32),
             json_object('body',json_object('session',json_object('kind','signup','handle',Id)))
             FROM BluefinMeshSignups;
         INSERT INTO BluefinDeviceAccess(Id,RegisterRequestId,RegisterRequestHash,AuthorityId,AuthorityGeneration,
             DevicePublicKey,DeviceLabel,ShortCode,Created,Expires,State)
         SELECT randomblob(32),randomblob(32),randomblob(32),AuthorityId,AuthorityGeneration,
             randomblob(1952),'pending','00000003',Created,Expires,'pending' FROM BluefinDeviceAccess LIMIT 1;"
    ).execute(&mut c).await.unwrap();
    review(&mut c, Review::Prepare(2)).await.unwrap();
    let before = migration_records(&mut c).await;
    assert!(before.iter().all(|rows| !rows.is_empty()));
    (root, url, c, before)
}

#[tokio::test]
async fn interrupted_review_preserves_bindings_on_retry_and_snapshot_restore() {
    let (root, url, mut c, before) = review_fixture().await;
    // Fail the last write after staging, migration, grant restoration and validation.
    sqlx::raw_sql(
        "CREATE TRIGGER InterruptReview BEFORE DELETE ON FerrofinMeta
         WHEN OLD.Key='bluefin.reviewed-libraries.71'
         BEGIN SELECT RAISE(ABORT,'fixture interrupted cutover'); END;",
    )
    .execute(&mut c)
    .await
    .unwrap();
    c.close().await.unwrap();
    let Err(ferrofin_db::DbError::Sqlx(sqlx::Error::Database(error))) =
        Database::connect(&url).await
    else {
        panic!("expected the injected cutover error");
    };
    assert_eq!(error.message(), "fixture interrupted cutover");

    retry_and_restore(root.path(), &before).await;
}

// Terminate the SQLite worker's entire process during the last write. This
// exercises recovery without a Rust unwind, an explicit rollback or a close.
#[cfg(unix)]
#[tokio::test]
async fn process_loss_before_commit_preserves_review_and_backup() {
    use libsqlite3_sys as ffi;

    unsafe extern "C" fn terminate(
        _: *mut ffi::sqlite3_context,
        _: i32,
        _: *mut *mut ffi::sqlite3_value,
    ) {
        // SAFETY: _exit has no pointer arguments and runs no cleanup handlers.
        unsafe { libc::_exit(71) }
    }

    unsafe extern "C" fn register(
        db: *mut ffi::sqlite3,
        _: *mut *mut std::ffi::c_char,
        _: *const ffi::sqlite3_api_routines,
    ) -> i32 {
        // SAFETY: SQLite supplies a live connection. The name and callback
        // have static lifetimes and there is no application data to release.
        unsafe {
            ffi::sqlite3_create_function_v2(
                db,
                c"fixture_process_loss".as_ptr(),
                0,
                ffi::SQLITE_UTF8,
                std::ptr::null_mut(),
                Some(terminate),
                None,
                None,
                None,
            )
        }
    }

    const CHILD: &str = "BLUEFIN_TEST_REVIEW_PROCESS_LOSS";
    if std::env::var_os(CHILD).is_some() {
        // The child only ever opens its own newly created fixture.
        let (root, url, mut c, before) = review_fixture().await;
        std::fs::write(
            root.path().join("before.json"),
            serde_json::to_vec(&before).unwrap(),
        )
        .unwrap();
        sqlx::raw_sql(
            "CREATE TRIGGER InterruptReview BEFORE DELETE ON FerrofinMeta
             WHEN OLD.Key='bluefin.reviewed-libraries.71'
             BEGIN SELECT fixture_process_loss(); END;",
        )
        .execute(&mut c)
        .await
        .unwrap();
        c.close().await.unwrap();
        // SAFETY: the callback is static and only installed in this subprocess.
        assert_eq!(
            unsafe { ffi::sqlite3_auto_extension(Some(register)) },
            ffi::SQLITE_OK
        );
        let _ = Database::connect(&url).await;
        panic!("cutover returned without reaching the crash point");
    }

    let parent = tempfile::tempdir().unwrap();
    let child = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "reviewed::process_loss_before_commit_preserves_review_and_backup",
        ])
        .env(CHILD, "1")
        .env("TMPDIR", parent.path())
        .output()
        .unwrap();
    assert_eq!(child.status.code(), Some(71), "{child:?}");
    let root = std::fs::read_dir(parent.path())
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .find(|path| path.join("before.json").is_file())
        .unwrap();
    let before: Vec<Vec<String>> =
        serde_json::from_slice(&std::fs::read(root.join("before.json")).unwrap()).unwrap();
    retry_and_restore(&root, &before).await;
}

async fn retry_and_restore(root: &std::path::Path, before: &[Vec<String>]) {
    let url = format!("sqlite://{}", root.join("shares.db").display());
    // Retry the rolled-back file and independently restore the failed boot's actual backup.
    let restored = root.join("restored.db");
    std::fs::copy(root.join("shares.db.pre-0072"), &restored).unwrap();
    for source in [url, format!("sqlite://{}", restored.display())] {
        exercise_cutover(&source, before).await;
    }
}

async fn exercise_cutover(source: &str, before: &[Vec<String>]) {
    let mut old = SqliteConnection::connect(source).await.unwrap();
    assert_eq!(
        sqlx::query_scalar::<_, String>("PRAGMA integrity_check")
            .fetch_all(&mut old)
            .await
            .unwrap(),
        ["ok"]
    );
    assert!(review(&mut old, Review::Check).await.unwrap().prepared);
    assert!(migration_records(&mut old).await == before);
    sqlx::query("DROP TRIGGER InterruptReview")
        .execute(&mut old)
        .await
        .unwrap();
    schema_71().run(&mut old).await.unwrap();

    let db = Database::connect(source).await.unwrap();
    assert!(migration_records(&mut db.pool().acquire().await.unwrap()).await == before);
    let live: Vec<(String, bool)> =
        sqlx::query_as("SELECT Id,Shared FROM BluefinCurrentSessions ORDER BY Id")
            .fetch_all(db.pool())
            .await
            .unwrap();
    assert_eq!(
        live,
        vec![
            (format!("{:064}", 3), false),
            (ROOT.into(), true),
            ("2".repeat(64), true)
        ]
    );
    let grants: Vec<(String, Option<String>, String)> = sqlx::query_as(
        "SELECT SessionId,ViewerId,Folders FROM BluefinRetainedGrants ORDER BY SessionId",
    )
    .fetch_all(db.pool())
    .await
    .unwrap();
    let scope = format!("{FILM},{MUSIC}");
    assert_eq!(
        grants,
        vec![
            (ROOT.into(), None, scope.clone()),
            ("2".repeat(64), Some(VIEWER.into()), scope)
        ]
    );
    let viewers: Vec<String> = sqlx::query_scalar("SELECT ViewerId FROM BluefinScopedViewers")
        .fetch_all(db.pool())
        .await
        .unwrap();
    assert_eq!(viewers, [VIEWER]);
    // The still-open v71 connection can withdraw a parent after cutover.
    // Both handoffs retire while the unrelated direct login remains usable.
    assert_eq!(
        sqlx::query("UPDATE BluefinMeshSessions SET Revoked=1 WHERE Id=?")
            .bind(ROOT)
            .execute(&mut old)
            .await
            .unwrap()
            .rows_affected(),
        1
    );
    let withdrawn = migration_records(&mut old).await;
    old.close().await.unwrap();
    db.close().await;

    let mut legacy_boot = SqliteConnection::connect(source).await.unwrap();
    assert!(matches!(
        schema_71().run(&mut legacy_boot).await,
        Err(sqlx::migrate::MigrateError::VersionMissing(v)) if v > 71
    ));
    legacy_boot.close().await.unwrap();
    let db = Database::connect(source).await.unwrap();
    assert!(migration_records(&mut db.pool().acquire().await.unwrap()).await == withdrawn);
    let remaining: Vec<(String, bool)> =
        sqlx::query_as("SELECT Id,Shared FROM BluefinCurrentSessions")
            .fetch_all(db.pool())
            .await
            .unwrap();
    assert_eq!(remaining, vec![(format!("{:064}", 3), false)]);
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM BluefinPasskeyLibraries")
            .fetch_one(db.pool())
            .await
            .unwrap(),
        0
    );
    db.close().await;
}
