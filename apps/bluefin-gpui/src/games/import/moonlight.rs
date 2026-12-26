//! Handoff to a separately installed Moonlight client.
//! CLI contract from moonlight-qt/app/cli/commandlineparser.cpp.
use std::{
    path::PathBuf,
    process::{Command, Stdio},
};
pub struct Moonlight {
    installed: bool,
    host: String,
    app: String,
}
fn label(s: &str) -> bool {
    !s.trim().is_empty()
        && s.len() <= 128
        && !s.starts_with('-')
        && !s.chars().any(|c| {
            c.is_control() || matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
        })
}
fn host(s: &str) -> bool {
    if s.parse::<std::net::IpAddr>().is_ok() {
        return true;
    }
    !s.is_empty()
        && s.len() <= 253
        && s.split('.').all(|p| {
            !p.is_empty()
                && p.len() <= 63
                && !p.starts_with('-')
                && !p.ends_with('-')
                && p.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-')
        })
}
impl Moonlight {
    pub fn parse(bytes: &[u8]) -> Option<(String, Self)> {
        if bytes.len() > 4096 {
            return None;
        }
        let p: serde_json::Value = serde_json::from_slice(bytes).ok()?;
        if p.as_object()?.len() != 5 || p["version"].as_u64()? != 1 || p["runtime"] != "moonlight" {
            return None;
        }
        let title = p["title"].as_str()?;
        let app = p["app"].as_str()?;
        let target = p["host"].as_str()?;
        (label(title) && label(app) && host(target)).then(|| {
            (
                title.to_string(),
                Self {
                    installed: installed().is_some(),
                    host: target.to_string(),
                    app: app.to_string(),
                },
            )
        })
    }
    pub fn available(&self) -> bool {
        self.installed
    }
    pub fn description(&self) -> String {
        format!(
            "Moonlight  ·  {} on {}  ·  Pair this host in Moonlight first. Controls and streaming settings are managed there.",
            self.app, self.host
        )
    }
    fn arguments(&self) -> [&str; 3] {
        ["stream", &self.host, &self.app]
    }
    /// Imported data cannot specify executables, flags, shell, environment or credentials.
    pub fn launch(&self) -> Result<(), &'static str> {
        launch(&self.arguments())
    }
}
pub(crate) fn available() -> bool {
    installed().is_some()
}
pub(crate) fn launch(args: &[&str]) -> Result<(), &'static str> {
    let program = installed().ok_or("Install Moonlight, pair your gaming PC, then try again.")?;
    let mut command = Command::new(&program);
    #[cfg(target_os = "linux")]
    if program == std::path::Path::new("/usr/bin/flatpak") {
        command.args(["run", "com.moonlight_stream.Moonlight"]);
    }
    let mut child = command
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| "Moonlight could not open. Check its installation and try again.")?;
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}
fn installed() -> Option<PathBuf> {
    // Fixed installation paths avoid PATH or current-directory resolution.
    #[cfg(target_os = "linux")]
    let paths: Vec<PathBuf> = [
        "/usr/bin/moonlight",
        "/usr/bin/moonlight-qt",
        "/usr/local/bin/moonlight",
        "/usr/local/bin/moonlight-qt",
    ]
    .into_iter()
    .map(PathBuf::from)
    .collect();
    #[cfg(target_os = "macos")]
    let paths: Vec<PathBuf> = [
        "/Applications/Moonlight.app/Contents/MacOS/Moonlight",
        "/Applications/Moonlight.app/Contents/MacOS/moonlight",
    ]
    .into_iter()
    .map(PathBuf::from)
    .collect();
    #[cfg(target_os = "windows")]
    let paths: Vec<PathBuf> = ["ProgramFiles", "ProgramFiles(x86)"]
        .into_iter()
        .filter_map(std::env::var_os)
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .map(|p| p.join("Moonlight Game Streaming").join("Moonlight.exe"))
        .collect();
    #[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
    let paths: Vec<PathBuf> = vec![];
    let native = paths.into_iter().find(|p| p.is_file());
    #[cfg(target_os = "linux")]
    if native.is_none() && std::path::Path::new("/usr/bin/flatpak").is_file() {
        let user = std::env::var_os("HOME")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .map(|p| p.join(".local/share/flatpak"));
        if user
            .into_iter()
            .chain([PathBuf::from("/var/lib/flatpak")])
            .any(|p| {
                p.join("app/com.moonlight_stream.Moonlight/current/active/metadata")
                    .is_file()
            })
        {
            return Some("/usr/bin/flatpak".into());
        }
    }
    native
}
#[cfg(test)]
mod tests {
    use super::*;
    fn profile(host: &str, app: &str) -> Vec<u8> {
        serde_json::to_vec(&serde_json::json!({"version":1,"runtime":"moonlight","title":"My PC","host":host,"app":app})).unwrap()
    }
    #[test]
    fn declarative_arguments_and_confirmation() {
        let (_, p) = Moonlight::parse(&profile("gaming-pc.local", "Game & spaces")).unwrap();
        assert_eq!(
            p.arguments(),
            ["stream", "gaming-pc.local", "Game & spaces"]
        );
        assert!(p.description().contains("gaming-pc.local"));
        assert!(p.description().contains("Game & spaces"));
        for address in ["192.0.2.1", "2001:db8::1", "PC-1"] {
            assert!(Moonlight::parse(&profile(address, "Desktop")).is_some());
        }
    }
    #[test]
    fn rejects_flags_urls_and_unknown_operations() {
        for address in [
            "-app",
            "pc;command",
            "https://host",
            "user@host",
            "pc:47989",
            "a b",
            "a\nb",
            "a..b",
        ] {
            assert!(Moonlight::parse(&profile(address, "Desktop")).is_none());
        }
        for app in ["--help", "", "a\nb", "\u{202e}hidden"] {
            assert!(Moonlight::parse(&profile("PC", app)).is_none());
        }
        let mut v: serde_json::Value = serde_json::from_slice(&profile("PC", "Desktop")).unwrap();
        v["command"] = serde_json::json!("anything");
        assert!(Moonlight::parse(&serde_json::to_vec(&v).unwrap()).is_none());
        v.as_object_mut().unwrap().remove("command");
        v["version"] = serde_json::json!(2);
        assert!(Moonlight::parse(&serde_json::to_vec(&v).unwrap()).is_none());
        assert!(Moonlight::parse(&vec![b' '; 4097]).is_none());
    }
}
