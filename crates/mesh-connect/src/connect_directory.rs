//! Explicit deployment bootstrap for short Connect codes. A short lookup never
//! supplies its own directory pin or permission to use an unapproved relay.
use crate::{ConnectInvite, Error, InviteIntent, Result, ServerAddress};
use serde::{Deserialize, Serialize};

/// Installed through trusted application configuration or an existing library.
/// The directory identity is deliberately not encoded by eight display symbols.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all="camelCase",deny_unknown_fields)]
pub struct ConnectDirectory {
    pub version: u16,
    pub server_address: ServerAddress,
}
impl ConnectDirectory {
    pub fn parse(value:&str)->Result<Self> {
        if value.len()>8192 {return Err(Error::TooLarge);}
        let directory:Self=serde_json::from_str(value).map_err(|_|Error::InvalidFields)?;
        directory.validate()?;
        Ok(directory)
    }
    pub fn validate(&self)->Result<()> {
        if self.version!=1 {return Err(Error::UnsupportedVersion);}
        self.server_address.validate()?;
        if self.server_address.service!="bluefin/connect/1" {return Err(Error::ServiceMismatch);}
        Ok(())
    }
}

/// Validate the private full capsule returned by a trusted lookup. The ordinary
/// reciprocal pairing still proves possession of the advertised device key.
pub fn device_invitation(code:&str,now_unix_ms:u64)->Result<ConnectInvite> {
    let invitation=ConnectInvite::parse_at(code,now_unix_ms)?;
    invitation.require_service("bluefin/device-link/2")?;
    if invitation.account_hint.is_some() || invitation.authority_id!=invitation.endpoint_id
        || invitation.intent!=InviteIntent::Login {return Err(Error::InvalidFields);}
    Ok(invitation)
}
