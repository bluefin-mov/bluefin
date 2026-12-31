//! One-time, local owner review for the transition from schema 71.
//! Store a digest of the exact roster, never a blanket migration flag.
//! No network endpoint, pairing code or credential is needed.
use crate::{DbError, Result};
use sha2::{Digest, Sha256};
use sqlx::{Connection, Row, SqliteConnection, migrate::Migrator, sqlite::SqliteRow};
use uuid::Uuid;

const REVIEW: &str = "bluefin.reviewed-libraries.71";
const ROSTER: &str = include_str!("bluefin_roster.sql");

fn changed() -> DbError {
    DbError::BluefinReview
}

/// The operator can check, explicitly approve or cancel a pending migration.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Review {
    /// Report aggregate counts only.
    Check,
    /// Pin the precise current bindings at the expected count.
    Prepare(usize),
    /// Discard the review without changing the running grants.
    Cancel,
}

/// A summary without personal information or device identifiers.
#[derive(Debug)]
pub struct Summary {
    /// Live library shares in the review.
    pub shares: usize,
    /// Read-only shares that depend on another live session.
    pub children: usize,
    /// Shares with a saved passkey recovery record.
    pub saved: usize,
    /// Old aliases that need separate private viewers.
    pub aliases: usize,
    /// True if the stored approval matches the current snapshot.
    pub prepared: bool,
}

async fn marker(db: &mut SqliteConnection) -> Result<Option<String>> {
    Ok(
        sqlx::query_scalar("SELECT Value FROM FerrofinMeta WHERE Key=?")
            .bind(REVIEW)
            .fetch_optional(db)
            .await?,
    )
}

async fn clear(db: &mut SqliteConnection) -> Result<()> {
    sqlx::query("DELETE FROM FerrofinMeta WHERE Key=?")
        .bind(REVIEW)
        .execute(db)
        .await?;
    Ok(())
}

async fn snapshot(db: &mut SqliteConnection) -> Result<(Vec<SqliteRow>, String)> {
    let version: i64 = sqlx::query_scalar("SELECT coalesce(max(version),0) FROM _sqlx_migrations")
        .fetch_one(&mut *db)
        .await?;
    if version != 71 {
        return Err(changed());
    }
    let now = chrono::Utc::now().timestamp_millis();
    let active: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM BluefinDeviceAccess a
        JOIN BluefinMeshSessions s ON s.Id=a.SessionId WHERE a.State='consumed'
        AND s.Revoked=0 AND s.Expires>?",
    )
    .bind(now)
    .fetch_one(&mut *db)
    .await?;
    let rows = sqlx::query(ROSTER).bind(now).fetch_all(&mut *db).await?;
    if rows.is_empty() || usize::try_from(active).ok() != Some(rows.len()) {
        return Err(changed());
    }
    let mut digest = Sha256::new();
    for row in &rows {
        let folders: &str = row.try_get("Folders")?;
        if folders.len() > 9471
            || folders.split(',').any(|f| {
                !Uuid::parse_str(f)
                    .is_ok_and(|u| !u.is_nil() && u.to_string().to_ascii_uppercase() == f)
            })
        {
            return Err(changed());
        }
        digest.update(row.try_get::<&str, _>("Binding")?);
        digest.update([0]);
        digest.update(folders);
        digest.update([0]);
        digest.update(row.try_get::<&str, _>("Collections")?);
        digest.update([0]);
    }
    use std::fmt::Write as _;
    let mut checksum = String::with_capacity(64);
    for byte in digest.finalize() {
        write!(checksum, "{byte:02x}").map_err(|_| changed())?;
    }
    Ok((rows, checksum))
}

