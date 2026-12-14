//! Account-independent directory publication by authenticated installation keys.
use super::*;

// At the bounded publication rate, retain the full two-hour delivery window
// for many installations without applying a private-account mailbox cap.
const MAX_DIRECTORY_OFFERS: i64 = 16_384;

fn publication_reply(row: &SqliteRow) -> Result<Value, ApiError> {
    let code: String = row.get("ShortCode");
    serde_json::to_value(Envelope::new(Response::ConnectOfferPublished {
        request_id: row
            .get::<Vec<u8>, _>("PublishRequestId")
            .try_into()
            .map_err(|_| failed())?,
        offer_id: row
            .get::<Vec<u8>, _>("Id")
            .try_into()
            .map_err(|_| failed())?,
        short_code: format!("{}-{}", &code[..4], &code[4..]),
        expires_at_unix_ms: u64::try_from(row.get::<i64, _>("Expires")).map_err(storage)?,
    }))
    .map_err(storage)
}

impl Service {
    /// The transport authenticates the publisher's own key. A fresh installation
    /// needs no media account because this operation creates no library grant.
    pub(in super::super) async fn publish_device_offer(
        &self,
        state: &AppState,
        device: DeviceRequest<'_>,
        code: &str,
    ) -> Result<Value, ApiError> {
        crate::mesh_transport::require_network(state)?;
        let at = now();
        let invitation = bluefin_mesh_connect::connect_directory::device_invitation(
            code,
            u64::try_from(at).map_err(storage)?,
        )
        .map_err(|_| failed())?;
        if invitation.expires_at_unix_ms > u64::try_from(at + OFFER_MS).map_err(storage)? {
            return Err(failed());
        }
        let canonical = invitation.to_code().map_err(|_| failed())?;
        let expires = i64::try_from(invitation.expires_at_unix_ms).map_err(storage)?;
        let mut tx = self
            .db
            .writer()
            .begin_with("BEGIN IMMEDIATE")
            .await
            .map_err(storage)?;
        self.live_tx(&mut tx).await?;
        if let Some(row) =
            sqlx::query("SELECT * FROM BluefinAllConnectOffers WHERE PublishRequestId=?")
                .bind(device.request_id.to_vec())
                .fetch_optional(&mut *tx)
                .await
                .map_err(storage)?
        {
            if row.get::<Option<Vec<u8>>, _>("PublisherKey").as_deref() != Some(device.peer)
                || row.get::<Vec<u8>, _>("PublishHash") != device.request_hash
                || !self.offer_authority_matches(&row)
                || row.get::<i64, _>("Expires") <= at
            {
                return Err(failed());
            }
            let reply = publication_reply(&row)?;
            tx.commit().await.map_err(storage)?;
            return Ok(reply);
        }
        let used: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM BluefinMeshReceipts WHERE RequestId=?)",
        )
        .bind(device.request_id.to_vec())
        .fetch_one(&mut *tx)
        .await
        .map_err(storage)?;
        if used {
            return Err(failed());
        }
        sqlx::query("DELETE FROM BluefinDeviceConnectOffers WHERE Expires<=?")
            .bind(at)
            .execute(&mut *tx)
            .await
            .map_err(storage)?;
        sqlx::query("DELETE FROM BluefinConnectOffers WHERE Expires<=?")
            .bind(at)
            .execute(&mut *tx)
            .await
            .map_err(storage)?;
        sqlx::query(
            "DELETE FROM BluefinConnectOfferPublications WHERE WindowStart<? AND Bucket!=?",
        )
        .bind(at - 2 * LOOKUP_MS)
        .bind(vec![0u8; 32])
        .execute(&mut *tx)
        .await
        .map_err(storage)?;
        for (bucket, maximum) in [(digest(device.peer), 4i64), ([0u8; 32], 64i64)] {
            let attempts: i64 = sqlx::query_scalar(
                "INSERT INTO BluefinConnectOfferPublications(Bucket,WindowStart,Attempts)
                VALUES(?,?,1) ON CONFLICT(Bucket) DO UPDATE SET
                WindowStart=CASE WHEN WindowStart<=? THEN excluded.WindowStart ELSE WindowStart END,
                Attempts=CASE WHEN WindowStart<=? THEN 1 ELSE Attempts+1 END RETURNING Attempts",
            )
            .bind(bucket.to_vec())
            .bind(at)
            .bind(at - LOOKUP_MS)
            .bind(at - LOOKUP_MS)
            .fetch_one(&mut *tx)
            .await
            .map_err(storage)?;
            if attempts > maximum {
                tx.commit().await.map_err(storage)?;
                return Err(ApiError::ServiceUnavailable(
                    "Too many connection codes. Please wait a minute and retry.".into(),
                ));
            }
        }
        let total: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM BluefinAllConnectOffers")
            .fetch_one(&mut *tx)
            .await
            .map_err(storage)?;
        let own: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM BluefinDeviceConnectOffers WHERE PublisherKey=?",
        )
        .bind(device.peer)
        .fetch_one(&mut *tx)
        .await
        .map_err(storage)?;
        if total >= MAX_DIRECTORY_OFFERS || own >= MAX_OWN_OFFERS {
            return Err(ApiError::ServiceUnavailable(
                "Too many pending connection codes. Try again shortly.".into(),
            ));
        }
        for _ in 0..8 {
            let offer_id = random()?;
            let entropy = random()?;
            let short_code: String = entropy[..8]
                .iter()
                .map(|byte| char::from(ALPHABET[usize::from(byte & 31)]))
                .collect();
            let changed=sqlx::query("INSERT INTO BluefinDeviceConnectOffers
                (Id,PublishRequestId,PublishHash,PublisherKey,AuthorityId,AuthorityGeneration,Invitation,ShortCode,Created,Expires)
                VALUES(?,?,?,?,?,?,?,?,?,?) ON CONFLICT(ShortCode) DO NOTHING")
                .bind(offer_id.to_vec()).bind(device.request_id.to_vec()).bind(device.request_hash.to_vec()).bind(device.peer)
                .bind(self.authority.to_vec()).bind(i64::try_from(self.generation).map_err(storage)?)
                .bind(&canonical).bind(&short_code).bind(at).bind(expires).execute(&mut *tx).await.map_err(storage)?.rows_affected();
            if changed == 1 {
                let row = sqlx::query("SELECT * FROM BluefinDeviceConnectOffers WHERE Id=?")
                    .bind(offer_id.to_vec())
                    .fetch_one(&mut *tx)
                    .await
                    .map_err(storage)?;
                let response = publication_reply(&row)?;
                tx.commit().await.map_err(storage)?;
                return Ok(response);
            }
        }
        Err(ApiError::ServiceUnavailable(
            "Please retry the connection shortly.".into(),
        ))
    }
}
