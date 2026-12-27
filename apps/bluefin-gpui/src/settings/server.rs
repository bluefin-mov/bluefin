//! The browser signs in independently. Only the connected library supplies
//! the base URL, and only this catalog supplies dashboard routes.
use super::*;

impl Page {
    pub(super) fn server_list(self) -> bool {
        matches!(
            self,
            Self::Server | Self::Dashboard | Self::Config(_) | Self::Inventory(_)
        )
    }
}

#[derive(Clone, Copy)]
pub(super) struct Link(&'static str);

const HOME: Link = Link("/dashboard");
const PLUGINS: [(&str, &str, Link); 2] = [
    (
        "Ferrofin",
        "Ferrofin settings",
        Link("/configurationpage?name=Ferrofin"),
    ),
    (
        "BluefinDiscovery",
        "Search & requests",
        Link("/configurationpage?name=BluefinDiscovery"),
    ),
];

// Jellyfin Web v12.4, the version packaged by Ferrofin. Both menus use
// the same sections, with GPUI actions only for supported API documents.
enum Entry {
    Config(usize, Link),
    Inventory(usize, Link),
    Browser(&'static str, Link),
}

const SECTIONS: &[(&str, &[Entry])] = &[
    (
        "Server",
        &[
            Entry::Config(0, Link("/dashboard/settings")),
            Entry::Config(6, Link("/dashboard/branding")),
            Entry::Inventory(1, Link("/dashboard/users")),
            Entry::Inventory(2, Link("/dashboard/devices")),
            Entry::Browser("API keys", Link("/dashboard/keys")),
        ],
    ),
    (
        "Libraries",
        &[
            Entry::Inventory(0, Link("/dashboard/libraries")),
            Entry::Config(7, Link("/dashboard/libraries/display")),
            Entry::Config(2, Link("/dashboard/libraries/metadata")),
            Entry::Config(3, Link("/dashboard/libraries/nfo")),
            Entry::Browser("Metadata editor", Link("/metadata")),
        ],
    ),
    (
        "Playback",
        &[
            Entry::Config(1, Link("/dashboard/playback/transcoding")),
            Entry::Config(8, Link("/dashboard/playback/resume")),
            Entry::Config(9, Link("/dashboard/playback/streaming")),
            Entry::Config(10, Link("/dashboard/playback/trickplay")),
        ],
    ),
    (
        "Live TV",
        &[
            Entry::Browser("Tuners & listings", Link("/dashboard/livetv")),
            Entry::Browser("Add a tuner", Link("/dashboard/livetv/tuner")),
            Entry::Browser(
                "Add an XMLTV guide",
                Link("/dashboard/livetv/guide?type=xmltv"),
            ),
            Entry::Browser(
                "Add Schedules Direct",
                Link("/dashboard/livetv/guide?type=schedulesdirect"),
            ),
            Entry::Config(4, Link("/dashboard/livetv/recordings")),
        ],
    ),
    (
        "Plugins",
        &[
            Entry::Inventory(4, Link("/dashboard/plugins")),
            Entry::Browser("Repositories", Link("/dashboard/plugins/repositories")),
        ],
    ),
    (
        "Administration",
        &[
            Entry::Config(5, Link("/dashboard/networking")),
            Entry::Inventory(3, Link("/dashboard/tasks")),
            Entry::Browser("Activity", Link("/dashboard/activity")),
            Entry::Browser("Logs", Link("/dashboard/logs")),
            Entry::Browser("Backups", Link("/dashboard/backups")),
        ],
    ),
];

fn dashboard_base(s: &Session, admin: bool) -> Option<Url> {
    if !admin
        || s.user.is_nil()
        || s.token.is_empty()
        || mesh::is_mesh(&s.token)
        || protocol::server(s.base.as_str()).ok()? != s.base
        || s.base.port() == Some(0)
    {
        return None;
    }
    // A Connect identity, launcher loopback or static host isn't a dashboard.
    // Keep explicit HTTPS ports and ordinary reverse-proxy mount points.
    let domain = s.base.domain()?;
    if !domain.contains('.')
        || domain.len() > 253
        || domain == "bluefin.mov"
        || domain.ends_with(".bluefin.mov")
        || matches!(
            domain.rsplit('.').next()?,
            "localhost"
                | "local"
                | "lan"
                | "internal"
                | "invalid"
                | "home"
                | "arpa"
                | "onion"
                | "test"
                | "corp"
        )
        || domain.split('.').any(|label| {
            label.is_empty()
                || label.len() > 63
                || label.starts_with('-')
                || label.ends_with('-')
                || !label
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-')
        })
        || s.base.path().contains("//")
        || !s
            .base
            .path()
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'/' | b'.' | b'-' | b'_' | b'~'))
        || s.base.as_str().contains(&s.token)
    {
        return None;
    }
    protocol::api_url(&s.base, "web/", &[]).ok()
}

