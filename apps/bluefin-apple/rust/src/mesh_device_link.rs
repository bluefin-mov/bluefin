//! Journal-aware standalone invitations for native client adapters.

use crate::{err, mesh_connection, text, Result};
use bluefin_mesh_connect::{
    device_link::IssuerSnapshot,
    native::device_link::{self, ClaimAction, DeviceLinkHost, IssueState, IssueStatus, Peer},
    ConnectInvite, ServerAddress,
};
use serde_json::{json, Value};
use std::sync::Mutex;

enum Session {
    Open(DeviceLinkHost),
    Settled {
        status: IssueStatus,
        peer_address: Option<ServerAddress>,
        issuer_state: Option<IssuerSnapshot>,
    },
}

impl Session {
    fn status(&self) -> Result<IssueStatus> {
        match self {
            Self::Open(host) => host.status().map_err(|_| unavailable()),
            Self::Settled { status, .. } => Ok(*status),
        }
    }

    fn response(&self) -> Result<Value> {
        let status = self.status()?;
        let mut result = json!(status);
        let snapshot = match self {
            Self::Open(host) => Some(host.snapshot().map_err(|_| unavailable())?),
            Self::Settled { issuer_state, .. } => issuer_state.clone(),
        };
        if let Some(snapshot) = snapshot {
            result["issuerState"] = json!(snapshot);
        }
        let address = match self {
            Self::Open(host) => host.peer_address().map_err(|_| unavailable())?,
            Self::Settled { peer_address, .. } => peer_address.clone(),
        };
        if let Some(address) = address {
            if status.peer.is_some_and(|peer| {
                peer.endpoint_id == address.endpoint_id
                    && peer.certificate_sha256 == address.server_certificate_sha256
            }) {
                result["peerAddress"] = json!(address);
            }
        }
        if let Self::Open(host) = self {
            result["servingReceipts"] = json!(host.serving_receipts());
            let invite = host.invitation();
            result["expiresAtUnixMs"] = json!(invite.expires_at_unix_ms);
            if matches!(status.state, IssueState::Issued) {
                let code = invite.to_code().map_err(|_| unavailable())?;
                result["invitation"] = json!({
                    "code": code,
                    "manualCode": device_link::manual_code(invite).ok(),
                    "link": format!("bluefin://connect/{code}"),
                    "handle": mesh_connection::hex(&invite.invitation_id),
                    "singleUse": true,
                    "expiresAtUnixMs": invite.expires_at_unix_ms,
                    "intent": "deviceLink",
                });
            }
        }
        Ok(result)
    }
}

struct Active {
    owner: [u8; 32],
    request_id: [u8; 16],
    session: Session,
}

static ACTIVE: Mutex<Option<Active>> = Mutex::new(None);
mod matching;

fn unavailable() -> String {
    err("Bluefin could not complete the device link.")
}

fn state(state: &str) -> Value {
    json!({"state": state, "replaceable": false})
}

fn request_id(v: &Value) -> Result<[u8; 16]> {
    let value = text(v, "requestId")?;
    if value.len() != 32
        || !value
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    {
        return Err(err("Invalid device link request ID."));
    }
    let mut id = [0; 16];
    for (index, byte) in id.iter_mut().enumerate() {
        *byte =
            u8::from_str_radix(&value[index * 2..index * 2 + 2], 16).map_err(|_| unavailable())?;
    }
    if id == [0; 16] {
        return Err(err("Invalid device link request ID."));
    }
    Ok(id)
}

