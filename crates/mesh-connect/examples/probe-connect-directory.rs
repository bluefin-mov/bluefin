//! Verify a release directory's live pin through an approved relay using a new ephemeral identity.
//! No invitation, account session, lookup, publication, or authorization request is sent.
use mesh_connect::{
    connect_directory::ConnectDirectory,
    native::{DeviceIdentity, PqcEndpoint, RelayPolicy},
};
use sha2::{Digest, Sha256};
use std::{fs::File, io::Read, path::PathBuf, time::Duration};

fn run() -> Result<(), String> {
    let mut args = std::env::args_os().skip(1);
    if args.next().as_deref() != Some(std::ffi::OsStr::new("--descriptor-file")) {
        return Err("expected --descriptor-file and one validated public descriptor".into());
    }
    let path = PathBuf::from(args.next().ok_or("missing descriptor path")?);
    if args.next().is_some() {
        return Err("unexpected argument".into());
    }
    let metadata = std::fs::symlink_metadata(&path).map_err(|_| "descriptor unavailable")?;
    if !metadata.is_file() || metadata.len() > 8192 {
        return Err("descriptor must be a bounded regular file".into());
    }
    let mut bytes = Vec::new();
    File::open(path)
        .map_err(|_| "descriptor unavailable")?
        .take(8193)
        .read_to_end(&mut bytes)
        .map_err(|_| "descriptor unreadable")?;
    let value = std::str::from_utf8(&bytes).map_err(|_| "descriptor is not UTF-8")?;
    let directory = ConnectDirectory::parse(value).map_err(|_| "descriptor is invalid")?;
    let approved = [
        "https://use1-1.relay.n0.iroh.link./",
        "https://usw1-1.relay.n0.iroh.link./",
    ];
    if !directory.server_address.direct_addresses.is_empty()
        || directory.server_address.relay_urls.is_empty()
        || directory
            .server_address
            .relay_urls
            .iter()
            .any(|url| !approved.contains(&url.as_str()))
    {
        return Err("release probes require only approved relay routes".into());
    }
    let fingerprint: String = Sha256::digest(&bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|_| "probe runtime unavailable")?;
    runtime.block_on(async {
        let identity = DeviceIdentity::generate().map_err(|_| "ephemeral identity unavailable")?;
        let policy = RelayPolicy::allowlist(approved.into_iter().map(str::to_owned))
            .map_err(|_| "approved relay policy is invalid")?;
        let endpoint = tokio::time::timeout(
            Duration::from_secs(10),
            PqcEndpoint::relay_only_client(&identity, policy),
        )
        .await
        .map_err(|_| "relay client setup timed out")?
        .map_err(|_| "relay client setup failed")?;
        let outcome = tokio::time::timeout(
            Duration::from_secs(40),
            endpoint.connect_server(&directory.server_address),
        )
        .await;
        let connected = match outcome {
            Ok(Ok(mut connection)) => {
                let live = !connection.is_closed();
                connection.abort();
                if live {
                    Ok(())
                } else {
                    Err("pinned relay connection closed before observation".to_owned())
                }
            }
            Ok(Err(error)) => Err(format!("pinned relay handshake failed: {error}")),
            Err(_) => Err("pinned relay handshake timed out".to_owned()),
        };
        let _ = tokio::time::timeout(Duration::from_secs(10), endpoint.close()).await;
        connected
    })?;
    println!(
        "{}",
        serde_json::json!({
            "descriptorSha256": fingerprint, "pinnedHandshake": true,
            "relayOnly": true, "freshEphemeralIdentity": true, "accountRequestSent": false
        })
    );
    Ok(())
}
fn main() -> std::process::ExitCode {
    match run() {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("{message}");
            std::process::ExitCode::FAILURE
        }
    }
}