#[derive(Default)]
pub(super) struct Panel {
    pub(super) loading: bool,
    web: Option<Url>,
    pages: [bool; PLUGINS.len()],
    pending: Option<Job<[bool; PLUGINS.len()]>>,
    #[cfg(not(target_family = "wasm"))]
    link: Option<Url>,
    pub(super) scroll: ScrollHandle,
}

fn plugin_pages(data: &Value) -> [bool; PLUGINS.len()] {
    // Never use server-provided HTML, labels or arbitrary plugin URLs.
    PLUGINS.map(|(name, _, _)| {
        data.as_array().is_some_and(|pages| {
            pages
                .iter()
                .any(|p| p["Name"] == name && p["EnableInMainMenu"] == true)
        })
    })
}

impl Panel {
    pub(super) fn new(session: Option<&Session>, admin: bool) -> Self {
        Self {
            web: session.and_then(|s| dashboard_base(s, admin)),
            ..Default::default()
        }
    }

    fn current<'s>(&self, session: Option<&'s Session>, admin: bool) -> Option<&'s Session> {
        let web = self.web.as_ref()?;
        session.filter(|s| dashboard_base(s, admin).as_ref() == Some(web))
    }

    pub(super) fn dashboard(&mut self, session: Option<&Session>, admin: bool) -> bool {
        let Some(s) = self.current(session, admin).cloned() else {
            return false;
        };
        self.scroll = ScrollHandle::new();
        // Optional extensions must not delay or disable the standard links.
        self.pending = Some(instance::run(async move {
            let data = request(&s, "GET", "web/ConfigurationPages", &[], None).await?;
            Ok(plugin_pages(&data))
        }));
        true
    }

    fn destination(&self, link: Link, session: Option<&Session>, admin: bool) -> Option<Url> {
        self.current(session, admin)?;
        let mut url = self.web.clone()?;
        url.set_fragment(Some(link.0));
        Some(url)
    }

    pub(super) fn open(&mut self, link: Link, session: Option<&Session>, admin: bool) -> bool {
        let Some(url) = self.destination(link, session, admin) else {
            return false;
        };
        #[cfg(target_family = "wasm")]
        {
            // Stay inside the click/key gesture and isolate the new tab.
            web_sys::window().is_some_and(|w| {
                w.open_with_url_and_target_and_features(
                    url.as_str(),
                    "_blank",
                    "noopener,noreferrer",
                )
                .is_ok()
            })
        }
        #[cfg(not(target_family = "wasm"))]
        {
            self.link = Some(url);
            true
        }
    }

    pub(super) fn tick(
        &mut self,
        session: Option<&Session>,
        admin: bool,
        cx: &mut Context<Bluefin>,
    ) {
        if self.web.is_none() {
            return;
        }
        if self.current(session, admin).is_none() {
            *self = Self::default();
            return;
        }
        #[cfg(not(target_family = "wasm"))]
        if let Some(url) = self.link.take() {
            cx.open_url(url.as_str());
        }
        if let Some(job) = &mut self.pending {
            job.notify_on_completion(cx);
            if let Some(result) = job.poll() {
                self.pending = None;
                self.pages = result.unwrap_or_default();
            }
        }
    }

    pub(super) fn rows(&self, rows: &mut Vec<Row>, page: Page, connected: bool, admin: bool) {
        if !connected || !admin {
            rows.push(Row::text(
                if connected {
                    "Administrator access required"
                } else {
                    "No library connected"
                },
                "Sign in as a library administrator to manage this server.",
            ));
            rows.push(Row::action("Bluefin Connect", "Link a library", Op::Pair));
            if !pairing::native_handoff() {
                rows.push(Row::action("Sources", "Manual sign-in", Op::Sources));
            }
            return;
        }
        let browser = page == Page::Dashboard;
        if let Some(web) = &self.web {
            let host = &web[url::Position::BeforeHost..url::Position::AfterPort];
            if !browser {
                rows.push(Row::action(
                    "Dashboard sections",
                    "Browse by topic ›",
                    Op::Dashboard,
                ));
            }
            rows.push(Row::action("Open dashboard ↗", host, Op::Web(HOME)));
            if browser {
                rows.push(Row::text(
                    "Opens on your library’s website.",
                    "Sign in there if prompted.",
                ));
            }
        } else {
            rows.push(if pairing::native_handoff() {
                Row::text(
                    "Web dashboard unavailable",
                    "Open the library’s website to manage advanced settings.",
                )
            } else {
                Row::action(
                    "Web dashboard unavailable",
                    "Open Sources and sign in manually with your server’s HTTPS hostname.",
                    Op::Sources,
                )
            });
            if browser {
                return;
            }
        }
        for &(section, entries) in SECTIONS {
            let mut heading = Some(section);
            for entry in entries {
                let (label, link, op) = match *entry {
                    Entry::Config(i, link) => (GROUPS[i].0, link, Op::Open(i)),
                    Entry::Inventory(i, link) => (INVENTORY[i].0, link, Op::Inspect(i)),
                    Entry::Browser(label, link) if browser => (label, link, Op::Web(link)),
                    Entry::Browser(..) => continue,
                };
                let mut row = if browser {
                    Row::action(label, "Open ↗", Op::Web(link))
                } else {
                    Row::action(label, "›", op)
                };
                row.section = heading.take();
                rows.push(row);
            }
        }
        if browser {
            let mut heading = Some("Server extensions");
            for ((_, title, link), enabled) in PLUGINS.into_iter().zip(self.pages) {
                if enabled {
                    let mut row = Row::action(title, "Open ↗", Op::Web(link));
                    row.section = heading.take();
                    rows.push(row);
                }
            }
        }
    }
}

