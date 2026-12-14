//! Fetch a release trust descriptor from an operator-configured HTTPS origin.
//! Run through a source-bound Forge workflow, then bake the same output into
//! every client core using BLUEFIN_CONNECT_DIRECTORY_JSON.
use mesh_connect::connect_directory::ConnectDirectory;
use sha2::{Digest, Sha256};
use std::{
    env,
    error::Error,
    fs::{self, OpenOptions},
    io::{Read, Write},
    path::PathBuf,
    process::{Command, Stdio},
};
use url::Url;

const MAX_DESCRIPTOR_BYTES: usize = 8192;
const APPROVED_RELAYS: [&str; 2] = [
    "https://use1-1.relay.n0.iroh.link./",
    "https://usw1-1.relay.n0.iroh.link./",
];
type AnyResult<T> = Result<T, Box<dyn Error>>;

fn directory_endpoint(origin: &str) -> AnyResult<Url> {
    if origin.len() > 2048 {
        return Err("The release HTTPS origin is too long".into());
    }
    let origin = Url::parse(origin)?;
    if origin.scheme() != "https"
        || origin.host().is_none()
        || !origin.username().is_empty()
        || origin.password().is_some()
        || origin.query().is_some()
        || origin.fragment().is_some()
        || origin.path() != "/"
    {
        return Err(
            "Supply only a trusted HTTPS origin, without credentials, path, query, or fragment"
                .into(),
        );
    }
    Ok(origin.join("/Bluefin/Connect/Directory")?)
}

fn release_descriptor(body: &[u8]) -> AnyResult<ConnectDirectory> {
    if body.len() > MAX_DESCRIPTOR_BYTES {
        return Err("The directory descriptor exceeds its size limit".into());
    }
    let mut directory = ConnectDirectory::parse(std::str::from_utf8(body)?)?;
    if directory.server_address.relay_urls.is_empty()
        || directory
            .server_address
            .relay_urls
            .iter()
            .any(|relay| !APPROVED_RELAYS.contains(&relay.as_str()))
    {
        return Err("The directory must advertise only approved Bluefin relays, with at least one approved relay".into());
    }
    directory.server_address.relay_urls.sort();
    directory.server_address.relay_urls.dedup();
    // General distribution never bakes an operator's LAN, VPN, or public direct
    // address into every installation. Discovery may supply later route hints.
    directory.server_address.direct_addresses.clear();
    directory.validate()?;
    Ok(directory)
}

fn directory_response(response: &[u8]) -> AnyResult<ConnectDirectory> {
    let Some(separator) = response.iter().rposition(|byte| *byte == b'\n') else {
        return Err("The HTTPS response is missing its status".into());
    };
    if &response[separator + 1..] != b"200" {
        return Err(
            "The directory endpoint must return HTTP 200 directly; redirects are not accepted"
                .into(),
        );
    }
    release_descriptor(&response[..separator])
}

fn fetch_directory(endpoint: &Url) -> AnyResult<ConnectDirectory> {
    let mut child = Command::new("curl")
        // A user's curlrc must not enable redirects or add unrelated credentials.
        .arg("--disable")
        .args(["--fail", "--silent", "--proto", "=https", "--tlsv1.2"])
        .args(["--proto-redir", "=https", "--max-redirs", "0"])
        .args(["--connect-timeout", "10", "--max-time", "30"])
        .args([
            "--max-filesize",
            "8192",
            "--header",
            "Accept: application/json",
        ])
        .args(["--write-out", "\n%{http_code}", "--url"])
        .arg(endpoint.as_str())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?;
    let mut response = Vec::new();
    let limit = MAX_DESCRIPTOR_BYTES + 4; // Newline plus the HTTP status.
    let read = child
        .stdout
        .take()
        .ok_or("Cannot read the HTTPS response")?
        .take((limit + 1) as u64)
        .read_to_end(&mut response);
    if read.is_err() || response.len() > limit {
        let _ = child.kill();
        let _ = child.wait();
        read?;
        return Err("The directory descriptor exceeds its size limit".into());
    }
    let status = child.wait()?;
    if !status.success() {
        return Err(format!(
            "The trusted directory HTTPS request failed (curl exit {:?})",
            status.code()
        )
        .into());
    }
    directory_response(&response)
}

