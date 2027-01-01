//! Shared validation for the native passkey RP embedded in Apple distributions.
use std::{env, error::Error};

pub fn valid_rp_id(value: &str) -> bool {
    (3..=253).contains(&value.len())
        && value.contains('.')
        && value.split('.').all(|label| {
            (1..=63).contains(&label.len())
                && label.as_bytes()[0].is_ascii_alphanumeric()
                && label.as_bytes()[label.len() - 1].is_ascii_alphanumeric()
                && label
                    .bytes()
                    .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
        })
        && value
            .rsplit('.')
            .next()
            .is_some_and(|label| label.bytes().any(|byte| byte.is_ascii_lowercase()))
}

pub fn from_env(required: bool) -> Result<Option<String>, Box<dyn Error>> {
    let value = match env::var("BLUEFIN_PASSKEY_RP_ID") {
        Err(env::VarError::NotPresent) => String::new(),
        Ok(value) => value,
        Err(error) => return Err(error.into()),
    };
    if value.is_empty() {
        return if required {
            Err(
                "Set BLUEFIN_PASSKEY_RP_ID to the verified native passkey distribution domain"
                    .into(),
            )
        } else {
            Ok(None)
        };
    }
    if !valid_rp_id(&value) {
        return Err("BLUEFIN_PASSKEY_RP_ID must be a lowercase domain without a URL, wildcard, port or trailing dot".into());
    }
    if env::var("BLUEFIN_APP_PROFILE").as_deref() == Ok("personal") {
        return Err(
            "Native passkeys require the provisioned app with its Associated Domains capability"
                .into(),
        );
    }
    Ok(Some(value))
}

#[cfg(test)]
mod tests {
    use super::valid_rp_id;

    #[test]
    fn pins_are_canonical_and_nonzero() {
        assert!(super::valid_owner_key(&"3a".repeat(32)));
        for bad in [
            "0".repeat(64),
            "f".repeat(63),
            "F".repeat(64),
            "z".repeat(64),
            "f".repeat(65),
        ] {
            assert!(!super::valid_owner_key(&bad));
        }
    }

    // Each case runs in an isolated process so concurrent tests never see
    // another profile's domain, identity or signing configuration.
    #[test]
    fn personal_remote_never_selects_a_browser_or_an_rp() {
        use std::process::Command;
        if let Ok(case) = std::env::var("BLUEFIN_TEST_PERSONAL_PROFILE") {
            for mac in [true, false] {
                let mut cmd = Command::new("xcodebuild");
                let result = super::configure_remote(&mut cmd, mac);
                if case != "valid" {
                    assert!(result.is_err());
                    continue;
                }
                result.unwrap();
                let args: Vec<_> = cmd.get_args().map(|a| a.to_string_lossy()).collect();
                let swift = args
                    .iter()
                    .find(|a| a.starts_with("OTHER_SWIFT_FLAGS="))
                    .unwrap();
                assert!(swift.contains("-DBLUEFIN_NATIVE_PERSONAL_REMOTE "));
                assert!(swift.contains("-Xcc -DBLUEFIN_NATIVE_PERSONAL_REMOTE=1"));
                assert!(!swift.contains("BLUEFIN_BROWSER_REMOTE"));
                assert_eq!(
                    args.iter().any(|a| a == "BLUEFIN_MAC_ENTITLEMENTS=Mac/PersonalRemote.entitlements"),
                    mac
                );
                assert!(args.iter().any(|a| a == "BLUEFIN_REMOTE_DOMAIN="));
                assert!(args.iter().any(|a| a == "BLUEFIN_REMOTE_BROWSER_DOMAIN="));
                assert!(args.iter().any(|a| a == "BLUEFIN_REMOTE_OWNER_KEY="));
            }
            return;
        }
        for (name, setting, value) in [
            ("valid", "BLUEFIN_NATIVE_REMOTE", "1"),
            ("invalid", "BLUEFIN_NATIVE_PERSONAL_REMOTE", "yes"),
            ("no_engine", "BLUEFIN_NATIVE_REMOTE", "0"),
            ("browser", "BLUEFIN_REMOTE_BROWSER_DOMAIN", "example.org"),
            ("owner", "BLUEFIN_REMOTE_OWNER_KEY", "abc"),
            ("domain", "BLUEFIN_PASSKEY_RP_ID", "example.org"),
            ("distribution", "BLUEFIN_APP_PROFILE", "provisioned"),
        ] {
            let result = Command::new(std::env::current_exe().unwrap())
                .arg("personal_remote_never_selects_a_browser_or_an_rp")
                .env_clear()
                .env("BLUEFIN_TEST_PERSONAL_PROFILE", name)
                .env("BLUEFIN_APP_PROFILE", "personal")
                .env("BLUEFIN_NATIVE_REMOTE", "1")
                .env("BLUEFIN_NATIVE_PERSONAL_REMOTE", "1")
                .env(setting, value)
                .output()
                .unwrap();
            assert!(result.status.success(), "{name}");
        }
    }

