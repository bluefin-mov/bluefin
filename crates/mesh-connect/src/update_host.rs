//! Private one-shot companion for a native Bluefin host. Local approved
//! package path only. No network-controlled filesystem or execution commands.
use mesh_connect::{
    device_link::Peer,
    device_link_journal::Profile,
    native::{
        DeviceIdentity,
        mesh_runtime::{
            MeshRuntime,
            updates::{MAX_PACKAGE, Platform, Publisher, Release, ReleasePolicy, SignedRelease},
        },
    },
};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::{
    io::{BufRead, IsTerminal, Read, Write},
    net::SocketAddr,
    path::Path,
};
use tokio::fs::File;
use zeroize::Zeroizing;

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

/// One local vault decision, delivered by an anonymous pipe. No launch
/// argument, environment variable or network payload carries key material.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Job {
    profile: Profile,
    peer: Peer,
    #[serde(default)]
    alternates: Vec<Peer>,
    bind: SocketAddr,
    allowed_relays: Vec<String>,
    platform: Platform,
    installed: u64,
    publisher_pin: [u8; 32],
    manifest: SignedRelease,
    expires: u64,
}

// Only the unlocked host can answer the open and commit challenges. It checks the
// local intent and exact release. No reusable account key enters this process.
// A blocked pipe cannot extend the network approval's deadline.
async fn prove(context: Vec<u8>) -> Option<[u8; 32]> {
    let (send, receive) = tokio::sync::oneshot::channel();
    std::thread::Builder::new()
        .name("bluefin-update-approval".into())
        .spawn(move || {
            if print_json(&serde_json::json!({"state":"owner_proof","context":context})).is_err() {
                return;
            }
            let mut buf = Zeroizing::new(Vec::with_capacity(257));
            if std::io::stdin()
                .lock()
                .take(257)
                .read_until(b'\n', &mut buf)
                .is_ok()
                && buf.len() <= 256
                && buf.last() == Some(&b'\n')
            {
                if let Ok(proof) = serde_json::from_slice::<[u8; 32]>(&buf) {
                    let _ = send.send(proof);
                }
            }
        })
        .ok()?;
    receive.await.ok()
}

fn approval() -> Result<Job> {
    if std::io::stdin().is_terminal() {
        return Err("A private host pipe is required".into());
    }
    const MAX: u64 = mesh_connect::device_link_journal::MAX_BYTES as u64 + 65536;
    let mut buf = Zeroizing::new(Vec::with_capacity(MAX as usize + 1));
    std::io::stdin()
        .lock()
        .take(MAX + 1)
        .read_until(b'\n', &mut buf)?;
    if buf.len() as u64 > MAX || buf.last() != Some(&b'\n') {
        return Err("Oversized local approval".into());
    }
    let job: Job = serde_json::from_slice(&buf).map_err(|_| "Invalid local approval")?;
    job.profile.validate().map_err(|_| "Invalid profile")?;
    if job.profile.mesh_paused
        || !job.profile.peers.contains(&job.peer)
        || job
            .alternates
            .iter()
            .any(|p| !job.profile.peers.contains(p))
    {
        return Err("An active profile, a pinned peer and owner approval are required".into());
    }
    Ok(job)
}

fn print_json(value: &impl serde::Serialize) -> Result<()> {
    let mut out = std::io::stdout().lock();
    serde_json::to_writer(&mut out, value)?;
    out.write_all(b"\n")?;
    out.flush()?;
    Ok(())
}

fn describe(path: &Path, platform: Platform, build: u64) -> Result<Release> {
    let mut file = std::fs::File::open(path)?;
    let meta = file.metadata()?;
    if !meta.is_file() || !(1..=MAX_PACKAGE).contains(&meta.len()) || build == 0 {
        return Err("Invalid build number or package size".into());
    }
    let mut hash = Sha256::new();
    let mut buf = vec![0; 65536];
    let mut bytes = 0;
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        bytes += n as u64;
        if bytes > meta.len() {
            return Err("Package changed".into());
        }
        hash.update(&buf[..n]);
    }
    if bytes != meta.len() {
        return Err("Package changed".into());
    }
    Ok(Release {
        platform,
        build,
        bytes,
        sha256: hash.finalize().into(),
    })
}

