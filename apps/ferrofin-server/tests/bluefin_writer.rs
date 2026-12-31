//! Synthetic Linux writer checks. No listener, media service or launcher RPC.
//! These fixtures exercise path confinement, never storage admission.
#![cfg(target_os = "linux")]
#![forbid(unsafe_code)]

use std::fs;
use std::os::unix::fs::symlink;
use std::path::Path;
use std::process::Command;
use std::sync::Arc;

use ferrofin_core::FerrofinServerConfigurationManager;
use ferrofin_server::bootstrap;
use ferrofin_server::config::{Cli, Config};
use ferrofin_traits::configuration::{ServerConfigurationManager as _, writer};
use ferrofin_traits::system::ServerApplicationPaths as _;
use ferrofin_util::writer_scope;

const DATASET: &str = "12345678-0000-4000-8000-000000000001";

fn isolated(command: &mut Command, root: &Path) {
    command
        .env_clear()
        .env("OMNIDIA_WRITER_ROOT", root)
        .env("OMNIDIA_WRITER_EPOCH", "7")
        .env("OMNIDIA_WRITER_DATASET", DATASET)
        .env("FERROFIN_DB_POOL", "1");
}

fn server(root: &Path) -> Command {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_ferrofin-server"));
    isolated(&mut cmd, root);
    // A second stop before serve_once even if a negative case regresses.
    cmd.env("BLUEFIN_MESH_CONNECT_CONFIG", root.join("absent.json"));
    cmd
}

fn refused(command: &mut Command, root: &Path) -> anyhow::Result<()> {
    let output = command.output()?;
    assert_eq!(output.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&output.stderr).contains("Error:"));
    for name in ["log", "cache", "ferrofin.db", ".jellyfin-data", "plugins"] {
        assert!(!root.join(name).try_exists()?, "created {name}");
    }
    Ok(())
}

#[test]
fn standalone_binary_still_loads_configuration_without_writer_selection() -> anyhow::Result<()> {
    let tmp = tempfile::tempdir()?;
    let settings = tmp.path().join("config.toml");
    fs::write(&settings, "invalid = [")?;
    let output = Command::new(env!("CARGO_BIN_EXE_ferrofin-server"))
        .env_clear()
        .arg("--data-dir")
        .arg(tmp.path())
        .arg("--config")
        .arg(&settings)
        .output()?;
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(1));
    assert!(stderr.contains("TOML parse error"), "{stderr}");
    assert!(!stderr.contains("service writer"), "{stderr}");
    assert!(!tmp.path().join("log").exists());
    Ok(())
}

#[test]
fn binary_rejects_missing_or_crossed_inputs_before_writing() -> anyhow::Result<()> {
    let tmp = tempfile::tempdir()?;
    let root = tmp.path().canonicalize()?;
    for variable in [
        "OMNIDIA_WRITER_ROOT",
        "OMNIDIA_WRITER_EPOCH",
        "OMNIDIA_WRITER_DATASET",
    ] {
        refused(server(&root).env_remove(variable), &root)?;
    }
    let absent = root.join("absent");
    refused(&mut server(&absent), &absent)?;
    assert!(!absent.try_exists()?);
    refused(server(&root).env("OMNIDIA_WRITER_EPOCH", "0"), &root)?;
    refused(server(&root).env("OMNIDIA_WRITER_EPOCH", "-1"), &root)?;
    refused(server(&root).env("OMNIDIA_WRITER_DATASET", "bad"), &root)?;

    let other = tempfile::tempdir()?;
    let outside = other.path();
    refused(server(&root).arg("--data-dir").arg(outside), &root)?;
    refused(server(&root).arg("--config").arg(outside.join("a")), &root)?;
    for key in [
        "FERROFIN_CONFIG_DIR",
        "FERROFIN_CACHE_DIR",
        "FERROFIN_WEB_DIR",
        "BLUEFIN_LOCAL_CONNECT_SOCKET",
    ] {
        refused(server(&root).env(key, outside), &root)?;
    }
    fs::write(root.join("config.toml"), "cache_dir = '../outside'\n")?;
    refused(&mut server(&root), &root)?;
    fs::remove_file(root.join("config.toml"))?;
    let karaoke = root.join("karaoke.json");
    fs::write(
        &karaoke,
        serde_json::to_vec(&serde_json::json!({
            "modelArchive": outside.join("model"),
            "timingRoot": outside.join("timing"),
            "cacheRoot": outside.join("generated"),
            "cacheBytes": 4194304,
            "cpuThreads": 1,
            "deadlineSeconds": 60
        }))?,
    )?;
    refused(server(&root).env("BLUEFIN_KARAOKE_CONFIG", &karaoke), &root)?;
    fs::create_dir_all(root.join("config/users/named"))?;
    for (file, key) in [
        ("system.json", "CachePath"),
        ("system.json", "MetadataPath"),
        ("users/named/encoding.json", "TranscodingTempPath"),
        ("users/named/livetv.json", "SeriesRecordingPath"),
    ] {
        let path = root.join("config").join(file);
        fs::write(
            &path,
            serde_json::to_vec(&serde_json::json!({(key): outside}))?,
        )?;
        refused(&mut server(&root), &root)?;
        fs::remove_file(path)?;
    }
    assert!(fs::read_dir(outside)?.next().is_none());
    Ok(())
}