    #[test]
    fn validates_distribution_domain_without_accepting_build_or_url_injection() {
        assert!(valid_rp_id("accounts.example"));
        assert!(valid_rp_id("passkeys-2.example.org"));
        for value in [
            "",
            "localhost",
            "127.0.0.1",
            "*.example",
            "accounts.example.",
            "https://accounts.example",
            "Accounts.example",
            "accounts.example:443",
            "a..example",
            "-a.example",
            "a-.example",
            "$(DOMAIN)",
            "accounts.example\nCODE_SIGNING_ALLOWED=NO",
            "user@accounts.example",
        ] {
            assert!(!valid_rp_id(value), "{value}");
        }
        assert!(!valid_rp_id(&format!("{}.example", "a".repeat(64))));
    }
}

// Interactive browser builds are explicit. Never retry a failed native assertion
// with a web login, or promote an unprovisioned profile to distribution.
pub fn browser_config() -> Result<Option<(String, String)>, Box<dyn Error>> {
    if env::var_os("BLUEFIN_REMOTE_BROWSER_DOMAIN").is_none()
        && env::var_os("BLUEFIN_REMOTE_OWNER_KEY").is_none()
    {
        return Ok(None);
    }
    let domain = env::var("BLUEFIN_REMOTE_BROWSER_DOMAIN")?;
    let key = env::var("BLUEFIN_REMOTE_OWNER_KEY")?;
    if !valid_rp_id(&domain)
        || !valid_owner_key(&key)
        || env::var("BLUEFIN_APP_PROFILE").as_deref() != Ok("personal")
        || env::var("BLUEFIN_NATIVE_REMOTE").as_deref() != Ok("1")
        || env::var_os("BLUEFIN_PASSKEY_RP_ID").is_some()
    {
        return Err(
            "Use the personal Remote profile with its HTTPS domain and public owner key only"
                .into(),
        );
    }
    Ok(Some((domain, key)))
}
fn valid_owner_key(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|v| v.is_ascii_digit() || (b'a'..=b'f').contains(&v))
        && value.bytes().any(|v| v != b'0')
}
// Personal membership is a distinct verification path. A missing or failed
// membership check must never fall back to browser approval or a shared login.
fn personal_config() -> Result<bool, Box<dyn Error>> {
    match env::var("BLUEFIN_NATIVE_PERSONAL_REMOTE").as_deref() {
        Err(env::VarError::NotPresent) | Ok("0") => return Ok(false),
        Ok("1") => {}
        _ => return Err("Set BLUEFIN_NATIVE_PERSONAL_REMOTE to 0 or 1".into()),
    }
    if env::var("BLUEFIN_APP_PROFILE").as_deref() != Ok("personal")
        || env::var("BLUEFIN_NATIVE_REMOTE").as_deref() != Ok("1")
        || [
            "BLUEFIN_PASSKEY_RP_ID",
            "BLUEFIN_REMOTE_OWNER_KEY",
            "BLUEFIN_REMOTE_BROWSER_DOMAIN",
        ]
        .iter()
        .any(|name| env::var_os(name).is_some())
    {
        return Err(
            "Use personal account custody alone with the personal native Remote build".into(),
        );
    }
    Ok(true)
}

