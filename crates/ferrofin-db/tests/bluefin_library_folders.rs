//! The schema upgrade cannot manufacture consent from the current catalog.
use sqlx::{
    migrate::Migrator,
    sqlite::{SqliteConnectOptions, SqlitePoolOptions},
};
use std::borrow::Cow;

static MIGRATOR: Migrator = sqlx::migrate!("./migrations");

#[tokio::test]
async fn only_explicit_single_library_grants_survive_the_upgrade() {
    ferrofin_db::init_sqlite();
    let pool = SqlitePoolOptions::new()
        .max_connections(1)
        .connect_with(
            SqliteConnectOptions::new()
                .in_memory(true)
                .foreign_keys(false),
        )
        .await
        .unwrap();
    Migrator {
        migrations: Cow::Owned(
            MIGRATOR
                .iter()
                .filter(|m| m.version <= 72)
                .cloned()
                .collect(),
        ),
        ..Migrator::DEFAULT
    }
    .run(&pool)
    .await
    .unwrap();

    let movies = "11111111-1111-1111-1111-111111111111";
    let music = "22222222-2222-2222-2222-222222222222";
    for (folder, kind) in [(movies, "movies"), (music, "music")] {
        sqlx::query("INSERT INTO BaseItems(Id,Type,Data,IsFolder,IsInMixedFolder,IsLocked,IsMovie,IsRepeat,IsSeries,IsVirtualItem)
           VALUES(?,'MediaBrowser.Controller.Entities.CollectionFolder',json_object('CollectionType',?),1,0,0,0,0,0,0)")
            .bind(folder).bind(kind).execute(&pool).await.unwrap();
    }
    for i in 1..=4 {
        let user = format!("00000000-0000-0000-0000-{i:012}");
        sqlx::query("INSERT INTO Users(Id,AuthenticationProviderId,DisplayCollectionsView,DisplayMissingEpisodes,EnableAutoLogin,
            EnableLocalPassword,EnableNextEpisodeAutoPlay,EnableUserPreferenceAccess,HidePlayedInLatest,InternalId,
            InvalidLoginAttemptCount,MaxActiveSessions,MustUpdatePassword,PasswordResetProviderId,PlayDefaultAudioTrack,
            RememberAudioSelections,RememberSubtitleSelections,RowVersion,SubtitleMode,SyncPlayAccess,Username,NormalizedUsername)
            VALUES(?1,'test',0,0,0,0,0,0,0,?2,0,0,0,'test',0,0,0,0,0,0,?1,?1)")
            .bind(&user).bind(i).execute(&pool).await.unwrap();
        let allowed = if i == 3 {
            format!("{movies},{music}")
        } else {
            movies.to_owned()
        };
        sqlx::query("INSERT INTO Preferences(Kind,RowVersion,UserId,Value) VALUES(5,0,?,?)")
            .bind(&user)
            .bind(allowed)
            .execute(&pool)
            .await
            .unwrap();
        sqlx::query("INSERT INTO Permissions(Kind,RowVersion,UserId,Value) VALUES(16,0,?,?)")
            .bind(&user)
            .bind(i == 2)
            .execute(&pool)
            .await
            .unwrap();
        let session = format!("{i:064}");
        sqlx::query("INSERT INTO BluefinMeshSessions(Id,UserId,DevicePublicKey,DeviceLabel,DeviceId,Created,Expires)
          VALUES(?1,?2,zeroblob(1952),'fixture',?1,1,10000)")
            .bind(&session).bind(&user).execute(&pool).await.unwrap();
        sqlx::query("INSERT INTO BluefinDeviceAccess(Id,RegisterRequestId,RegisterRequestHash,AuthorityId,AuthorityGeneration,
            DevicePublicKey,DeviceLabel,ShortCode,Created,Expires,State,UserId,ApprovalRequestId,ApprovedExpires,
            SessionId,ResolveRequestId,ResolveRequestHash) VALUES(randomblob(32),randomblob(32),zeroblob(32),zeroblob(32),
            1,zeroblob(1952),'synthetic',?,1,10000,'consumed',?,randomblob(32),10000,?,randomblob(32),zeroblob(32))")
            .bind(format!("{i:08}")).bind(&user).bind(&session).execute(&pool).await.unwrap();
        if i == 4 {
            sqlx::query("INSERT INTO BluefinSessionViewers(SessionId,ViewerId) VALUES(?,?)")
                .bind(&session)
                .bind(&user)
                .execute(&pool)
                .await
                .unwrap();
        }
    }
    MIGRATOR.run(&pool).await.unwrap();
    let grants: Vec<(Option<String>, bool)> = sqlx::query_as(
        "SELECT a.FolderId,s.Revoked FROM BluefinDeviceAccess a
         JOIN BluefinMeshSessions s ON s.Id=a.SessionId ORDER BY s.Id",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(
        grants,
        vec![
            (Some(movies.into()), false),
            (None, true),
            (None, true),
            (Some(movies.into()), true)
        ]
    );

    // The single live handoff has no viewer row yet. Cleanup must not
    // turn the guest into a direct login even in that interval.
    let session = format!("{:064}", 1);
    let removed = sqlx::query("DELETE FROM BluefinDeviceAccess WHERE SessionId=?")
        .bind(&session)
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(removed.rows_affected(), 1);
    let revoked: bool = sqlx::query_scalar("SELECT Revoked FROM BluefinMeshSessions WHERE Id=?")
        .bind(&session)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert!(revoked);
}
