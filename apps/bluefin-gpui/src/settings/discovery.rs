//! Desktop administrators and the server-hosted dashboard can configure Seerr.
//! Paired viewers use the grants issued by that server.
use super::*;

#[cfg(any(
    test,
    feature = "web-admin",
    target_os = "linux",
    target_os = "macos",
    target_os = "windows"
))]
mod config;
#[cfg(any(
    test,
    feature = "web-admin",
    target_os = "linux",
    target_os = "macos",
    target_os = "windows"
))]
mod editor;
#[cfg(any(
    test,
    feature = "web-admin",
    target_os = "linux",
    target_os = "macos",
    target_os = "windows"
))]
pub(super) use editor::Input;

#[derive(Clone, Copy)]
pub(super) enum Action {
    OpenWeb,
    Dashboard,
    #[cfg(any(
        test,
        feature = "web-admin",
        target_os = "linux",
        target_os = "macos",
        target_os = "windows"
    ))]
    Manage(editor::Command),
}

#[derive(Default, Clone)]
enum Owner {
    #[default]
    Guest,
    Attached,
    Library(Session, bool),
}

#[derive(Default, PartialEq, Eq, Debug)]
enum Access {
    #[default]
    Unknown,
    Off,
    Search,
    Requests,
}

impl Access {
    fn read(value: &Value) -> Self {
        match (value["search"].as_bool(), value["requests"].as_bool()) {
            (Some(true), Some(true)) => Self::Requests,
            (Some(true), Some(false)) => Self::Search,
            (Some(false), _) => Self::Off,
            _ => Self::Unknown,
        }
    }

    fn label(&self) -> &'static str {
        match self {
            Self::Unknown => "Couldn’t verify access",
            Self::Off => "Unavailable for this account",
            Self::Search => "Search only",
            Self::Requests => "Search and requests",
        }
    }
}

impl Owner {
    fn same(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Guest, Self::Guest) | (Self::Attached, Self::Attached) => true,
            (Self::Library(a, admin), Self::Library(b, other_admin)) => {
                admin == other_admin && a.user == b.user && a.base == b.base && a.token == b.token
            }
            _ => false,
        }
    }

    async fn access(&self) -> Access {
        match self {
            Self::Library(s, _) => match request(s, "GET", "Bluefin/Capabilities", &[], None).await
            {
                Ok(value) if value["protocolVersion"] == 1 => {
                    if value["discovery"].is_null() {
                        Access::Off
                    } else {
                        Access::read(&value["discovery"])
                    }
                }
                Ok(_) => Access::Off,
                Err(_) => Access::Unknown,
            },
            Self::Attached => attached::request(json!({"op":"discoveryAccess"}))
                .await
                .map_or(Access::Unknown, |v| Access::read(&v)),
            Self::Guest => Access::Off,
        }
    }

    // Rebuild from the signed-in library, never a caller-supplied destination.
    // A paired identity is not a routable HTTPS address. Do not export it.
    fn handoff(&self, action: Action) -> Option<Url> {
        let Self::Library(s, true) = self else {
            return None;
        };
        if mesh::is_mesh(&s.token) || protocol::server(s.base.as_str()).ok()? != s.base {
            return None;
        }
        let mut url = protocol::api_url(&s.base, "web/", &[]).ok()?;
        if matches!(action, Action::OpenWeb) {
            url = url.join("bluefin/gpui/").ok()?;
            url.set_fragment(Some("discovery"));
        }
        Some(url)
    }
}

#[cfg(target_family = "wasm")]
pub(super) fn web_entry() -> bool {
    !pairing::native_handoff()
        && instance::origin().is_some()
        && web_sys::window()
            .and_then(|w| w.location().hash().ok())
            .as_deref()
            == Some("#discovery")
}

enum Reply {
    Access(Access),
    #[cfg(any(
        test,
        feature = "web-admin",
        target_os = "linux",
        target_os = "macos",
        target_os = "windows"
    ))]
    Editor(Box<editor::Editor>, Access, bool),
}

#[derive(Default)]
pub(super) struct Panel {
    owner: Owner,
    access: Access,
    pending: Option<Job<Reply>>,
    progress: &'static str,
    open_web: Option<Action>,
    pub(super) scroll: ScrollHandle,
    #[cfg(any(
        test,
        feature = "web-admin",
        target_os = "linux",
        target_os = "macos",
        target_os = "windows"
    ))]
    editor: Option<Box<editor::Editor>>,
}