pub(super) fn call(v: &Value, operation: &str) -> Result<Value> {
    let identity = mesh_connection::identity(v)?;
    // Public diagnostics use the existing key, without creating a runtime,
    // listener, invitation, or journal request.
    if operation == "meshDeviceLinkPublicIdentity" {
        return Ok(json!({
            "endpoint_id": identity.listener_endpoint_id().map_err(|_| unavailable())?,
            "certificate_sha256": identity.certificate_sha256(),
        }));
    }
    if operation == "meshDeviceLinkResolveManual" {
        // Lookup grants no authority. Return exactly the same checked preview as
        // a QR scan, before taking the issuer lock or starting a claim journal.
        let code = device_link::normalize_manual_code(text(v, "code")?)
            .map_err(|_| err("Check the connection code and try again."))?;
        let policy = mesh_connection::policy(v)?;
        let invite = mesh_connection::runtime()?
            .block_on(device_link::resolve_manual_code(&code, &identity, policy))
            .map_err(|_| {
                err("Could not reach the other device. Check the code or use its private link.")
            })?;
        if invite.service != device_link::SERVICE || invite.account_hint.is_some() {
            return Err(unavailable());
        }
        let code = invite.to_code().map_err(|_| unavailable())?;
        return crate::mesh_onboarding::call(&json!({ "code": code }), "meshInviteDecode");
    }
    let owner = identity.certificate_sha256();
    let runtime = mesh_connection::runtime()?;
    let request_id = request_id(v)?;
    if operation.starts_with("meshDeviceLinkMatch") {
        return matching::call(v, operation, owner, request_id);
    }

    let action = match operation {
        "meshDeviceLinkClaimPrepare" => Some(ClaimAction::Prepare),
        "meshDeviceLinkClaimConfirm" => Some(ClaimAction::Confirm),
        "meshDeviceLinkClaimAcknowledge" => Some(ClaimAction::Acknowledge),
        _ => None,
    };
    if let Some(action) = action {
        let invite = ConnectInvite::parse(text(v, "code")?)
            .map_err(|_| err("This is not a valid Bluefin connection code."))?;
        let policy = mesh_connection::policy(v)?;
        let mut response = claim_response(runtime.block_on(device_link::claim(
            &invite, &identity, policy, request_id, action,
        )))?;
        // A completed claim may contribute a generic peer route. An authenticated
        // Pending Confirm exposes a separate library-only route so the NAS grant can
        // become durable before the issuer sends the final pairing receipt.
        let library_pending =
            matches!(action, ClaimAction::Confirm) && response["state"] == "pending";
        if response["state"] == "confirmed" || library_pending {
            let peer: Peer =
                serde_json::from_value(response["peer"].clone()).map_err(|_| unavailable())?;
            let relays: Vec<String> =
                serde_json::from_value(v["relayAllowlist"].clone()).map_err(|_| unavailable())?;
            if let Some(address) = confirmed_invitation_address(&invite, peer, &relays) {
                response[if library_pending {
                    "libraryPeerAddress"
                } else {
                    "peerAddress"
                }] = json!(address);
            }
        }
        return Ok(response);
    }

    let mut active = ACTIVE.lock().map_err(|_| unavailable())?;
    let mut matching = active
        .as_ref()
        .is_some_and(|slot| slot.owner == owner && slot.request_id == request_id);
    if !matching && v.get("issuerState").is_some_and(Value::is_object) {
        let snapshot: IssuerSnapshot =
            serde_json::from_value(v["issuerState"].clone()).map_err(|_| unavailable())?;
        if let Some(slot) = active.as_ref() {
            let resumable = match &slot.session {
                Session::Open(host)
                    if host.serving_receipts() || !host.status().is_ok_and(|s| s.replaceable) =>
                {
                    host.can_resume_next(&snapshot).unwrap_or(false)
                }
                _ => slot.session.status()?.replaceable,
            };
            if slot.owner != owner || !resumable {
                return Ok(state("busy"));
            }
        }
        let relays: Vec<String> =
            serde_json::from_value(v["relayAllowlist"].clone()).map_err(|_| unavailable())?;
        if let Some(Active {
            session: Session::Open(host),
            ..
        }) = active.take()
        {
            runtime.block_on(host.retire());
        }
        let host = runtime
            .block_on(DeviceLinkHost::restore(
                &identity,
                ([0, 0, 0, 0], 0).into(),
                relays,
                snapshot,
            ))
            .map_err(|_| unavailable())?;
        *active = Some(Active {
            owner,
            request_id,
            session: Session::Open(host),
        });
        matching = true;
    }
    match operation {
        "meshDeviceLinkIssue" => {
            let lifetime = bluefin_mesh_connect::connect_window_seconds(v.get("lifetimeSeconds"))
                .map_err(|_| {
                err("Choose a connection code duration between 30 seconds and 2 hours.")
            })?;
            if matching {
                let session = &active.as_ref().ok_or_else(unavailable)?.session;
                if v["prepareNext"] == true {
                    let Session::Open(host) = session else {
                        return Err(unavailable());
                    };
                    let next = host.next_invitation(lifetime).map_err(|_| unavailable())?;
                    return Ok(json!({"state":"prepared", "issuerState":next}));
                }
                return session.response();
            }
            if v["prepareNext"] == true {
                return Err(unavailable());
            }
            if let Some(slot) = active.as_ref() {
                if slot.owner != owner
                    || !slot.session.status()?.replaceable
                    || matches!(&slot.session, Session::Open(host) if host.serving_receipts())
                {
                    return Ok(state("busy"));
                }
            }
            if let Some(Active {
                session: Session::Open(host),
                ..
            }) = active.take()
            {
                runtime.block_on(host.retire());
            }
            let relays: Vec<String> =
                serde_json::from_value(v["relayAllowlist"].clone()).map_err(|_| unavailable())?;
            let host = match runtime.block_on(DeviceLinkHost::issue_durable_with_lifetime(
                &identity,
                ([0, 0, 0, 0], 0).into(),
                relays,
                lifetime,
            )) {
                Ok(host) => host,
                Err(_) => return Ok(state("unavailable")),
            };
            let session = Session::Open(host);
            let response = session.response()?;
            *active = Some(Active {
                owner,
                request_id,
                session,
            });
            Ok(response)
        }
        "meshDeviceLinkPersisted" => {
            if !matching {
                return Ok(state("unavailable"));
            }
            let snapshot: IssuerSnapshot =
                serde_json::from_value(v["issuerState"].clone()).map_err(|_| unavailable())?;
            let slot = active.as_ref().ok_or_else(unavailable)?;
            if let Session::Open(host) = &slot.session {
                match host.persisted(&snapshot) {
                    Ok(()) | Err(bluefin_mesh_connect::Error::InvalidMessage) => (),
                    Err(_) => return Err(unavailable()),
                }
            }
            slot.session.response()
        }
        "meshDeviceLinkStatus" => {
            if matching {
                active.as_ref().ok_or_else(unavailable)?.session.response()
            } else {
                Ok(state("unavailable"))
            }
        }
        "meshDeviceLinkRetire" => {
            if !matching {
                return Ok(state("unavailable"));
            }
            let saved: Option<Peer> =
                serde_json::from_value(v["savedPeer"].clone()).map_err(|_| unavailable())?;
            let slot = active.as_mut().ok_or_else(unavailable)?;
            if let Session::Open(host) = &slot.session {
                let status = host.seal(saved).map_err(|_| unavailable())?;
                if status.replaceable && !host.serving_receipts() {
                    let peer_address = host.peer_address().map_err(|_| unavailable())?;
                    let issuer_state = Some(host.snapshot().map_err(|_| unavailable())?);
                    let old = std::mem::replace(
                        &mut slot.session,
                        Session::Settled {
                            status,
                            peer_address,
                            issuer_state,
                        },
                    );
                    if let Session::Open(host) = old {
                        runtime.block_on(host.retire());
                    }
                }
            } else if let Some(peer) = saved {
                if slot.session.status()?.peer != Some(peer) {
                    return Err(unavailable());
                }
            }
            slot.session.response()
        }
        _ => Err(unavailable()),
    }
}