#[test]
fn rejects_directory_and_sidecar_aliases_before_the_first_write() -> anyhow::Result<()> {
    let tmp = tempfile::tempdir()?;
    let parent = tmp.path().canonicalize()?;
    let root = parent.join("service");
    fs::create_dir(&root)?;
    let alias = parent.join("alias");
    symlink(&root, &alias)?;
    refused(&mut server(&alias), &root)?;
    let other = parent.join("other");
    fs::create_dir(&other)?;
    symlink(&other, root.join("log"))?;
    // The link itself exists. Check the actual destinations separately.
    assert!(!server(&root).output()?.status.success());
    assert!(fs::read_dir(&other)?.next().is_none());
    assert!(!root.join("cache").try_exists()?);
    fs::remove_file(root.join("log"))?;
    let sentinel = other.join("sentinel");
    fs::write(&sentinel, b"original")?;
    symlink(&sentinel, root.join("ferrofin.db-wal"))?;
    refused(&mut server(&root), &root)?;
    fs::remove_file(root.join("ferrofin.db-wal"))?;
    fs::hard_link(&sentinel, root.join("ferrofin.db-shm"))?;
    refused(&mut server(&root), &root)?;
    assert_eq!(fs::read(sentinel)?, b"original");
    Ok(())
}

#[test]
fn managed_settings_never_fall_back_or_cross_the_writer() -> anyhow::Result<()> {
    let tmp = tempfile::tempdir()?;
    let root = tmp.path().canonicalize()?;
    let launch = || {
        let mut cmd = server(&root);
        cmd.args(["--data-dir", "/config", "--config", "/config/bluefin.toml"]);
        cmd
    };
    refused(&mut launch(), &root)?;
    let path = root.join("bluefin.toml");
    for toml in [
        "cache_dir='/config/../escape'",
        "config_dir='/config-other'",
        "data_dir='/unrelated'",
        "web_dir='/config/../input'",
    ] {
        fs::write(&path, toml)?;
        refused(&mut launch(), &root)?;
    }
    let mutable = tempfile::tempdir()?;
    fs::write(mutable.path().join("index.html"), b"mutable")?;
    fs::write(&path, "data_dir='/config'")?;
    refused(launch().env("FERROFIN_WEB_DIR", mutable.path()), &root)?;
    Ok(())
}

