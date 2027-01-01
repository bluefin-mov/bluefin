//! Web pairing with a short, public rendezvous locator. Anyone who sees the
//! locator can address the temporary listener. It must never be a bearer key.
//! Both screens must explicitly confirm this particular live TLS connection
//! before the normal single-use invitation crosses it.
use super::*;
use crate::device_link::{MAX_MATCH_ATTEMPTS, MatchStep};
use crate::library_link::normalize_short_code;

fn locator_identity(code: &str) -> Result<DeviceIdentity> {
    DeviceIdentity::from_seed(*derive(code.as_bytes(), b"web-match-listener/v1", &[])?)
}

// Only a public meeting address. Never accept it as a manual secret or
// send it to the separate library approval directory.
pub fn normalize_locator(input: &str) -> Result<String> {
    if input.len() > 32 || !input.is_ascii() {
        return Err(Error::InvalidCode);
    }
    let compact: String = input
        .chars()
        .filter(|c| *c != '-' && !c.is_ascii_whitespace())
        .collect();
    if input.trim().len() == 3 && input.trim().bytes().all(|b| b.is_ascii_digit()) {
        return Ok(compact);
    }
    if compact.len() != 6 {
        return normalize_short_code(input); // Receive older eight-symbol offers.
    }
    let mut code = String::with_capacity(6);
    for byte in compact.bytes() {
        code.push(match byte.to_ascii_uppercase() {
            b'O' => '0',
            b'I' | b'L' => '1',
            b if b.is_ascii_alphanumeric() && b != b'U' => char::from(b),
            _ => return Err(Error::InvalidCode),
        });
    }
    Ok(code)
}

pub fn pairing_locator(invite: &ConnectInvite) -> Result<String> {
    locator_for(invite, 6)
}

/// Only a public rendezvous address. Collisions are expected, so both
/// parties must still compare the full connection-bound challenge.
pub fn numeric_locator(invite: &ConnectInvite) -> Result<String> {
    locator_for(invite, 3)
}

fn locator_for(invite: &ConnectInvite, width: usize) -> Result<String> {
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
    if width == 3 {
        let value = derive::<4>(&bytes, b"web-match-locator/decimal/v1", &[])?;
        return Ok(format!("{:03}", u32::from_be_bytes(*value) % 1000));
    }
    if width == 8 {
        let value = derive::<5>(&bytes, b"web-match-locator/v1", &[])?;
        return Ok(base32_encode(value.as_ref()));
    }
    let value = derive::<4>(&bytes, b"web-match-locator/v2", &[])?;
    Ok(base32_encode(value.as_ref())[..6].to_owned())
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
    offer_at(invite, policy, confirm, 6, |_| std::future::ready(true)).await
}

pub async fn offer_numeric<F: Future<Output = bool>>(
    invite: ConnectInvite,
    policy: RelayPolicy,
    confirm: impl Fn(String) -> F,
) -> Result<()> {
    offer_at(invite, policy, confirm, 3, |_| std::future::ready(true)).await
}

/// A resumable issuer must also enforce the budget across listener restarts.
/// Reject a lost journal, cancelled operation or failed write before disclosure.
pub async fn offer_numeric_guarded<F: Future<Output = bool>, G: Future<Output = bool>>(
    invite: ConnectInvite,
    policy: RelayPolicy,
    confirm: impl Fn(String) -> F,
    commit: impl Fn(MatchStep) -> G,
) -> Result<()> {
    offer_at(invite, policy, confirm, 3, commit).await
}

async fn offer_at<F: Future<Output = bool>, G: Future<Output = bool>>(
    invite: ConnectInvite,
    policy: RelayPolicy,
    confirm: impl Fn(String) -> F,
    width: usize,
    commit: impl Fn(MatchStep) -> G,
) -> Result<()> {
    let code = locator_for(&invite, width)?;
    let identity = locator_identity(&code)?;
    policy.permits(&invite.server_address())?;
    // Returning to Connect can race a previous listener being torn down.
    let endpoint = timeout(Duration::from_secs(5), async {
        loop {
            match relay_endpoint(&identity, policy.clone(), true).await {
                Err(Error::ServiceInUse | Error::Closed) => {
                    sleep_until(Instant::now() + Duration::from_millis(100)).await;
                }
                other => return other,
            }
        }
    })
    .await
    .map_err(|_| Error::Timeout)??;
    let ttl = Duration::from_millis(invite.expires_at_unix_ms.saturating_sub(now_ms()?));
    let delivered = timeout(ttl, async {
        for _ in 0..MAX_MATCH_ATTEMPTS {
            let Ok(incoming) = endpoint.incoming().await else {
                break;
            };
            if !commit(MatchStep::Attempt).await {
                break;
            }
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
            if matches!(
                timeout(Duration::from_secs(23), confirm(digits)).await,
                Ok(true)
            ) && !channel.is_closed()
                && let Ok(Ok(accept)) =
                    timeout(Duration::from_secs(24), channel.receive_frame()).await
                && accept == b"matched"
                && now_ms().is_ok_and(|now| now < invite.expires_at_unix_ms)
                && commit(MatchStep::Deliver).await
                && !channel.is_closed()
                && now_ms().is_ok_and(|now| now < invite.expires_at_unix_ms)
                && let Ok(payload) = invite.to_bytes()
            {
                let payload = Zeroizing::new(payload);
                if channel.send_frame(&payload).await.is_ok() {
                    let _ = timeout(Duration::from_secs(2), channel.close()).await;
                    return true;
                }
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
    let code = normalize_locator(input)?;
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
    let result = timeout(Duration::from_secs(55), async {
        // A freshly displayed code may precede the listener's registration.
        // Retry only before a review, never a decline or a claim.
        let mut channel = timeout(Duration::from_secs(23), async {
            loop {
                match endpoint.connect_server(&address).await {
                    Err(Error::Network | Error::Timeout) => {
                        sleep_until(Instant::now() + Duration::from_millis(350)).await;
                    }
                    result => return result,
                }
            }
        })
        .await
        .map_err(|_| Error::Timeout)??;
        channel.send_frame(b"bluefin-match-v1").await?;
        if channel.receive_frame().await? != b"review" || !confirm(comparison(&channel)?).await {
            return Err(Error::Authentication);
        }
        channel.send_frame(b"matched").await?;
        let payload = Zeroizing::new(channel.receive_frame().await?);
        let invite = ConnectInvite::from_bytes(&payload)?;
        if locator_for(&invite, code.len())? != code {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn locator_is_not_a_library_code_or_private_invitation() {
        for value in ["abc-123", "ABC123", " abC oL3 "] {
            let locator = normalize_locator(value).unwrap();
            assert_eq!(locator.len(), 6);
            assert!(normalize_short_code(value).is_err());
            assert!(normalize_manual_code(value).is_err());
        }
        assert_eq!(normalize_locator("abc-123").unwrap(), "ABC123");
        assert_eq!(normalize_locator("abcd-0123").unwrap(), "ABCD0123");
        for n in 0..1000 {
            let public = format!("{n:03}");
            assert_eq!(normalize_locator(&public).unwrap(), public);
            assert!(normalize_short_code(&public).is_err());
            assert!(normalize_manual_code(&public).is_err());
        }
        for bad in [
            "01", "1234", "1-23", "1 23", "O12", "１２３",
            "12345",
            "AB?-123",
            "ABC-1234",
            "ßAB123",
            "A🦀B123",
            "0123456789ABCDEFGHJKMNPQRS",
        ] {
            assert!(normalize_locator(bad).is_err());
        }
    }
}
