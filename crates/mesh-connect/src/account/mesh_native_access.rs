//! A completed mailbox grant enters the existing native restore/revoke lifecycle.
use super::{Result, err, invalid, mesh_connection, text};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Journal {
    version: u8,
    kind: Kind,
    request_id: String,
    session: Value,
    discard_requested: bool,
}
#[derive(Clone, Serialize, Deserialize)]
enum Kind {
    #[serde(rename = "device_access_session")]
    DeviceAccessSession,
}

fn validate(saved: &Journal, relays: &Value) -> Result<()> {
    if saved.version != 1
        || mesh_connection::bytes32(&saved.request_id)? == [0; 32]
        || saved.request_id == text(&saved.session, "revokeRequestId")?
    {
        return Err(invalid());
    }
    // Use the same installation-key, server-pin, user and policy validator as
    // every native restored session; this does not create or authorize a grant.
    super::call(
        &json!({"session":saved.session,"relayAllowlist":relays}),
        "meshNativeSession",
    )?;
    Ok(())
}

fn output(saved: Option<&Journal>, again: bool, message: &str) -> Value {
    match saved {
        Some(saved) => json!({"journal":saved,"again":again,
            "session":if saved.discard_requested {Value::Null} else {saved.session.clone()},
            "view":{"phase":if saved.discard_requested {"disconnecting"} else {"pairing"},
                "message":message,"attemptId":saved.request_id,"needsFinishRetry":false,
                "deviceEnrollment":false,"passkey":null,"browserUrl":null,"deviceRequest":null}}),
        None => json!({"journal":null,"again":false,"view":{"phase":"empty","message":message}}),
    }
}

fn advance(
    mut saved: Journal,
    action: &str,
    mut revoke: impl FnMut(&Value, &str) -> Result<()>,
) -> Result<Value> {
    if !matches!(action, "resume" | "proceed" | "discard") {
        return Err(invalid());
    }
    if action == "discard" && !saved.discard_requested {
        saved.discard_requested = true;
        return Ok(output(Some(&saved), true, "Saving the disconnect request."));
    }
    if saved.discard_requested {
        revoke(&saved.session, text(&saved.session, "revokeRequestId")?)?;
        let mut result = output(None, false, "Connection revoked.");
        result["retiredSession"] = saved.session;
        return Ok(result);
    }
    Ok(output(
        Some(&saved),
        false,
        "Verifying your saved library connection.",
    ))
}

pub(super) fn call(v: &Value, operation: &str) -> Result<Value> {
    let relays = &v["relayAllowlist"];
    if operation == "meshNativeAdoptSession" {
        if !v["journal"].is_null() {
            return Err(err("A saved connection already owns this account."));
        }
        let saved = Journal {
            version: 1,
            kind: Kind::DeviceAccessSession,
            request_id: text(v, "requestId")?.to_owned(),
            session: v["session"].clone(),
            discard_requested: false,
        };
        validate(&saved, relays)?;
        return Ok(output(
            Some(&saved),
            false,
            "Saving your paired library connection.",
        ));
    }
    let saved: Journal = serde_json::from_value(v["journal"].clone()).map_err(|_| invalid())?;
    validate(&saved, relays)?;
    if operation == "meshNativeInspect" {
        return Ok(output(
            Some(&saved),
            false,
            if saved.discard_requested {
                "Resume to finish disconnecting."
            } else {
                "Resume to verify your saved library connection."
            },
        ));
    }
    if operation != "meshNativeStep" {
        return Err(err("Unsupported native connection operation."));
    }
    advance(saved, text(v, "action")?, |session, request_id| {
        mesh_connection::call(
            &json!({"mesh":session,"requestId":request_id,
            "relayAllowlist":relays}),
            "meshRevoke",
        )
        .map(|_| ())
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn discard_retains_the_exact_session_until_original_revoke_is_acknowledged() {
        let saved = Journal {
            version: 1,
            kind: Kind::DeviceAccessSession,
            request_id: "1".repeat(64),
            session: json!({"sessionId":"2".repeat(64),"revokeRequestId":"3".repeat(64)}),
            discard_requested: false,
        };
        let canceled = advance(saved, "discard", |_, _| panic!("commit before effect")).unwrap();
        let restored: Journal = serde_json::from_value(canceled["journal"].clone()).unwrap();
        assert!(advance(restored.clone(), "resume", |_, _| Err("lost reply".into())).is_err());
        let completed = advance(restored, "resume", |session, id| {
            assert_eq!(id, "3".repeat(64));
            assert_eq!(session["sessionId"], "2".repeat(64));
            Ok(())
        })
        .unwrap();
        assert!(completed["journal"].is_null());
        assert_eq!(completed["retiredSession"]["sessionId"], "2".repeat(64));
    }
}