// These dashboard pages share the server configuration document. Project a
// small draft, then merge only changes into a fresh full document on save.
fn group_for(key: &str) -> usize {
    match key {
        "EnableFolderView"
        | "DisplaySpecialsWithinSeasons"
        | "EnableGroupingMoviesIntoCollections"
        | "EnableGroupingShowsIntoCollections"
        | "EnableExternalContentInSuggestions" => 7,
        "MinResumePct"
        | "MaxResumePct"
        | "MinResumeDurationSeconds"
        | "MinAudiobookResume"
        | "MaxAudiobookResume" => 8,
        "RemoteClientBitrateLimit" => 9,
        _ => 0,
    }
}

pub(super) fn field_label(key: &str) -> String {
    match key {
        "MinResumePct" => "Start saving progress (%)",
        "MaxResumePct" => "Mark as played (%)",
        "MinResumeDurationSeconds" => "Minimum video length (seconds)",
        "MinAudiobookResume" => "Audiobook start (minutes)",
        "MaxAudiobookResume" => "Audiobook end (minutes)",
        "RemoteClientBitrateLimit" => "Remote bitrate limit (bits/s, 0 for unlimited)",
        "EnableHwAcceleration" => "Hardware acceleration",
        "EnableHwEncoding" => "Hardware encoding",
        "EnableKeyFrameOnlyExtraction" => "Extract key frames only",
        _ => return readable(key),
    }
    .into()
}

fn in_group(index: usize, key: &str, value: &Value) -> bool {
    if sensitive(key) {
        return false;
    }
    match index {
        0 | 7..=9 => group_for(key) == index,
        10 => {
            value.is_boolean()
                && matches!(
                    key,
                    "EnableHwAcceleration" | "EnableHwEncoding" | "EnableKeyFrameOnlyExtraction"
                )
        }
        _ => true,
    }
}

const UNAVAILABLE: &str = "This server doesn’t offer settings for this section.";

fn fields(index: usize, doc: &mut Value) -> Result<&mut serde_json::Map<String, Value>, String> {
    let section = if index == 10 {
        doc.get_mut("TrickplayOptions").ok_or(UNAVAILABLE)?
    } else {
        doc
    };
    section.as_object_mut().ok_or_else(|| UNAVAILABLE.into())
}

pub(super) fn configuration(index: usize, mut doc: Value) -> Result<Value, String> {
    let map = fields(index, &mut doc)?;
    map.retain(|k, v| in_group(index, k, v) && (editable(k, v) || v.is_array()));
    if map.is_empty() {
        return Err(UNAVAILABLE.into());
    }
    Ok(Value::Object(std::mem::take(map)))
}