async fn transfer(job: Job, mode: &str, path: &Path) -> Result<()> {
    let policy = ReleasePolicy::new(job.publisher_pin, job.platform, job.installed)?;
    let release = job.manifest.verify(&policy, now()?)?;
    let identity = DeviceIdentity::from_seed(job.profile.seed)?;
    let runtime = MeshRuntime::start(&identity, job.bind, job.allowed_relays.clone()).await?;
    let mut routes = job.profile.peer_routes.clone();
    for peer in std::iter::once(job.peer).chain(job.alternates.iter().copied()) {
        if routes.iter().any(|route| route.peer == peer) {
            continue;
        }
        routes.push(mesh_connect::device_link_journal::PeerRoute {
            peer,
            direct_addresses: vec![],
            relay_urls: vec![],
        });
    }
    runtime.set_peers(routes).await?;
    let decision = runtime.approve_update(job.peer, &policy, &job.manifest, job.expires)?;
    if mode == "offer" {
        if !job.alternates.is_empty() {
            return Err("An offer requires a single recipient".into());
        }
        let expected = release.clone();
        let source = path.to_owned();
        let actual = tokio::task::spawn_blocking(move || {
            describe(&source, expected.platform, expected.build).ok()
        })
        .await?;
        if actual.as_ref() != Some(release) {
            return Err("Source differs from approved package".into());
        }
        let file = File::open(path).await?;
        let offer = decision.offer().await?;
        print_json(&serde_json::json!({"state":"listening","route":offer.address()?}))?;
        let paths = offer.send_with_paths(file, prove).await?;
        print_json(&serde_json::json!({"state":"peer_verified_bytes","paths":paths}))?;
    } else {
        if path.try_exists()? {
            return Err("Destination already exists".into());
        }
        let parent = path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        let temp = tempfile::NamedTempFile::new_in(parent)?;
        let mut file = File::from_std(temp.reopen()?);
        let staged = decision
            .stage_from(&job.alternates, &mut file, prove)
            .await?;
        file.sync_all().await?;
        drop(file);
        if now()? >= job.expires || job.manifest.verify(&policy, now()?)? != staged.release() {
            return Err("Release no longer current".into());
        }
        temp.persist_noclobber(path)
            .map_err(|_| "Could not commit private staging file")?;
        print_json(&serde_json::json!({"state":"staged","release":staged.release(),"paths":staged.paths()}))?;
    }
    runtime.shutdown().await;
    Ok(())
}

fn now() -> Result<u64> {
    Ok(std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)?
        .as_secs())
}

// Separate offline operation. No signing seed in arguments, logs or manifests.
fn publisher() -> Result<Publisher> {
    if std::io::stdin().is_terminal() {
        return Err("Use a protected, 32-byte offline signing input".into());
    }
    let mut seed = Zeroizing::new([0; 32]);
    let mut input = std::io::stdin().lock();
    input.read_exact(seed.as_mut())?;
    if input.read(&mut [0])? != 0 {
        return Err("Invalid signing input".into());
    }
    Ok(Publisher::from_seed(*seed)?)
}

fn read_record<T: serde::de::DeserializeOwned>(path: &str) -> Result<T> {
    let mut data = Vec::new();
    std::fs::File::open(path)?
        .take(mesh_connect::protocol::MAX_FRAME_BYTES as u64 + 1)
        .read_to_end(&mut data)?;
    Ok(mesh_connect::protocol::decode(&data)?)
}

// This database belongs to the trusted local deployment owner. Never place
// it inside the candidate, or recreate it automatically after a read failure.
// The independently observed installed build remains required even with a DB.
const CHANNEL: redb::TableDefinition<u8, &[u8]> =
    redb::TableDefinition::new("bluefin.release.channel.v1");

#[derive(serde::Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
struct Channel {
    platform: Platform,
    publisher: [u8; 32],
    installed: u64,
}
impl Channel {
    fn read(platform: &str, installed: &str, pin: &str) -> Result<Self> {
        let platform = serde_json::from_value(serde_json::Value::String(platform.to_owned()))?;
        let publisher = read_record(pin)?;
        let installed = installed.parse()?;
        ReleasePolicy::new(publisher, platform, installed)?;
        Ok(Self {
            platform,
            publisher,
            installed,
        })
    }