#[test]
#[ignore = "requires Forge's read-only source mount"]
fn managed_binary_reads_only_the_selected_external_bundle() -> anyhow::Result<()> {
    let assets = Path::new("/src/apps/bluefin-smarttv/web");
    let index = assets.join("index.html");
    let before = fs::read(&index)?;
    let tmp = tempfile::tempdir()?;
    let root = tmp.path().canonicalize()?;
    let settings = root.join("bluefin.toml");
    fs::write(
        &settings,
        format!(
            "data_dir='/config'\nconfig_dir='/config/config'\ncache_dir='/config/cache'\nweb_dir='{}'\n",
            assets.display()
        ),
    )?;
    let launch = || {
        let mut cmd = server(&root);
        cmd.args(["--data-dir", "/config", "--config", "/config/bluefin.toml"]);
        cmd
    };
    // Even an immutable tree needs the matching launcher's selection.
    refused(&mut launch(), &root)?;
    for _ in 0..2 {
        let out = launch().env("FERROFIN_WEB_DIR", assets).output()?;
        let err = String::from_utf8_lossy(&out.stderr);
        assert!(!out.status.success());
        assert!(
            err.contains("mesh connection configuration unavailable"),
            "{err}"
        );
        assert!(root.join("cache/temp").is_dir());
        assert!(root.join("log").is_dir());
        assert_eq!(fs::read(&index)?, before);
    }
    Ok(())
}

#[test]
fn binary_roots_scratch_before_the_deliberate_mesh_stop() -> anyhow::Result<()> {
    let tmp = tempfile::tempdir()?;
    let root = tmp.path().canonicalize()?;
    let output = server(&root).output()?;
    assert!(!output.status.success());
    assert!(
        String::from_utf8_lossy(&output.stderr)
            .contains("mesh connection configuration unavailable")
    );
    assert!(root.join("cache/temp").is_dir());
    assert!(root.join("log").is_dir());
    assert!(!root.join("ferrofin.db").try_exists()?);
    Ok(())
}

// Use a fresh test process. A Landlock domain is inherited by new threads
// and cannot be removed from the test runner after this test returns.
#[test]
fn hosted_writer() -> anyhow::Result<()> {
    if std::env::var_os("BLUEFIN_PRIVATE_TEST_CHILD").is_some() {
        let cwd = std::env::current_dir()?;
        let root = cwd.join("service");
        anyhow::ensure!(
            std::env::var_os("OMNIDIA_WRITER_ROOT").as_deref() == Some(root.as_os_str())
        );
        fs::create_dir(&root)?;
        writer_scope::install()?;
        return tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()?
            .block_on(exercise(&root, &cwd.join("input")));
    }
    let tmp = tempfile::tempdir()?;
    let cwd = tmp.path().canonicalize()?;
    let input = cwd.join("input");
    let root = cwd.join("service");
    fs::create_dir(&input)?;
    fs::write(input.join("sentinel"), b"original")?;
    let mut child = Command::new(std::env::current_exe()?);
    isolated(&mut child, &root);
    let output = child
        .current_dir(&cwd)
        .env("BLUEFIN_PRIVATE_TEST_CHILD", "1")
        .env("FERROFIN_LIBRARY_ROOTS", &input)
        .env("TMPDIR", root.join("cache/temp"))
        .env("SQLITE_TMPDIR", root.join("cache/temp"))
        .env("XDG_CACHE_HOME", root.join("cache"))
        .args(["--exact", "hosted_writer", "--nocapture"])
        .output()?;
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(fs::read(root.join("cache/transcodes/proof.ts"))?, b"test");
    assert_eq!(fs::read(input.join("sentinel"))?, b"original");
    assert_eq!(fs::read_dir(input)?.count(), 1);
    tmp.close()?;
    Ok(())
}

