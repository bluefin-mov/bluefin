//! Local operator utility. Report aggregate counts only. A rehearsal migrates
//! a disposable copy in a private directory, never the supplied database.
use ferrofin_db::{
    Database,
    bluefin_upgrade::{Review, review},
};
use sqlx::{Connection, SqliteConnection, sqlite::SqliteConnectOptions};
use std::path::Path;

#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let (path, action, trial) =
        match args.as_slice() {
            [path, mode] if mode == "--check" => (path, Review::Check, false),
            [path, mode] if mode == "--rehearse" => (path, Review::Check, true),
            [path, mode, n] if mode == "--prepare" => (path, Review::Prepare(n.parse()?), false),
            [path, mode] if mode == "--cancel" => (path, Review::Cancel, false),
            _ => return Err(
                "usage: bluefin-share-review DATABASE --check|--rehearse|--prepare COUNT|--cancel"
                    .into(),
            ),
        };
    ferrofin_db::init_sqlite();
    let mut db = SqliteConnection::connect_with(
        &SqliteConnectOptions::new()
            .filename(Path::new(path))
            .read_only(action == Review::Check),
    )
    .await?;
    let result = review(&mut db, action).await?;
    if action == Review::Cancel {
        println!("Review removed. No device access changed.");
        return Ok(());
    }
    println!(
        "Active shares {}. Dependent viewers {}. Sealed recovery records {}. Profiles to isolate {}. Review matches {}.",
        result.shares, result.children, result.saved, result.aliases, result.prepared
    );
    if trial {
        let root = tempfile::Builder::new()
            .prefix("bluefin-review-")
            .tempdir()?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(root.path(), std::fs::Permissions::from_mode(0o700))?;
        }
        let copy = root.path().join("review.db");
        let file = copy.to_str().ok_or("Invalid temporary directory")?;
        sqlx::query("VACUUM INTO ?")
            .bind(file)
            .execute(&mut db)
            .await?;
        db.close().await?;
        let mut shadow =
            SqliteConnection::connect_with(&SqliteConnectOptions::new().filename(&copy)).await?;
        if result.prepared {
            if !review(&mut shadow, Review::Check).await?.prepared {
                return Err("The roster changed during the copy".into());
            }
        } else {
            review(&mut shadow, Review::Prepare(result.shares)).await?;
        }
        let passkeys: i64 = sqlx::query_scalar("SELECT count(*) FROM BluefinPasskeys")
            .fetch_one(&mut shadow)
            .await?;
        shadow.close().await?;
        let url = format!("sqlite://{file}");
        for _ in 0..2 {
            let upgraded = Database::connect(&url).await?;
            let (shares, logins, saved): (i64, i64, i64) = sqlx::query_as(
                "SELECT coalesce(sum(s.Shared),0),
                count(*)-coalesce(sum(s.Shared),0),count(b.SessionId) FROM BluefinCurrentSessions s
                LEFT JOIN BluefinPasskeyLibraries b ON b.SessionId=s.Id AND s.Shared=1",
            )
            .fetch_one(upgraded.pool())
            .await?;
            let remaining: i64 = sqlx::query_scalar("SELECT count(*) FROM BluefinPasskeys")
                .fetch_one(upgraded.pool())
                .await?;
            if remaining != passkeys
                || usize::try_from(shares)? != result.shares
                || usize::try_from(saved)? != result.saved
            {
                return Err(
                    "Rehearsal did not retain all approved shares and passkey records".into(),
                );
            }
            println!(
                "Rehearsal verified {shares} shares, {logins} direct sign-ins, {passkeys} account passkey(s) and {saved} sealed recovery records."
            );
            upgraded.close().await;
        }
    }
    Ok(())
}
