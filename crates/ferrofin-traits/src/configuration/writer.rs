//! Shared checks before bootstrap, configuration publication or restore.

use std::io;
use std::path::Path;

use ferrofin_model::configuration::{EncodingOptions, ServerConfiguration};
use ferrofin_model::live_tv::LiveTvOptions;
use ferrofin_util::writer_scope::{check_output, root};

const SYSTEM: &str = "system.json";
const ENCODING: &str = "users/named/encoding.json";
const LIVE_TV: &str = "users/named/livetv.json";

/// Check cache and metadata before even probing a dashboard directory.
///
/// # Errors
/// Rejects an output outside the selected service tree.
pub fn system(config: &ServerConfiguration) -> io::Result<()> {
    for path in [
        config.cache_path.as_deref().unwrap_or_default(),
        &config.metadata_path,
    ] {
        if !path.trim().is_empty() {
            check_output(Path::new(path))?;
        }
    }
    Ok(())
}

fn invalid(_: serde_json::Error) -> io::Error {
    io::Error::other("invalid service writer configuration")
}

/// Check the actual normalized encoding and recording options before save.
///
/// # Errors
/// Returns an error for malformed or escaping output settings.
pub fn named(key: &str, bytes: &[u8]) -> io::Result<()> {
    if root().is_none() {
        return Ok(());
    }
    if key.eq_ignore_ascii_case("encoding") {
        let options: EncodingOptions = serde_json::from_slice(bytes).map_err(invalid)?;
        // The transcode consumer treats even whitespace as an override.
        if let Some(path) = options.transcoding_temp_path.filter(|p| !p.is_empty()) {
            check_output(Path::new(&path))?;
        }
    } else if key.eq_ignore_ascii_case("livetv") {
        let options: LiveTvOptions = serde_json::from_slice(bytes).map_err(invalid)?;
        for path in [
            options.recording_path,
            options.movie_recording_path,
            options.series_recording_path,
        ]
        .iter()
        .flatten()
        {
            if !path.trim().is_empty() {
                check_output(Path::new(path.trim()))?;
            }
        }
    }
    Ok(())
}

/// Check a configuration file by final relative name, including while staged.
///
/// # Errors
/// Returns an error if a relevant document cannot be read or validated.
pub fn document(relative: &Path, source: &Path) -> io::Result<()> {
    if root().is_none() {
        return Ok(());
    }
    if relative == Path::new(SYSTEM) {
        let config = serde_json::from_slice(&std::fs::read(source)?).map_err(invalid)?;
        system(&config)
    } else if relative == Path::new(ENCODING) {
        named("encoding", &std::fs::read(source)?)
    } else if relative == Path::new(LIVE_TV) {
        named("livetv", &std::fs::read(source)?)
    } else {
        Ok(())
    }
}

/// Preflight persisted overrides before file logging and before each new host.
///
/// # Errors
/// Propagates unreadable or invalid configuration. Only absence uses defaults.
pub fn startup(config_dir: &Path) -> io::Result<()> {
    if root().is_some() {
        for name in [SYSTEM, ENCODING, LIVE_TV] {
            let file = config_dir.join(name);
            if file.try_exists()? {
                document(Path::new(name), &file)?;
            }
        }
    }
    Ok(())
}