async fn exercise(root: &Path, input: &Path) -> anyhow::Result<()> {
    assert_eq!(writer_scope::root(), Some(root));
    let settings = root.join("settings.toml");
    fs::write(
        &settings,
        "data_dir='/config'\nconfig_dir='/config/state'\ncache_dir='/config/cache'\n",
    )?;
    let managed = Config::load(Cli {
        data_dir: Some("/config".into()),
        config_file: Some("/config/settings.toml".into()),
        ..Cli::default()
    })?;
    assert!(managed.config_file_found);
    assert_eq!(managed.config_file, settings);
    assert_eq!(managed.data_dir, root);
    assert_eq!(managed.config_dir, root.join("state"));
    assert_eq!(managed.cache_dir, root.join("cache"));
    assert_eq!(managed.library_roots, [input.to_owned()]);
    assert_eq!(managed.database_path(), root.join("ferrofin.db"));
    let config = Config::load(Cli::default())?;
    assert_eq!(config.library_roots, [input.to_owned()]);
    assert_eq!(config.database_path(), root.join("ferrofin.db"));
    assert_eq!(fs::read(input.join("sentinel"))?, b"original");
    assert!(fs::write(input.join("sentinel"), b"changed").is_err());
    assert!(fs::remove_file(input.join("sentinel")).is_err());
    assert!(fs::write(root.join("../input/escape"), b"x").is_err());
    assert!(fs::hard_link(input.join("sentinel"), root.join("link")).is_err());
    assert!(symlink(input, root.join("alias")).is_err());
    let outside = input.join("new");
    assert!(
        tokio::spawn(async move { fs::write(outside, b"x") })
            .await?
            .is_err()
    );

    bootstrap::check_application_paths(&config)?;
    let paths = Arc::new(bootstrap::application_paths(&config));
    let manager = FerrofinServerConfigurationManager::load(Arc::clone(&paths)).await?;
    assert_eq!(
        Path::new(&paths.transcode_path()),
        root.join("cache/transcodes")
    );
    assert_eq!(Path::new(&paths.temp_path()), root.join("cache/temp"));
    assert_eq!(
        Path::new(&paths.internal_metadata_path()),
        root.join("metadata")
    );
    fs::create_dir_all(paths.temp_path())?;
    fs::write(root.join("cache/transcodes/proof.ts"), b"test")?;
    let mut replacement = manager.snapshot();
    replacement.cache_path = Some(input.to_string_lossy().into_owned());
    assert!(manager.update_configuration(&replacement).await.is_err());
    assert_eq!(Path::new(&paths.cache_path()), root.join("cache"));
    assert!(writer::named("encoding", br#"{"TranscodingTempPath":" "}"#).is_err());
    assert!(writer::named("livetv", br#"{"MovieRecordingPath":"../input"}"#).is_err());
    let staged = root.join("config/system.json.restore-tmp");
    fs::write(&staged, br#"{"MetadataPath":"../input"}"#)?;
    assert!(writer::document(Path::new("system.json"), &staged).is_err());
    fs::remove_file(staged)?;
    fs::write(root.join("config.toml"), "web_dir = '../input'\n")?;
    assert!(Config::load(Cli::default()).is_err());
    fs::remove_file(root.join("config.toml"))?;
    writer::startup(&config.config_dir)?;

    let db = bootstrap::open_database(&config).await?;
    let main_file: String =
        sqlx::query_scalar("SELECT file FROM pragma_database_list WHERE name='main'")
            .fetch_one(db.pool())
            .await?;
    assert_eq!(Path::new(&main_file), config.database_path());
    let indexes: i64 =
        sqlx::query_scalar("SELECT count(*) FROM main.sqlite_schema WHERE type='index'")
            .fetch_one(db.pool())
            .await?;
    assert!(indexes > 0);
    sqlx::query("CREATE TABLE WriterProof (value TEXT PRIMARY KEY)")
        .execute(db.writer())
        .await?;
    sqlx::query("INSERT INTO WriterProof VALUES ('kept')")
        .execute(db.writer())
        .await?;
    for name in ["ferrofin.db", "ferrofin.db-wal", "ferrofin.db-shm"] {
        assert!(root.join(name).is_file(), "missing {name}");
    }
    db.close().await;
    writer_scope::verify()?;
    let reopened = bootstrap::open_database(&Config::load(Cli::default())?).await?;
    let value: String = sqlx::query_scalar("SELECT value FROM WriterProof")
        .fetch_one(reopened.pool())
        .await?;
    assert_eq!(value, "kept");
    reopened.close().await;
    Ok(())
}
