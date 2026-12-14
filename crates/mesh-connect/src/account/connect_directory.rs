//! Private capsule publication and exact lookup through a configured directory.
use super::{Result, err, mesh_connection, text};
use crate::{
    connect_directory::ConnectDirectory,
    protocol::{Envelope, Request, Response},
};
use serde_json::{Value, json};
fn invalid() -> String {
    err("The saved short Connect code is invalid.")
}
fn id(v: &Value, key: &str) -> Result<[u8; 32]> {
    let value = mesh_connection::bytes32(text(v, key)?)?;
    if value == [0; 32] {
        return Err(invalid());
    }
    Ok(value)
}
fn now() -> Result<u64> {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .ok()
        .and_then(|value| u64::try_from(value.as_millis()).ok())
        .ok_or_else(invalid)
}
pub(super) fn call(v: &Value, operation: &str) -> Result<Value> {
    if operation == "meshConnectDirectoryDefault" {
        return serde_json::to_value(ConnectDirectory::compiled().map_err(|_| invalid())?)
            .map_err(|_| invalid());
    }
    if operation == "meshConnectDirectoryValidate" {
        let directory: ConnectDirectory =
            serde_json::from_value(v["directory"].clone()).map_err(|_| invalid())?;
        directory.validate().map_err(|_| invalid())?;
        return serde_json::to_value(directory).map_err(|_| invalid());
    }
    let request_id = id(v, "requestId")?;
    if operation == "meshConnectOfferPublish" {
        if let Some(directory) = v.get("directory") {
            let directory: ConnectDirectory =
                serde_json::from_value(directory.clone()).map_err(|_| invalid())?;
            directory.validate().map_err(|_| invalid())?;
            let invitation =
                crate::connect_directory::device_invitation(text(v, "invitation")?, now()?)
                    .map_err(|_| invalid())?;
            let identity = mesh_connection::identity(v)?;
            let request = serde_json::to_value(Envelope::new(Request::ConnectOfferPublish {
                request_id,
                invitation: invitation.to_code().map_err(|_| invalid())?,
            }))
            .map_err(|_| invalid())?;
            let response = mesh_connection::runtime()?.block_on(mesh_connection::exchange(
                v,
                &identity,
                &directory.server_address,
                &request,
            ))?;
            let response: Envelope<Response> =
                serde_json::from_value(response).map_err(|_| invalid())?;
            response.require_version().map_err(|_| invalid())?;
            let Response::ConnectOfferPublished {
                request_id: returned,
                offer_id,
                short_code,
                expires_at_unix_ms,
            } = response.body
            else {
                return Err(invalid());
            };
            if returned != request_id
                || offer_id == [0; 32]
                || expires_at_unix_ms > invitation.expires_at_unix_ms
                || expires_at_unix_ms <= now()?
            {
                return Err(invalid());
            }
            let code =
                crate::library_link::normalize_short_code(&short_code).map_err(|_| invalid())?;
            return Ok(
                json!({"requestId":v["requestId"],"offerId":crate::library_link::hex(&offer_id),
                "shortCode":format!("{}-{}",&code[..4],&code[4..]),"expiresAtUnixMs":expires_at_unix_ms,
                "serverAddress":directory.server_address}),
            );
        }
        let config = mesh_connection::Config::from_request(v)?;
        let invitation =
            crate::connect_directory::device_invitation(text(v, "invitation")?, now()?)
                .map_err(|_| invalid())?;
        let code = invitation.to_code().map_err(|_| invalid())?;
        let target = config
            .origin
            .join("/Bluefin/Connect/Offers")
            .map_err(|_| invalid())?;
        let mut response = mesh_connection::request(
            v,
            "POST",
            &target,
            Some(json!({"requestId":v["requestId"],"invitation":code})),
        )?;
        if id(&response, "requestId")? != request_id {
            return Err(invalid());
        }
        id(&response, "offerId")?;
        let code = crate::library_link::normalize_short_code(text(&response, "shortCode")?)
            .map_err(|_| invalid())?;
        let expires = response["expiresAtUnixMs"].as_u64().ok_or_else(invalid)?;
        if expires > invitation.expires_at_unix_ms || expires <= now()? {
            return Err(invalid());
        }
        response["shortCode"] = json!(format!("{}-{}", &code[..4], &code[4..]));
        response["serverAddress"] = json!(config.server);
        return Ok(response);
    }
    if operation != "meshConnectOfferResolve" {
        return Err(invalid());
    }
    let server = mesh_connection::address(&v["serverAddress"])?;
    let identity = mesh_connection::identity(v)?;
    let short_code =
        crate::library_link::normalize_short_code(text(v, "shortCode")?).map_err(|_| invalid())?;
    let message = serde_json::to_value(Envelope::new(Request::ConnectOfferResolve {
        request_id,
        short_code,
    }))
    .map_err(|_| invalid())?;
    let response = mesh_connection::runtime()?
        .block_on(mesh_connection::exchange(v, &identity, &server, &message))?;
    let response: Envelope<Response> = serde_json::from_value(response).map_err(|_| invalid())?;
    response.require_version().map_err(|_| invalid())?;
    match response.body {
        Response::ConnectOfferResolved {
            request_id: returned,
            invitation,
            expires_at_unix_ms,
        } if returned == request_id => {
            let value = crate::connect_directory::device_invitation(&invitation, now()?)
                .map_err(|_| invalid())?;
            if expires_at_unix_ms > value.expires_at_unix_ms || expires_at_unix_ms <= now()? {
                return Err(invalid());
            }
            Ok(
                json!({"kind":"resolved","code":value.to_code().map_err(|_|invalid())?,
                "expiresAtUnixMs":expires_at_unix_ms,"serverAddress":server,
                "peer":{"endpoint_id":value.endpoint_id,"certificate_sha256":value.server_certificate_sha256}}),
            )
        }
        Response::ConnectOfferNotFound {
            request_id: returned,
        } if returned == request_id => Ok(json!({"kind":"not_found","requestId":v["requestId"]})),
        _ => Err(err(
            "The Connect directory did not complete this saved lookup. Retry the same code.",
        )),
    }
}