fn confirmed_invitation_address(
    invite: &ConnectInvite,
    peer: Peer,
    approved_relays: &[String],
) -> Option<ServerAddress> {
    if peer.endpoint_id != invite.endpoint_id
        || peer.certificate_sha256 != invite.server_certificate_sha256
    {
        return None;
    }
    let mut address = invite.server_address();
    address
        .relay_urls
        .retain(|relay| approved_relays.contains(relay));
    if address.direct_addresses.is_empty() && address.relay_urls.is_empty() {
        return None;
    }
    address.validate().ok()?;
    Some(address)
}

// A failed network exchange does not establish that the remote listener is
// absent. Preserve an adapter's uncertain receipt so the same request can retry.
// Only the shared action-specific retry window is a terminal claim expiry.
fn claim_response(
    result: bluefin_mesh_connect::Result<(device_link::ClaimState, Peer)>,
) -> Result<Value> {
    match result {
        Ok((state, peer)) => Ok(json!({"state": state, "peer": peer})),
        Err(bluefin_mesh_connect::Error::Expired) => Ok(state("expired")),
        Err(_) => Err(unavailable()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use base64::{engine::general_purpose::STANDARD, Engine};

    #[test]
    fn manual_code_and_both_qr_appearances_use_the_same_offline_invitation() {
        let identity = bluefin_mesh_connect::native::DeviceIdentity::from_seed([71; 32]).unwrap();
        let runtime = mesh_connection::runtime().unwrap();
        // A closed local port cannot provide relay registration or a directory.
        let host = runtime
            .block_on(DeviceLinkHost::issue_durable_with_lifetime(
                &identity,
                ([127, 0, 0, 1], 0).into(),
                vec!["https://127.0.0.1:9/".into()],
                900,
            ))
            .unwrap();
        host.persisted(&host.snapshot().unwrap()).unwrap();
        let session = Session::Open(host);
        let issued = session.response().unwrap();
        let invitation = &issued["invitation"];
        let full = invitation["code"].as_str().unwrap();
        let manual = invitation["manualCode"].as_str().unwrap();
        let decoded = ConnectInvite::parse(full).unwrap();
        assert!(manual == device_link::manual_code(&decoded).unwrap());
        assert_eq!(
            manual.split('-').map(str::len).collect::<Vec<_>>(),
            [5, 5, 5, 5, 6]
        );
        for appearance in ["light", "dark"] {
            let rendered = crate::call(&json!({
                "operation": "meshInviteQr", "code": full, "appearance": appearance,
            }))
            .unwrap();
            let png = STANDARD
                .decode(rendered["pngBase64"].as_str().unwrap())
                .unwrap();
            let preview = crate::mesh_onboarding::image(&png).unwrap();
            assert!(preview["code"] == full);
            assert!(session.response().unwrap()["invitation"] == *invitation);
        }
        let Session::Open(host) = &session else {
            unreachable!()
        };
        host.seal(None).unwrap();
        assert!(session.response().unwrap().get("invitation").is_none());
        if let Session::Open(host) = session {
            runtime.block_on(host.retire());
        }
    }

    #[test]
    fn failed_manual_lookup_never_echoes_the_code_or_requires_a_claim_id() {
        for code in ["ABCD-EFGH", "01234-56789-ABCDE-FGHJK-MNPQRS"] {
            let result = crate::call(&json!({
                "operation": "meshDeviceLinkResolveManual",
                "deviceSeed": mesh_connection::hex(&[72; 32]),
                "code": code,
                "relayAllowlist": [],
            }));
            let Err(message) = result else {
                panic!("Lookup must fail without a permitted relay")
            };
            assert!(!message.contains(code));
            assert!(!message.contains("request ID"));
        }
    }

    #[test]
    fn confirmed_routes_preserve_exact_pins_and_only_approved_relays() {
        let invite = ConnectInvite {
            authority_id: [1; 32],
            authority_generation: 1,
            authority_epoch: [2; 32],
            endpoint_id: [3; 32],
            server_certificate_sha256: [4; 32],
            invitation_id: [5; 32],
            secret: [6; 32],
            expires_at_unix_ms: u64::MAX,
            service: "bluefin/device-link/2".into(),
            intent: bluefin_mesh_connect::InviteIntent::DeviceApproval,
            account_hint: None,
            relay_urls: vec![
                "https://approved.example/".into(),
                "https://other.example/".into(),
            ],
            direct_addresses: vec!["127.0.0.1:43210".parse().unwrap()],
        };
        let peer = Peer {
            endpoint_id: invite.endpoint_id,
            certificate_sha256: invite.server_certificate_sha256,
        };
        let address =
            confirmed_invitation_address(&invite, peer, &["https://approved.example/".into()])
                .unwrap();
        assert_eq!(address.relay_urls, ["https://approved.example/"]);
        assert_eq!(address.direct_addresses, invite.direct_addresses);
        assert!(confirmed_invitation_address(
            &invite,
            Peer {
                certificate_sha256: [9; 32],
                ..peer
            },
            &[]
        )
        .is_none());
        let no_route = ConnectInvite {
            direct_addresses: vec![],
            ..invite
        };
        assert!(confirmed_invitation_address(&no_route, peer, &[]).is_none());
        let settled = Session::Settled {
            status: IssueStatus {
                state: IssueState::Used,
                peer: Some(peer),
                replaceable: true,
            },
            peer_address: Some(address.clone()),
            issuer_state: None,
        };
        assert_eq!(settled.response().unwrap()["peerAddress"], json!(address));
        let unconfirmed = Session::Settled {
            status: IssueStatus {
                state: IssueState::Retired,
                peer: None,
                replaceable: true,
            },
            peer_address: Some(address),
            issuer_state: None,
        };
        assert!(unconfirmed.response().unwrap().get("peerAddress").is_none());
    }

    #[test]
    fn public_identity_reports_only_the_existing_peer_identity() {
        let identity = bluefin_mesh_connect::native::DeviceIdentity::from_seed([37; 32]).unwrap();
        let input = json!({
            "operation": "meshDeviceLinkPublicIdentity",
            "deviceSeed": mesh_connection::hex(&[37; 32]),
        });
        let public = crate::call(&input).unwrap();
        let expected = json!({
            "endpoint_id": identity.listener_endpoint_id().unwrap(),
            "certificate_sha256": identity.certificate_sha256(),
        });
        assert_eq!(public, expected);
        assert_eq!(crate::call(&input).unwrap(), expected);
        assert_eq!(public.as_object().unwrap().len(), 2);
        // A different saved profile cannot accidentally report the first owner.
        let other = crate::call(&json!({
            "operation": "meshDeviceLinkPublicIdentity",
            "deviceSeed": mesh_connection::hex(&[38; 32]),
        }))
        .unwrap();
        assert_ne!(other["endpoint_id"], public["endpoint_id"]);
        assert_ne!(other["certificate_sha256"], public["certificate_sha256"]);
    }

    #[test]
    fn public_identity_never_creates_a_missing_or_invalid_identity() {
        for input in [
            json!({"operation": "meshDeviceLinkPublicIdentity"}),
            json!({"operation": "meshDeviceLinkPublicIdentity", "deviceSeed": ""}),
            json!({"operation": "meshDeviceLinkPublicIdentity", "deviceSeed": "invalid"}),
            json!({"operation": "meshDeviceLinkPublicIdentity", "deviceSeed": "11".repeat(31)}),
        ] {
            assert!(crate::call(&input).is_err());
        }
    }

    #[test]
    fn uncertain_claim_delivery_never_reports_a_missing_host() {
        for error in [
            bluefin_mesh_connect::Error::Timeout,
            bluefin_mesh_connect::Error::Closed,
            bluefin_mesh_connect::Error::Authentication,
        ] {
            assert!(claim_response(Err(error)).is_err());
        }
        let expired = claim_response(Err(bluefin_mesh_connect::Error::Expired)).unwrap();
        assert_eq!(expired["state"], "expired");
        assert!(expired.get("peer").is_none());
        let peer = Peer {
            endpoint_id: [1; 32],
            certificate_sha256: [2; 32],
        };
        let confirmed = claim_response(Ok((device_link::ClaimState::Confirmed, peer))).unwrap();
        assert_eq!(confirmed["state"], "confirmed");
        assert_eq!(confirmed["peer"], json!(peer));
    }
}
