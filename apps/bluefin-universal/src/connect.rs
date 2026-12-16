//! Typed UI boundary over the same device journal, pairing and approval
//! transports used by Bluefin's existing desktop and web clients.
use crate::protocol::{Result, Session};
use mesh_connect::{ConnectInvite, QrAppearance, QrTheme, library_link::normalize_short_code};
#[cfg(target_arch = "wasm32")]
use serde_json::Value;

#[derive(Default)]
pub struct Devices {
    #[cfg(not(target_arch = "wasm32"))]
    owner: Option<crate::desktop_device_links::Controller>,
}
pub enum Action {
    Status,
    Show,
    Hide,
    Claim(String),
    Resume,
}
#[derive(Default)]
pub struct View {
    pub pending: bool,
    pub busy: bool,
    pub peers: Vec<String>,
    pub invitation: Option<ConnectInvite>,
    pub issuing: bool,
    pub short: Option<String>,
    pub message: String,
    pub libraries: Vec<(String, String)>,
    #[cfg(target_arch = "wasm32")]
    current: Option<String>,
}

#[cfg(target_arch = "wasm32")]
impl View {
    pub fn preferred_library(&self) -> Option<&str> {
        match self.libraries.as_slice() {
            [(id, _)] => Some(id),
            _ => self
                .current
                .as_deref()
                .filter(|id| self.libraries.iter().any(|(key, _)| key == id)),
        }
    }
}

pub fn device_code(input: &str) -> Result<String> {
    if let Ok(short) = normalize_short_code(input) {
        return Ok(short);
    }
    let invite = ConnectInvite::parse(input)
        .map_err(|_| "Enter eight characters or paste a complete Bluefin invitation.")?;
    invite
        .require_service(mesh_connect::device_link::SERVICE)
        .map_err(|_| "Use a Bluefin Connect device invitation.")?;
    invite
        .to_code()
        .map_err(|_| "Invalid Bluefin invitation.".into())
}

pub fn image(invite: &ConnectInvite, dark: bool) -> Result<Vec<u8>> {
    render_invitation(invite, dark, false)
}

pub fn render_invitation(invite: &ConnectInvite, dark: bool, expanded: bool) -> Result<Vec<u8>> {
    let appearance = if dark {
        QrAppearance::Dark
    } else {
        QrAppearance::Light
    };
    let theme = if expanded {
        QrTheme::scan(appearance)
    } else {
        let mut branded = QrTheme::for_appearance(appearance);
        branded.module_pixels = 4;
        branded.quiet_zone_modules = 4;
        branded
    };
    #[cfg(target_arch = "wasm32")]
    if let Some(location) = web_sys::window().map(|w| w.location())
        && let (Ok(origin), Ok(path)) = (location.origin(), location.pathname())
        && let Ok(base) = mesh_connect::launch::WebLaunchBase::parse(&format!("{origin}{path}"))
    {
        return mesh_connect::qr_png_for_web(invite, &base, &theme)
            .map_err(|_| "The invitation image is unavailable.".into());
    }
    mesh_connect::qr_png(invite, &theme).map_err(|_| "The invitation image is unavailable.".into())
}

#[cfg(target_arch = "wasm32")]
pub fn read_device_qr(bytes: &[u8]) -> Result<String> {
    crate::web_device_links::image(bytes)
}

#[cfg(target_arch = "wasm32")]
fn library_list(value: &Value) -> Vec<(String, String)> {
    value["libraries"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|item| {
            Some((
                item["id"].as_str()?.to_owned(),
                item["label"].as_str()?.to_owned(),
            ))
        })
        .collect()
}

impl Devices {
    #[cfg(not(target_arch = "wasm32"))]
    pub fn update(&mut self, action: Action) -> Result<View> {
        use crate::desktop_device_links::{Command, Controller, label};
        if self.owner.is_none() {
            self.owner = Some(Controller::start()?);
        }
        let owner = self
            .owner
            .as_ref()
            .ok_or("Device storage is unavailable.")?;
        match action {
            Action::Status => (),
            Action::Show => owner.send(Command::Issue {
                lifetime_seconds: 1800,
            })?,
            Action::Hide => owner.send(Command::Retire)?,
            Action::Claim(code) => owner.send(Command::Claim(device_code(&code)?))?,
            Action::Resume => owner.send(Command::Resume)?,
        };
        let state = owner.snapshot();
        let links = crate::desktop_library_links::status();
        Ok(View {
            pending: state.pending.is_some(),
            busy: state.busy,
            peers: state.peers.iter().map(label).collect(),
            issuing: state.invitation.is_some() || state.waiting_for_receipt,
            invitation: state.invitation,
            short: state.short_code,
            message: if !state.error.is_empty() {
                state.error
            } else {
                links.message
            },
            libraries: links.libraries,
        })
    }

    #[cfg(target_arch = "wasm32")]
    pub async fn update(action: Action) -> Result<View> {
        Self::browser(action, false).await
    }

    /// Called by the unlocked first-party client with profile-scoped keys.
    /// Embedded and temporary clients keep the existing ephemeral behavior.
    #[cfg(target_arch = "wasm32")]
    pub async fn browser(action: Action, remember: bool) -> Result<View> {
        use serde_json::json;
        if remember {
            crate::mesh::select_connection_storage(true).await?;
        }
        let command = match action {
            Action::Status => json!({"operation":"status"}),
            Action::Show => json!({"operation":"issue","lifetimeSeconds":1800}),
            Action::Hide => json!({"operation":"retire"}),
            Action::Claim(code) => json!({"operation":"claim","code":device_code(&code)?}),
            Action::Resume => json!({"operation":"resume"}),
        };
        let state = crate::web_device_links::dispatch(&command.to_string(), remember).await?;
        let links = crate::mesh::library_links::sources()
            .await
            .unwrap_or_default();
        Ok(View {
            pending: !state["pending"].is_null(),
            busy: false,
            peers: state["peers"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|p| p["label"].as_str().map(String::from))
                .collect(),
            issuing: state["issuing"] == true,
            invitation: state["invitation"]["code"]
                .as_str()
                .and_then(|v| crate::web_device_links::preview(v).ok()),
            short: state["invitation"]["shortCode"].as_str().map(String::from),
            message: links["progress"].as_str().unwrap_or_default().to_owned(),
            libraries: library_list(&links),
            current: links["libraries"]
                .as_array()
                .and_then(|rows| rows.iter().find(|r| r["current"] == true))
                .and_then(|r| r["id"].as_str())
                .map(str::to_owned),
        })
    }
}

pub async fn open_library(id: String) -> Result<Session> {
    #[cfg(not(target_arch = "wasm32"))]
    {
        crate::desktop_library_links::open_source_id(id).await
    }
    #[cfg(target_arch = "wasm32")]
    {
        crate::mesh::library_links::open_source(&id).await
    }
}