    fn initialize(&self, path: &Path) -> Result<()> {
        let mut options = std::fs::OpenOptions::new();
        options.create_new(true).write(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        drop(options.open(path)?);
        let database = redb::Database::create(path)?;
        let tx = database.begin_write()?;
        if tx
            .open_table(CHANNEL)?
            .insert(0, serde_json::to_vec(self)?.as_slice())?
            .is_some()
        {
            return Err("Release channel already provisioned".into());
        }
        tx.commit()?;
        Ok(())
    }

    fn verify(&self, manifest: &str, path: &str) -> Result<Release> {
        let policy = ReleasePolicy::new(self.publisher, self.platform, self.installed)?;
        let signed: SignedRelease = read_record(manifest)?;
        let release = signed.verify(&policy, now()?)?;
        if describe(Path::new(path), self.platform, release.build)? != *release {
            return Err("Package does not match signed release".into());
        }
        Ok(signed.verify(&policy, now()?)?.clone())
    }

    // Re-open under an exclusive lock for every invocation. Reverify before
    // advancing only after independent confirmation of successful installation.
    fn checked(&self, db: &Path, manifest: &str, path: &str, commit: bool) -> Result<Release> {
        use redb::ReadableTable;
        if !db.symlink_metadata()?.is_file() {
            return Err("Expected a local release checkpoint".into());
        }
        let database = redb::Database::open(db)?;
        let tx = database.begin_write()?;
        let release;
        {
            let mut table = tx.open_table(CHANNEL)?;
            let saved: Channel =
                serde_json::from_slice(table.get(0)?.ok_or("Missing release checkpoint")?.value())?;
            if *self != saved {
                return Err("Platform, publisher or release checkpoint changed".into());
            }
            release = self.verify(manifest, path)?;
            if commit {
                let next = Self {
                    installed: release.build,
                    ..saved
                };
                table.insert(0, serde_json::to_vec(&next)?.as_slice())?;
            }
        }
        if commit {
            tx.commit()?;
        } else {
            tx.abort()?;
        }
        Ok(release)
    }
}

#[tokio::main(flavor = "multi_thread", worker_threads = 2)]
async fn main() -> Result<()> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    match args.as_slice() {
        [cmd, platform, build, path] if cmd == "describe" => {
            let platform = serde_json::from_value(serde_json::Value::String(platform.clone()))?;
            print_json(&describe(Path::new(path), platform, build.parse()?)?)
        }
        [cmd, path] if cmd == "offer" || cmd == "stage" => {
            transfer(approval()?, cmd, Path::new(path)).await
        }
        [cmd] if cmd == "publisher-pin" => print_json(&publisher()?.pin()?),
        [cmd, platform, build, expires, path] if cmd == "sign" => {
            let platform = serde_json::from_value(serde_json::Value::String(platform.clone()))?;
            let package = describe(Path::new(path), platform, build.parse()?)?;
            print_json(&publisher()?.sign(package, now()?, expires.parse()?)?)
        }
        [cmd, platform, installed, pin, manifest, path] if cmd == "verify" => {
            print_json(&Channel::read(platform, installed, pin)?.verify(manifest, path)?)
        }
        [cmd, platform, installed, pin, db] if cmd == "initialize" => {
            Channel::read(platform, installed, pin)?.initialize(Path::new(db))
        }
        [cmd, platform, installed, pin, manifest, path, db] if matches!(cmd.as_str(),"check" | "record") => {
            let channel = Channel::read(platform, installed, pin)?;
            print_json(&channel.checked(Path::new(db), manifest, path, cmd == "record")?)
        }
        _ => Err("Expected publisher-pin, sign PLATFORM BUILD EXPIRY PACKAGE, verify PLATFORM INSTALLED PIN MANIFEST PACKAGE, initialize PLATFORM INSTALLED PIN STATE, (check|record) PLATFORM INSTALLED PIN MANIFEST PACKAGE STATE, describe PLATFORM BUILD PACKAGE, offer PACKAGE or stage DESTINATION".into()),
    }
}
