//! Web pairing with a short, public rendezvous locator. Anyone who sees the
//! locator can address the temporary listener. It must never be a bearer key.
//! Both screens must explicitly confirm this particular live TLS connection
//! before the normal single-use invitation crosses it.
use super::*;
use crate::library_link::normalize_short_code;

fn locator_identity(code: &str) -> Result<DeviceIdentity> {
    DeviceIdentity::from_seed(*derive(code.as_bytes(), b"web-match-listener/v1", &[])?)
}

pub fn pairing_locator(invite: &ConnectInvite) -> Result<String> {
    // Use a separate domain so publishing this locator discloses no prefix
    // of the private manual key. Validate the capsule and service first.
    invite.require_service(SERVICE)?;
    invite.validate_at(now_ms()?)?;
    if invite.relay_urls.is_empty()
        || invite.account_hint.is_some()
        || invite.intent != InviteIntent::Login
        || invite.authority_id != invite.endpoint_id
    {
        return Err(Error::InvalidFields);
    }
    let bytes = Zeroizing::new(invite.to_bytes()?);
    let value = derive::<5>(&bytes, b"web-match-locator/v1", &[])?;
    Ok(base32_encode(value.as_ref()))
}

fn comparison(connection: &PqcConnection) -> Result<String> {
    let value = derive::<5>(&connection.binding(), b"web-match-comparison/v1", &[])?;
    let digits = base32_encode(value.as_ref());
    Ok(format!("{} {}", &digits[..4], &digits[4..]))
}

// Keep at most one review on screen and limit the duration of each review.
// No installation identity or library data is used to locate another screen.
pub async fn offer_matching<F: Future<Output = bool>>(
    invite: ConnectInvite,
    policy: RelayPolicy,
    confirm: impl Fn(String) -> F,
) -> Result<()> {
    let code = pairing_locator(&invite)?;
    let identity = locator_identity(&code)?;
    policy.permits(&invite.server_address())?;
    let endpoint = relay_endpoint(&identity, policy, true).await?;
    let ttl = Duration::from_millis(invite.expires_at_unix_ms.saturating_sub(now_ms()?));
    let delivered = timeout(ttl, async {
        let mut reviews = 0;
        while let Ok(incoming) = endpoint.incoming().await {
            let Ok(Ok(mut channel)) =
                timeout(Duration::from_secs(6), incoming.authenticate()).await
            else {
                continue;
            };
            let Ok(Ok(request)) = timeout(Duration::from_secs(4), channel.receive_frame()).await
            else {
                continue;
            };
            if request != b"bluefin-match-v1" {
                continue;
            }
            let Ok(digits) = comparison(&channel) else {
                continue;
            };
            if channel.send_frame(b"review").await.is_err() {
                continue;
            }
            reviews += 1;
            if matches!(
                timeout(Duration::from_secs(23), confirm(digits)).await,
                Ok(true)
            ) && !channel.is_closed()
                && let Ok(Ok(accept)) =
                    timeout(Duration::from_secs(24), channel.receive_frame()).await
                && accept == b"matched"
                && now_ms().is_ok_and(|now| now < invite.expires_at_unix_ms)
                && let Ok(payload) = invite.to_bytes()
            {
                let payload = Zeroizing::new(payload);
                if channel.send_frame(&payload).await.is_ok() {
                    let _ = timeout(Duration::from_secs(2), channel.close()).await;
                    return true;
                }
            }
            if reviews >= 5 {
                break;
            }
        }
        false
    })
    .await;
    let _ = timeout(Duration::from_secs(1), endpoint.close()).await;
    match delivered {
        Ok(true) => Ok(()),
        Ok(false) => Err(Error::Authentication),
        Err(_) => Err(Error::Timeout),
    }
}

pub async fn find_matching<F: Future<Output = bool>>(
    input: &str,
    policy: RelayPolicy,
    confirm: impl FnOnce(String) -> F,
) -> Result<ConnectInvite> {
    let code = normalize_short_code(input)?;
    let identity = locator_identity(&code)?;
    let address = ServerAddress {
        endpoint_id: identity.listener_endpoint_id()?,
        server_certificate_sha256: identity.certificate_sha256(),
        service: MANUAL_SERVICE.into(),
        relay_urls: policy.allowed.iter().cloned().collect(),
        direct_addresses: Vec::new(),
    };
    address.validate()?;
    let endpoint = relay_endpoint(&DeviceIdentity::generate()?, policy.clone(), false).await?;
    let result = timeout(Duration::from_secs(45), async {
        let mut channel = timeout(Duration::from_secs(17), endpoint.connect_server(&address))
            .await
            .map_err(|_| Error::Timeout)??;
        channel.send_frame(b"bluefin-match-v1").await?;
        if channel.receive_frame().await? != b"review" || !confirm(comparison(&channel)?).await {
            return Err(Error::Authentication);
        }
        channel.send_frame(b"matched").await?;
        let payload = Zeroizing::new(channel.receive_frame().await?);
        let invite = ConnectInvite::from_bytes(&payload)?;
        if pairing_locator(&invite)? != code {
            return Err(Error::Authentication);
        }
        policy.permits(&invite.server_address())?;
        Ok(invite)
    })
    .await
    .map_err(|_| Error::Timeout);
    let _ = timeout(Duration::from_secs(1), endpoint.close()).await;
    result?
}