impl Panel {
    fn new(owner: Owner) -> Self {
        let pending = (!matches!(owner, Owner::Guest)).then(|| {
            let source = owner.clone();
            instance::run(async move { Ok(Reply::Access(source.access().await)) })
        });
        Self {
            owner,
            pending,
            progress: "Checking catalog access…",
            ..Self::default()
        }
    }

    pub(super) fn back_label(&self) -> &'static str {
        #[cfg(any(
            test,
            feature = "web-admin",
            target_os = "linux",
            target_os = "macos",
            target_os = "windows"
        ))]
        if let Some(editor) = &self.editor {
            return editor.back_label();
        }
        "‹ Sources"
    }

    pub(super) fn back(&mut self) -> bool {
        #[cfg(any(
            test,
            feature = "web-admin",
            target_os = "linux",
            target_os = "macos",
            target_os = "windows"
        ))]
        if let Some(editor) = &mut self.editor {
            if !editor.back() {
                self.editor = None;
            }
            return true;
        }
        false
    }

    pub(super) fn rows(&self, rows: &mut Vec<Row>) {
        #[cfg(all(target_family = "wasm", feature = "static-site"))]
        let website = || Row::action(
            "Request website",
            "Open titles on an external site",
            Op::RequestWebsite,
        );
        if matches!(self.owner, Owner::Guest) {
            rows.push(Row::text("Catalog access", "Connect a library to check access"));
            rows.push(Row::text(
                "In-app requests",
                if cfg!(all(target_family = "wasm", feature = "static-site")) {
                    "Your library needs a request service. A request website opens separately."
                } else {
                    "Connect a library with Seerr enabled"
                },
            ));
            #[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
            rows.push(Row::action(
                "Set up Seerr",
                "Sign in to Bluefin as administrator",
                Op::Login,
            ));
            if !pairing::native_handoff() && instance::origin().is_some() {
                rows.push(Row::action("Sign in to this server", "", Op::LocalLogin));
            }
            rows.push(Row::action("Bluefin Connect", "Link a library", Op::Pair));
            #[cfg(all(target_family = "wasm", feature = "static-site"))]
            rows.push(website());
            return;
        }
        if self.pending.is_some() {
            rows.push(Row::text(self.progress, ""));
            return;
        }
        #[cfg(any(
            test,
            feature = "web-admin",
            target_os = "linux",
            target_os = "macos",
            target_os = "windows"
        ))]
        if let Some(editor) = &self.editor {
            editor.rows(rows);
            return;
        }
        rows.push(Row::text("Your catalog access", self.access.label()));
        rows.push(Row::action("Refresh access", "", Op::Discovery));
        #[cfg(all(target_family = "wasm", feature = "static-site"))]
        rows.push(website());
        rows.push(Row::text(
            "Only request media you’re authorized to obtain.",
            "",
        ));
        rows.push(Row::text(
            if cfg!(all(target_family = "wasm", feature = "static-site")) { "The connected library handles approvals and downloads." } else { "Your library handles approvals. Configure optional Radarr and Sonarr services in Seerr." },
            "",
        ));
        #[cfg(any(
            test,
            feature = "web-admin",
            target_os = "linux",
            target_os = "macos",
            target_os = "windows"
        ))]
        if self.owner.administrator().is_some() {
            rows.push(editor::manage_row());
            return;
        }
        if let Owner::Library(session, true) = &self.owner
            && self.owner.handoff(Action::Dashboard).is_some()
        {
            if instance::origin().as_ref() != Some(&session.base) {
                rows.push(Row::action(
                    "Open server settings ↗",
                    "Sign in through your browser",
                    Op::Connection(Action::OpenWeb),
                ));
            }
            rows.push(Row::action(
                "Open web dashboard ↗",
                "BluefinDiscovery",
                Op::Connection(Action::Dashboard),
            ));
        } else {
            #[cfg(not(all(target_family = "wasm", feature = "static-site")))]
            rows.push(Row::text("Set up Seerr on Bluefin desktop or the library’s web dashboard. Sign in as an administrator and open Search & requests.", ""));
        }
    }
}

impl Bluefin {
    fn discovery_owner(&self) -> Owner {
        if attached::available() && self.attached.connected {
            Owner::Attached
        } else if let Some(session) = &self.library.session {
            Owner::Library(session.clone(), self.settings.admin)
        } else {
            Owner::Guest
        }
    }

    pub(super) fn open_discovery(&mut self) {
        self.settings.discovery = Panel::new(self.discovery_owner());
        self.settings.page = Page::Discovery;
        self.selected = 0;
        self.reset_scroll();
    }

