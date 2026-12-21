//! Explicit administrator edits are always scoped to the signed-in server.
use super::{
    config::{self, Accounts, Config, Grant},
    *,
};
use uuid::Uuid;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(in crate::settings) enum Input {
    Address,
    Key,
    Account,
}

#[derive(Clone, Copy)]
pub(in crate::settings) enum Command {
    Load,
    Enabled,
    Clients,
    LocalHttp,
    RemoveKey,
    UndoKey,
    Choose,
    Account(Uuid),
    Search,
    Requests,
    Apply,
    Remove,
    Review,
    Confirm,
}

enum Mode {
    Main,
    Choose,
    Account(Grant),
    Review,
}

pub(super) struct Editor {
    saved: Config,
    draft: Config,
    users: Accounts,
    key: Zeroizing<String>,
    clear: bool,
    mode: Mode,
}

const STALE: &str = "Reload settings to review the current connection.";
const ID_REQUIRED: &str = "Enter the existing service account ID, from 1 to 2147483647.";

fn button(title: &str, value: &str, action: Command) -> Row {
    Row::action(title, value, Op::Connection(Action::Manage(action)))
}

fn field(title: &str, value: &str, input: Input) -> Row {
    Row::action(title, value, Op::Edit(Field::Connection(input)))
}

fn on(enabled: bool) -> &'static str {
    if enabled { "On" } else { "Off" }
}

pub(super) fn manage_row() -> Row {
    button("Set up Seerr", "Administrator", Command::Load)
}

impl Owner {
    pub(super) fn administrator(&self) -> Option<&Session> {
        #[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
        {
            self.desktop_administrator(instance::origin().as_ref())
        }
        #[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
        self.administrator_at(instance::origin().as_ref())
    }

    #[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
    fn desktop_administrator(&self, launcher: Option<&Url>) -> Option<&Session> {
        let Self::Library(s, true) = self else {
            return None;
        };
        // Only the launcher can vouch for its own local HTTP endpoint.
        let local = launcher == Some(&s.base)
            && instance::local_origin(s.base.as_str()).as_ref() == Some(&s.base);
        let direct = protocol::server(s.base.as_str()).as_ref().ok() == Some(&s.base);
        (!mesh::is_mesh(&s.token) && (local || direct)).then_some(s)
    }

    #[cfg(any(test, target_family = "wasm"))]
    fn administrator_at(&self, origin: Option<&Url>) -> Option<&Session> {
        let Self::Library(s, true) = self else {
            return None;
        };
        (!pairing::native_handoff()
            && !mesh::is_mesh(&s.token)
            && s.base.scheme() == "https"
            && origin == Some(&s.base))
        .then_some(s)
    }
}

impl Panel {
    pub(in crate::settings) fn value(&self, input: Input) -> String {
        let Some(editor) = &self.editor else {
            return String::new();
        };
        match (&editor.mode, input) {
            (Mode::Main, Input::Address) => editor.draft.address.clone(),
            (Mode::Account(g), Input::Account) if g.account > 0 => g.account.to_string(),
            // Never put a credential back into the shared input buffer.
            _ => String::new(),
        }
    }

    pub(in crate::settings) fn finish(
        &mut self,
        input: Input,
        value: String,
    ) -> Result<(), &'static str> {
        let value = Zeroizing::new(value);
        self.editor.as_mut().ok_or(STALE)?.finish(input, value)
    }

    // Returning true starts a new page, with focus and scroll at the top.
    pub(super) fn manage(&mut self, command: Command) -> Result<bool, &'static str> {
        let session = self.owner.administrator().ok_or(STALE)?;
        match command {
            Command::Load => {
                self.editor = None;
                self.progress = "Loading connection and accounts…";
                let session = session.clone();
                let owner = self.owner.clone();
                self.pending = Some(instance::run(async move {
                    let (config, users) = Config::load(&session).await?;
                    let editor = Box::new(Editor::new(config, users));
                    Ok(Reply::Editor(editor, owner.access().await, false))
                }));
            }
            Command::Confirm => {
                let editor = self.editor.as_ref().ok_or(STALE)?;
                if !matches!(editor.mode, Mode::Review) {
                    return Err(STALE);
                }
                editor.validate()?;
                // Move the entire draft out. Failed or interrupted writes
                // require a fresh GET, never an automatic second PUT.
                let editor = self.editor.take().ok_or(STALE)?;
                self.progress = "Saving changes on this server…";
                self.access = Access::Unknown;
                let session = session.clone();
                let owner = self.owner.clone();
                self.pending = Some(instance::run(async move {
                    let config = editor
                        .draft
                        .save(&session, editor.key, editor.clear)
                        .await?;
                    let editor = Box::new(Editor::new(config, editor.users));
                    Ok(Reply::Editor(editor, owner.access().await, true))
                }));
            }
            other => return self.editor.as_mut().ok_or(STALE)?.act(other),
        }
        Ok(true)
    }
}