pub fn configure_remote(
    command: &mut std::process::Command,
    mac: bool,
) -> Result<(), Box<dyn Error>> {
    let personal = personal_config()?;
    let browser = browser_config()?;
    if personal || browser.is_some() {
        if !mac && let Some(value) = env::var_os("BLUEFIN_REMOTE_IOS_BUNDLE") {
            let bundle = value.into_string().map_err(|_| "Invalid personal bundle")?;
            if !valid_rp_id(&bundle) || bundle == "mov.bluefin.app.mac" {
                return Err("Use the exact lowercase personal iOS bundle identifier".into());
            }
            command.arg(format!("BLUEFIN_PERSONAL_IOS_BUNDLE={bundle}"));
        }
        command.arg("BLUEFIN_REMOTE_DOMAIN=").arg(if mac && personal {
            "BLUEFIN_MAC_ENTITLEMENTS=Mac/PersonalRemote.entitlements"
        } else if mac {
            "BLUEFIN_MAC_ENTITLEMENTS=Mac/BrowserRemote.entitlements"
        } else {
            "BLUEFIN_IOS_ENTITLEMENTS=PersonalTeam.entitlements"
        });
        if let Some((domain, key)) = browser {
            command.arg(format!("BLUEFIN_REMOTE_BROWSER_DOMAIN={domain}"))
                .arg(format!("BLUEFIN_REMOTE_OWNER_KEY={key}"))
                .arg("SWIFT_ACTIVE_COMPILATION_CONDITIONS=")
                .arg("OTHER_SWIFT_FLAGS=$(inherited) -DBLUEFIN_NATIVE_REMOTE -DBLUEFIN_BROWSER_REMOTE -Xcc -DBLUEFIN_NATIVE_REMOTE=1");
        } else {
            command.args(["BLUEFIN_REMOTE_BROWSER_DOMAIN=", "BLUEFIN_REMOTE_OWNER_KEY=",
                "OTHER_SWIFT_FLAGS=$(inherited) -DBLUEFIN_NATIVE_REMOTE -DBLUEFIN_NATIVE_PERSONAL_REMOTE -Xcc -DBLUEFIN_NATIVE_REMOTE=1 -Xcc -DBLUEFIN_NATIVE_PERSONAL_REMOTE=1"]);
        }
    } else {
        if from_env(true)?.as_deref() != Some("bluefin.mov") {
            return Err("Native Remote requires the matching bluefin.mov passkey identity".into());
        }
        command.args(["BLUEFIN_REMOTE_DOMAIN=bluefin.mov", "BLUEFIN_REMOTE_OWNER_KEY=", "BLUEFIN_REMOTE_BROWSER_DOMAIN=",
            "OTHER_SWIFT_FLAGS=$(inherited) -DBLUEFIN_NATIVE_REMOTE -Xcc -DBLUEFIN_NATIVE_REMOTE=1"])
            .arg(if mac {"BLUEFIN_MAC_ENTITLEMENTS=Mac/BluefinRemote.entitlements"}else{"BLUEFIN_IOS_ENTITLEMENTS=BluefinRemote.entitlements"});
    }
    Ok(())
}

/// Signing a development pair is separate from distribution and from simulator builds.
pub fn configure_remote_signing(command: &mut std::process::Command) -> Result<(), Box<dyn Error>> {
    if env::var("BLUEFIN_NATIVE_REMOTE").as_deref() != Ok("1")
        || (!personal_config()?
            && browser_config()?.is_none()
            && (from_env(true)?.as_deref() != Some("bluefin.mov")
                || !matches!(
                    env::var("BLUEFIN_APP_PROFILE").as_deref(),
                    Err(env::VarError::NotPresent) | Ok("provisioned")
                )))
    {
        return Err(
            "Signed Remote builds require the provisioned native Remote configuration".into(),
        );
    }
    let team = env::var("BLUEFIN_APPLE_TEAM_ID")?;
    if team.len() != 10
        || !team
            .bytes()
            .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit())
    {
        return Err("Invalid Apple development team".into());
    }
    command
        .args([
            "CODE_SIGNING_ALLOWED=YES",
            "CODE_SIGNING_REQUIRED=YES",
            "CODE_SIGN_STYLE=Automatic",
            "CODE_SIGN_IDENTITY=Apple Development",
        ])
        .arg(format!("DEVELOPMENT_TEAM={team}"));
    match env::var("BLUEFIN_ALLOW_PROVISIONING_UPDATES").as_deref() {
        Err(env::VarError::NotPresent) | Ok("0") => {}
        Ok("1") => {
            command.arg("-allowProvisioningUpdates");
        }
        _ => return Err("BLUEFIN_ALLOW_PROVISIONING_UPDATES must be 0 or 1".into()),
    }
    Ok(())
}

/// Preserve signatures, nested bundles and resource metadata for device qualification.
pub fn retain_signed(
    source: &std::path::Path,
    destination: &std::path::Path,
) -> Result<(), Box<dyn Error>> {
    if destination.exists()
        || !std::process::Command::new("/usr/bin/ditto")
            .arg(source)
            .arg(destination)
            .status()?
            .success()
    {
        return Err("Could not retain signed Remote application".into());
    }
    if !std::process::Command::new("/usr/bin/codesign")
        .args(["--verify", "--deep", "--strict", "--all-architectures"])
        .arg(destination)
        .status()?
        .success()
    {
        return Err("Remote application failed signature verification".into());
    }
    println!(
        "Retained development build. Verify both signed applications with tools/verify-remote-apple.py before installation."
    );
    Ok(())
}
