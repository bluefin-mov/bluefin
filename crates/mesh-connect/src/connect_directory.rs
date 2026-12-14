//! Explicit deployment bootstrap for short Connect codes. A short lookup never
//! supplies its own directory pin or permission to use an unapproved relay.
use crate::{ConnectInvite, Error, InviteIntent, Result, ServerAddress};
use serde::{Deserialize, Serialize};

/// Installed through trusted application configuration or an existing library.
/// The directory identity is deliberately not encoded by eight display symbols.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ConnectDirectory {
    pub version: u16,
    pub server_address: ServerAddress,
}
impl ConnectDirectory {
    /// The common release pin is compiled into every platform's shared core.
    /// Absence is permitted for development builds; malformed configuration is
    /// an error and must never become an unpinned network fallback.
    pub fn compiled() -> Result<Option<Self>> {
        Self::from_optional_configuration(option_env!("BLUEFIN_CONNECT_DIRECTORY_JSON"))
    }

    fn from_optional_configuration(value: Option<&str>) -> Result<Option<Self>> {
        match value.map(str::trim).filter(|value| !value.is_empty()) {
            Some(value) => Self::parse(value).map(Some),
            None => Ok(None),
        }
    }

    pub fn parse(value: &str) -> Result<Self> {
        if value.len() > 8192 {
            return Err(Error::TooLarge);
        }
        let directory: Self = serde_json::from_str(value).map_err(|_| Error::InvalidFields)?;
        directory.validate()?;
        Ok(directory)
    }
    pub fn validate(&self) -> Result<()> {
        if self.version != 1 {
            return Err(Error::UnsupportedVersion);
        }
        self.server_address.validate()?;
        if self.server_address.service != "bluefin/connect/1" {
            return Err(Error::ServiceMismatch);
        }
        Ok(())
    }
}

/// Validate the private full capsule returned by a trusted lookup. The ordinary
/// reciprocal pairing still proves possession of the advertised device key.
pub fn device_invitation(code: &str, now_unix_ms: u64) -> Result<ConnectInvite> {
    let invitation = ConnectInvite::parse_at(code, now_unix_ms)?;
    invitation.require_service("bluefin/device-link/2")?;
    if invitation.account_hint.is_some()
        || invitation.authority_id != invitation.endpoint_id
        || invitation.intent != InviteIntent::Login
    {
        return Err(Error::InvalidFields);
    }
    Ok(invitation)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn connect_directory_configuration_is_optional_but_never_silently_invalid() {
        assert!(
            ConnectDirectory::from_optional_configuration(None)
                .unwrap()
                .is_none()
        );
        assert!(
            ConnectDirectory::from_optional_configuration(Some(" \n"))
                .unwrap()
                .is_none()
        );
        assert!(ConnectDirectory::from_optional_configuration(Some("{}")).is_err());
        assert!(ConnectDirectory::from_optional_configuration(Some("not JSON")).is_err());
    }

    #[test]
    fn connect_directory_configuration_preserves_the_exact_endpoint_and_certificate() {
        let value = ConnectDirectory {
            version: 1,
            server_address: ServerAddress {
                endpoint_id: [7; 32],
                server_certificate_sha256: [8; 32],
                service: "bluefin/connect/1".into(),
                relay_urls: vec!["https://use1-1.relay.n0.iroh.link./".into()],
                direct_addresses: Vec::new(),
            },
        };
        let encoded = serde_json::to_string(&value).unwrap();
        assert_eq!(
            ConnectDirectory::from_optional_configuration(Some(&encoded)).unwrap(),
            Some(value)
        );
        let wrong_service = encoded.replace("bluefin/connect/1", "bluefin/device-link/2");
        assert!(ConnectDirectory::from_optional_configuration(Some(&wrong_service)).is_err());
    }
}