impl Editor {
    fn new(config: Config, users: Accounts) -> Self {
        Self {
            draft: config.clone(),
            saved: config,
            users,
            key: Zeroizing::default(),
            clear: false,
            mode: Mode::Main,
        }
    }

    fn dirty(&self) -> bool {
        self.saved != self.draft || !self.key.is_empty()
    }

    fn reset_key(&mut self) {
        self.key.zeroize();
        self.clear = false;
        self.draft.credential = self.saved.credential;
    }

    fn validate(&self) -> Result<(), &'static str> {
        if !self.dirty() {
            return Err("There are no changes to save.");
        }
        if self.saved.credential
            && self.saved.address != self.draft.address
            && self.key.is_empty()
            && !self.clear
        {
            return Err(
                "Enter a new key for this address, or remove the saved key. The old key stays with its original address.",
            );
        }
        self.draft.validate()
    }

    fn finish(&mut self, input: Input, value: Zeroizing<String>) -> Result<(), &'static str> {
        match (&mut self.mode, input) {
            (Mode::Main, Input::Address) => {
                let address = value.trim();
                // Allow entering a private address before turning HTTP on.
                // Enforce the actual switch at review and again at save.
                config::address(address, true, self.draft.session)?;
                if address != self.draft.address {
                    self.reset_key();
                    self.draft.address = address.to_owned();
                }
            }
            (Mode::Main, Input::Key) if !self.draft.session => {
                self.reset_key();
                if !value.is_empty() {
                    if !(8..=512).contains(&value.len())
                        || !value.bytes().all(|b| b.is_ascii_graphic())
                    {
                        return Err(
                            "Enter a key of 8 to 512 printable ASCII characters without spaces.",
                        );
                    }
                    if self.draft.address.is_empty() {
                        return Err("Enter the service address before entering a key.");
                    }
                    self.key = value;
                    self.draft.credential = true;
                }
            }
            (Mode::Account(g), Input::Account) => {
                g.account = value
                    .trim()
                    .parse::<u32>()
                    .ok()
                    .filter(|id| (1..=i32::MAX as u32).contains(id))
                    .ok_or(ID_REQUIRED)?;
            }
            _ => return Err(STALE),
        }
        Ok(())
    }

    fn act(&mut self, command: Command) -> Result<bool, &'static str> {
        let draft = &mut self.draft;
        match (&mut self.mode, command) {
            (Mode::Main, Command::Enabled) => draft.enabled = !draft.enabled,
            (Mode::Main, Command::Clients) => draft.clients = !draft.clients,
            (Mode::Main, Command::LocalHttp) => draft.local_http = !draft.local_http,
            (Mode::Main, Command::RemoveKey) if self.saved.credential => {
                self.key.zeroize();
                self.clear = true;
                draft.credential = false;
            }
            (Mode::Main, Command::UndoKey) => self.reset_key(),
            (Mode::Account(g), Command::Search) => {
                g.search = !g.search;
                g.requests &= g.search;
            }
            (Mode::Account(g), Command::Requests) if g.search => g.requests = !g.requests,
            (Mode::Main, Command::Choose) if draft.grants.len() < config::LIMIT => {
                self.mode = Mode::Choose;
                return Ok(true);
            }
            (Mode::Choose, Command::Account(user))
                if self.users.contains_key(&user)
                    && !draft.grants.iter().any(|g| g.user == user) =>
            {
                self.mode = Mode::Account(Grant {
                    user,
                    account: 0,
                    search: false,
                    requests: false,
                });
                return Ok(true);
            }
            (Mode::Main, Command::Account(user)) => {
                let grant = draft.grants.iter().find(|g| g.user == user).ok_or(STALE)?;
                self.mode = Mode::Account(grant.clone());
                return Ok(true);
            }
            (Mode::Account(g), Command::Apply) => {
                if g.account == 0 {
                    return Err(ID_REQUIRED);
                }
                if let Some(existing) = draft.grants.iter_mut().find(|v| v.user == g.user) {
                    *existing = g.clone();
                } else {
                    draft.grants.push(g.clone());
                }
                self.mode = Mode::Main;
                return Ok(true);
            }
            (Mode::Account(g), Command::Remove) => {
                draft.grants.retain(|v| v.user != g.user);
                self.mode = Mode::Main;
                return Ok(true);
            }
            (Mode::Main, Command::Review) => {
                self.validate()?;
                self.mode = Mode::Review;
                return Ok(true);
            }
            _ => return Err(STALE),
        }
        Ok(false)
    }

    pub(super) fn back(&mut self) -> bool {
        !matches!(std::mem::replace(&mut self.mode, Mode::Main), Mode::Main)
    }

    pub(super) fn back_label(&self) -> &'static str {
        match self.mode {
            Mode::Main if self.dirty() => "‹ Discard changes",
            Mode::Main => "‹ Search & requests",
            Mode::Review => "‹ Continue editing",
            _ => "‹ Cancel",
        }
    }

    fn credential(&self) -> &'static str {
        if self.draft.session {
            "Viewer session"
        } else if self.clear {
            "Remove saved key"
        } else if !self.key.is_empty() {
            "Save new key"
        } else if self.saved.credential {
            "Leave blank to keep the saved key"
        } else {
            "No key saved"
        }
    }

    fn account(&self, id: Uuid) -> String {
        self.users
            .get(&id)
            .cloned()
            .unwrap_or_else(|| format!("Unavailable account · {id}"))
    }

    pub(super) fn rows(&self, rows: &mut Vec<Row>) {
        let draft = &self.draft;
        match &self.mode {
            Mode::Main => {
                rows.push(Row::text(
                    "Seerr",
                    &format!(
                        "{} · Revision {}",
                        on(self.saved.enabled),
                        self.saved.revision
                    ),
                ));
                rows.push(Row::text("Configure Radarr and Sonarr in Seerr under Settings → Services. Map each viewer to their Seerr account below.", ""));
                rows.push(button(
                    "Enable connection",
                    on(draft.enabled),
                    Command::Enabled,
                ));
                rows.push(button(
                    "Offer in client apps",
                    on(draft.clients),
                    Command::Clients,
                ));
                rows.push(field(
                    "Seerr service address",
                    if draft.address.is_empty() {
                        "https://"
                    } else {
                        &draft.address
                    },
                    Input::Address,
                ));
                rows.push(button(
                    "Allow HTTP to private IPs",
                    on(draft.local_http),
                    Command::LocalHttp,
                ));
                if draft.session {
                    rows.push(Row::text("Authentication", self.credential()));
                } else {
                    rows.push(field("New service API key", self.credential(), Input::Key));
                    if self.clear || !self.key.is_empty() {
                        rows.push(button("Undo key change", "", Command::UndoKey));
                    } else if self.saved.credential {
                        rows.push(button("Remove saved key", "", Command::RemoveKey));
                    }
                }
                if self.dirty() {
                    rows.push(button("Review changes", "", Command::Review));
                }
                rows.push(button(
                    "Reload from server",
                    if self.dirty() { "Discard changes" } else { "" },
                    Command::Load,
                ));
                rows.push(Row::text(
                    "Connected accounts",
                    "Access is off until granted",
                ));
                if draft.grants.len() < config::LIMIT
                    && self
                        .users
                        .keys()
                        .any(|id| !draft.grants.iter().any(|g| g.user == *id))
                {
                    rows.push(button("Add account", "", Command::Choose));
                }
                for g in &draft.grants {
                    rows.push(button(
                        &self.account(g.user),
                        &g.label(),
                        Command::Account(g.user),
                    ));
                }
            }
            Mode::Choose => {
                rows.push(Row::text("Choose a bluefin account", ""));
                for (id, name) in &self.users {
                    if !draft.grants.iter().any(|g| g.user == *id) {
                        rows.push(button(name, "", Command::Account(*id)));
                    }
                }
            }
            Mode::Account(g) => {
                rows.push(Row::text(&self.account(g.user), "bluefin account"));
                rows.push(field(
                    "Existing service account ID",
                    &g.account_label(),
                    Input::Account,
                ));
                rows.push(button("Search", on(g.search), Command::Search));
                if g.search {
                    rows.push(button("Requests", on(g.requests), Command::Requests));
                } else {
                    rows.push(Row::text("Requests", "Requires search"));
                }
                rows.push(button("Apply to draft", "", Command::Apply));
                if draft.grants.iter().any(|v| v.user == g.user) {
                    rows.push(button("Remove access", "", Command::Remove));
                }
            }
            Mode::Review => {
                rows.push(Row::text("Review changes", "Applies to this server"));
                rows.push(Row::text("Connection", on(draft.enabled)));
                rows.push(Row::text("Client access", on(draft.clients)));
                rows.push(Row::text("Service address", &draft.address));
                rows.push(Row::text(
                    "Authentication",
                    if self.saved.credential && !self.clear && self.key.is_empty() {
                        "Keep saved key"
                    } else {
                        self.credential()
                    },
                ));
                if draft.local_http {
                    rows.push(Row::text(
                        "Private HTTP allowed",
                        "Traffic may be unencrypted",
                    ));
                }
                for grant in &draft.grants {
                    rows.push(Row::text(&self.account(grant.user), &grant.label()));
                }
                for old in &self.saved.grants {
                    if !draft.grants.iter().any(|g| g.user == old.user) {
                        rows.push(Row::text(&self.account(old.user), "Remove access"));
                    }
                }
                rows.push(Row::text("Connect only services and accounts you’re authorized to use. Existing permissions, quotas and approvals still apply.", ""));
                rows.push(button(
                    "Confirm and save",
                    "Apply immediately",
                    Command::Confirm,
                ));
            }
        }
    }
}

