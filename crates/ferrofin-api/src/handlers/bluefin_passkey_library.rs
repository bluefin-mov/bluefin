//! The browser seals one already-authorized library session. The library
//! retains the opaque result locally and serves it only to the separate
//! passkey-derived ML-DSA identity. A listener seed alone grants no access.
use super::*;
use bluefin_mesh_connect::native::{DeviceIdentity, PqcConnection, PqcEndpoint};
use std::time::Duration;
use tokio::{sync::watch, task::JoinSet};

const ALPN: &str = "bluefin/library-return/1";
const LIMIT: i64 = 32;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Registration {
    #[serde(rename = "type")]
    _kind: RegistrationKind,
    pub(crate) binding: [u8; 32],
    session_id: String,
    listener: [u8; 32],
    verifier: [u8; 32],
    sealed: String,
}
#[derive(Deserialize)]
enum RegistrationKind {
    #[serde(rename = "remember_library")]
    Remember,
}

impl Service {
    pub(crate) async fn remember_library(
        &self,
        state: &AppState,
        peer: &[u8],
        registration: Registration,
    ) -> Result<(), ApiError> {
        let r = registration;
        if self.address.relay_urls.is_empty()
            || !id_valid(&r.session_id)
            || r.listener == [0; 32]
            || r.verifier == [0; 32]
            || !(64..=16384).contains(&r.sealed.len())
            || !r
                .sealed
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || b"+/=".contains(&c))
        {
            return Err(failed());
        }
        let _permit = self.operations.try_acquire().map_err(|_| failed())?;
        let _gate = self.gate.lock().await;
        let user: String = sqlx::query_scalar(
            "SELECT UserId FROM BluefinMeshSessions
            WHERE Id=? AND DevicePublicKey=? AND Revoked=0 AND Expires>?",
        )
        .bind(&r.session_id)
        .bind(peer)
        .bind(now())
        .fetch_optional(self.db.pool())
        .await
        .map_err(storage)?
        .ok_or_else(failed)?;
        self.account_allowed(state, Uuid::parse_str(&user).map_err(|_| failed())?)
            .await?;
        let mut tx = self
            .db
            .writer()
            .begin_with("BEGIN IMMEDIATE")
            .await
            .map_err(storage)?;
        self.live_tx(&mut tx).await?;
        sqlx::query(
            "DELETE FROM BluefinPasskeyLibraries WHERE SessionId IN
            (SELECT Id FROM BluefinMeshSessions WHERE Revoked!=0 OR Expires<=?)",
        )
        .bind(now())
        .execute(&mut *tx)
        .await
        .map_err(storage)?;
        // An owner can update its own sealed record. Never rebind another
        // account's listener, even if an unrelated device supplies the same ID.
        let changed = sqlx::query(
            "INSERT INTO BluefinPasskeyLibraries(SessionId,Listener,Verifier,Sealed)
            SELECT Id,?,?,? FROM BluefinMeshSessions WHERE Id=? AND DevicePublicKey=? AND UserId=?
            AND Revoked=0 AND Expires>? AND ((SELECT COUNT(*) FROM BluefinPasskeyLibraries)<?
              OR EXISTS (SELECT 1 FROM BluefinPasskeyLibraries WHERE SessionId=?))
            ON CONFLICT(SessionId) DO UPDATE SET Sealed=excluded.Sealed
            WHERE Listener=excluded.Listener AND Verifier=excluded.Verifier",
        )
        .bind(r.listener.as_slice())
        .bind(r.verifier.as_slice())
        .bind(r.sealed)
        .bind(&r.session_id)
        .bind(peer)
        .bind(user)
        .bind(now())
        .bind(LIMIT)
        .bind(&r.session_id)
        .execute(&mut *tx)
        .await
        .map_err(storage)?
        .rows_affected();
        if changed != 1 {
            return Err(failed());
        }
        tx.commit().await.map_err(storage)?;
        self.library_returns.notify_one();
        Ok(())
    }

    async fn reply(
        &self,
        state: &AppState,
        seed: &[u8; 32],
        channel: &mut PqcConnection,
    ) -> Result<(), ApiError> {
        crate::mesh_transport::require_network(state)?;
        let verifier = digest(channel.peer_device().ok_or_else(failed)?.public_key());
        let binding: [u8; 32] = channel.receive().await.map_err(storage)?;
        if binding != channel.binding() {
            return Err(failed());
        }
        self.live().await?;
        let row = sqlx::query(
            "SELECT s.UserId, b.Sealed FROM BluefinPasskeyLibraries b
            JOIN BluefinMeshSessions s ON s.Id=b.SessionId
            WHERE b.Listener=? AND b.Verifier=? AND s.Revoked=0 AND s.Expires>?",
        )
        .bind(seed.as_slice())
        .bind(verifier.as_slice())
        .bind(now())
        .fetch_optional(self.db.pool())
        .await
        .map_err(storage)?
        .ok_or_else(failed)?;
        self.account_allowed(
            state,
            Uuid::parse_str(row.get("UserId")).map_err(|_| failed())?,
        )
        .await?;
        channel
            .send(&row.get::<String, _>("Sealed"))
            .await
            .map_err(storage)
    }

    async fn return_listener(
        self: Arc<Self>,
        state: AppState,
        seed: [u8; 32],
    ) -> Result<(), ApiError> {
        let identity = DeviceIdentity::from_seed(seed).map_err(storage)?;
        let endpoint = PqcEndpoint::server(
            &identity,
            ([0, 0, 0, 0], 0).into(),
            self.address.relay_urls.clone(),
            ALPN,
        )
        .await
        .map_err(storage)?;
        loop {
            let incoming = endpoint.incoming().await.map_err(storage)?;
            let _ = tokio::time::timeout(Duration::from_secs(10), async {
                if let Ok(mut channel) = incoming.authenticate().await {
                    let _ = self.reply(&state, &seed, &mut channel).await;
                    channel.close().await;
                }
            })
            .await;
        }
    }

    pub(crate) async fn library_return_loop(
        self: Arc<Self>,
        state: AppState,
        mut stop: watch::Receiver<bool>,
    ) {
        if self.address.relay_urls.is_empty() {
            return;
        }
        let mut jobs = JoinSet::new();
        let mut running = HashMap::new();
        loop {
            if *stop.borrow() {
                break;
            }
            let enabled =
                crate::mesh_transport::require_network(&state).is_ok() && self.live().await.is_ok();
            let seeds: Vec<[u8; 32]> = if enabled {
                sqlx::query_scalar::<_,Vec<u8>>("SELECT b.Listener FROM BluefinPasskeyLibraries b
                    JOIN BluefinMeshSessions s ON s.Id=b.SessionId WHERE s.Revoked=0 AND s.Expires>? LIMIT ?")
                    .bind(now()).bind(LIMIT).fetch_all(self.db.pool()).await.unwrap_or_default()
                    .into_iter().filter_map(|b| b.try_into().ok()).collect()
            } else {
                Vec::new()
            };
            while jobs.try_join_next().is_some() {}
            running.retain(|key, handle: &mut tokio::task::AbortHandle| {
                if !seeds.contains(key) {
                    handle.abort();
                    return false;
                }
                !handle.is_finished()
            });
            for seed in seeds {
                running.entry(seed).or_insert_with(|| {
                    jobs.spawn(self.clone().return_listener(state.clone(), seed))
                });
            }
            tokio::select! {
                _ = stop.changed() => break,
                _ = self.library_returns.notified() => {},
                _ = tokio::time::sleep(Duration::from_secs(15)) => {},
            }
        }
        jobs.shutdown().await;
    }
}