fn arguments() -> AnyResult<Option<(Url, PathBuf)>> {
    let mut origin = None;
    let mut output = None;
    let mut args = env::args().skip(1);
    while let Some(argument) = args.next() {
        match argument.as_str() {
            "--origin" if origin.is_none() => {
                origin = Some(args.next().ok_or("--origin needs a value")?)
            }
            "--out" if output.is_none() => {
                output = Some(PathBuf::from(args.next().ok_or("--out needs a file")?))
            }
            "--help" | "-h" => {
                println!(
                    "provision-connect-directory --origin TRUSTED_HTTPS_ORIGIN --out NEW_JSON_FILE"
                );
                return Ok(None);
            }
            _ => return Err("Use --origin TRUSTED_HTTPS_ORIGIN --out NEW_JSON_FILE".into()),
        }
    }
    let endpoint = directory_endpoint(&origin.ok_or("--origin is required")?)?;
    Ok(Some((endpoint, output.ok_or("--out is required")?)))
}

fn main() -> AnyResult<()> {
    let Some((endpoint, output)) = arguments()? else {
        return Ok(());
    };
    if output.exists() {
        return Err("The output already exists; retain it and choose a new release file".into());
    }
    let directory = fetch_directory(&endpoint)?;
    let mut bytes = serde_json::to_vec(&directory)?;
    bytes.push(b'\n');
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options.open(&output)?;
    if let Err(error) = file.write_all(&bytes).and_then(|()| file.sync_all()) {
        drop(file);
        let _ = fs::remove_file(&output);
        return Err(error.into());
    }
    println!(
        "{}",
        serde_json::json!({
            "path": output,
            "bytes": bytes.len(),
            "sha256": Sha256::digest(&bytes).iter().map(|byte| format!("{byte:02x}")).collect::<String>(),
        })
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use mesh_connect::ServerAddress;

    fn descriptor() -> ConnectDirectory {
        ConnectDirectory {
            version: 1,
            server_address: ServerAddress {
                endpoint_id: [3; 32],
                server_certificate_sha256: [4; 32],
                service: "bluefin/connect/1".into(),
                relay_urls: vec![APPROVED_RELAYS[0].into(), APPROVED_RELAYS[1].into()],
                direct_addresses: vec![
                    "8.8.8.8:19816".parse().unwrap(),
                    "192.168.1.4:19816".parse().unwrap(),
                ],
            },
        }
    }

    #[test]
    fn release_origin_cannot_supply_credentials_or_a_different_route() {
        assert_eq!(
            directory_endpoint("https://directory.example.org")
                .unwrap()
                .as_str(),
            "https://directory.example.org/Bluefin/Connect/Directory"
        );
        for value in [
            "http://directory.example.org",
            "https://user:password@directory.example.org",
            "https://directory.example.org/other",
            "https://directory.example.org?token=x",
            "https://directory.example.org#fragment",
        ] {
            assert!(directory_endpoint(value).is_err());
        }
    }

    #[test]
    fn release_descriptor_keeps_identity_but_removes_every_direct_address() {
        let before = descriptor();
        let after = release_descriptor(&serde_json::to_vec(&before).unwrap()).unwrap();
        assert_eq!(
            before.server_address.identity(),
            after.server_address.identity()
        );
        assert!(after.server_address.direct_addresses.is_empty());
        assert_eq!(after.server_address.relay_urls, APPROVED_RELAYS);
    }

    #[test]
    fn release_descriptor_rejects_missing_or_unapproved_relays() {
        let mut value = descriptor();
        value.server_address.relay_urls.clear();
        assert!(release_descriptor(&serde_json::to_vec(&value).unwrap()).is_err());
        value.server_address.relay_urls = vec!["https://unapproved.example.org/".into()];
        assert!(release_descriptor(&serde_json::to_vec(&value).unwrap()).is_err());
        value
            .server_address
            .relay_urls
            .push(APPROVED_RELAYS[0].into());
        assert!(release_descriptor(&serde_json::to_vec(&value).unwrap()).is_err());
    }

    #[test]
    fn redirects_and_malformed_or_oversized_responses_cannot_be_release_pins() {
        let mut body = serde_json::to_vec(&descriptor()).unwrap();
        body.extend_from_slice(b"\n302");
        assert!(directory_response(&body).is_err());
        assert!(directory_response(b"{}\n200").is_err());
        assert!(directory_response(b"{}\n500").is_err());
        let mut oversized = vec![b' '; MAX_DESCRIPTOR_BYTES + 1];
        oversized.extend_from_slice(b"\n200");
        assert!(directory_response(&oversized).is_err());
        let mut body = serde_json::to_vec(&descriptor()).unwrap();
        body.extend_from_slice(b"\n200");
        assert!(directory_response(&body).is_ok());
    }
}