impl Grant {
    fn account_label(&self) -> String {
        if self.account == 0 {
            "Enter ID".into()
        } else {
            self.account.to_string()
        }
    }

    fn label(&self) -> String {
        let access = if self.requests {
            "Search and requests"
        } else if self.search {
            "Search"
        } else {
            "Off"
        };
        format!("ID {} · {access}", self.account)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn existing() -> Editor {
        Editor::new(
            Config {
                revision: 5,
                enabled: true,
                clients: true,
                address: "https://catalog.example".into(),
                local_http: false,
                credential: true,
                session: false,
                grants: vec![Grant {
                    user: Uuid::from_u128(1),
                    account: 42,
                    search: true,
                    requests: true,
                }],
            },
            Accounts::from([(Uuid::from_u128(2), "Other account".into())]),
        )
    }

    #[test]
    fn administrator_requires_the_hosting_library_and_an_https_session() {
        let origin = Url::parse("https://library.example/media/").unwrap();
        let session = Session {
            base: origin.clone(),
            user: Uuid::from_u128(3),
            token: Uuid::new_v4().to_string(),
        };
        let admin = Owner::Library(session.clone(), true);
        assert!(admin.administrator_at(Some(&origin)).is_some());
        assert!(admin.administrator_at(None).is_none());
        assert!(
            admin
                .administrator_at(Some(&origin.join("/").unwrap()))
                .is_none()
        );
        assert!(
            Owner::Library(session, false)
                .administrator_at(Some(&origin))
                .is_none()
        );
    }

    #[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
    #[test]
    fn desktop_requires_an_admin_and_a_direct_server_or_exact_launcher() {
        let mut session = Session {
            base: Url::parse("https://library.example/").unwrap(),
            user: Uuid::from_u128(3),
            token: Uuid::new_v4().to_string(),
        };
        assert!(
            Owner::Library(session.clone(), true)
                .desktop_administrator(None)
                .is_some()
        );
        assert!(
            Owner::Library(session.clone(), false)
                .desktop_administrator(None)
                .is_none()
        );
        let launcher = Url::parse("http://127.0.0.1:8201/").unwrap();
        session.base = launcher.clone();
        assert!(
            Owner::Library(session.clone(), true)
                .desktop_administrator(None)
                .is_none()
        );
        assert!(
            Owner::Library(session.clone(), true)
                .desktop_administrator(Some(&launcher))
                .is_some()
        );
        session.base = Url::parse("http://127.0.0.1:8202/").unwrap();
        assert!(
            Owner::Library(session, true)
                .desktop_administrator(Some(&launcher))
                .is_none()
        );
    }

    #[cfg(feature = "render-tests")]
    #[test]
    fn keyboard_scrolls_to_confirmation_and_leaving_clears_input() {
        let mut app = gpui::HeadlessAppContext::new(gpui_platform::bench_text_system());
        let window = app
            .open_window(size(px(390.), px(520.)), |w, cx| {
                cx.new(|cx| {
                    let mut ui = Bluefin::new(w, cx);
                    ui.browse(Shelf::Settings);
                    // Inject a review without running source jobs on a test account.
                    ui.data_pending = false;
                    let mut editor = existing();
                    for index in 2..20 {
                        editor.draft.grants.push(Grant {
                            user: Uuid::from_u128(index),
                            account: index as u32,
                            search: true,
                            requests: false,
                        });
                    }
                    editor.act(Command::Review).unwrap();
                    ui.settings.page = Page::Discovery;
                    ui.settings.discovery.owner = Owner::Attached;
                    ui.settings.discovery.editor = Some(Box::new(editor));
                    ui
                })
            })
            .unwrap();
        let draw = |app: &mut gpui::HeadlessAppContext| {
            app.update_window(window.into(), |_, w, cx| w.draw(cx).clear(cx))
                .unwrap();
        };
        draw(&mut app);
        window
            .update(&mut app, |ui, _, _| {
                let count = ui.settings.rows(true, false, false, Default::default()).len();
                for _ in 1..count {
                    ui.settings_key("down");
                }
                assert_eq!(ui.selected, count - 1);
            })
            .unwrap();
        draw(&mut app);
        window
            .update(&mut app, |ui, _, _| {
                let scroll = &ui.settings.discovery.scroll;
                assert!(scroll.offset().y < px(0.));
                assert!(scroll.bounds_for_item(ui.selected).is_some());
                ui.settings_key("escape");
                ui.settings_op(Op::Edit(Field::Connection(Input::Key)));
                ui.query = Uuid::new_v4().to_string();
                assert!(ui.settings.secret());
                ui.browse(Shelf::Search);
                assert!(ui.query.is_empty() && !ui.settings.secret());
                assert!(ui.settings.discovery.editor.is_none());
            })
            .unwrap();
    }

    #[test]
    fn key_entry_is_write_only_and_a_different_address_cannot_inherit_it() {
        let mut settings = Settings {
            page: Page::Discovery,
            field: Some(Field::Connection(Input::Key)),
            ..Settings::default()
        };
        settings.discovery.owner = Owner::Attached;
        settings.discovery.editor = Some(Box::new(existing()));
        let key = Uuid::new_v4().to_string();
        assert!(settings.secret());
        assert!(!settings.input_mask(&key).contains(&key));
        settings.discovery.finish(Input::Key, key.clone()).unwrap();
        assert_eq!(settings.discovery.value(Input::Key), "");
        assert!(
            !settings
                .rows(true, false, false, Default::default())
                .iter()
                .any(|r| r.label.contains(&key) || r.value.contains(&key))
        );
        let editor = settings.discovery.editor.as_mut().unwrap();
        editor
            .finish(Input::Address, Zeroizing::new("https://new.example".into()))
            .unwrap();
        assert!(editor.key.is_empty());
        assert!(editor.act(Command::Review).is_err());
        for bad in ["short".to_owned(), "no spaces".into(), "x".repeat(513)] {
            assert!(editor.finish(Input::Key, Zeroizing::new(bad)).is_err());
            assert!(editor.key.is_empty());
        }
        editor
            .finish(Input::Key, Zeroizing::new(key.clone()))
            .unwrap();
        editor.act(Command::Review).unwrap();
        assert!(editor.act(Command::Clients).is_err());
        assert!(
            settings
                .rows(true, false, false, Default::default())
                .iter()
                .any(|r| matches!(r.op, Some(Op::Connection(Action::Manage(Command::Confirm)))))
        );
        assert!(
            !settings
                .rows(true, false, false, Default::default())
                .iter()
                .any(|r| r.label.contains(&key) || r.value.contains(&key))
        );
        settings.leave();
        assert!(settings.discovery.editor.is_none() && !settings.secret());
    }

    #[test]
    fn removal_is_explicit_and_session_mode_does_not_accept_a_key() {
        let mut editor = existing();
        editor.act(Command::RemoveKey).unwrap();
        assert!(editor.act(Command::Review).is_err());
        editor.act(Command::UndoKey).unwrap();
        assert!(!editor.clear && !editor.dirty());
        editor.act(Command::Enabled).unwrap();
        editor.act(Command::RemoveKey).unwrap();
        editor.act(Command::Review).unwrap();
        assert!(editor.clear && editor.key.is_empty());
        let mut config = editor.draft;
        config.session = true;
        config.address = "https://127.0.0.1".into();
        let mut editor = Editor::new(config, Accounts::new());
        assert!(
            editor
                .finish(Input::Key, Zeroizing::new(Uuid::new_v4().to_string()))
                .is_err()
        );
        let mut rows = Vec::new();
        editor.rows(&mut rows);
        assert!(
            !rows
                .iter()
                .any(|r| matches!(r.op, Some(Op::Edit(Field::Connection(Input::Key)))))
        );
        assert!(
            editor
                .finish(
                    Input::Address,
                    Zeroizing::new("https://catalog.example".into())
                )
                .is_err()
        );
    }

    #[test]
    fn grants_are_explicit_and_unavailable_accounts_are_preserved() {
        let mut editor = existing();
        let old = editor.saved.grants[0].clone();
        let id = Uuid::from_u128(2);
        editor.act(Command::Choose).unwrap();
        assert!(editor.act(Command::Account(old.user)).is_err());
        editor.act(Command::Account(id)).unwrap();
        assert!(editor.act(Command::Apply).is_err());
        for id in ["0", "-2", "2147483648", "1.5"] {
            assert!(
                editor
                    .finish(Input::Account, Zeroizing::new(id.into()))
                    .is_err()
            );
        }
        editor
            .finish(Input::Account, Zeroizing::new("9".into()))
            .unwrap();
        assert!(editor.act(Command::Requests).is_err());
        editor.act(Command::Search).unwrap();
        editor.act(Command::Requests).unwrap();
        editor.act(Command::Apply).unwrap();
        assert_eq!(editor.draft.grants.len(), 2);
        assert!(editor.draft.grants[0] == old && editor.draft.grants[1].requests);
        editor.act(Command::Account(id)).unwrap();
        editor.act(Command::Search).unwrap();
        editor.act(Command::Apply).unwrap();
        assert!(!editor.draft.grants[1].search && !editor.draft.grants[1].requests);
        editor.act(Command::Account(old.user)).unwrap();
        editor.act(Command::Remove).unwrap();
        assert_eq!(editor.draft.grants[0].user, id);
        editor.act(Command::Review).unwrap();
        let mut rows = Vec::new();
        editor.rows(&mut rows);
        assert!(rows.iter().any(|row| row.value == "Remove access"));
    }
}