    pub(super) fn discovery_action(&mut self, action: Action) {
        if self.settings.page != Page::Discovery
            || !self.settings.discovery.owner.same(&self.discovery_owner())
            || self.settings.discovery.pending.is_some()
        {
            return;
        }
        match action {
            Action::OpenWeb | Action::Dashboard => self.settings.discovery.open_web = Some(action),
            #[cfg(any(
                test,
                feature = "web-admin",
                target_os = "linux",
                target_os = "macos",
                target_os = "windows"
            ))]
            Action::Manage(command) => {
                match self.settings.discovery.manage(command) {
                    Ok(false) => return,
                    Ok(true) => (),
                    Err(error) => self.settings.note = error.into(),
                }
                self.selected = 0;
                self.settings.discovery.scroll = ScrollHandle::new();
            }
        }
    }

    pub(super) fn discovery_tick(&mut self, cx: &mut Context<Self>) {
        if !self.settings.discovery.owner.same(&self.discovery_owner()) {
            self.finish_field(false);
            self.settings.leave();
            self.open_discovery();
        }
        let panel = &mut self.settings.discovery;
        if let Some(action) = panel.open_web.take()
            && let Some(url) = panel.owner.handoff(action)
        {
            cx.open_url(url.as_str());
        }
        let Some(job) = &mut panel.pending else {
            return;
        };
        job.notify_on_completion(cx);
        let Some(result) = job.poll() else { return };
        panel.pending = None;
        match result {
            Ok(Reply::Access(access)) => panel.access = access,
            #[cfg(any(
                test,
                feature = "web-admin",
                target_os = "linux",
                target_os = "macos",
                target_os = "windows"
            ))]
            Ok(Reply::Editor(editor, access, saved)) => {
                panel.editor = Some(editor);
                panel.access = access;
                if saved {
                    self.settings.note = format!("Saved on this server. {}", panel.access.label());
                }
            }
            Err(message) => self.settings.note = message,
        }
        self.selected = 0;
        panel.scroll = ScrollHandle::new();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn owner(base: &str, admin: bool, token: &str) -> Owner {
        Owner::Library(
            Session {
                base: Url::parse(base).unwrap(),
                user: uuid::Uuid::from_u128(1),
                token: token.to_owned(),
            },
            admin,
        )
    }

    #[test]
    fn handoff_is_an_admin_only_same_server_link_without_session_data() {
        let base = "https://library.example/media/";
        let admin = owner(base, true, "fixture-session");
        assert_eq!(
            admin.handoff(Action::OpenWeb).unwrap().as_str(),
            "https://library.example/media/web/bluefin/gpui/#discovery"
        );
        assert_eq!(
            admin.handoff(Action::Dashboard).unwrap().as_str(),
            "https://library.example/media/web/"
        );
        assert!(!admin.same(&owner(base, false, "fixture-session")));
        assert!(!admin.same(&owner(base, true, "another-session")));
        for other in [
            owner(base, false, "fixture-session"),
            owner(base, true, "bluefin-mesh-v1:fixture"),
            owner("https://user@library.example/", true, "fixture-session"),
            owner("https://library.example/?session", true, "fixture-session"),
            owner("http://127.0.0.1:1234/", true, "fixture-session"),
            Owner::Attached,
            Owner::Guest,
        ] {
            assert!(other.handoff(Action::OpenWeb).is_none());
            assert!(other.handoff(Action::Dashboard).is_none());
            let mut panel = Panel {
                owner: other,
                ..Panel::default()
            };
            let mut rows = Vec::new();
            panel.rows(&mut rows);
            assert!(
                !rows
                    .iter()
                    .any(|r| matches!(r.op, Some(Op::Connection(_) | Op::Edit(_))))
            );
            assert!(panel.manage(editor::Command::Load).is_err());
        }
    }

    #[test]
    fn access_never_infers_permissions_from_administrator_or_request_flags() {
        assert_eq!(
            Access::read(&json!({"search":true, "requests":true})),
            Access::Requests
        );
        assert_eq!(
            Access::read(&json!({"search":true, "requests":false})),
            Access::Search
        );
        assert_eq!(
            Access::read(&json!({"search":false, "requests":true})),
            Access::Off
        );
        assert_eq!(
            Access::read(&json!({"administrator":true,"requests":true})),
            Access::Unknown
        );
        assert_eq!(
            Access::read(&json!({"search":"yes","requests":true})),
            Access::Unknown
        );
    }
}
