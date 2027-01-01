//! Explicit deployment bootstrap for short Connect codes. A short lookup never
//! supplies its own directory pin or permission to use an unapproved relay.
use crate::{ConnectInvite, Error, InviteIntent, Result, ServerAddress};
use serde::{Deserialize, Serialize};

const RELEASE_CONFIGURATION: &str = include_str!("../release/connect-directory.json");
const APPROVED_RELEASE_RELAYS: [&str; 2] = [
    "https://use1-1.relay.n0.iroh.link./",
    "https://usw1-1.relay.n0.iroh.link./",
];

/// Installed through trusted application configuration or an existing library.
/// The directory identity is deliberately not encoded by eight display symbols.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ConnectDirectory {
    pub version: u16,
    pub server_address: ServerAddress,
}
impl ConnectDirectory {
    /// Stock builds have no shared directory. A deployment can explicitly
    /// provision a pinned directory for its legacy library approvals.
    pub fn compiled() -> Result<Option<Self>> {
        Self::from_release_configuration(
            option_env!("BLUEFIN_CONNECT_DIRECTORY_JSON"),
            RELEASE_CONFIGURATION,
        )
    }

    fn from_release_configuration(
        build_override: Option<&str>,
        release: &str,
    ) -> Result<Option<Self>> {
        if let Some(value) = build_override {
            return Self::from_optional_configuration(Some(value));
        }
        let directory = Self::from_optional_configuration(Some(release))?;
        if let Some(directory) = &directory {
            let address = &directory.server_address;
            if !address.direct_addresses.is_empty()
                || address.relay_urls.is_empty()
                || address
                    .relay_urls
                    .iter()
                    .any(|relay| !APPROVED_RELEASE_RELAYS.contains(&relay.as_str()))
            {
                return Err(Error::InvalidFields);
            }
        }
        Ok(directory)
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
    #[test]
    fn connect_directory_release_asset_is_used_without_local_build_configuration() {
        let release = ConnectDirectory {
            version: 1,
            server_address: ServerAddress {
                endpoint_id: [7; 32],
                server_certificate_sha256: [8; 32],
                service: "bluefin/connect/1".into(),
                relay_urls: vec![APPROVED_RELEASE_RELAYS[0].into()],
                direct_addresses: Vec::new(),
            },
        };
        let encoded = serde_json::to_string(&release).unwrap();
        assert_eq!(
            ConnectDirectory::from_release_configuration(None, &encoded).unwrap(),
            Some(release.clone())
        );
        let mut override_directory = release.clone();
        override_directory.server_address.endpoint_id = [9; 32];
        let override_json = serde_json::to_string(&override_directory).unwrap();
        assert_eq!(
            ConnectDirectory::from_release_configuration(Some(&override_json), &encoded).unwrap(),
            Some(override_directory)
        );
        assert!(ConnectDirectory::from_release_configuration(Some("{}"), &encoded).is_err());
        assert!(
            ConnectDirectory::from_release_configuration(Some(""), &encoded)
                .unwrap()
                .is_none()
        );
        let unapproved = encoded.replace(APPROVED_RELEASE_RELAYS[0], "https://unapproved.example/");
        assert!(ConnectDirectory::from_release_configuration(None, &unapproved).is_err());
        let mut direct = release;
        direct.server_address.direct_addresses = vec!["192.0.2.1:443".parse().unwrap()];
        assert!(
            ConnectDirectory::from_release_configuration(
                None,
                &serde_json::to_string(&direct).unwrap()
            )
            .is_err()
        );
    }

    #[cfg(all(feature = "native", not(target_arch = "wasm32")))]
    #[test]
    fn private_directory_override_does_not_authorize_its_relay() {
        use crate::native::RelayPolicy;

        let relay = "https://relay.example/".to_owned();
        let mut directory = ConnectDirectory {
            version: 1,
            server_address: ServerAddress {
                endpoint_id: [7; 32],
                server_certificate_sha256: [8; 32],
                service: "bluefin/connect/1".into(),
                relay_urls: vec![relay.clone()],
                direct_addresses: vec![],
            },
        };
        let load = |value: &ConnectDirectory| {
            let json = serde_json::to_string(value).unwrap();
            let loaded =
                ConnectDirectory::from_release_configuration(Some(&json), RELEASE_CONFIGURATION)
                    .unwrap()
                    .unwrap();
            assert_eq!(&loaded, value);
            loaded.server_address
        };
        let direct = RelayPolicy::direct_only();
        let relayed = load(&directory);
        assert!(matches!(
            direct.validate_server_address(&relayed),
            Err(Error::RelayNotAllowed)
        ));
        RelayPolicy::allowlist([relay])
            .unwrap()
            .validate_server_address(&relayed)
            .unwrap();

        directory.server_address.relay_urls.clear();
        directory.server_address.direct_addresses = vec!["192.0.2.1:4433".parse().unwrap()];
        let local = load(&directory);
        direct.validate_server_address(&local).unwrap();
        assert_eq!(local.identity(), relayed.identity());
    }

    #[test]
    fn stock_builds_do_not_register_devices_with_a_directory() {
        assert!(ConnectDirectory::from_release_configuration(None, RELEASE_CONFIGURATION)
            .unwrap().is_none());
    }
}