pub(super) fn merge(
    index: usize,
    fresh: &mut Value,
    before: &Value,
    after: &Value,
) -> Result<(), String> {
    let map = fields(index, fresh)?;
    for (key, value) in after.as_object().ok_or(UNAVAILABLE)? {
        let old = before.get(key).ok_or(UNAVAILABLE)?;
        if old == value {
            continue;
        }
        if !in_group(index, key, old) || !editable(key, old) || map.get(key) != Some(old) {
            return Err(format!(
                "{} changed elsewhere. Reload before saving.",
                field_label(key)
            ));
        }
        map.insert(key.clone(), value.clone());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn library(base: &str) -> Session {
        Session {
            base: Url::parse(base).unwrap(),
            user: uuid::Uuid::from_u128(42),
            token: "fixture-private-token".into(),
        }
    }

    #[test]
    fn only_the_active_https_admin_library_can_supply_web_links() {
        let s = library("https://media.example:8920/jellyfin/");
        let panel = Panel::new(Some(&s), true);
        let url = panel.destination(HOME, Some(&s), true).unwrap();
        assert_eq!(
            url.as_str(),
            "https://media.example:8920/jellyfin/web/#/dashboard"
        );
        assert!(panel.destination(HOME, Some(&s), false).is_none());
        assert!(panel.destination(HOME, None, true).is_none());
        let other = library("https://other.example/");
        assert!(panel.destination(HOME, Some(&other), true).is_none());
        for token in ["", "bluefin-mesh-v1:fixture"] {
            let mut paired = s.clone();
            paired.token = token.into();
            assert!(dashboard_base(&paired, true).is_none());
        }
        for base in [
            "http://media.example/",
            "javascript:alert(1)",
            "https://user:pass@media.example/",
            "https://media.example/?api_key=secret",
            "https://media.example/#token",
            "https://media.example/fixture-private-token/",
            "https://media.example/no-trailing-slash",
            "https://media.example/a%2Fb/",
            "https://media.example//another.example/",
            "https://media.example:0/",
            "https://invalid_host.example/",
            "https://bluefin.mov/",
            "https://sub.bluefin.mov/",
            "https://localhost/",
            "https://server.lan/",
            "https://server.local/",
            "https://mesh.invalid/",
            "https://127.0.0.1:8920/",
            "https://192.168.1.1/",
            "https://[::1]/",
        ] {
            assert!(dashboard_base(&library(base), true).is_none(), "{base}");
        }
    }

    #[test]
    fn only_fixed_routes_and_advertised_server_extensions_are_offered() {
        let s = library("https://library.example/prefix/");
        let mut panel = Panel::new(Some(&s), true);
        panel.pages = plugin_pages(&json!([
            {"Name":"Ferrofin", "EnableInMainMenu":true},
            {"Name":"BluefinDiscovery", "EnableInMainMenu":false},
            {"Name":"https://another.example/", "EnableInMainMenu":true}
        ]));
        assert_eq!(panel.pages, [true, false]);
        let mut rows = vec![];
        panel.rows(&mut rows, Page::Dashboard, true, true);
        let paths: std::collections::HashSet<_> = rows
            .iter()
            .filter_map(|row| {
                let Some(Op::Web(link)) = row.op else {
                    return None;
                };
                let url = panel.destination(link, Some(&s), true).unwrap();
                assert_eq!(url.origin(), s.base.origin());
                assert_eq!(url.path(), "/prefix/web/");
                assert!(url.query().is_none());
                assert!(!url.as_str().contains(&s.token));
                assert!(!url.as_str().contains(&s.user.to_string()));
                Some(url.fragment().unwrap().to_owned())
            })
            .collect();
        assert_eq!(paths.len(), 28);
        for route in [
            "/dashboard",
            "/dashboard/libraries/nfo",
            "/dashboard/playback/trickplay",
            "/dashboard/livetv/recordings",
            "/dashboard/livetv/guide?type=xmltv",
            "/dashboard/networking",
            "/dashboard/plugins/repositories",
            "/dashboard/tasks",
            "/configurationpage?name=Ferrofin",
        ] {
            assert!(paths.contains(route), "{route}");
        }
        assert!(!paths.contains("/configurationpage?name=BluefinDiscovery"));
    }

    #[test]
    fn signed_out_and_non_admin_guidance_uses_existing_login_flows() {
        for (connected, admin) in [(false, false), (false, true), (true, false)] {
            let mut settings = Settings {
                admin,
                ..Settings::default()
            };
            let overview = settings.rows(connected, false, false, Default::default());
            assert!(overview.iter().any(|row| matches!(row.op, Some(Op::Server))));
            settings.page = Page::Server;
            let rows = settings.rows(connected, false, false, Default::default());
            assert!(rows.iter().any(|r| matches!(r.op, Some(Op::Pair))));
            assert!(rows.iter().any(|r| matches!(r.op, Some(Op::Sources))));
            assert!(
                rows.iter()
                    .all(|r| matches!(r.op, None | Some(Op::Back | Op::Pair | Op::Sources)))
            );
        }
    }

    #[test]
    fn leaving_cancels_an_outstanding_settings_read() {
        let mut settings = Settings {
            page: Page::Server,
            job: Some(instance::run(std::future::pending())),
            ..Settings::default()
        };
        settings.server.loading = true;
        settings.leave();
        assert!(settings.job.is_none());
        assert!(settings.overview());
    }

    #[test]
    fn config_sections_preserve_hidden_and_concurrently_changed_fields() {
        let doc = json!({
            "ServerName":"before","api_key":"hidden","EnableRemoteAccess":false,
            "EnableFolderView":true,"MinResumePct":5,"RemoteClientBitrateLimit":8000000,
            "TrickplayOptions":{"EnableHwEncoding":false,"WidthResolutions":[320],"ApiToken":"hidden"}
        });
        assert_eq!(
            configuration(0, doc.clone()).unwrap(),
            json!({"ServerName":"before"})
        );
        assert_eq!(
            configuration(7, doc.clone()).unwrap(),
            json!({"EnableFolderView":true})
        );
        assert_eq!(
            configuration(8, doc.clone()).unwrap(),
            json!({"MinResumePct":5})
        );
        assert_eq!(
            configuration(9, doc.clone()).unwrap(),
            json!({"RemoteClientBitrateLimit":8000000})
        );
        let before = configuration(10, doc.clone()).unwrap();
        assert_eq!(before, json!({"EnableHwEncoding":false}));
        let after = json!({"EnableHwEncoding":true});
        let mut fresh = doc.clone();
        fresh["ServerName"] = json!("concurrent");
        let mut expected = fresh.clone();
        expected["TrickplayOptions"]["EnableHwEncoding"] = json!(true);
        merge(10, &mut fresh, &before, &after).unwrap();
        assert_eq!(fresh, expected);
        assert!(merge(10, &mut fresh, &before, &after).is_err());
        assert!(configuration(10, json!({})).is_err());
        assert!(merge(0, &mut fresh, &doc, &json!({"EnableRemoteAccess":true})).is_err());
    }

    #[cfg(all(feature = "render-tests", not(target_family = "wasm")))]
    #[test]
    fn dashboard_scrolls_and_keyboard_opens_the_selected_server_route() {
        let mut app = gpui::HeadlessAppContext::new(gpui_platform::bench_text_system());
        let window = app
            .open_window(size(px(390.), px(520.)), |w, cx| {
                cx.new(|cx| {
                    let mut ui = Bluefin::new(w, cx);
                    ui.browse(Shelf::Settings);
                    ui.data_pending = false;
                    ui.settings = Settings {
                        admin: true,
                        ..Settings::default()
                    };
                    ui.library.session = Some(library("https://library.example/prefix/"));
                    ui.settings_op(Op::Server);
                    // Skip the optional server extension lookup in this offline test.
                    ui.settings.page = Page::Dashboard;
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
                for _ in 0..ui.settings.rows(true, false, false, Default::default()).len() {
                    ui.settings_key("down");
                }
            })
            .unwrap();
        draw(&mut app);
        window
            .update(&mut app, |ui, _, _| {
                assert!(ui.settings.server.scroll.offset().y < px(0.));
                ui.settings_key("enter");
                assert_eq!(
                    ui.settings.server.link.as_ref().unwrap().as_str(),
                    "https://library.example/prefix/web/#/dashboard/backups"
                );
                ui.settings_key("escape");
                assert_eq!(ui.settings.title(), "Server settings");
                assert!(ui.settings.server.link.is_none());
                ui.settings_key("escape");
                assert!(ui.settings.overview());
            })
            .unwrap();
    }
}
