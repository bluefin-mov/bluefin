//! One set of controls for desktop, touch and remote. Server permissions are
//! authoritative. Login details never enter the navigation preferences.
mod discovery;
#[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
mod browser_review;
#[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
mod desktop;
#[cfg(target_family = "wasm")]
mod remote;

mod server;
#[cfg(all(target_family = "wasm", feature = "static-site"))]
mod web_pair;

use super::catalog::RoomMode;
use super::{
    instance::{self, Job},
    *,
};
use bluefin_universal::{
    connect::Action as DeviceAction,
    mesh, plex,
    protocol::{self, Session},
};
use serde_json::{Value, json};
use url::Url;
use zeroize::{Zeroize, Zeroizing};

const GROUPS: [(&str, &str); 11] = [
    ("General", "System/Configuration"),
    ("Playback & transcoding", "System/Configuration/encoding"),
    ("Metadata", "System/Configuration/metadata"),
    ("NFO metadata", "System/Configuration/xbmcmetadata"),
    ("Live TV & recordings", "System/Configuration/livetv"),
    ("Network", "System/Configuration/network"),
    ("Branding", "System/Configuration/branding"),
    ("Library display", "System/Configuration"),
    ("Resume playback", "System/Configuration"),
    ("Streaming", "System/Configuration"),
    ("Trickplay", "System/Configuration"),
];
const INVENTORY: [(&str, &str); 5] = [
    ("Libraries", "Library/VirtualFolders"),
    ("Users", "Users"),
    ("Devices", "Devices"),
    ("Scheduled tasks", "ScheduledTasks"),
    ("Plugins", "Plugins"),
];
#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub(super) enum Page {
    #[default]
    Overview,
    Remote,
    Rooms,
    Pair,
    Sources,
    Server,
    Dashboard,
    Discovery,
    Plex,
    Login,
    Folders,
    Config(usize),
    Inventory(usize),
}
#[derive(Clone, PartialEq, Eq)]
enum Field {
    Code,
    #[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
    Desktop(desktop::Input),
    Address,
    Name,
    Password,
    Library,
    Path,
    #[cfg(any(
        test,
        feature = "web-admin",
        target_os = "linux",
        target_os = "macos",
        target_os = "windows"
    ))]
    Connection(discovery::Input),
    Option(String),
}
#[derive(Clone)]
enum Op {
    Back,
    Pair,
    #[cfg(not(target_family = "wasm"))]
    PairForAnother(bool),
    #[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
    Browser(browser_review::Action),
    Issue,
    ToggleQr,
    #[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
    CopyPrivateLink,
    #[cfg(all(target_family = "wasm", feature = "static-site"))]
    CopyCode,
    #[cfg(all(target_family = "wasm", feature = "static-site"))]
    CopyInvitation,
    #[cfg(all(target_family = "wasm", feature = "static-site"))]
    ReadInvitation,
    Hide,
    Claim,
    #[cfg(not(target_family = "wasm"))]
    ShareLinked(
        [u8; 32],
        Option<bluefin_universal::connect::LinkedPeer>,
        bool,
    ),
    Resume,
    ClearExpired,
    Retry,
    Linked(String),
    Local,
    PublicSources,
    Server,
    Dashboard,
    Web(server::Link),
    Discovery,
    Connection(discovery::Action),
    Plex,
    PlexStart,
    PlexCheck,
    PlexSelect(usize),
    PlexRemove,
    Login,
    LocalLogin,
    Connect,
    Probe,
    Create,
    SignOut,
    Save,
    Open(usize),
    Inspect(usize),
    Edit(Field),
    Switch(String),
    AddLibrary,
    SubmitFolder,
    Scan,
    CycleType,
    Sources,
    Refresh,
    StartTask(String),
    ToggleNav,
    #[cfg(all(target_family = "wasm", feature = "static-site"))]
    LockBrowser,
    #[cfg(all(target_family = "wasm", feature = "static-site"))]
    InstallBrowser,
    #[cfg(all(target_family = "wasm", feature = "static-site"))]
    AddFiles,
    #[cfg(all(target_family = "wasm", feature = "static-site"))]
    BrowserStorage,
    #[cfg(all(target_family = "wasm", feature = "static-site"))]
    ConnectSettings,
    #[cfg(all(target_family = "wasm", feature = "static-site"))]
    LibraryCards,
    #[cfg(all(target_family = "wasm", feature = "static-site"))]
    RequestWebsite,
    #[cfg(all(target_family = "wasm", feature = "static-site"))]
    VideoSettings,
    Rooms,
    SelectRooms(RoomMode),
    #[cfg(target_family="wasm")]
    TvHome,
    ToggleGlass,
    Remote,
    #[cfg(target_family = "wasm")]
    Screen(bluefin_universal::connect::RemoteTarget),
    #[cfg(target_family = "wasm")]
    LinkRemote,
    #[cfg(all(target_family = "wasm", feature = "static-site"))]
    HostDesktop,
    OpenRemote,
    #[cfg(target_family = "wasm")]
    NativeView,
}
// A glyph identifies the setting. The trailing control indicates what a tap does.
fn setting_icon(op: Option<&Op>) -> gpui::Svg {
    let path = match op {
        #[cfg(all(target_family = "wasm", feature = "static-site"))]
        Some(Op::ConnectSettings) => return connect_icon(),
        Some(Op::Remote | Op::OpenRemote) => return nav_icon(Shelf::Remote),
        #[cfg(target_family = "wasm")]
        Some(Op::Screen(..)) => return nav_icon(Shelf::Remote),
        #[cfg(target_family = "wasm")]
        Some(Op::LinkRemote) => return connect_icon(),
        Some(Op::Pair) => return connect_icon(),
        Some(Op::Sources | Op::PublicSources) => return nav_icon(Shelf::Sources),
        Some(Op::Discovery) => return nav_icon(Shelf::Search),
        Some(Op::Server) => "M4 3h16v7H4zM4 14h16v7H4zM7 6.5h1M7 17.5h1M15 6.5h2M15 17.5h2",
        #[cfg(all(target_family = "wasm", feature = "static-site"))]
        Some(Op::VideoSettings) => "M3 4h18v14H3zM8 21h8M7 14h4m2 0h4",
        Some(Op::Rooms) => "M12 2 3 7v10l9 5 9-5V7L12 2ZM3 7l9 5 9-5M12 12v10",
        Some(Op::ToggleGlass) => {
            "M12 2c2 4 8 9 8 12a8 8 0 0 1-16 0c0-3 6-8 8-12ZM8 14a4 4 0 0 0 4 4"
        }
        Some(Op::ToggleNav) => "M6 4h12q3 0 3 3v10q0 3-3 3H6q-3 0-3-3V7q0-3 3-3ZM9 4v16",
        Some(Op::Refresh) => "M20 10a8.2 8.2 0 1 0-1 7M20 4v6h-6",
        Some(Op::Login | Op::LocalLogin) => {
            "M14 11a5.5 5.5 0 1 0-3-3L2 17v5h5v-3h3v-3l4-5ZM17 6h.1"
        }
        Some(Op::Plex) => "M8 4h4l6 8-6 8H8l6-8z",
        #[cfg(all(target_family = "wasm", feature = "static-site"))]
        Some(Op::LockBrowser) => "M5 10h14v11H5zM8 10V7a4 4 0 0 1 8 0v3M12 14v3",
        #[cfg(all(target_family = "wasm", feature = "static-site"))]
        Some(Op::InstallBrowser) => "M8 9H4v12h16V9h-4M12 14V2m-4 4 4-4 4 4",
        Some(Op::AddLibrary) => "M12 5v14M5 12h14",
        #[cfg(all(target_family = "wasm", feature = "static-site"))]
        Some(Op::LibraryCards) => "M3 5h18v14H3zM3 10h18M7 15h4",
        #[cfg(all(target_family = "wasm", feature = "static-site"))]
        Some(Op::BrowserStorage) => "M3 15 6 5h12l3 10m-18 0h18v5H3zM7 17.5h2",
        #[cfg(all(target_family = "wasm", feature = "static-site"))]
        Some(Op::RequestWebsite) => "M14 4h6v6M20 4l-9 9M10 5H4v15h15v-6",
        #[cfg(all(target_family = "wasm", feature = "static-site"))]
        Some(Op::AddFiles) => "M5 3h10l4 4v14H5zM12 10v7m-3.5-3.5h7",
        Some(Op::SignOut) => "M10 4H4v16h6M9 12h12m-4-4 4 4-4 4",
        _ => "M16 8a4 4 0 1 1-8 0 4 4 0 1 1 8 0ZM4 21a8 6 0 0 1 16 0",
    };
    gpui::svg().data(format!(r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path fill="none" stroke="black" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" d="{path}"/></svg>"#).as_bytes())
}

struct Row {
    section: Option<&'static str>,
    label: String,
    value: String,
    op: Option<Op>,
}
impl Row {
    fn action(label: &str, value: &str, op: Op) -> Self {
        Self {
            section: None,
            label: label.into(),
            value: value.into(),
            op: Some(op),
        }
    }
    fn text(label: &str, value: &str) -> Self {
        Self {
            section: None,
            label: label.into(),
            value: value.into(),
            op: None,
        }
    }
}
pub(super) enum Change {
    #[cfg(all(target_family = "wasm", feature = "static-site"))]
    Invitation(Zeroizing<String>),
    Probe(String, bool),
    Pin(plex::Pin),
    Servers(Option<Vec<plex::Server>>),
    SignedIn(Session, String, bool),
    SignedOut(bool),
    Document(Page, Value),
    Message(String),
}
#[derive(Default)]
pub struct Settings {
    #[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
    browser_review: Option<browser_review::Panel>,
    #[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
    desktop: desktop::Panel,
    pub(super) market_page: Option<usize>,
    pub(super) public_from_settings: bool,
    page: Page,
    remote_from_more: bool,
    #[cfg(all(target_family = "wasm", feature = "static-site"))]
    remote_discovery: bool,
    #[cfg(target_family = "wasm")]
    return_to_remote: Option<bool>,
    #[cfg(all(target_family = "wasm", feature = "static-site"))]
    connect_from_home: bool,
    pin: Option<plex::Pin>,
    servers: Vec<plex::Server>,
    plex_label: String,
    pub pairing: pairing::Pairing,
    #[cfg(not(target_family = "wasm"))]
    pairing_for_another: bool,
    #[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
    copy_private_link: bool,
    #[cfg(all(target_family = "wasm", feature = "static-site"))]
    web_pair: web_pair::Browser,
    #[cfg(all(target_family = "wasm", feature = "static-site"))]
    auto_connect: bool,
    #[cfg(all(target_family = "wasm", feature = "static-site"))]
    restore_saved: bool,
    #[cfg(all(target_family = "wasm", feature = "static-site"))]
    restoring: Option<Job<Change>>,
    #[cfg(all(target_family = "wasm", feature = "static-site"))]
    opening_home: bool,
    #[cfg(all(target_family = "wasm", feature = "static-site"))]
    restore_attempts: u8,
    #[cfg(all(target_family = "wasm", feature = "static-site"))]
    restore_waiting: bool,
    #[cfg(all(target_family = "wasm", feature = "static-site"))]
    restore_epoch: u64,
    #[cfg(all(target_family = "wasm", feature = "static-site"))]
    enrollment: bool,
    local: bool,
    local_login: bool,
    discovery_login: bool,
    discovery: discovery::Panel,
    server: server::Panel,
    local_pending: bool,
    active_local: bool,
    local_admin: bool,
    field: Option<Field>,
    address: String,
    name: String,
    login_name: String,
    password: Zeroizing<String>,
    library: String,
    path: String,
    kind: usize,
    checked: Option<Url>,
    pub label: String,
    setup: bool,
    pub admin: bool,
    job: Option<Job<Change>>,
    original: Value,
    draft: Value,
    note: String,
}
// A saved selection can be revalidated while another invitation is open.
// This selects work only. The library still authenticates and returns Users/Me.
#[cfg(any(all(target_family = "wasm", feature = "static-site"), test))]
fn can_verify_linked_library(restore_saved: bool, issuing: bool, pending: bool, awaiting_receipt: bool) -> bool {
    restore_saved || (!issuing && (!pending || awaiting_receipt))
}

fn open_linked_library(id: String) -> Job<Change> {
    instance::run(async move {
        #[cfg(target_arch = "wasm32")]
        let (s, user) = bluefin_universal::connect::open_library_account(&id).await?;
        #[cfg(not(target_arch = "wasm32"))]
        let (s, user) = {
            let s = bluefin_universal::connect::open_library(id).await?;
            let user = request(&s, "GET", "Users/Me", &[], None).await?;
            (s, user)
        };
        let name = user["Name"].as_str().unwrap_or("bluefin").to_owned();
        Ok(Change::SignedIn(
            s,
            name,
            user["Policy"]["IsAdministrator"] == true,
        ))
    })
}

fn readable(key: &str) -> String {
    let mut result = String::new();
    let mut lower = false;
    for c in key.chars() {
        if lower && c.is_uppercase() {
            result.push(' ')
        }
        lower = c.is_lowercase();
        result.push(c)
    }
    result
}
fn sensitive(key: &str) -> bool {
    let k = key.to_ascii_lowercase().replace(['_', '-'], "");
    [
        "secret",
        "password",
        "credential",
        "certificate",
        "token",
        "apikey",
        "webhook",
        "connectionstring",
        "privatekey",
    ]
    .iter()
    .any(|t| k.contains(t))
}
fn editable(key: &str, value: &Value) -> bool {
    !sensitive(key)
        && !matches!(
            key,
            "IsStartupWizardCompleted"
                | "EnableLegacyAuthorization"
                | "EnableRemoteAccess"
                | "EnableUPnP"
                | "EnableAutomaticPortMapping"
                | "ProgramDataPath"
                | "EncoderAppPath"
                | "EncoderAppPathDisplay"
                | "EncoderAppPathType"
                | "CustomCss"
                | "CustomCssCode"
                | "ServerId"
                | "Id"
                | "BaseUrl"
        )
        && (value.is_boolean()
            || value.is_number()
            || value
                .as_str()
                .is_some_and(|v| v.len() < 900 && !v.contains(['\r', '\n'])))
}
fn parse(previous: &Value, text: &str) -> Result<Value, String> {
    match previous {
        Value::String(_) => Ok(text.into()),
        Value::Number(n) => {
            let v: Value =
                serde_json::from_str(text.trim()).map_err(|_| "Enter a valid number.")?;
            if !v.is_number() || (n.is_i64() && !v.is_i64()) || (n.is_u64() && !v.is_u64()) {
                return Err("Use the same number format as the current setting.".into());
            }
            Ok(v)
        }
        _ => Err("Select a value from the settings list.".into()),
    }
}
async fn request(
    s: &Session,
    method: &str,
    path: &str,
    params: &[(&str, String)],
    body: Option<Value>,
) -> Result<Value, String> {
    protocol::request(&s.base, &s.token, method, path, params, body).await
}
pub(super) async fn probe(base: &Url) -> Result<Change, String> {
    let info = protocol::request(base, "", "GET", "System/Info/Public", &[], None).await?;
    let complete = info["StartupWizardCompleted"]
        .as_bool()
        .ok_or("This address did not return a bluefin library.")?;
    Ok(Change::Probe(
        info["ServerName"].as_str().unwrap_or("Bluefin").to_owned(),
        !complete,
    ))
}
pub(super) async fn sign_in(
    base: Url,
    name: String,
    password: Zeroizing<String>,
    create: bool,
) -> Result<Change, String> {
    if name.trim().is_empty() {
        return Err("Enter your username.".into());
    }
    if create {
        if password.is_empty() {
            return Err("Choose a password for this library.".into());
        }
        if !matches!(probe(&base).await?, Change::Probe(_, true)) {
            return Err("Setup has already finished. Sign in instead.".into());
        }
        protocol::request(&base, "", "GET", "Startup/User", &[], None).await?;
        protocol::request(
            &base,
            "",
            "POST",
            "Startup/User",
            &[],
            Some(json!({"Name":name,"Password":password.as_str()})),
        )
        .await?;
    }
    let s = protocol::login(base, name.clone(), password.to_string()).await?;
    let check = async {
        let user = request(&s, "GET", "Users/Me", &[], None).await?;
        let admin = user["Policy"]["IsAdministrator"].as_bool() == Some(true);
        if admin && matches!(probe(&s.base).await?, Change::Probe(_, true)) {
            // Do not enable UPnP or change an already configured instance.
            request(
                &s,
                "POST",
                "Startup/RemoteAccess",
                &[],
                Some(json!({"EnableRemoteAccess":false,"EnableAutomaticPortMapping":false})),
            )
            .await?;
            request(&s, "POST", "Startup/Complete", &[], None).await?;
        }
        Ok::<_, String>((user["Name"].as_str().unwrap_or(&name).to_owned(), admin))
    }
    .await;
    match check {
        Ok((name, admin)) => Ok(Change::SignedIn(s, name, admin)),
        Err(e) => {
            let _ = request(&s, "POST", "Sessions/Logout", &[], None).await;
            Err(e)
        }
    }
}
async fn save(s: &Session, index: usize, before: Value, after: Value) -> Result<Change, String> {
    let path = GROUPS[index].1;
    let mut fresh = request(s, "GET", path, &[], None).await?;
    server::merge(index, &mut fresh, &before, &after)?;
    request(s, "POST", path, &[], Some(fresh)).await?;
    let saved = server::configuration(index, request(s, "GET", path, &[], None).await?)?;
    for (key, value) in after.as_object().unwrap() {
        if before.get(key) != Some(value) && saved.get(key) != Some(value) {
            return Err(
                "bluefin returned a different value. Reload to review the saved settings.".into(),
            );
        }
    }
    Ok(Change::Document(Page::Config(index), saved))
}
const TYPES: [(&str, &str); 6] = [
    ("Movies", "movies"),
    ("TV shows", "tvshows"),
    ("Music", "music"),
    ("Books", "books"),
    ("Home videos", "homevideos"),
    ("Mixed", ""),
];
impl Settings {
    fn reviewing_browser(&self) -> bool {
        #[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
        return self.browser_review.is_some();
        #[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
        false
    }
    pub(super) fn page_loading(&self) -> bool {
        self.job.is_some()
    }

    pub fn startup() -> Self {
        #[allow(unused_mut)]
        let mut model = Self::default();
        #[cfg(not(target_family = "wasm"))]
        if local_owner::available() {
            model.local = true;
            model.open_local();
        }
        model
    }
    fn open_local(&mut self) {
        #[cfg(not(target_family = "wasm"))]
        if let Some(base) = instance::origin().filter(|_| self.local) {
            self.local_pending = true;
            self.job = Some(instance::run(async move {
                let (session, name, admin) = local_owner::open(base).await?;
                Ok(Change::SignedIn(session, name, admin))
            }));
        }
    }
    pub fn show_remote(&mut self, from_more: bool) {
        self.remote_from_more = from_more;
        #[cfg(all(target_family = "wasm", feature = "static-site"))]
        { self.remote_discovery = true; }
        self.reset_editor();
        self.page = Page::Remote;
        #[cfg(all(target_family = "wasm", not(test)))]
        if !pairing::native_handoff() && remote::personal() {
            self.pairing.open();
        }
    }

    pub fn leave(&mut self) {
        #[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
        self.dismiss_browser_review();
        // Drop a pending settings read so it cannot reopen a dismissed page.
        if self.server.loading {
            self.job = None;
        }
        #[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
        { self.desktop = desktop::Panel::default(); }
        self.reset_editor();
        #[cfg(all(target_family = "wasm", feature = "static-site"))]
        {
            self.connect_from_home = false;
            self.web_pair.close();
        }
        self.pairing.close();
        #[cfg(not(target_family = "wasm"))]
        { self.pairing_for_another = false; }
        #[cfg(target_family = "wasm")]
        { self.return_to_remote = None; }
        self.pin = None;
        self.servers.clear();
        self.page = Page::Overview;
        self.original = Value::Null;
        self.draft = Value::Null;
        self.checked = None;
        self.note.clear();
        self.local_login = false;
        self.discovery_login = false;
        self.discovery = Default::default();
        self.server = Default::default();
    }
    pub fn entering_code(&self) -> bool {
        self.field == Some(Field::Code)
    }
    pub fn input_mask(&self, text: &str) -> String {
        #[cfg(any(
            test,
            feature = "web-admin",
            target_os = "linux",
            target_os = "macos",
            target_os = "windows"
        ))]
        match self.field {
            Some(Field::Connection(discovery::Input::Address))
                if text.contains(['@', '?', '#']) =>
            {
                return "Remove credentials, query or fragment".into();
            }
            Some(Field::Connection(discovery::Input::Key)) => {
                return "•".repeat(text.chars().count().min(24));
            }
            _ => {}
        }
        if self.entering_code() {
            if text.len() > 32 || text.contains(':') || text.contains('/') {
                "Invitation ready".into()
            } else {
                text.to_uppercase()
            }
        } else if self.secret() {
            "•".repeat(text.chars().count())
        } else {
            text.to_owned()
        }
    }
    fn address(&self) -> Result<Url, String> {
        if let Some(base) = instance::origin().filter(|b| b.as_str() == self.address) {
            return Ok(base);
        }
        protocol::server(self.address.trim())
    }
    #[cfg(all(target_family = "wasm", feature = "static-site"))]
    pub(super) fn history_target(&self) -> (Page, bool) {
        (self.page, self.page == Page::Pair && self.reviewing_browser())
    }

    pub(super) fn overview(&self) -> bool {
        self.page == Page::Overview
    }
    pub fn title(&self) -> &'static str {
        match self.page {
            Page::Pair if self.reviewing_browser() => "Browser membership",
            Page::Pair => "bluefin Connect",
            Page::Plex => "Plex",
            Page::Sources => "Sources",
            Page::Server => "Server settings",
            Page::Dashboard => "Web dashboard",
            Page::Discovery => "Search & requests",
            Page::Login => "Manual sign-in",
            Page::Folders => "Add a library",
            Page::Inventory(i) => INVENTORY[i].0,
            Page::Config(i) => GROUPS[i].0,
            Page::Overview => "Settings",
            Page::Remote => "Remote",
            Page::Rooms => "3D Rooms",
        }
    }
    pub fn reset_editor(&mut self) {
        self.login_name.clear();
        self.password.zeroize();
        self.field = None;
    }
    pub fn secret(&self) -> bool {
        #[cfg(any(
            test,
            feature = "web-admin",
            target_os = "linux",
            target_os = "macos",
            target_os = "windows"
        ))]
        if matches!(self.field, Some(Field::Connection(discovery::Input::Key))) {
            return true;
        }
        #[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
        if matches!(self.field, Some(Field::Desktop(desktop::Input::Password))) { return true; }
        matches!(self.field, Some(Field::Password | Field::Code))
    }
    fn value(&self, field: &Field) -> String {
        match field {
            #[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
            Field::Desktop(input) => self.desktop.value(*input),
            Field::Code => self.pairing.code.to_string(),
            Field::Address => self.address.clone(),
            Field::Name => self.login_name.clone(),
            Field::Password => self.password.to_string(),
            Field::Library => self.library.clone(),
            Field::Path => self.path.clone(),
            #[cfg(any(
                test,
                feature = "web-admin",
                target_os = "linux",
                target_os = "macos",
                target_os = "windows"
            ))]
            Field::Connection(input) => self.discovery.value(*input),
            Field::Option(k) => self.draft[k]
                .as_str()
                .map(ToOwned::to_owned)
                .unwrap_or_else(|| self.draft[k].to_string()),
        }
    }
    // This choice changes the review only. Both invitations link a device without a grant.
    #[cfg(not(target_family = "wasm"))]
    fn native_pair_rows(&self, rows: &mut Vec<Row>) {
        let view = &self.pairing.view;
        let other = self.pairing_for_another;
        rows.push(Row::action("My device", if other { "" } else { "Selected" }, Op::PairForAnother(false)));
        rows.push(Row::action("Another person", if other { "Selected" } else { "" }, Op::PairForAnother(true)));
        rows.push(Row::action(
            if other { "Link their device" } else { "Link my device" },
            "Link only · 30 min",
            Op::Issue,
        ));
        if !other {
            return;
        }
        rows.push(Row::text("Share access", "Linking alone shares nothing."));
        rows.push(Row::text("Movie libraries", "Share a selected library with one device."));
        rows.push(Row::text("Music libraries", "Share a selected library with one device."));
        rows.push(Row::text("Computers", "Remote requires separate approval."));
        rows.push(Row::text("Private files", "Excluded from library sharing."));
        if view.share_scope.is_none() {
            rows.push(Row::text("Library access", "Open a library to share it."));
        }
        for peer in &view.linked_peers {
            let alias = bluefin_universal::desktop_device_links::sharing_label(peer);
            if let Some(scope) = view.share_scope
                && !view.busy
                && view.browser_review.is_none()
                && view.unshared.iter().any(|(_, candidate)| candidate == peer)
            {
                rows.push(Row::action(
                    "Share selected library",
                    &alias,
                    Op::ShareLinked(scope, Some(*peer), true),
                ));
            } else {
                rows.push(Row::text(&alias, "Linked"));
            }
        }
    }

    fn rows(&self, connected: bool, tv: bool, glass: bool, rooms: RoomMode) -> Vec<Row> {
        #[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
        if let Some(review) = &self.browser_review {
            return review.rows(&self.pairing.view);
        }
        let mut rows = Vec::new();
        if self.page != Page::Overview {
            rows.push(Row::action(
                if self.page == Page::Remote && self.remote_from_more {
                    "‹ More"
                } else if self.page == Page::Discovery {
                    self.discovery.back_label()
                } else if matches!(self.page, Page::Login | Page::Plex) {
                    "‹ Sources"
                } else if matches!(
                    self.page,
                    Page::Dashboard | Page::Inventory(_) | Page::Config(_)
                ) {
                    "‹ Server settings"
                } else {
                    "‹ Settings"
                },
                "",
                Op::Back,
            ));
        }
        match self.page {
            Page::Rooms => {
                for mode in RoomMode::MODES {
                    let detail = match mode {
                        RoomMode::Auto => "Skip rooms on slower devices or connections.",
                        RoomMode::On => "Use rooms even on slower devices.",
                        RoomMode::Off => "Go straight to the video.",
                    };
                    let mut option = Row::action(mode.label(), detail, Op::SelectRooms(mode));
                    if rooms == mode {
                        option.label.push_str("  ✓");
                    }
                    rows.push(option);
                }
                #[cfg(target_family="wasm")]
                rows.push(Row::action(
                    if crate::space::start_on_home() {
                        "Bluefin on TV  ✓"
                    } else {
                        "Bluefin on TV"
                    },
                    "Show Bluefin when you turn the virtual TV back on.",
                    Op::TvHome,
                ));
            }
            Page::Overview => {
                #[cfg(all(target_family = "wasm", feature = "static-site"))]
                rows.push(Row::action(
                    "Bluefin Connect",
                    "Access, activity and storage",
                    Op::ConnectSettings,
                ));
                #[cfg(not(all(target_family = "wasm", feature = "static-site")))]
                rows.push(Row::action("Bluefin Connect", "Link a device", Op::Pair));
                rows.push(Row::action(
                    "Sources",
                    "Libraries, search and live TV",
                    Op::Sources,
                ));
                rows.push(Row::action(
                    "Remote",
                    "Personal computers and screen sharing",
                    Op::Remote,
                ));
                rows.push(Row::action(
                    "Server settings",
                    if !connected {
                        "Connect a library to get started"
                    } else if self.admin {
                        "Manage your library and dashboard"
                    } else {
                        "Administrator access required"
                    },
                    Op::Server,
                ));
                if connected {
                    rows.push(Row::text(&self.label, &self.name));
                    rows.push(Row::action("Refresh library", "", Op::Refresh));
                }
                #[cfg(all(target_family = "wasm", feature = "static-site"))]
                rows.push(Row::action("Video settings", "Audio, subtitles & closed captions", Op::VideoSettings));
                rows.push(Row::action("3D Rooms", rooms.label(), Op::Rooms));
                if !cfg!(target_os = "tvos") {
                    rows.push(Row::action(
                        "Top bar in landscape",
                        if tv { "Top bar" } else { "Sidebar" },
                        Op::ToggleNav,
                    ));
                }
                rows.push(Row::action(
                    "Glass mode",
                    if glass { "On" } else { "Off" },
                    Op::ToggleGlass,
                ));
                #[cfg(all(target_family = "wasm", feature = "static-site"))]
                if web_sys::window()
                    .and_then(|w| w.document())
                    .and_then(|d| d.document_element())
                    .is_some_and(|e| e.has_attribute("data-installable"))
                {
                    rows.push(Row::action(
                        "Install & desktop",
                        "Install the app or desktop player",
                        Op::InstallBrowser,
                    ));
                }
                #[cfg(all(target_family = "wasm", feature = "static-site"))]
                rows.push(Row::action(
                    "Lock Bluefin",
                    "Return to the welcome screen",
                    Op::LockBrowser,
                ));
                #[cfg(target_family = "wasm")]
                if attached::available() {
                    rows.push(Row::action(
                        "Device settings",
                        "Manage playback and Apple device services",
                        Op::NativeView,
                    ));
                }
                if connected && !self.active_local {
                    rows.push(Row::action("Sign out", "", Op::SignOut))
                }
            }
            Page::Server | Page::Dashboard => self
                .server
                .rows(&mut rows, self.page, connected, self.admin),
            Page::Sources => {
                #[cfg(all(target_family = "wasm", feature = "static-site"))]
                rows.push(Row::action(
                    "Add media from this device",
                    "Audio, video or plain text books",
                    Op::AddFiles,
                ));
                #[cfg(all(target_family = "wasm", feature = "static-site"))]
                rows.push(Row::action(
                    "Storage",
                    "Copies and download location",
                    Op::BrowserStorage,
                ));
                rows.push(Row::action(
                    "Bluefin Connect",
                    "Link a device or open a library",
                    Op::Pair,
                ));
                if self.local && !self.active_local && !connected {
                    rows.push(Row::action(
                        "On this device",
                        "Open local library",
                        Op::Local,
                    ));
                }
                if self.admin && self.active_local {
                    rows.push(Row::action("Add a media folder", "", Op::AddLibrary));
                }
                #[cfg(all(target_family = "wasm", feature = "static-site"))]
                rows.push(Row::action(
                    "Library cards",
                    &super::browser_files::library_summary(),
                    Op::LibraryCards,
                ));
                rows.push(Row::action(
                    if cfg!(all(target_family = "wasm", feature = "static-site")) {
                        "Free collections and live TV"
                    } else {
                        "Public libraries and live TV"
                    },
                    "Choose collections and channels",
                    Op::PublicSources,
                ));
                rows.push(Row::action(
                    "Search & requests",
                    if cfg!(all(target_family = "wasm", feature = "static-site")) {
                        "Check access on your library"
                    } else {
                        "Seerr & automation"
                    },
                    Op::Discovery,
                ));
                #[cfg(all(target_family = "wasm", feature = "static-site"))]
                rows.push(Row::action(
                    "Request website",
                    "Open titles on an external site",
                    Op::RequestWebsite,
                ));
                if !pairing::native_handoff() {
                    rows.push(Row::action(
                        "Plex",
                        if self.plex_label.is_empty() {
                            "Link with a PIN"
                        } else {
                            &self.plex_label
                        },
                        Op::Plex,
                    ));
                    rows.push(Row::action(
                        "Manual sign-in",
                        "Jellyfin or compatible server",
                        Op::Login,
                    ));
                    if !self.local && instance::origin().is_some() {
                        rows.push(Row::action(
                            "This bluefin library",
                            "Legacy account",
                            Op::LocalLogin,
                        ));
                    }
                }
            }
            Page::Remote => {
                #[cfg(target_family = "wasm")]
                if pairing::native_handoff() {
                    rows.push(Row::action("Bluefin Remote", "Personal devices and optional desktop gateway", Op::OpenRemote));
                } else if remote::personal() {
                    let targets = bluefin_universal::connect::RemoteTarget::saved();
                    let names: Vec<_> = targets.iter().map(|device| remote::name(&device.display_key())).collect();
                    for (i, device) in targets.iter().enumerate() {
                        let name = &names[i];
                        let label = if names.iter().filter(|n| *n == name).count() > 1 {
                            format!("{name} {}", names[..=i].iter().filter(|n| *n == name).count())
                        } else {
                            name.clone()
                        };
                        if device.reachable() {
                            rows.push(Row::action(&label, "Open Remote",
                                Op::Screen(device.clone())));
                        } else {
                            rows.push(Row::text(&label, "No saved route. Open Bluefin Connect on this device."));
                        }
                    }
                    #[cfg(feature = "static-site")]
                    if !targets.is_empty() && remote::host_available() {
                        rows.push(Row::action("Host this desktop", "Keep this display available until stopped", Op::HostDesktop));
                    }
                    rows.push(Row::action("Link a device", "Bluefin Connect", Op::LinkRemote));
                    if cfg!(feature = "static-site") || remote::gateway_available() {
                        rows.push(Row::action("Moonlight Web", "Optional external gateway", Op::OpenRemote));
                    }
                    if !self.pairing.error.is_empty() {
                        rows.push(Row::text("Bluefin Connect", &self.pairing.error));
                    } else if targets.is_empty() {
                        rows.push(Row::text("Your devices", "Sign in with the same personal passkey on both devices, then link them in Bluefin Connect."));
                    }
                    rows.push(Row::text("Your passkey", "Choose a device to control Bluefin. Library sharing never gives Remote access."));
                } else {
                    rows.push(Row::text("Personal passkey required", "Open Bluefin with a passkey that supports protected storage to share or view a screen."));
                    if !cfg!(feature = "static-site") && remote::gateway_available() {
                        rows.push(Row::action("Moonlight Web", "Optional external gateway", Op::OpenRemote));
                    }
                }
                #[cfg(target_os = "tvos")]
                rows.push(Row::action("Desktop gateway", "Use a paired Moonlight Web desktop", Op::OpenRemote));
                #[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
                self.desktop.rows(&mut rows);
                rows.push(Row::text("Personal use", "Only transmit content you may share. Respect service terms and capture restrictions."));
            }
            Page::Discovery => self.discovery.rows(&mut rows),
            Page::Plex => {
                if !self.plex_label.is_empty() {
                    rows.push(Row::action(
                        "Disconnect Plex",
                        &self.plex_label,
                        Op::PlexRemove,
                    ));
                } else if !self.servers.is_empty() {
                    for (i, server) in self.servers.iter().enumerate() {
                        rows.push(Row::action(
                            server.name(),
                            "Add to library",
                            Op::PlexSelect(i),
                        ));
                    }
                } else if let Some(pin) = &self.pin {
                    rows.push(Row::text("Enter at plex.tv/link", pin.code()));
                    rows.push(Row::action("Check connection", "", Op::PlexCheck));
                    rows.push(Row::action("Get a new PIN", "", Op::PlexStart));
                } else {
                    rows.push(Row::action("Get a Plex PIN", "", Op::PlexStart));
                }
            }
            Page::Pair => {
                let v = &self.pairing.view;
                if self.pairing.preparing {
                    rows.push(Row::action("Cancel", "", Op::Hide));
                } else if v.issuing {
                    if v.invitation.is_some() {
                        // On touch the QR itself toggles between the two forms.
                        // A remote also needs a focusable control for that action.
                        if tv || !cfg!(all(target_family = "wasm", feature = "static-site")) {
                            rows.push(Row::action(
                                if self.pairing.expanded {
                                    "Show fin"
                                } else {
                                    "Full-size QR"
                                },
                                "",
                                Op::ToggleQr,
                            ));
                        }
                        #[cfg(all(target_family = "wasm", feature = "static-site"))]
                        {
                            if v.short.is_some() {
                                rows.push(Row::action("Copy pairing code", "", Op::CopyCode));
                            }
                            rows.push(Row::action("Copy invitation link", "", Op::CopyInvitation));
                        }
                        #[cfg(any(
                            target_os = "linux",
                            target_os = "macos",
                            target_os = "windows"
                        ))]
                        rows.push(Row::action("Copy private link", "", Op::CopyPrivateLink));
                    }
                    rows.push(Row::action("Stop sharing this code", "", Op::Hide));
                } else if v.expired {
                    rows.push(Row::action("Clear expired request", "", Op::ClearExpired));
                } else if v.pending {
                    if cfg!(all(target_family = "wasm", feature = "static-site")) {
                        rows.push(Row::action("Check connection", "", Op::Retry));
                    } else {
                        rows.push(Row::action("Resume connection", "", Op::Resume));
                    }
                } else {
                    let code = &self.pairing.code;
                    #[cfg(not(target_family = "wasm"))]
                    self.native_pair_rows(&mut rows);
                    #[cfg(target_family = "wasm")]
                    rows.push(Row::action(
                        "Invite a device",
                        "Device only · 30 min",
                        Op::Issue,
                    ));
                    rows.push(Row::action(
                        "Code or invitation link",
                        if code.len() > 32 || code.contains(':') || code.contains('/') {
                            "Invitation ready"
                        } else if code.is_empty() {
                            if cfg!(all(target_family = "wasm", feature = "static-site")) {
                                "Paste here"
                            } else {
                                "Pairing code"
                            }
                        } else {
                            code
                        },
                        Op::Edit(Field::Code),
                    ));
                    if !code.is_empty() {
                        rows.push(Row::action("Connect", "", Op::Claim));
                    }
                    #[cfg(all(target_family = "wasm", feature = "static-site"))]
                    rows.push(Row::action(
                        "Open QR image",
                        "From this device",
                        Op::ReadInvitation,
                    ));
                }
                if v.busy && !self.pairing.preparing {
                    rows.push(Row::text("Connecting…", ""));
                }
                if (!self.pairing.error.is_empty() || !v.message.is_empty())
                    && !(v.pending && cfg!(all(target_family = "wasm", feature = "static-site")))
                {
                    rows.push(Row::action("Refresh connection", "", Op::Retry));
                }
                for (id, label) in &v.libraries {
                    rows.push(Row::action(label, "Open library", Op::Linked(id.clone())));
                }
                // Account review is only for a personal device. The sharing list uses aliases.
                #[cfg(not(target_family = "wasm"))]
                if self.pairing_for_another {
                    return rows;
                }
                #[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
                browser_review::linked_devices(&self.pairing, &mut rows);
                #[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
                for label in &v.peers {
                    rows.push(Row::text(label, "Linked"));
                }
                if v.reachable > 0 {
                    rows.push(Row::text(
                        "Other devices on this network",
                        &format!("{} online", v.reachable),
                    ));
                }
            }
            Page::Login => {
                if !self.local_login {
                    rows.push(Row::action(
                        "Library address",
                        if self.address.is_empty() {
                            "https://"
                        } else {
                            &self.address
                        },
                        Op::Edit(Field::Address),
                    ));
                }
                if self.checked.is_none() {
                    rows.push(Row::action("Continue", "", Op::Probe))
                } else {
                    rows.push(Row::text(
                        &self.label,
                        if self.setup {
                            "Set up your first account"
                        } else {
                            "Sign in"
                        },
                    ));
                    rows.push(Row::action(
                        "Username",
                        &self.login_name,
                        Op::Edit(Field::Name),
                    ));
                    rows.push(Row::action(
                        "Password",
                        if self.password.is_empty() {
                            ""
                        } else {
                            "••••••••"
                        },
                        Op::Edit(Field::Password),
                    ));
                    if self.setup {
                        rows.push(Row::action(
                            "Create administrator",
                            "Local access only",
                            Op::Create,
                        ));
                    }
                    rows.push(Row::action("Sign in", "", Op::Connect));
                }
            }
            Page::Folders => {
                rows.push(Row::action(
                    "Library name",
                    &self.library,
                    Op::Edit(Field::Library),
                ));
                rows.push(Row::action("Media type", TYPES[self.kind].0, Op::CycleType));
                rows.push(Row::action(
                    "Folder path on the server",
                    &self.path,
                    Op::Edit(Field::Path),
                ));
                rows.push(Row::action("Add and scan", "", Op::SubmitFolder));
            }
            Page::Inventory(i) => {
                rows.push(Row::action("Refresh", INVENTORY[i].0, Op::Inspect(i)));
                if i == 0 {
                    rows.push(Row::action("Add a library folder", "", Op::AddLibrary));
                    rows.push(Row::action("Scan libraries", "", Op::Scan))
                }
                let data = self
                    .draft
                    .as_array()
                    .or_else(|| self.draft["Items"].as_array());
                for item in data.into_iter().flatten() {
                    let title = item["Name"]
                        .as_str()
                        .or_else(|| item["DeviceName"].as_str())
                        .unwrap_or("Unnamed");
                    let info = ["CollectionType", "State", "Version", "AppName", "Status"]
                        .into_iter()
                        .find_map(|k| item[k].as_str())
                        .unwrap_or_default();
                    if i == 3
                        && info == "Idle"
                        && let Some(id) = item["Id"].as_str().filter(|s| {
                            !s.is_empty()
                                && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
                        })
                    {
                        rows.push(Row::action(title, "Run", Op::StartTask(id.to_owned())));
                    } else {
                        rows.push(Row::text(title, info))
                    }
                    if i == 0 {
                        for path in item["Locations"]
                            .as_array()
                            .into_iter()
                            .flatten()
                            .filter_map(Value::as_str)
                        {
                            rows.push(Row::text(path, ""))
                        }
                    }
                }
            }
            Page::Config(i) => {
                if self.original != self.draft {
                    rows.push(Row::action("Save changes", "", Op::Save));
                }
                rows.push(Row::action(
                    "Reload from server",
                    if self.original != self.draft {
                        "Discard changes"
                    } else {
                        ""
                    },
                    Op::Open(i),
                ));
                for (k, v) in self
                    .draft
                    .as_object()
                    .into_iter()
                    .flatten()
                    .filter(|(k, _)| !sensitive(k))
                {
                    let label = server::field_label(k);
                    if editable(k, v) {
                        if let Some(flag) = v.as_bool() {
                            rows.push(Row::action(
                                &label,
                                if flag { "On" } else { "Off" },
                                Op::Switch(k.clone()),
                            ))
                        } else {
                            let field = Field::Option(k.clone());
                            rows.push(Row::action(&label, &self.value(&field), Op::Edit(field)))
                        }
                    } else if let Some(arr) = v.as_array() {
                        rows.push(Row::text(&label, &format!("{} entries", arr.len())))
                    }
                }
            }
        }
        // Attach headings to the existing rows so a remote or keyboard still
        // navigates the same controls and scrolls each heading with its row.
        let mut app_section = Some("App & account");
        for row in &mut rows {
            row.section = match (self.page, &row.op) {
                #[cfg(all(target_family = "wasm", feature = "static-site"))]
                (Page::Overview, Some(Op::VideoSettings)) => Some("Appearance & playback"),
                #[cfg(not(all(target_family = "wasm", feature = "static-site")))]
                (Page::Overview, Some(Op::Rooms)) => Some("Appearance & playback"),
                #[cfg(all(target_family = "wasm", feature = "static-site"))]
                (Page::Overview, Some(Op::InstallBrowser | Op::LockBrowser)) => app_section.take(),
                (Page::Overview, Some(Op::SignOut)) => app_section.take(),
                #[cfg(all(target_family = "wasm", feature = "static-site"))]
                (Page::Sources, Some(Op::AddFiles)) => Some("This browser"),
                (Page::Sources, Some(Op::Pair)) => Some("Libraries & devices"),
                (Page::Sources, Some(Op::Discovery)) => Some("Services & sign-in"),
                _ => row.section,
            };
        }
        rows
    }
}
impl Bluefin {
    pub fn finish_field(&mut self, commit: bool) {
        let mut text = std::mem::take(&mut self.query);
        if let Some(field) = self.settings.field.take()
            && commit
        {
            let v = std::mem::take(&mut text);
            match field {
                #[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
                Field::Desktop(input) => self.settings.desktop.edit(input, v),
                Field::Code => self.settings.pairing.code = Zeroizing::new(v.trim().to_owned()),
                Field::Name => self.settings.login_name = v,
                Field::Password => self.settings.password = Zeroizing::new(v),
                Field::Address => {
                    if v != self.settings.address {
                        self.settings.address = v;
                        self.settings.checked = None;
                        self.settings.password.zeroize();
                    }
                }
                Field::Library => self.settings.library = v,
                Field::Path => self.settings.path = v,
                #[cfg(any(
                    test,
                    feature = "web-admin",
                    target_os = "linux",
                    target_os = "macos",
                    target_os = "windows"
                ))]
                Field::Connection(input) => {
                    if let Err(error) = self.settings.discovery.finish(input, v) {
                        self.settings.note = error.into();
                        self.settings.discovery.scroll.scroll_to_top_of_item(0);
                    }
                }
                Field::Option(k) => match parse(&self.settings.draft[&k], &v) {
                    Ok(value) => self.settings.draft[&k] = value,
                    Err(e) => self.settings.note = e,
                },
            }
        }
        text.zeroize();
        self.searching = false;
        self.marked = None;
        self.text_selection = 0..0;
    }
    // An approval can arrive after dismissing Connect. A notification only
    // wakes the saved, verified journal read. No identity comes from the event.
    #[cfg(all(target_family = "wasm", feature = "static-site"))]
    pub(super) fn observe_grants(cx: &mut Context<Self>) {
        Self::install_connect(cx);
        remote::listen(cx);
        use futures_util::StreamExt;
        use wasm_bindgen::{JsCast, closure::Closure};
        let Some(window) = web_sys::window() else {
            return;
        };
        let (mut tx, mut rx) = futures_channel::mpsc::channel(1);
        let wake = Closure::<dyn FnMut()>::new(move || {
            if web_sys::window()
                .and_then(|w| w.document())
                .is_some_and(|d| !d.hidden())
            {
                let _ = tx.try_send(());
            }
        });
        let events = [
            "bluefin-library-linked",
            "bluefin-retry-library",
            "online",
            "pageshow",
            "visibilitychange",
        ];
        for event in events {
            let _ = window.add_event_listener_with_callback(event, wake.as_ref().unchecked_ref());
        }
        cx.spawn(async move |this, cx| {
            while rx.next().await.is_some() {
                if this
                    .update(cx, |view, cx| {
                        bluefin_universal::connect::wake();
                        if view.library.session.is_none()
                            && view.settings.restoring.is_none()
                            && view.settings.job.is_none()
                            && (view.settings.auto_connect || host::restore_connect())
                        {
                            // Waking a scheduled retry must preserve the same
                            // saved-library restore as the timer it supersedes.
                            if view.settings.restore_waiting {
                                view.settings.restore_saved = true;
                                view.settings.restore_waiting = false;
                            }
                            view.settings.restore_epoch =
                                view.settings.restore_epoch.wrapping_add(1);
                            view.settings.auto_connect = true;
                            view.settings.pairing.action(DeviceAction::Status);
                            view.changed(cx);
                        }
                    })
                    .is_err()
                {
                    break;
                }
            }
            for event in events {
                let _ = window
                    .remove_event_listener_with_callback(event, wake.as_ref().unchecked_ref());
            }
        })
        .detach();
    }

    #[cfg(all(target_family = "wasm", feature = "static-site"))]
    fn retry_library(&mut self, cx: &mut Context<Self>) {
        let s = &mut self.settings;
        s.auto_connect = false;
        if s.restore_waiting || !host::restore_connect() || self.library.session.is_some() {
            return;
        }
        s.restore_waiting = true;
        s.restore_epoch = s.restore_epoch.wrapping_add(1);
        let epoch = s.restore_epoch;
        s.restore_attempts = (s.restore_attempts + 1).min(6);
        let delay = cx
            .background_executor()
            .timer(std::time::Duration::from_secs(
                (1u64 << s.restore_attempts).min(60),
            ));
        cx.spawn(async move |this, cx| {
            delay.await;
            let _ = this.update(cx, |this, cx| {
                let s = &mut this.settings;
                if s.restore_epoch != epoch || !s.restore_waiting {
                    return;
                }
                s.restore_waiting = false;
                if this.library.session.is_none()
                    && s.job.is_none()
                    && s.restoring.is_none()
                    && host::restore_connect()
                {
                    s.restore_saved = true;
                    s.auto_connect = true;
                    s.pairing.action(DeviceAction::Status);
                    this.changed(cx);
                }
            });
        })
        .detach();
    }

    pub fn launch_invitation(&mut self) {
        #[cfg(target_family = "wasm")]
        if discovery::web_entry() {
            self.browse(Shelf::Settings);
            self.settings_op(Op::Discovery);
            return;
        }
        let code = mesh::launch_code();
        #[cfg(all(target_family = "wasm", feature = "static-site"))]
        if code.is_empty() {
            mesh::library_return::find();
            self.settings.opening_home =
                host::restore_connect() || mesh::library_return::status() == "finding";
        }
        #[cfg(all(target_family = "wasm", feature = "static-site"))]
        if code.is_empty() && host::restore_connect() {
            self.settings.restore_saved = true;
            self.settings.auto_connect = true;
            self.settings.pairing.action(DeviceAction::Status);
        }
        #[cfg(all(target_family = "wasm", feature = "static-site"))]
        if !code.is_empty() && mesh::check_invitation(&code).is_ok() {
            self.open_instance();
            self.settings.pairing.code = Zeroizing::new(code);
            self.selected = 3;
            return;
        }
        if let Ok(verified) = bluefin_universal::connect::device_code(&code) {
            self.open_instance();
            self.settings.pairing.code = Zeroizing::new(verified);
            self.selected = 3;
            // One explicit passkey-and-connect gesture on the launch screen.
            // Account enrollment, scans, manual codes and browser-only profiles
            // still require their own review. Never grant reciprocal access.
            #[cfg(all(target_family = "wasm", feature = "static-site"))]
            if self.settings.page == Page::Pair && host::accepts_account_invitation()
                && js_sys::Reflect::get(&js_sys::global(), &"bluefinJoinOnUnlock".into())
                    .is_ok_and(|value| value.as_bool() == Some(true))
                && bluefin_universal::connect::compare_received(&self.settings.pairing.code).is_some()
            {
                self.settings.pairing.device_only = Some(true);
                self.settings_op(Op::Claim);
            }
        }
    }
    pub fn pairing_tick(&mut self, _w: &Window, cx: &mut Context<Self>) {
        let visible = self.shelf == Shelf::Settings && self.settings.page == Page::Pair;
        #[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
        if !visible || !_w.is_window_active() || !_w.visibility().is_visible() {
            self.settings.dismiss_browser_review();
        }
        #[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
        if std::mem::take(&mut self.settings.copy_private_link) && visible {
            let now = chrono::Utc::now().timestamp_millis() as u64;
            if let Some(link) = self
                .settings
                .pairing
                .view
                .invitation
                .as_ref()
                .and_then(|invite| bluefin_universal::connect::private_device_link(invite, now))
            {
                cx.write_to_clipboard(gpui::ClipboardItem::new_string(link));
                self.settings.note = "Link copied. Only share it with a device you trust.".into();
            } else {
                self.settings.note = "This invitation is no longer available.".into();
            }
        }
        #[cfg(all(target_family = "wasm", feature = "static-site"))]
        let restoring = self.settings.auto_connect;
        #[cfg(not(all(target_family = "wasm", feature = "static-site")))]
        let restoring = false;
        #[cfg(target_family = "wasm")]
        if !visible && self.settings.pairing.retiring() {
            #[cfg(feature = "static-site")]
            {
                self.settings.auto_connect = false;
            }
            self.settings.pairing.tick(false, cx);
            return;
        }
        #[cfg(all(target_family = "wasm", feature = "static-site"))]
        if !visible {
            self.settings.web_pair.close();
        }
        #[cfg(target_family = "wasm")]
        if self.settings.page == Page::Remote && !pairing::native_handoff() && remote::personal() {
            #[cfg(feature = "static-site")]
            if matches!(self.shelf, Shelf::Settings | Shelf::Remote) && self.settings.remote_discovery
                && !bluefin_universal::connect::RemoteTarget::saved().is_empty()
            {
                self.settings.remote_discovery = false;
                remote::discover(cx);
            }
            self.settings.pairing.tick(false, cx);
            return;
        }
        if !visible && !restoring {
            return;
        }
        self.settings.pairing.tick(visible, cx);
        #[cfg(all(target_family = "wasm", feature = "static-site"))]
        if visible {
            self.update_web_pair(visible, cx);
        }
        #[cfg(all(target_family = "wasm", feature = "static-site"))]
        {
            let pairing = &self.settings.pairing;
            let v = &pairing.view;
            if !pairing.error.is_empty() {
                if restoring {
                    self.retry_library(cx);
                }
                return;
            }
            if v.issuing || v.pending || !v.peers.is_empty() || !v.libraries.is_empty() {
                if !host::restore_connect()
                    && let Err(e) = host::remember_connect(true)
                {
                    self.error = e;
                }
            }
            // The phone transfers a signed grant. The paired peer by itself is
            // never sufficient. Ask the owning library to verify Users/Me first.
            if self.settings.auto_connect && !pairing.checking() && self.settings.job.is_none() {
                if self.library.session.is_none()
                    && v.enrolling
                    && self.settings.restoring.is_none()
                {
                    self.settings.auto_connect = false;
                    let mut job = instance::run(async {
                        let mesh::Progress::Connected(session) =
                            mesh::resume_device_enrollment().await?
                        else {
                            return Err("The library did not confirm this device.".into());
                        };
                        let user = request(&session, "GET", "Users/Me", &[], None).await?;
                        Ok(Change::SignedIn(
                            session,
                            user["Name"].as_str().unwrap_or("bluefin").to_owned(),
                            user["Policy"]["IsAdministrator"] == true,
                        ))
                    });
                    job.notify_on_completion(cx);
                    self.settings.restoring = Some(job);
                } else if self.library.session.is_none()
                    && can_verify_linked_library(
                        self.settings.restore_saved, v.issuing, v.pending, v.awaiting_receipt,
                    )
                    && let Some(id) = v.preferred_library()
                {
                    let id = id.to_owned();
                    self.settings.auto_connect = false;
                    if self.settings.restoring.is_none() {
                        if std::mem::take(&mut self.settings.restore_saved) || !visible {
                            // A saved library can take seconds to verify. It must never
                            // reserve the dialog, consume a tap or navigate away.
                            let mut job = open_linked_library(id);
                            job.notify_on_completion(cx);
                            self.settings.restoring = Some(job);
                        } else {
                            self.settings_op(Op::Linked(id));
                            if let Some(job) = &mut self.settings.job {
                                job.notify_on_completion(cx);
                            }
                        }
                    }
                } else if self.library.session.is_some()
                    || (!visible && !v.issuing && !v.pending && v.libraries.is_empty())
                {
                    self.settings.auto_connect = false;
                }
            }
        }
    }
    // The passkey surface stays in place through account verification and
    // the first usable Home batch. Never wait for artwork or recommendations.
    #[cfg(all(target_family = "wasm", feature = "static-site"))]
    pub(super) fn hand_off_home(&mut self) {
        if !self.settings.opening_home {
            return;
        }
        // A remembered Connect installation can have only device links.
        // Once the journal confirms that, Home can open immediately. Leave
        // background discovery running in case a library is offered later.
        let settings = &self.settings;
        let view = &settings.pairing.view;
        // The first invitation has no peer until both comparisons
        // finish. The invitation may still be waiting on another phone
        // when this browser is unlocked after a reload.
        let devices_only = (view.pending || view.issuing || !view.peers.is_empty())
            && view.libraries.is_empty()
            && !view.enrolling
            && settings.pairing.error.is_empty();
        let waiting = self.home_root()
            && if self.library.session.is_some() {
                self.library.busy() && self.library.rows.is_empty()
            } else {
                settings.restoring.is_some()
                    || (!devices_only && (settings.auto_connect
                        || settings.restore_waiting
                        || mesh::library_return::status() == "finding"
                        || (mesh::library_return::status() == "found" && host::restore_connect())))
            };
        let (done, total, rate) = self.library.load_progress();
        self.settings.opening_home = host::home_progress(waiting, done, total, rate);
    }

    pub fn settings_tick(&mut self, cx: &mut Context<Self>) {
        self.settings
            .server
            .tick(self.library.session.as_ref(), self.settings.admin, cx);
        if self.settings.page == Page::Discovery {
            self.discovery_tick(cx);
        }
        #[cfg(all(target_family = "wasm", feature = "static-site"))]
        let restoring = self.settings.restoring.is_some() && self.settings.job.is_none();
        #[cfg(not(all(target_family = "wasm", feature = "static-site")))]
        let restoring = false;
        let job = &mut self.settings.job;
        #[cfg(all(target_family = "wasm", feature = "static-site"))]
        let job = if restoring {
            &mut self.settings.restoring
        } else {
            job
        };
        if let Some(job) = job.as_mut() {
            job.notify_on_completion(cx);
        }
        let Some(answer) = job.as_ref().and_then(Job::poll) else {
            return;
        };
        *job = None;
        if restoring && self.library.session.is_some() {
            return;
        }
        let loading = std::mem::take(&mut self.settings.server.loading);
        let opening_local = std::mem::take(&mut self.settings.local_pending);
        #[cfg(all(target_family = "wasm", feature = "static-site"))]
        if (restoring || std::mem::take(&mut self.settings.enrollment))
            && answer.is_err()
            && host::restore_connect()
        {
            // Only a saved enrollment or verified library can be resumed. The
            // invitation itself is never passed to the retry timer.
            if !restoring {
                self.settings.note = answer.err().unwrap_or_default();
            }
            self.retry_library(cx);
            return;
        }
        match answer {
            Err(e) if restoring || self.shelf != Shelf::Settings => self.error = e,
            Err(e) => self.settings.note = e,
            #[cfg(all(target_family = "wasm", feature = "static-site"))]
            Ok(Change::Invitation(code)) => {
                if self.settings.page == Page::Pair && !code.is_empty() {
                    self.settings.pairing.code = code;
                    self.settings.note = "Invitation ready. Choose Connect to approve.".into();
                    self.selected = 3;
                }
            }
            Ok(Change::Probe(label, setup)) => {
                self.settings.label = label;
                self.settings.setup = setup;
                self.settings.checked = self.settings.address().ok();
                if self.shelf == Shelf::Settings && self.settings.page == Page::Login {
                    self.selected = if self.settings.local_login { 2 } else { 3 };
                }
            }
            Ok(Change::Pin(pin)) => {
                if self.settings.page == Page::Plex {
                    self.settings.pin = Some(pin);
                    self.selected = 2;
                }
            }
            Ok(Change::Servers(servers)) => {
                if self.settings.page == Page::Plex {
                    match servers {
                        Some(servers) => {
                            self.settings.pin = None;
                            self.settings.servers = servers;
                            self.selected = 1;
                            if self.settings.servers.is_empty() {
                                self.settings.note =
                                    "Your account has no available HTTPS libraries.".into();
                            }
                        }
                        None => self.settings.note = "Waiting for approval at plex.tv/link.".into(),
                    }
                }
            }
            Ok(Change::SignedIn(s, name, admin)) => {
                #[cfg(all(target_family = "wasm", feature = "static-site"))]
                {
                    self.settings.restore_attempts = 0;
                    self.settings.restore_waiting = false;
                }
                #[cfg(not(target_family = "wasm"))]
                if mesh::is_mesh(&s.token) {
                    mesh::adopt(&s.token);
                }
                if self.settings.active_local && !opening_local {
                    self.on_device = std::mem::take(&mut self.library);
                    self.on_device.local_source(true);
                }
                self.settings.active_local = opening_local;
                if opening_local {
                    self.settings.label = "On this device".into();
                    self.settings.local_admin = admin;
                } else if mesh::is_mesh(&s.token) {
                    self.settings.label = "bluefin Connect".into();
                    #[cfg(all(target_family = "wasm", feature = "static-site"))]
                    mesh::library_return::remember(s.token.clone());
                    #[cfg(all(target_family = "wasm", feature = "static-site"))]
                    if let Err(e) = host::remember_connect(true) {
                        self.error = e;
                    }
                }
                #[cfg(all(target_family = "wasm", feature = "static-site"))]
                self.trail.forget_session();
                self.reset_music_assistant();
                self.library = Default::default();
                #[cfg(all(target_family = "wasm", feature = "static-site"))]
                Self::bind_storage_host(Some(&s));
                self.library.session = Some(s);
                self.settings.name = name;
                self.settings.admin = admin;
                self.settings.setup = false;
                if self.shelf == Shelf::Settings && !opening_local && !restoring {
                    if self.settings.discovery_login {
                        self.settings.leave();
                        self.settings_op(Op::Discovery);
                        // This job started inside the completion handler. Arm
                        // its wakeup before the current data pass finishes.
                        self.discovery_tick(cx);
                    } else {
                        self.browse(Shelf::Home);
                    }
                }
            }
            Ok(Change::SignedOut(confirmed)) => {
                #[cfg(all(target_family = "wasm", feature = "static-site"))]
                Self::bind_storage_host(None);
                #[cfg(all(target_family = "wasm", feature = "static-site"))]
                if let Err(e) = host::remember_connect(false) {
                    self.error = e;
                }
                #[cfg(all(target_family = "wasm", feature = "static-site"))]
                self.trail.forget_session();
                self.reset_music_assistant();
                self.library = Default::default();
                if self.on_device.session.is_some() {
                    self.library = std::mem::take(&mut self.on_device);
                    self.library.local_source(false);
                    self.settings = Settings {
                        active_local: true,
                        local: true,
                        admin: self.settings.local_admin,
                        local_admin: self.settings.local_admin,
                        name: "bluefin".into(),
                        label: "On this device".into(),
                        ..Default::default()
                    };
                } else {
                    self.settings = Settings::startup();
                }
                self.browse(Shelf::Home);
                if !confirmed {
                    self.error =
                        "Signed out on this device. The other library could not confirm sign-out."
                            .into();
                }
            }
            Ok(Change::Document(page, doc)) if self.shelf == Shelf::Settings => {
                if !loading && matches!(page, Page::Config(_)) {
                    self.settings.note = "Changes saved.".into();
                    if self.settings.page != page {
                        return;
                    }
                }
                self.settings.server.scroll = ScrollHandle::new();
                self.settings.page = page;
                self.settings.original = doc.clone();
                self.settings.draft = doc;
                self.selected = 0;
                self.reset_scroll();
            }
            Ok(Change::Document(..)) => (),
            Ok(Change::Message(message)) => self.settings.note = message,
        }
    }
    fn settings_op(&mut self, op: Op) {
        #[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
        if self.settings.reviewing_browser() && !matches!(op, Op::Back | Op::Browser(_)) {
            return;
        }
        if self.settings.job.is_some() && !matches!(op, Op::Pair | Op::Back | Op::Sources) {
            return;
        }
        self.settings.note.clear();
        self.finish_field(self.settings.page != Page::Discovery || !matches!(op, Op::Back));
        if !self.settings.note.is_empty() {
            return;
        }
        let s = self.library.session.clone();
        let model = &mut self.settings;
        match op {
            #[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
            Op::Browser(action) => self.browser_action(action),
            #[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
            Op::Back if model.reviewing_browser() => {
                model.dismiss_browser_review();
                self.selected = 0;
                self.reset_scroll();
            }
            Op::Server => {
                model.server = server::Panel::new(s.as_ref(), model.admin);
                model.page = Page::Server;
                self.selected = if s.is_some() && model.admin { 1 } else { 2 };
                self.reset_scroll();
            }
            Op::Dashboard => {
                if model.page == Page::Server && model.server.dashboard(s.as_ref(), model.admin) {
                    model.page = Page::Dashboard;
                    self.selected = 1;
                    self.reset_scroll();
                }
            }
            Op::Web(link) => {
                if matches!(model.page, Page::Server | Page::Dashboard)
                    && !model.server.open(link, s.as_ref(), model.admin)
                {
                    model.note =
                        "Couldn’t open this dashboard. Check your library connection.".into();
                }
            }
            Op::Discovery => self.open_discovery(),
            Op::Connection(action) => self.discovery_action(action),
            Op::Plex => {
                model.plex_label = self
                    .plex
                    .server
                    .as_ref()
                    .map(|s| s.name().to_owned())
                    .unwrap_or_default();
                model.page = Page::Plex;
                self.selected = 1;
                self.reset_scroll();
            }
            Op::PlexStart => {
                model.job = Some(instance::run(async {
                    plex::start().await.map(Change::Pin)
                }));
            }
            Op::PlexCheck => {
                if let Some(pin) = model.pin.clone() {
                    model.job = Some(instance::run(async move {
                        pin.check().await.map(Change::Servers)
                    }));
                }
            }
            Op::PlexSelect(index) => {
                if let Some(server) = model.servers.get(index).cloned() {
                    model.plex_label = server.name().to_owned();
                    self.plex.connect(server);
                    self.browse(Shelf::Home);
                }
            }
            Op::PlexRemove => {
                self.plex = Default::default();
                model.plex_label.clear();
                model.page = Page::Sources;
                self.selected = 1;
            }
            #[cfg(all(target_family = "wasm", feature = "static-site"))]
            Op::ConnectSettings => {
                if pairing::handoff() {
                    return;
                }
                web_pair::manageConnect();
                model.page = Page::Pair;
                self.selected = 1;
                self.scroll = ScrollHandle::new();
                #[cfg(not(test))]
                model.pairing.open();
            }
            Op::Pair => {
                if pairing::handoff() {
                    return;
                }
                model.page = Page::Pair;
                self.selected = 1;
                self.scroll = ScrollHandle::new();
                #[cfg(not(test))]
                model.pairing.open();
            }
            #[cfg(not(target_family = "wasm"))]
            Op::PairForAnother(other) => model.pairing_for_another = other,
            Op::Issue => {
                #[cfg(all(target_family = "wasm", feature = "static-site"))]
                {
                    model.restore_saved = false;
                    model.auto_connect = true;
                    if let Err(error) = host::remember_connect(true) {
                        self.error = error;
                    }
                }
                self.scroll.set_offset(Default::default());
                let duration = model
                    .pairing
                    .duration
                    .take()
                    .unwrap_or(bluefin_universal::connect::DEFAULT_INVITE_SECONDS);
                model.pairing.action(DeviceAction::Show(duration))
            }
            #[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
            Op::CopyPrivateLink => model.copy_private_link = true,
            Op::ToggleQr => model.pairing.expanded = !model.pairing.expanded,
            #[cfg(all(target_family = "wasm", feature = "static-site"))]
            Op::CopyCode | Op::CopyInvitation => {
                if model.pairing.remaining_minutes().is_some_and(|m| m > 0)
                    && let Some(invite) = &model.pairing.view.invitation
                {
                    let (value, message) = if matches!(op, Op::CopyCode) {
                        let Some(text) = model.pairing.view.short.as_deref() else {
                            return;
                        };
                        (Zeroizing::new(text.to_owned()), "Code copied")
                    } else {
                        let Ok(text) = invite.to_code() else { return };
                        let code = Zeroizing::new(text);
                        (
                            Zeroizing::new(format!(
                                "https://bluefin.mov/#bluefin-connect={}",
                                *code
                            )),
                            "Link copied",
                        )
                    };
                    model.job = Some(instance::run(async move {
                        mesh::copy_code(&value)
                            .await
                            .map_err(|_| "Allow clipboard access or scan the QR instead.")?;
                        Ok(Change::Message(format!(
                            "{message}. Only share it with a device you trust."
                        )))
                    }));
                }
            }
            #[cfg(all(target_family = "wasm", feature = "static-site"))]
            Op::ReadInvitation => {
                model.job = Some(instance::run(async move {
                    let bytes = crate::browser_files::read_invitation()
                        .await
                        .map_err(|_| "Choose a QR image smaller than 8 MB.")?;
                    let data = js_sys::Uint8Array::new(&bytes).to_vec();
                    if data.is_empty() {
                        return Ok(Change::Message(String::new()));
                    }
                    let code = bluefin_universal::connect::read_device_qr(&data)
                        .or_else(|_| mesh::image_code(&data))?;
                    Ok(Change::Invitation(Zeroizing::new(code)))
                }));
            }
            Op::Hide => {
                #[cfg(all(target_family = "wasm", feature = "static-site"))]
                {
                    model.auto_connect = false;
                }
                model.pairing.action(DeviceAction::Hide)
            }
            Op::Resume => {
                #[cfg(all(target_family = "wasm", feature = "static-site"))]
                {
                    model.auto_connect = true;
                }
                model.pairing.action(DeviceAction::Resume)
            }
            Op::ClearExpired => model.pairing.action(DeviceAction::ClearExpired),
            Op::Retry => {
                #[cfg(all(target_family = "wasm", feature = "static-site"))]
                {
                    model.restore_waiting = false;
                    model.auto_connect = host::restore_connect();
                    bluefin_universal::connect::wake();
                }
                model.pairing.action(DeviceAction::Status);
            }
            #[cfg(not(target_family = "wasm"))]
            Op::ShareLinked(scope, peer, enabled) => model
                .pairing
                .action(DeviceAction::DesktopSharing(scope, peer, enabled)),
            Op::Claim => {
                #[cfg(all(target_family = "wasm", feature = "static-site"))]
                {
                    model.restore_saved = false;
                }
                let code = std::mem::take(&mut model.pairing.code);
                #[cfg(all(target_family = "wasm", feature = "static-site"))]
                if mesh::check_invitation(&code).is_ok() {
                    if !host::accepts_account_invitation() {
                        model.note = "Use a device link for this browser. Ask the owner to share a library after pairing.".into();
                        return;
                    }
                    if let Err(error) = host::remember_connect(true) {
                        model.note = error;
                        return;
                    }
                    model.enrollment = true;
                    model.restoring = None;
                    model.job = Some(instance::run(async move {
                        mesh::begin(code.to_string(), String::new(), true).await?;
                        let mesh::Progress::Connected(session) = mesh::proceed().await? else {
                            return Err(
                                "Open the issuing library to approve, then retry the invitation."
                                    .into(),
                            );
                        };
                        let user = request(&session, "GET", "Users/Me", &[], None).await?;
                        Ok(Change::SignedIn(
                            session,
                            user["Name"].as_str().unwrap_or("bluefin").to_owned(),
                            user["Policy"]["IsAdministrator"] == true,
                        ))
                    }));
                    return;
                }
                #[cfg(all(target_family = "wasm", feature = "static-site"))]
                if code.len() <= 12 {
                    model.note = "Enter all five groups of the pairing code, paste the full link or scan the QR.".into();
                    return;
                }
                match bluefin_universal::connect::device_code(&code) {
                    Ok(code) => {
                        #[cfg(all(target_family = "wasm", feature = "static-site"))]
                        {
                            model.auto_connect = true;
                            if let Err(error) = host::remember_connect(true) {
                                self.error = error;
                            }
                        }
                        model.pairing.action(DeviceAction::Claim(code))
                    }
                    Err(e) => model.note = e,
                }
            }
            Op::Linked(id) => {
                #[cfg(all(target_family = "wasm", feature = "static-site"))]
                {
                    model.restoring = None;
                }
                model.job = Some(open_linked_library(id));
            }
            Op::Local => model.open_local(),
            Op::Login | Op::LocalLogin => {
                model.discovery_login = model.page == Page::Discovery;
                model.discovery = Default::default();
                model.page = Page::Login;
                model.local_login = matches!(op, Op::LocalLogin);
                model.checked = None;
                model.address.clear();
                model.login_name.clear();
                model.password.zeroize();
                self.selected = 1;
                self.scroll = ScrollHandle::new();
                if model.local_login
                    && let Some(base) = instance::origin()
                {
                    self.settings.address = base.to_string();
                    self.settings_op(Op::Probe);
                }
            }
            #[cfg(target_family = "wasm")]
            Op::Back if model.page == Page::Pair && model.return_to_remote.is_some() => {
                let more = model.return_to_remote.take() == Some(true);
                model.leave();
                self.shelf = if more { Shelf::Remote } else { Shelf::Settings };
                model.show_remote(more);
                self.selected = 1;
                self.reset_scroll();
            }
            #[cfg(all(target_family = "wasm", feature = "static-site"))]
            Op::Back if model.page == Page::Pair && model.connect_from_home => {
                self.browse(Shelf::Home);
            }
            Op::Back if self.shelf == Shelf::Remote => {
                self.browse(Shelf::More);
                self.selected = self.order.iter().position(|s| *s == Shelf::Remote).unwrap_or(0);
                self.scroll.scroll_to_item(self.selected + 1);
            }
            Op::Back => {
                if model.page == Page::Discovery && model.discovery.back() {
                    self.selected = 0;
                    model.discovery.scroll = ScrollHandle::new();
                    return;
                }
                let previous = match model.page {
                    Page::Login | Page::Plex | Page::Discovery => Page::Sources,
                    Page::Dashboard | Page::Config(_) | Page::Inventory(_) => Page::Server,
                    _ => Page::Overview,
                };
                model.leave();
                if previous == Page::Server {
                    model.server = server::Panel::new(s.as_ref(), model.admin);
                }
                model.page = previous;
                self.selected = 0;
                self.reset_scroll();
            }
            Op::Probe => match model.address() {
                Ok(base) => {
                    model.job = Some(instance::run(async move { probe(&base).await }));
                }
                Err(e) => model.note = e,
            },
            Op::Connect | Op::Create => {
                let Ok(base) = model.address() else { return };
                if Some(&base) != model.checked.as_ref() {
                    model.note = "Check the new library address first.".into();
                    return;
                }
                model.job = Some(instance::run(sign_in(
                    base,
                    model.login_name.trim().into(),
                    std::mem::take(&mut model.password),
                    matches!(op, Op::Create),
                )));
            }
            Op::Edit(field) => {
                self.query = model.value(&field);
                let n = self.query.encode_utf16().count();
                self.text_selection = n..n;
                model.field = Some(field);
                self.searching = true;
            }
            Op::Switch(key) => {
                model.draft[&key] = Value::Bool(model.draft[&key] != true);
            }
            Op::CycleType => model.kind = (model.kind + 1) % TYPES.len(),
            Op::AddLibrary => {
                model.page = Page::Folders;
                self.selected = 1;
                self.reset_scroll();
            }
            Op::Sources => {
                model.page = Page::Sources;
                self.selected = 1;
                self.reset_scroll();
            }
            Op::PublicSources => {
                self.browse(Shelf::Sources);
                self.settings.public_from_settings = true;
            }
            Op::Remote => {
                model.show_remote(false);
                self.selected = 1;
                self.reset_scroll();
            }
            #[cfg(target_family = "wasm")]
            Op::LinkRemote => {
                let more = model.remote_from_more;
                self.open_instance();
                if self.settings.page == Page::Pair {
                    self.settings.return_to_remote = Some(more);
                    self.settings.pairing.device_only = Some(true);
                }
            }
            #[cfg(target_family = "wasm")]
            Op::Screen(target) => {
                if self.player.is_some() {
                    model.note = "Close playback before opening Remote.".into();
                } else if model.page != Page::Remote || !remote::linked(target) {
                    model.note = "Check your personal passkey and the linked device, then try again.".into();
                }
            }
            #[cfg(all(target_family = "wasm", feature = "static-site"))]
            Op::HostDesktop => {
                if self.player.is_some() || model.page != Page::Remote || !remote::host() {
                    model.note = "Keep Bluefin unlocked and close playback to host this desktop.".into();
                }
            }
            Op::OpenRemote => {
                if self.player.is_some() {
                    model.note = "Close playback before opening Remote.".into();
                    return;
                }
                #[cfg(target_family = "wasm")]
                if pairing::native_handoff() {
                    if let (Some(window), Ok(event)) = (web_sys::window(), web_sys::Event::new("bluefin-remote")) {
                        let _ = window.dispatch_event(&event);
                    }
                } else if !remote::available() || !remote::open() {
                    model.note = "Remote needs a secure browser window.".into();
                }
                #[cfg(target_os = "tvos")]
                {
                    unsafe extern "C" { fn bluefin_tv_remote() -> bool; }
                    if !unsafe { bluefin_tv_remote() } {
                        model.note = "Close the current presentation first.".into();
                    }
                }
                #[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
                if let Err(message) = model.desktop.connect() {
                    model.note = message.to_owned();
                }
            }
            #[cfg(target_family = "wasm")]
            Op::NativeView => host::notify_host("bluefin-native"),
            #[cfg(all(target_family = "wasm", feature = "static-site"))]
            Op::AddFiles => self.add_files(),
            #[cfg(all(target_family = "wasm", feature = "static-site"))]
            Op::BrowserStorage => self.browser_storage(),
            #[cfg(all(target_family = "wasm", feature = "static-site"))]
            Op::LibraryCards => self.library_cards(""),
            #[cfg(all(target_family = "wasm", feature = "static-site"))]
            Op::RequestWebsite => super::browser_files::request_settings(),
            #[cfg(all(target_family = "wasm", feature = "static-site"))]
            Op::VideoSettings => { let _ = super::browser_files::video_settings(None, ""); }
            #[cfg(all(target_family = "wasm", feature = "static-site"))]
            Op::LockBrowser | Op::InstallBrowser => {
                let name = if matches!(op, Op::LockBrowser) {
                    "bluefin-lock"
                } else {
                    "bluefin-install"
                };
                if let (Some(w), Ok(event)) = (web_sys::window(), web_sys::Event::new(name)) {
                    let _ = w.dispatch_event(&event);
                }
            }
            Op::Rooms => {
                model.page = Page::Rooms;
                self.selected = 1 + RoomMode::MODES
                    .iter()
                    .position(|mode| *mode == self.preferences.rooms)
                    .unwrap_or(0);
                self.reset_scroll();
            }
            #[cfg(target_family="wasm")]
            Op::TvHome => {
                let mode=if crate::space::start_on_home(){"off"}else{"on"};
                model.note=if super::host::store().is_ok_and(|s|s.set_item(crate::space::START_HOME,mode).is_ok()){String::new()}else{"Could not save this TV preference.".into()};
            }
            Op::SelectRooms(mode) => match super::host::save_rooms(mode) {
                Ok(()) => {
                    self.preferences.rooms = mode;
                    model.note.clear();
                }
                Err(message) => model.note = message,
            },
            Op::ToggleGlass => {
                let enabled = !self.preferences.glass;
                match super::host::save_glass(enabled) {
                    Ok(()) => {
                        self.preferences.glass = enabled;
                        self.settings.note.clear();
                    }
                    Err(error) => self.settings.note = error,
                }
            }
            Op::ToggleNav => {
                self.television = !self.television;
                self.settings.note = super::host::save_top_bar(self.television)
                    .err()
                    .unwrap_or_default();
            }
            Op::Refresh => {
                self.library.refresh();
                self.on_device.refresh();
                self.browse(Shelf::Home)
            }
            _ => {
                let Some(s) = s else { return };
                if !model.admin && !matches!(op, Op::SignOut) {
                    return;
                }
                let old = model.original.clone();
                let draft = model.draft.clone();
                model.server.loading = matches!(op, Op::Open(_) | Op::Inspect(_));
                let page = model.page;
                let path = model.path.trim().to_owned();
                let name = model.library.trim().to_owned();
                let kind = TYPES[model.kind].1;
                model.job = Some(instance::run(async move {
                    match op {
                        Op::SignOut => {
                            let result = request(&s, "POST", "Sessions/Logout", &[], None).await;
                            Ok(Change::SignedOut(result.is_ok()))
                        }
                        Op::Inspect(i) => Ok(Change::Document(
                            Page::Inventory(i),
                            request(&s, "GET", INVENTORY[i].1, &[], None).await?,
                        )),
                        Op::Open(i) => Ok(Change::Document(
                            Page::Config(i),
                            server::configuration(
                                i,
                                request(&s, "GET", GROUPS[i].1, &[], None).await?,
                            )?,
                        )),
                        Op::Save => {
                            let Page::Config(i) = page else {
                                return Err("Choose a settings group.".into());
                            };
                            save(&s, i, old, draft).await
                        }
                        Op::Scan => {
                            request(&s, "POST", "Library/Refresh", &[], None).await?;
                            Ok(Change::Message("Library scan requested.".into()))
                        }
                        Op::StartTask(id) => {
                            request(
                                &s,
                                "POST",
                                &format!("ScheduledTasks/Running/{id}"),
                                &[],
                                None,
                            )
                            .await?;
                            Ok(Change::Message("Task started.".into()))
                        }
                        Op::SubmitFolder => {
                            if path.is_empty() || path.contains(',') || name.is_empty() {
                                return Err("Enter a library name and one folder path.".into());
                            }
                            let mut args = vec![
                                ("name", name),
                                ("paths", path),
                                ("refreshLibrary", "true".to_owned()),
                            ];
                            if !kind.is_empty() {
                                args.push(("collectionType", kind.into()))
                            }
                            request(&s, "POST", "Library/VirtualFolders", &args, None).await?;
                            Ok(Change::Document(
                                Page::Inventory(0),
                                request(&s, "GET", "Library/VirtualFolders", &[], None).await?,
                            ))
                        }
                        _ => Err("Unavailable action.".into()),
                    }
                }));
            }
        }
    }
    pub(super) fn open_library_sources(&mut self) {
        self.browse(Shelf::Settings);
        self.settings_op(Op::Sources);
    }
    pub fn open_instance(&mut self) {
        if pairing::handoff() {
            return;
        }
        #[cfg(all(target_family = "wasm", feature = "static-site"))]
        let from_home = self.shelf == Shelf::Home;
        self.browse(Shelf::Settings);
        self.settings_op(Op::Pair);
        #[cfg(all(target_family = "wasm", feature = "static-site"))]
        {
            self.settings.connect_from_home = from_home && self.settings.page == Page::Pair;
        }
    }
    pub(super) fn return_to_sources(&mut self) {
        self.browse(Shelf::Settings);
        self.settings_op(Op::Sources);
        self.selected = self
            .settings
            .rows(
                self.library.session.is_some(),
                self.television,
                self.preferences.glass,
                self.preferences.rooms,
            )
            .iter()
            .position(|r| matches!(r.op, Some(Op::PublicSources)))
            .unwrap_or(0);
    }

    pub fn settings_key(&mut self, key: &str) {
        let rows = self.settings.rows(
            self.library.session.is_some(),
            self.television,
            self.preferences.glass,
            self.preferences.rooms,
        );
        let last = rows.len().saturating_sub(1);
        match key {
            // Like every other top-level shelf, Escape returns focus to the
            // navigation bar. The explicit More row reopens the list.
            "escape" | "back" | "left" if self.shelf == Shelf::Remote => self.in_menu = true,
            "escape" | "back" | "left" if self.settings.page != Page::Overview => {
                self.settings_op(Op::Back)
            }
            "escape" | "back" | "left" | "tab" => self.in_menu = true,
            "up" if self.selected == 0 => self.in_menu = true,
            "up" => self.selected = self.selected.saturating_sub(1),
            "down" => self.selected = (self.selected + 1).min(last),
            "enter" | "space"
                if let Some(op) = rows.get(self.selected).and_then(|r| r.op.clone()) =>
            {
                self.settings_op(op)
            }
            _ => {}
        }
        if self.settings.page.server_list() {
            let extra = usize::from(!self.settings.note.is_empty())
                + usize::from(self.settings.job.is_some());
            self.settings
                .server
                .scroll
                .scroll_to_item(self.selected + extra);
        } else if self.settings.page == Page::Discovery {
            // Discovery rows are a nested list, including the review and
            // account picker. Keep the selected control visible on a remote.
            let note = usize::from(!self.settings.note.is_empty());
            self.settings
                .discovery
                .scroll
                .scroll_to_item(self.selected + note);
        } else {
            self.scroll.scroll_to_item(self.selected + 1);
        }
    }
    pub fn settings_view(
        &self,
        stage: cinema::Stage,
        ink: u32,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        #[cfg(all(target_family = "wasm", feature = "static-site"))]
        if self.settings.page == Page::Pair {
            // The browser dialog owns the controls and the invitation image.
            return div().id("web-pair-backdrop").flex_none();
        }
        let scroll = if self.settings.page.server_list() {
            Some(&self.settings.server.scroll)
        } else if self.settings.page == Page::Discovery {
            Some(&self.settings.discovery.scroll)
        } else {
            None
        };
        let mut page = div()
            .id("settings-page")
            .flex()
            .flex_col()
            .gap_2()
            .pb_4()
            .when(scroll.is_none(), |d| d.flex_none())
            .when_some(scroll, |d, scroll| {
                d.flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .track_scroll(scroll)
            });
        #[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
        if let Some(review) = &self.settings.browser_review {
            page = page.child(review.summary(&self.settings.pairing.view));
        }
        if self.settings.page == Page::Pair && !self.settings.reviewing_browser() {
            let pairing = &self.settings.pairing;
            let comparison = |label: &'static str, code: String| {
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .justify_center()
                    .gap_2()
                    .child(div().text_sm().child(label))
                    .child(
                        div()
                            .text_2xl()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(code),
                    )
            };
            if pairing.preparing {
                page = page.child(
                    div()
                        .text_sm()
                        .text_center()
                        .child("Creating your invitation…"),
                );
            } else if let Some(minutes) = pairing.remaining_minutes().filter(|m| *m > 0) {
                if let Some(code) = &pairing.view.short {
                    if code.len() > 12 {
                        // Two stable rows keep actions in place when wide letters
                        // replace narrow digits. Each group stays unbroken.
                        let pieces = code.split('-').collect::<Vec<_>>();
                        let mut groups = div().flex().flex_col().items_center().gap_1();
                        for row in pieces.chunks(3) {
                            let mut line = div().flex().gap_3().justify_center();
                            for piece in row {
                                line = line.child(
                                    div()
                                        .flex_none()
                                        .text_size(px(if stage.width < 360. { 17. } else { 20. }))
                                        .line_height(px(24.))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .child((*piece).to_owned()),
                                );
                            }
                            groups = groups.child(line);
                        }
                        page = page
                            .child(div().text_center().text_sm().child("One-time pairing code"))
                            .child(groups);
                    } else {
                        page = page.child(comparison("One-time code", code.clone()));
                    }
                } else if let Some(code) = &pairing.comparison {
                    page = page.child(comparison("Compare after scanning", code.clone()));
                }
                page = page.child(div().text_sm().text_center().child(format!(
                    "Scan or type on your other device · {minutes} min left"
                )));
            } else if pairing.view.expired {
                page = page.child(
                    div()
                        .text_sm()
                        .child("This request expired. Clear it to start a new one."),
                );
            } else if pairing.view.issuing || pairing.view.pending {
                page = page.child(
                    div()
                        .text_sm()
                        .child("Request saved. You can keep browsing. Pairing resumes when both devices are online."),
                );
            } else if let Some(code) = bluefin_universal::connect::compare_received(&pairing.code) {
                page = page.child(comparison("Compare before connecting", code));
            } else if !pairing.view.peers.is_empty() && pairing.view.libraries.is_empty() {
                page =
                    page.child(div().text_sm().child(
                        "Device linked. Your library opens when its owner approves access.",
                    ));
            } else if !pairing.view.pending {
                page = page.child(div().text_sm().when(stage.width < 734., |d| d.text_center()).line_height(px(21.)).child(if cfg!(all(target_family = "wasm", feature = "static-site")) {
                    "Show this device’s QR or enter the code from another bluefin device."
                } else { "Enter the pairing code shown on your other device or paste its invitation link." }));
            }
            if !pairing.view.libraries.is_empty() && !pairing.view.pending && !pairing.view.issuing
            {
                page = page.child(div().text_sm().child(
                    "Connect only devices you trust. They can request access to your linked libraries.",
                ));
            }
            for message in [&pairing.error, &pairing.view.message] {
                if !message.is_empty() {
                    page = page.child(div().text_sm().child(message.clone()));
                }
            }
        }
        // Constrain help and status text to the content column. A flex row
        // with an icon can give a long message its intrinsic width on phones.
        let message = || {
            div()
                .flex_none()
                .w_full()
                .min_w_0()
                .max_w_full()
                .text_sm()
                .line_height(px(20.))
        };
        if self.settings.page == Page::Plex {
            let text = if !self.settings.plex_label.is_empty() {
                "Plex is linked for this session. Titles play in Plex Web."
            } else if !self.settings.servers.is_empty() {
                "Choose a Plex server for this session. Titles play in Plex Web."
            } else {
                "Approve the PIN on Plex, then choose your server."
            };
            page = page.child(message().child(text));
            if self.settings.pin.is_some() {
                page = page.child(
                    self.button("plex-link", "Open plex.tv/link ↗", ink)
                        .on_click(|_, _, cx| cx.open_url(plex::LINK_URL)),
                );
            }
        }
        if self.settings.page == Page::Login {
            let text = if self.settings.checked.is_some() {
                if self.settings.setup {
                    "Choose a username and password for the first administrator."
                } else {
                    "Sign in to see your media and resume playback."
                }
            } else if self.settings.local_login {
                "Checking this server…"
            } else {
                "Enter your library’s HTTPS address."
            };
            page = page.child(message().child(text));
        }
        if !self.settings.note.is_empty() {
            page = page.child(message().child(self.settings.note.clone()));
        }
        if self.settings.job.is_some() {
            page = page.child(div().child("Working…"))
        }
        for (i, row) in self
            .settings
            .rows(
                self.library.session.is_some(),
                self.television,
                self.preferences.glass,
                self.preferences.rooms,
            )
            .into_iter()
            .enumerate()
        {
            let field =
                matches!(&row.op,Some(Op::Edit(k)) if self.settings.field.as_ref()==Some(k));
            let active = row.op.is_some()
                && i == self.selected
                && !self.in_menu
                && (self.television
                    || field
                    || self.settings.reviewing_browser()
                    || !matches!(self.settings.page, Page::Overview | Page::Pair));
            #[cfg(all(target_family = "wasm", feature = "static-site"))]
            let copy_code = matches!(&row.op, Some(Op::CopyCode));
            #[cfg(not(all(target_family = "wasm", feature = "static-site")))]
            let copy_code = false;
            let primary = self.settings.page == Page::Pair
                && (copy_code
                    || matches!(&row.op, Some(Op::ToggleQr))
                    || if self.settings.pairing.code.is_empty() {
                        matches!(&row.op, Some(Op::Issue))
                    } else {
                        matches!(&row.op, Some(Op::Claim))
                    });
            let overview = self.settings.page == Page::Overview;
            let hub = overview
                || self.settings.page == Page::Sources && !matches!(&row.op, Some(Op::Back));
            let option = matches!(&row.op, Some(Op::SelectRooms(_)));
            let stacked = hub
                || option
                || (stage.width < 520.
                    && (field || (!row.value.is_empty() && row.value != "›")));
            let switch = matches!(&row.op, Some(Op::ToggleGlass | Op::ToggleNav));
            let badge = hub.then(|| setting_icon(row.op.as_ref()));
            let front = if active && !self.preferences.glass {
                NAVY
            } else {
                ink
            };
            let back = matches!(row.op, Some(Op::Back));
            let mut cell = div()
                .id((
                    if self.settings.reviewing_browser() {
                        "browser-review"
                    } else {
                        "setting"
                    },
                    i,
                ))
                .relative()
                .flex()
                .flex_none()
                .when(!stacked, |d| {
                    d.items_center().flex_wrap().justify_between().gap_2()
                })
                .when(stacked, |d| {
                    d.flex_col()
                        .items_start()
                        .justify_center()
                        .gap(px(4.))
                        .min_h(px(65.))
                })
                .rounded(px(17.))
                .px_4()
                .py_3()
                .when(hub, |d| {
                    d.pl(px(62.))
                        .pr(px(if switch { 76. } else { 42. }))
                        .py(px(10.))
                        .when(stage.width < 520. && !self.television, |d| {
                            d.min_h(px(58.)).py(px(6.)).gap(px(3.))
                        })
                })
                .when(!self.preferences.glass, |d| {
                    d.bg(rgba((ink << 8) | if back { 0 } else { 17 })).when(
                        primary || active,
                        |d| {
                            d.bg(rgb(PERIWINKLE))
                                .text_color(rgb(NAVY))
                                .child(texture::layer(&self.selection, 17.))
                        },
                    )
                })
                .when(self.preferences.glass && !back, |d| {
                    d.child(material::rim(17., ink, primary || active))
                })
                .child(
                    div()
                        .relative()
                        .min_w_0()
                        .max_w_full()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(row.label),
                );
            if field {
                let focus = self.focus.clone();
                let entity = cx.entity();
                let value = self.settings.input_mask(&self.query);
                cell = cell
                    .child(
                        div()
                            .relative()
                            .min_w_0()
                            .max_w_full()
                            .overflow_hidden()
                            .child(format!("{value}|")),
                    )
                    .child(
                        gpui::canvas(
                            |_, _, _| (),
                            move |bounds, _, w, cx| {
                                w.handle_input(
                                    &focus,
                                    ElementInputHandler::new(bounds, entity),
                                    cx,
                                );
                            },
                        )
                        .absolute()
                        .inset_0()
                        .size_full(),
                    );
            } else if !row.value.is_empty() && !switch {
                cell = cell.child(
                    div()
                        .relative()
                        .min_w_0()
                        .max_w_full()
                        .text_sm()
                        .when(stacked && !active, |d| {
                            d.text_color(rgb(material::secondary(ink)))
                                .line_height(px(18.))
                        })
                        .child(row.value),
                )
            }
            if let Some(icon) = badge {
                let side = || div().absolute().top_0().bottom_0().flex().items_center();
                cell = cell.child(
                    side().left(px(13.)).child(
                        div()
                            .size(px(36.))
                            .rounded(px(11.))
                            .bg(rgba((front << 8) | 23))
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(icon.size(px(21.)).text_color(rgb(if front == NAVY {
                                NAVY
                            } else {
                                material::LILAC
                            }))),
                    ),
                );
                if switch {
                    cell = cell.child(side().right_4().child(material::toggle(
                        if matches!(row.op, Some(Op::ToggleNav)) {
                            self.television
                        } else {
                            self.preferences.glass
                        },
                        front,
                    )));
                } else if row.op.is_some() {
                    cell = cell.child(side().right_3().child(material::chevron(front)));
                }
            }
            if let Some(op) = row.op {
                cell = cell
                    .cursor_pointer()
                    .when(!primary && !active, |d| d.hover(|s| s.bg(rgba(0xffffff16))))
                    .on_click(cx.listener(move |this, _, w, cx| {
                        #[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
                        if matches!(op, Op::Browser(_))
                            && (!w.is_window_active() || !w.visibility().is_visible())
                        {
                            return;
                        }
                        w.focus(&this.focus, cx);
                        this.selected = i;
                        this.settings_op(op.clone());
                        this.changed(cx);
                    }));
            }
            page = if let Some(heading) = row.section {
                page.child(
                    div()
                        .flex_none()
                        .flex()
                        .flex_col()
                        .gap_2()
                        .pt_2()
                        .child(
                            div()
                                .px_2()
                                .text_sm()
                                .font_weight(FontWeight::BOLD)
                                .child(heading),
                        )
                        .child(cell),
                )
            } else {
                page.child(cell)
            };
        }
        if self.settings.page == Page::Pair && self.settings.reviewing_browser() {
            return div()
                .id("browser-membership")
                .w_full()
                .flex()
                .flex_none()
                .justify_center()
                .child(page.w_full().max_w(px(540.)));
        }
        if self.settings.page == Page::Pair && !self.settings.pairing.view.pending {
            let split = stage.width >= 734.;
            let side = if split {
                (stage.width - 338.)
                    .min(stage.height - 142.)
                    .clamp(248., 820.)
            } else {
                stage.width.min(428.).min((stage.height * 0.36).max(218.))
            };
            // The two states occupy the same square and use exactly the same
            // viewBox, silhouette and wave strokes as mesh_connect::qr.
            let mut mark = div()
                .id("connect-fin")
                .relative()
                .flex_none()
                .size(px(side))
                .when(!self.settings.pairing.expanded, |d| {
                    let pigment = if self.settings.pairing.qr.is_some() {
                        SILVER
                    } else {
                        ink
                    };
                    d.child(crate::fin(side, pigment).absolute().left_0().top_0())
                });
            if let Some(qr) = &self.settings.pairing.qr {
                mark = mark
                    .cursor_pointer()
                    .child(
                        img(qr.clone())
                            .absolute()
                            .left_0()
                            .top_0()
                            .w(px(side))
                            .h(px(side))
                            .object_fit(ObjectFit::Contain),
                    )
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.settings_op(Op::ToggleQr);
                        this.changed(cx);
                    }));
            } else {
                mark = mark
                    .cursor_pointer()
                    .on_click(cx.listener(|this, _, _, cx| {
                        if !this.settings.pairing.view.issuing && !this.settings.pairing.preparing {
                            this.settings_op(Op::Issue);
                            this.changed(cx);
                        }
                    }));
            }
            return div()
                .id("connect-presentation")
                .flex()
                .flex_none()
                .gap_4()
                .items_center()
                .justify_center()
                .when(!split, |d| d.flex_col().justify_start())
                .when(split, |d| d.items_start())
                .child(mark)
                .child(
                    page.when(split, |p| p.flex_1().min_w_0().max_w(px(438.)))
                        .when(!split, |p| p.w_full()),
                );
        }
        if self.settings.page == Page::Overview {
            return div()
                .id("settings-overview")
                .flex()
                .justify_center()
                .flex_none()
                .w_full()
                .child(page.w_full().max_w(px(740.)));
        }
        page
    }
}

