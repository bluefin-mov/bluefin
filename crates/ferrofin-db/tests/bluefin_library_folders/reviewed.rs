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
    .run(&mut c)
    .await
    .unwrap();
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
