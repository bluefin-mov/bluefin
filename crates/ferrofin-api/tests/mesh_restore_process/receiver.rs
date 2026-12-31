//! Start the identical binary against a disposable, independently pinned policy.
use super::*;
use bluefin_mesh_connect::{
    account::{
        authority::{PublicKey, ledger::Ledger},
        vault::VaultKey,
    },
    device_link_journal::Profile,
};
use std::os::unix::fs::OpenOptionsExt;

fn private_file(path: &Path, data: &[u8]) {
    use std::io::Write as _;
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(path)
        .unwrap();
    file.write_all(data).unwrap();
    file.sync_all().unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "requires an admitted Forge job with an exact candidate executable and SHA-256"]
async fn actual_binary_receiver_isolates_public_http_and_retires_idle_browser() {
    let temporary = tempfile::tempdir().unwrap();
    let root = temporary.path();
    let client = process_client();
    let first = Process::start(root, &[]).await;
    let auth = restore_admin(root, &client, &first).await;
    let admin = auth["AccessToken"].as_str().unwrap();
    let context = HttpContext {
        root,
        client: &client,
        base: &first.base,
        admin,
    };
    let mut address = issue(&context, "signup", None).await.server_address();
    first.stop_after_lifetimes(&client, admin, 1).await;

    let (authority, generation): (Vec<u8>, i64) =
        sqlx::query_as("SELECT AuthorityId,Generation FROM BluefinMeshAuthority WHERE Id=1")
            .fetch_one(&mut read_database(root).await)
            .await
            .unwrap();
    let key = || DeviceIdentity::generate().unwrap();
    let (mut ledger, _) =
        Ledger::create(&root.join("owner"), VaultKey::generate().unwrap(), &key()).unwrap();
    let install = key();
    let mut browser = Profile::new(*key().export_seed());
    let target = address.identity();
    let request = browser
        .request_library_membership(
            target.clone(),
            ledger.checkpoint().account,
            ledger.checkpoint().head,
            &install,
        )
        .unwrap();
    let device = request.device_id();
    let change = ledger
        .approve_browser(request, PublicKey::of(&install).unwrap().id())
        .unwrap();
    let tip = ledger.commit(&change).unwrap();
    let at = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_millis() as i64;
    let mesh = root.join("mesh.json");
    let legacy = std::fs::read(&mesh).unwrap();
    let mut config: Value = serde_json::from_slice(&legacy).unwrap();
    config.as_object_mut().unwrap().remove("compatibility_only");
    std::fs::write(&mesh, serde_json::to_vec(&config).unwrap()).unwrap();
    refused(root, Some(&mesh), "Provision signed Connect membership").await;
    let scope = root.join("identity/membership");
    std::fs::create_dir(&scope).unwrap();
    // The signed installation has an allowlist but no corresponding SQL grant.
    // Neither its proof nor a working compatibility credential should serve data.
    let session = "27".repeat(32);
    let policy = serde_json::to_vec(&json!({
        "server": address.identity(), "authority": authority, "generation": generation,
        "valid_from_ms": at, "valid_until_ms": at + 600_000,
        "accounts": [{"checkpoint":tip, "history":ledger.history(3).unwrap(),
            "bindings":[{"device":device,"session":session,"library":uuid::Uuid::new_v4(),
                "viewer":uuid::Uuid::new_v4(),"folder":uuid::Uuid::new_v4()}]}]
    }))
    .unwrap();
    let pin = scope.join("current.sha256");
    private_file(&scope.join("members.json"), &policy);
    private_file(&pin, &Sha256::digest(&policy));
    let mut running = Process::start_with_controls(root, &[], false, None, Some(&scope)).await;
    let witness = root.join("identity/.bluefin-membership-head");
    assert_eq!(
        std::fs::read(&witness).unwrap(),
        Sha256::digest(&policy).to_vec()
    );
    for base in ["identity", "data"] {
        assert_eq!(
            std::fs::read(root.join(base).join(".bluefin-signed-membership")).unwrap(),
            b"v1\n"
        );
    }
    let route = |path: &str| format!("{}{path}", running.base);
    assert_eq!(
        client
            .get(route("/health/ready"))
            .send()
            .await
            .unwrap()
            .status(),
        200
    );
    for path in [
        "/Users/Me",
        "/System/Info/Public",
        "/Bluefin/Accounts/Settings",
        "/Items",
        "/web/",
    ] {
        let result = client
            .get(route(path))
            .header("X-Emby-Token", admin)
            .send()
            .await
            .unwrap();
        assert_eq!(result.status(), 404, "{path}");
    }
    let login = client
        .post(route("/Users/AuthenticateByName"))
        .header("Authorization", CLIENT)
        .json(&json!({"Username":ADMIN,"Pw":PASSWORD}))
        .send()
        .await
        .unwrap();
    assert_eq!(login.status(), 404);
    let config: Value =
        serde_json::from_slice(&std::fs::read(root.join("mesh.json")).unwrap()).unwrap();
    address.direct_addresses =
        vec![serde_json::from_value(config["bind_address"].clone()).unwrap()];
    let endpoint = PqcEndpoint::client(&install).await.unwrap();
    let mut peer = endpoint.connect_server(&address).await.unwrap();
    browser
        .admit_browser_library(&target, &install, &mut peer)
        .await
        .unwrap();
    let control = json!({"version":1,"body":{
        "type":"control","session_id":session,"binding":peer.binding(),
        "request":{"method":"GET","path":"/Users/Me","headers":[],"body":[]}
    }});
    peer.send(&control).await.unwrap();
    assert!(
        tokio::time::timeout(Duration::from_secs(10), peer.receive::<Value>())
            .await
            .unwrap()
            .is_err()
    );

    let mut idle = endpoint.connect_server(&address).await.unwrap();
    browser
        .admit_browser_library(&target, &install, &mut idle)
        .await
        .unwrap();
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert!(!idle.is_closed());
    std::fs::remove_file(&pin).unwrap();
    tokio::time::timeout(Duration::from_secs(5), async {
        while !idle.is_closed() {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .unwrap();
    assert_eq!(
        client
            .get(route("/health/ready"))
            .send()
            .await
            .unwrap()
            .status(),
        503
    );
    endpoint.close().await;
    // Graceful shutdown through the OS. There is deliberately no HTTP admin API.
    let pid = running.child.id().unwrap();
    assert!(
        std::process::Command::new("kill")
            .args(["-TERM", &pid.to_string()])
            .status()
            .unwrap()
            .success()
    );
    assert!(
        tokio::time::timeout(DEADLINE, running.child.wait())
            .await
            .unwrap()
            .unwrap()
            .success()
    );
    assert!(
        running
            .output
            .await
            .unwrap()
            .contains("PQ mesh transport stopped")
    );
    private_file(&pin, &Sha256::digest(&policy));
    std::fs::remove_file(&witness).unwrap();
    refused(
        root,
        Some(&mesh),
        "Missing independently retained Connect policy head",
    )
    .await;
    std::fs::write(&mesh, legacy).unwrap();
    refused(
        root,
        Some(&mesh),
        "Cannot activate compatibility credentials",
    )
    .await;
    refused(
        root,
        None,
        "Signed Connect membership requires the mesh listener",
    )
    .await;
}

/// The server must refuse a missing policy before opening an HTTP listener.
/// Check both the normal startup default and accidental changes after adoption.
async fn refused(root: &Path, mesh: Option<&Path>, expected: &str) {
    let mut command = tokio::process::Command::new(candidate());
    command
        .env_clear()
        .current_dir(root)
        .kill_on_drop(true)
        .env("PATH", std::env::var_os("PATH").unwrap())
        .env("FERROFIN_DATA_DIR", root.join("data"))
        .env("FERROFIN_CONFIG_DIR", root.join("config"))
        .env("FERROFIN_CACHE_DIR", root.join("cache"))
        .env("FERROFIN_WEB_DIR", root.join("web"))
        .env("FERROFIN_BIND_ADDR", "127.0.0.1");
    if let Some(config) = mesh {
        command.env("BLUEFIN_MESH_CONNECT_CONFIG", config);
    }
    let output = tokio::time::timeout(DEADLINE, command.output())
        .await
        .unwrap()
        .unwrap();
    assert!(!output.status.success());
    let message = String::from_utf8_lossy(&output.stderr);
    assert!(
        message.contains(expected) || String::from_utf8_lossy(&output.stdout).contains(expected),
        "missing startup refusal for {expected}"
    );
}