#[cfg(all(test, feature = "render-tests"))]
impl Settings {
    pub fn populate_fixture(&mut self) {
        self.page = Page::Config(0);
        self.draft = json!({"ServerName":"Bluefin","MetadataCountryCode":"US","PreferredMetadataLanguage":"English","EnableMetrics":false,"SaveMetadataHidden":true,"EnableGroupingIntoCollections":true,"EnableExternalContentInSuggestions":true,"EnableSlowResponseWarning":true,"MinResumePct":5,"MaxResumePct":90});
        self.original = self.draft.clone();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn saved_library_verification_is_independent_of_another_invitation() {
        for issuing in [false, true] {
            for pending in [false, true] {
                for receipt in [false, true] {
                    assert!(can_verify_linked_library(true, issuing, pending, receipt));
                    let ordinary = can_verify_linked_library(false, issuing, pending, receipt);
                    if issuing || (pending && !receipt) {
                        assert!(!ordinary);
                    } else {
                        assert!(ordinary);
                    }
                }
            }
        }
    }

    #[test]
    fn remote_is_independent_of_sources_and_returns_to_its_entry_point() {
        let mut settings = Settings::default();
        let rows = |s: &Settings| s.rows(false, false, false, RoomMode::Auto);
        assert!(rows(&settings).iter().any(|r| r.label == "Remote" && matches!(r.op, Some(Op::Remote))));
        settings.page = Page::Sources;
        assert!(rows(&settings).iter().all(|r| !matches!(r.op, Some(Op::Remote | Op::OpenRemote))));
        for (from_more, back) in [(true, "‹ More"), (false, "‹ Settings")] {
            settings.show_remote(from_more);
            assert_eq!(settings.title(), "Remote");
            assert_eq!(rows(&settings)[0].label, back);
            assert!(rows(&settings).iter().any(|r| matches!(r.op, Some(Op::OpenRemote))));
            settings.leave();
            assert!(settings.overview());
        }
    }

    #[cfg(not(target_family = "wasm"))]
    #[test]
    fn sharing_is_separate_from_device_pairing() {
        let mut s = Settings::default();
        s.page = Page::Pair;
        let peer = bluefin_universal::connect::LinkedPeer {
            endpoint_id: [1; 32],
            certificate_sha256: [2; 32],
        };
        s.pairing.view.share_scope = Some([3; 32]);
        s.pairing.view.linked_peers.push(peer);
        s.pairing.view.unshared.push(("192.0.2.1:4321".into(), peer));
        let rows = |s: &Settings| s.rows(false, false, false, RoomMode::Auto);
        let grants = |s: &Settings| rows(s).into_iter().filter_map(|r| match r.op {
            Some(Op::ShareLinked(scope, target, enabled)) => Some((scope, target, enabled)),
            _ => None,
        }).collect::<Vec<_>>();
        let own = rows(&s);
        assert!(own.iter().any(|r| r.label == "My device" && matches!(r.op, Some(Op::PairForAnother(false)))));
        assert!(own.iter().any(|r| r.label == "Another person" && matches!(r.op, Some(Op::PairForAnother(true)))));
        assert!(grants(&s).is_empty());
        s.pairing_for_another = true;
        let other = rows(&s);
        for name in ["Share access", "Movie libraries", "Music libraries", "Computers", "Private files"] {
            assert!(other.iter().any(|r| r.label == name && r.op.is_none()));
        }
        assert!(other.iter().any(|r| r.value.contains("Remote requires separate approval")));
        assert!(other.iter().any(|r| r.value == "Bluefin f818afd37a6d"));
        for text in other.iter().flat_map(|r| [&r.label, &r.value]) {
            assert!(!text.contains("192.0.2.1") && !text.contains("01010101"));
        }
        assert_eq!(grants(&s), vec![([3; 32], Some(peer), true)]);
        s.pairing.view.busy = true;
        assert!(grants(&s).is_empty());
        s.pairing.view.busy = false;
        s.pairing.view.pending = true;
        assert!(grants(&s).is_empty());
        s.pairing.view.pending = false;
        s.pairing.view.issuing = true;
        assert!(grants(&s).is_empty());
        s.pairing.view.issuing = false;
        s.pairing.view.linked_peers.clear();
        assert!(grants(&s).is_empty());
        s.pairing.view.linked_peers.push(peer);
        s.pairing.view.share_scope = None;
        assert!(grants(&s).is_empty());
        s.leave();
        assert!(!s.pairing_for_another);
    }

    #[test]
    fn pairing_preparation_can_be_cancelled_without_a_second_issue_or_claim() {
        let mut s = Settings::default();
        s.page = Page::Pair;
        s.pairing.view.busy = true;
        s.pairing.preparing = true;
        let rows = s.rows(false, false, false, RoomMode::Auto);
        assert!(matches!(rows[1].op, Some(Op::Hide)));
        assert!(!rows.iter().any(|r| matches!(
            r.op,
            Some(Op::Issue | Op::Claim | Op::Edit(Field::Code) | Op::ToggleQr)
        )));
        s.leave();
        assert!(!s.pairing.preparing);
    }

    #[test]
    fn room_settings_have_one_saved_choice_and_force_overrides_all_hints() {
        assert_eq!(RoomMode::parse(None), RoomMode::Auto);
        assert_eq!(RoomMode::parse(Some("bad")), RoomMode::Auto);
        let mut settings = Settings::default();
        for mode in RoomMode::MODES {
            assert_eq!(RoomMode::parse(Some(mode.key())), mode);
            settings.page = Page::Overview;
            let overview = settings.rows(false, false, true, mode);
            let row = overview
                .iter()
                .find(|r| matches!(r.op, Some(Op::Rooms)))
                .unwrap();
            assert_eq!(row.value, mode.label());
            settings.page = Page::Rooms;
            let options = settings.rows(true, true, false, mode);
            assert!(matches!(options[0].op, Some(Op::Back)));
            assert_eq!(options.len(), 4);
            let selected: Vec<_> = options.iter().filter(|r| r.label.contains('✓')).collect();
            assert_eq!(selected.len(), 1);
            assert!(matches!(selected[0].op, Some(Op::SelectRooms(m)) if m == mode));
        }
        assert!(RoomMode::On.use_rooms(|| unreachable!()));
        assert!(!RoomMode::Off.use_rooms(|| unreachable!()));
        for ready in [true, false] {
            assert_eq!(RoomMode::Auto.use_rooms(|| ready), ready);
        }
    }

    #[test]
    fn connect_first_and_manual_credentials_only_in_sources() {
        let mut s = Settings::default();
        for signed_in in [false, true] {
            let overview = s.rows(signed_in, false, false, RoomMode::Auto);
            assert!(matches!(overview[0].op, Some(Op::Pair)));
            assert!(matches!(overview[1].op, Some(Op::Sources)));
            assert!(overview.iter().any(|row| row.label == "Remote" && matches!(row.op, Some(Op::Remote))));
            assert!(
                !overview
                    .iter()
                    .any(|row| matches!(row.op, Some(Op::Login | Op::Edit(_))))
            );
        }
        s.page = Page::Pair;
        let pair = s.rows(false, true, false, RoomMode::Auto);
        assert!(
            pair.iter()
                .any(|r| matches!(r.op, Some(Op::Edit(Field::Code))))
        );
        assert!(pair.iter().any(|r| matches!(r.op, Some(Op::Issue))));
        assert!(!pair.iter().any(|r| matches!(
            r.op,
            Some(Op::Login | Op::Edit(Field::Name | Field::Password | Field::Address))
        )));
        s.page = Page::Sources;
        assert!(
            s.rows(false, false, false, RoomMode::Auto)
                .iter()
                .any(|r| matches!(r.op, Some(Op::Login)))
        );
        s.field = Some(Field::Code);
        assert_eq!(s.input_mask("ab12-cd34"), "AB12-CD34");
        assert!(!s.input_mask("mesh-connect://invite/TEST").contains("TEST"));
        s.password = Zeroizing::new("secret".into());
        s.field = Some(Field::Password);
        assert_eq!(s.input_mask("secret"), "••••••");
        s.leave();
        assert!(s.password.is_empty());
        assert!(s.field.is_none());
    }
    #[test]
    fn roles_and_credential_visibility() {
        let mut model = Settings::default();
        model.page = Page::Server;
        assert!(
            !model
                .rows(true, false, false, RoomMode::Auto)
                .iter()
                .any(|r| matches!(r.op, Some(Op::Open(_))))
        );
        model.admin = true;
        assert_eq!(
            model
                .rows(true, false, false, RoomMode::Auto)
                .iter()
                .filter(|r| matches!(r.op, Some(Op::Open(_))))
                .count(),
            GROUPS.len()
        );
        model.page = Page::Config(0);
        model.draft = json!({"ServerName":"Bluefin","CertificatePassword":"hidden","ApiKey":"hidden","EnableRemoteAccess":true});
        let rows = model.rows(true, false, false, RoomMode::Auto);
        assert!(
            !rows
                .iter()
                .any(|r| r.value == "hidden" || r.label == "Enable Remote Access")
        );
        assert!(parse(&json!(2), "3.5").is_err());
        assert!(parse(&json!(2), "-3").is_err());
        assert_eq!(parse(&json!(2), "6"), Ok(json!(6)));
    }

    #[cfg(not(target_family = "wasm"))]
    #[test]
    #[ignore = "requires a fresh isolated Bluefin runtime and disposable test library"]
    fn local_runtime_round_trip() {
        use bluefin_universal::catalog;
        use std::time::Duration;
        let base = instance::origin().expect("The test requires the desktop launcher");
        let media = std::env::var("QA_MEDIA_DIR").unwrap();
        assert!(
            std::path::Path::new(&media)
                .join("Bluefin Fixture (2025).mp4")
                .is_file()
        );
        crate::announce_device();
        tokio::runtime::Runtime::new().unwrap().block_on(async {
            tokio::time::sleep(Duration::from_millis(200)).await;
            assert!(matches!(
                probe(&base).await.unwrap(),
                Change::Probe(_, true)
            ));
            let pass = Zeroizing::new(uuid::Uuid::new_v4().to_string());
            let Change::SignedIn(s, _, true) =
                sign_in(base.clone(), "BluefinQA".into(), pass.clone(), true)
                    .await
                    .unwrap()
            else {
                panic!("administrator unavailable")
            };
            assert!(matches!(
                probe(&base).await.unwrap(),
                Change::Probe(_, false)
            ));
            let mut data = request(&s, "GET", GROUPS[0].1, &[], None).await.unwrap();
            let original = data.clone();
            data["ServerName"] = json!("Bluefin QA");
            let Change::Document(_, saved) =
                save(&s, 0, original.clone(), data.clone()).await.unwrap()
            else {
                panic!("configuration not persisted")
            };
            assert_eq!(saved["ServerName"], "Bluefin QA");
            assert!(save(&s, 0, original, data).await.is_err());
            for (_, path) in GROUPS.iter().skip(1).chain(INVENTORY.iter()) {
                request(&s, "GET", path, &[], None)
                    .await
                    .unwrap_or_else(|e| panic!("{path} {e}"));
            }
            request(
                &s,
                "POST",
                "Library/VirtualFolders",
                &[
                    ("name", "Fixtures".into()),
                    ("collectionType", "movies".into()),
                    ("paths", media),
                    ("refreshLibrary", "true".into()),
                ],
                None,
            )
            .await
            .unwrap();
            let req = catalog::Request::items(s.user, "Movie", None);
            let mut movie = None;
            for _ in 0..60 {
                let result = catalog::page(&s, &req, 0).await.unwrap();
                if let Some(found) = result
                    .items
                    .into_iter()
                    .find(|t| t.name.contains("Bluefin Fixture"))
                {
                    movie = Some(found);
                    break;
                }
                tokio::time::sleep(Duration::from_millis(500)).await;
            }
            let item = movie.expect("library scan");
            let results = catalog::search(&s, "Bluefin Fixture", &Default::default())
                .await
                .unwrap();
            assert!(
                results
                    .shelves
                    .iter()
                    .flat_map(|p| &p.page.items)
                    .any(|t| t.id == item.id)
            );
            if std::env::var_os("QA_DECODE_MEDIA").is_some() {
                use bluefin_universal::service::{Command, Service};
                let p = Service::start(s.clone(), false, None);
                p.send(Command::Play(
                    Box::new(item.clone()),
                    Default::default(),
                    None,
                ));
                let mut decoded = false;
                for _ in 0..300 {
                    if let Some(frame) = p.frame() {
                        assert!(frame.size[0] > 0 && frame.size[1] > 0);
                        assert_eq!(
                            frame.rgba.len(),
                            frame.size[0] as usize * frame.size[1] as usize * 4
                        );
                        decoded = true;
                        break;
                    }
                    if p.snapshot().finished {
                        break;
                    }
                    tokio::time::sleep(Duration::from_millis(60)).await;
                }
                let status = p.snapshot();
                let ack = p.park();
                assert!(decoded, "No movie frame decoded. {}", status.message);
                ack.recv_timeout(Duration::from_secs(12)).unwrap().unwrap();
            }
            let plan = bluefin_universal::playback::negotiate(
                &s,
                item,
                Default::default(),
                bluefin_universal::playback::Platform::Native,
            )
            .await
            .unwrap();
            bluefin_universal::playback::release(&s, &plan)
                .await
                .unwrap();
            request(&s, "POST", "Sessions/Logout", &[], None)
                .await
                .unwrap();
            assert!(request(&s, "GET", "Users/Me", &[], None).await.is_err());
            let again = protocol::login(base, "BluefinQA".into(), pass.to_string())
                .await
                .unwrap();
            request(&again, "POST", "Sessions/Logout", &[], None)
                .await
                .unwrap();
        });
    }
}