/// Review the local, already approved collection lists. No live permissions change.
///
/// # Errors
/// Refuses a different schema, partial roster or incomplete evidence.
pub async fn review(db: &mut SqliteConnection, action: Review) -> Result<Summary> {
    let mut tx = if action == Review::Check {
        db.begin().await?
    } else {
        db.begin_with("BEGIN IMMEDIATE").await?
    };
    if action == Review::Cancel {
        clear(&mut tx).await?;
        tx.commit().await?;
        return Ok(Summary {
            shares: 0,
            children: 0,
            saved: 0,
            aliases: 0,
            prepared: false,
        });
    }
    let (rows, digest) = snapshot(&mut tx).await?;
    if let Review::Prepare(expected) = action {
        if expected != rows.len() {
            return Err(changed());
        }
        sqlx::query(
            "INSERT INTO FerrofinMeta(Key,Value) VALUES(?,?)
                    ON CONFLICT(Key) DO UPDATE SET Value=excluded.Value",
        )
        .bind(REVIEW)
        .bind(&digest)
        .execute(&mut *tx)
        .await?;
    }
    let prepared = marker(&mut tx).await?.as_ref() == Some(&digest);
    tx.commit().await?;
    Ok(Summary {
        shares: rows.len(),
        saved: rows.iter().filter(|r| r.get::<bool, _>("Saved")).count(),
        children: rows.iter().filter(|r| r.get::<bool, _>("Child")).count(),
        aliases: rows
            .iter()
            .filter(|r| r.get::<&str, _>("ViewerId") == r.get::<&str, _>("UserId"))
            .count(),
        prepared,
    })
}

// Keep the original revocation and approval receipts immutable. Move only
// reviewed access rows into a transaction-local staging table during the
// layout conversion. Sessions, passkey records and viewer bindings stay put.
// No other connection can observe a half-migrated database.
pub(crate) async fn migrate(db: &mut SqliteConnection, migrations: &Migrator) -> Result<()> {
    let meta: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM sqlite_schema WHERE type='table' AND name='FerrofinMeta')",
    )
    .fetch_one(&mut *db)
    .await?;
    if !meta {
        migrations.run(db).await?;
        return Ok(());
    }
    let v71: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM sqlite_schema WHERE type='table' AND name='_sqlx_migrations')",
    )
    .fetch_one(&mut *db)
    .await?
        && sqlx::query_scalar::<_, i64>("SELECT coalesce(max(version),0) FROM _sqlx_migrations")
            .fetch_one(&mut *db)
            .await?
            == 71;
    if !v71 && marker(db).await?.is_none() {
        migrations.run(db).await?;
        return Ok(());
    }
    let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
    if marker(&mut tx).await?.is_none() {
        // Do not let a lost review turn a routine upgrade into a bulk withdrawal.
        // Leave the old schema and every credential untouched for owner review.
        let live: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM BluefinDeviceAccess a
             JOIN BluefinMeshSessions s ON s.Id=a.SessionId
             WHERE a.State='consumed' AND s.Revoked=0 AND s.Expires>?)",
        )
        .bind(chrono::Utc::now().timestamp_millis())
        .fetch_one(&mut *tx)
        .await?;
        if live {
            return Err(changed());
        }
        migrations.run(&mut *tx).await?;
        tx.commit().await?;
        return Ok(());
    }
    let (rows, digest) = snapshot(&mut tx).await?;
    if marker(&mut tx).await? != Some(digest) {
        return Err(changed());
    }
    sqlx::raw_sql(
        "CREATE TEMP TABLE ReviewedAccess AS SELECT * FROM BluefinDeviceAccess WHERE 0;
        CREATE TEMP TABLE CurrentBluefinLogins AS SELECT s.Id FROM BluefinMeshSessions s
        WHERE s.Revoked=0 AND s.Expires>CAST(unixepoch('subsec')*1000 AS INTEGER)
          AND NOT EXISTS (SELECT 1 FROM BluefinDeviceAccess a WHERE a.SessionId=s.Id);",
    )
    .execute(&mut *tx)
    .await?;
    for row in &rows {
        sqlx::query(
            "INSERT INTO temp.ReviewedAccess SELECT * FROM BluefinDeviceAccess WHERE SessionId=?",
        )
        .bind(row.try_get::<&str, _>("SessionId")?)
        .execute(&mut *tx)
        .await?;
    }
    sqlx::query("DELETE FROM BluefinDeviceAccess WHERE Id IN (SELECT Id FROM temp.ReviewedAccess)")
        .execute(&mut *tx)
        .await?;
    migrations.run(&mut *tx).await?;
    sqlx::raw_sql(include_str!("bluefin_restore.sql"))
        .execute(&mut *tx)
        .await?;
    for row in &rows {
        let session: &str = row.try_get("SessionId")?;
        let folders: &str = row.try_get("Folders")?;
        let viewer: &str = row.try_get("ViewerId")?;
        let private = viewer != row.try_get::<&str, _>("UserId")?;
        if !row.try_get::<bool, _>("Child")? {
            // Edit individual approved entries in place. Rebuilding the
            // journal with a JSON aggregate can turn arrays into strings
            // across SQLite versions. Pending offers must stay unapproved.
            let indexes: Vec<i64> = sqlx::query_scalar(
                "SELECT h.key FROM BluefinDeviceLinkState d JOIN json_each(d.Peers,'$.library_handoffs') h
                 JOIN temp.ReviewedAccess a ON lower(hex(a.Id))=json_extract(h.value,'$.notice.registrationId')
                 WHERE d.Id=1 AND a.SessionId=? AND a.ParentSessionId IS NULL
                   AND lower(hex(a.ApprovalRequestId))=json_extract(h.value,'$.approvalRequest')
                   AND json_extract(h.value,'$.approved')=1",
            ).bind(session).fetch_all(&mut *tx).await?;
            let [index] = indexes.as_slice() else {
                return Err(changed());
            };
            sqlx::query(
                "UPDATE BluefinDeviceLinkState SET Revision=Revision+1,
                   Peers=json_remove(Peers,'$.automatic_library',?) WHERE Id=1",
            )
            .bind(format!("$.library_handoffs[{index}].automatic"))
            .execute(&mut *tx)
            .await?;
        }
        if private {
            // Only an exclusive hidden viewer can reach this branch. Never
            // edit the library account or a separately enrolled user.
            sqlx::query("UPDATE Permissions SET Value=0 WHERE UserId=? AND Kind IN (3,5,6,10,11,13,15,16,17,18,21,22,23)")
                .bind(viewer).execute(&mut *tx).await?;
            sqlx::query("UPDATE Preferences SET Value=? WHERE UserId=? AND Kind=5")
                .bind(folders)
                .bind(viewer)
                .execute(&mut *tx)
                .await?;
        }
        sqlx::query("INSERT INTO BluefinRetainedGrants(SessionId,Registration,ScopeId,Folders,ViewerId,CanRequest,CanStore)
                SELECT a.SessionId,a.Id,?,?,?,v.CanRequest,v.CanStore FROM BluefinDeviceAccess a
                JOIN BluefinSessionViewers v ON v.SessionId=a.SessionId WHERE a.SessionId=?")
            .bind(Uuid::new_v4().to_string().to_ascii_uppercase()).bind(folders)
            .bind(private.then_some(viewer)).bind(session).execute(&mut *tx).await?;
    }
    let verified: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM BluefinCurrentSessions s
           JOIN temp.ReviewedAccess a ON a.SessionId=s.Id AND a.UserId=s.UserId
             AND a.DevicePublicKey=s.DevicePublicKey WHERE s.Shared=1",
    )
    .fetch_one(&mut *tx)
    .await?;
    let lost: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM temp.CurrentBluefinLogins l
           WHERE NOT EXISTS (SELECT 1 FROM BluefinCurrentSessions s WHERE s.Id=l.Id AND s.Shared=0))",
    )
    .fetch_one(&mut *tx)
    .await?;
    let missing_offer: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM temp.ReviewedAccess a WHERE a.ParentSessionId IS NULL
          AND NOT EXISTS (SELECT 1 FROM BluefinDeviceLinkState d
            JOIN json_each(d.Peers,'$.library_handoffs') h
            WHERE d.Id=1 AND json_type(d.Peers,'$.library_handoffs')='array' AND h.type='object'
              AND json_extract(h.value,'$.notice.registrationId')=lower(hex(a.Id))
              AND json_extract(h.value,'$.approved')=1 AND NOT coalesce(json_extract(h.value,'$.automatic'),0)))",
    ).fetch_one(&mut *tx).await?;
    if lost || missing_offer || usize::try_from(verified).ok() != Some(rows.len()) {
        return Err(changed());
    }
    sqlx::raw_sql("DROP TABLE temp.ReviewedAccess; DROP TABLE temp.CurrentBluefinLogins;")
        .execute(&mut *tx)
        .await?;
    clear(&mut tx).await?;
    tx.commit().await?;
    Ok(())
}
