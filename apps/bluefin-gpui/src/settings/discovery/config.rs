//! The administrator endpoint is a revisioned replacement. Decode the complete
//! public snapshot before allowing edits, never merge arbitrary JSON into a PUT.
use super::*;
use std::collections::{BTreeMap, HashSet};
use uuid::Uuid;

const PATH: &str = "Bluefin/Admin/Discovery";
const INVALID: &str = "This server returned incompatible settings. Reload before editing.";
const UNCERTAIN: &str =
    "Couldn’t verify the save. Reload the connection before making more changes.";
pub(super) const LIMIT: usize = 1024;
pub(super) type Accounts = BTreeMap<Uuid, String>;

#[derive(Clone, PartialEq, Eq)]
pub(super) struct Grant {
    pub user: Uuid,
    pub account: u32,
    pub search: bool,
    pub requests: bool,
}

#[derive(Clone, PartialEq, Eq)]
pub(super) struct Config {
    pub revision: u64,
    pub enabled: bool,
    pub clients: bool,
    pub address: String,
    pub local_http: bool,
    pub credential: bool,
    pub session: bool,
    pub grants: Vec<Grant>,
}

fn user_id(value: &Value) -> Option<Uuid> {
    Uuid::parse_str(value.as_str()?)
        .ok()
        .filter(|id| !id.is_nil())
}

pub(super) fn address(raw: &str, local_http: bool, session: bool) -> Result<(), &'static str> {
    const BAD_URL: &str = "Enter a service address without credentials, a query or a fragment.";
    if raw.is_empty() {
        return Ok(());
    }
    if raw.len() > 2048
        || raw.contains(['\\', '@', '?', '#'])
        || raw.contains(char::is_whitespace)
        || raw.contains(char::is_control)
        || !raw.contains("://")
    {
        return Err(BAD_URL);
    }
    let url = Url::parse(raw).map_err(|_| BAD_URL)?;
    let (loopback, local) = match url.host().ok_or(BAD_URL)? {
        url::Host::Ipv4(ip) => (ip.is_loopback(), ip.is_private() || ip.is_loopback()),
        url::Host::Ipv6(ip) => (ip.is_loopback(), ip.is_unique_local() || ip.is_loopback()),
        url::Host::Domain(_) => (false, false),
    };
    if session && !loopback {
        return Err("A session catalog requires a loopback IP address on this server.");
    }
    if !(url.scheme() == "https" || (local_http && local && url.scheme() == "http")) {
        return Err("Use HTTPS, or explicitly allow HTTP to a private IP address.");
    }
    if url.port() == Some(0)
        || url.path_segments().is_none_or(|mut parts| {
            parts.any(|s| {
                !s.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
            })
        })
    {
        return Err(BAD_URL);
    }
    Ok(())
}

impl Config {
    fn parse(doc: &Value) -> Option<Self> {
        let grants = doc["viewers"].as_array()?;
        if grants.len() > LIMIT || doc.get("apiKey").is_some() {
            return None;
        }
        let config = Self {
            revision: doc["revision"].as_u64()?,
            enabled: doc["enabled"].as_bool()?,
            clients: doc["exposeToClients"].as_bool()?,
            address: match doc.get("baseUrl")? {
                Value::Null => String::new(),
                v => v.as_str()?.to_owned(),
            },
            local_http: doc["allowLocalHttp"].as_bool()?,
            credential: doc["credentialConfigured"].as_bool()?,
            session: doc["sessionCatalog"].as_bool()?,
            grants: grants
                .iter()
                .map(|g| {
                    Some(Grant {
                        user: user_id(&g["userId"])?,
                        account: g["upstreamUserId"].as_u64()?.try_into().ok()?,
                        search: g["search"].as_bool()?,
                        requests: g["requests"].as_bool()?,
                    })
                })
                .collect::<Option<_>>()?,
        };
        config.validate().ok()?;
        Some(config)
    }

    pub fn validate(&self) -> Result<(), &'static str> {
        address(&self.address, self.local_http, self.session)?;
        if self.session && self.credential {
            return Err("A session catalog can’t use a service key.");
        }
        if self.enabled && (self.address.is_empty() || (!self.session && !self.credential)) {
            return Err("Enter an address and credentials, or turn the connection off.");
        }
        let mut ids = HashSet::new();
        if self.grants.len() > LIMIT
            || self.grants.iter().any(|g| {
                g.user.is_nil()
                    || !ids.insert(g.user)
                    || !(1..=i32::MAX as u32).contains(&g.account)
                    || (g.requests && !g.search)
            })
        {
            return Err("Check account IDs and permissions. Requests require search access.");
        }
        Ok(())
    }

    pub async fn load(session: &Session) -> Result<(Self, Accounts), String> {
        let doc = request(session, "GET", PATH, &[], None)
            .await
            .map_err(|e| error(&e, false))?;
        let config = Self::parse(&doc).ok_or(INVALID)?;
        // Do not request users until the administrator endpoint has authorized us.
        let users = request(session, "GET", "Users", &[], None)
            .await
            .map_err(|e| error(&e, false))?;
        let mut accounts = Accounts::new();
        for entry in users.as_array().ok_or(INVALID)? {
            let id = user_id(&entry["Id"]).ok_or(INVALID)?;
            let name = entry["Name"].as_str().ok_or(INVALID)?;
            if name.trim().is_empty()
                || name.contains(char::is_control)
                || name.len() > 512
                || accounts.insert(id, name.to_owned()).is_some()
            {
                return Err(INVALID.into());
            }
        }
        Ok((config, accounts))
    }

    // No key or user-supplied identity goes in the URL. A missing key means
    // keep the server credential. Removal always needs its own explicit flag.
    pub async fn save(
        mut self,
        session: &Session,
        mut key: Zeroizing<String>,
        clear: bool,
    ) -> Result<Self, String> {
        let mut body = json!({
            "expectedRevision": self.revision, "enabled": self.enabled,
            "exposeToClients": self.clients,
            "baseUrl": (!self.address.is_empty()).then_some(&self.address),
            "allowLocalHttp": self.local_http, "sessionCatalog": self.session,
            "clearCredential": clear,
            "viewers": self.grants.iter().map(|g| json!({
                "userId":g.user, "upstreamUserId":g.account,
                "search":g.search, "requests":g.requests,
            })).collect::<Vec<_>>(),
        });
        self.revision = self.revision.checked_add(1).ok_or(INVALID)?;
        if !key.is_empty() {
            body["apiKey"] = Value::String(std::mem::take(&mut *key));
        }
        let doc = request(session, "PUT", PATH, &[], Some(body))
            .await
            .map_err(|e| error(&e, true))?;
        Self::parse(&doc)
            .filter(|saved| *saved == self)
            .ok_or_else(|| UNCERTAIN.into())
    }
}

// The shared protocol maps status codes to generic messages, including a
// queue-specific conflict. Never echo server responses, addresses or keys.
fn error(message: &str, saving: bool) -> &'static str {
    match message {
        "Account access denied. Sign in again." => {
            "Sign in again with a server administrator account."
        }
        "Queue changed on another client. Reload before saving." => {
            "Another administrator changed this connection. Reload before saving."
        }
        "Server returned HTTP 404" => "This server doesn’t offer connection settings.",
        "Server returned HTTP 400" | "Server returned HTTP 422" => {
            "The server rejected these settings. Reload and check the address, key and accounts."
        }
        _ if saving => UNCERTAIN,
        _ => "Couldn’t load connection settings. Check the server and try again.",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn snapshot() -> Value {
        json!({"revision":41, "enabled":true, "exposeToClients":true,
        "baseUrl":"https://catalog.example/base", "allowLocalHttp":false,
        "credentialConfigured":true, "sessionCatalog":false, "viewers":[
            {"userId":Uuid::from_u128(1),"upstreamUserId":9,"search":true,"requests":true}
        ]})
    }

    #[test]
    fn only_complete_sanitized_snapshots_can_be_edited() {
        assert!(Config::parse(&snapshot()).is_some());
        for (field, bad) in [
            ("revision", json!(-1)),
            ("apiKey", json!("unexpected")),
            ("credentialConfigured", json!(false)),
            ("sessionCatalog", json!(true)),
            ("exposeToClients", json!(null)),
            ("baseUrl", json!("https://user@library.example")),
            (
                "viewers",
                json!([snapshot()["viewers"][0], snapshot()["viewers"][0]]),
            ),
        ] {
            let mut doc = snapshot();
            doc[field] = bad;
            assert!(Config::parse(&doc).is_none(), "{field}");
        }
        let mut doc = snapshot();
        doc["viewers"][0]["search"] = json!(false);
        assert!(Config::parse(&doc).is_none());
        doc["viewers"][0]["requests"] = json!(false);
        doc["viewers"][0]["upstreamUserId"] = json!(0);
        assert!(Config::parse(&doc).is_none());
    }

    #[test]
    fn insecure_addresses_require_private_ips_and_explicit_opt_in() {
        for raw in [
            "https://user:password@library.example",
            "https://library.example/?key=1",
            "https://library.example/#key",
            "https://library.example/secret%2fkey",
            "http://example.com",
            "http://192.0.2.1",
            "http://localhost:8080",
            "ftp://library.example",
            "https://library.example\\path",
        ] {
            assert!(address(raw, true, false).is_err());
        }
        assert!(address("http://127.0.0.1:8080", false, false).is_err());
        assert!(address("http://10.0.0.1:8080", true, false).is_ok());
        assert!(address("http://10.0.0.1:8080", true, true).is_err());
        assert!(address("http://[::1]:8080/base-path", true, true).is_ok());
        assert!(address("https://library.example/custom_path", false, false).is_ok());
    }

    #[cfg(not(target_family = "wasm"))]
    #[test]
    fn authenticated_admin_protocol_round_trip_conflict_and_denial() {
        use std::{
            io::{BufRead, BufReader, Read, Write},
            net::TcpListener,
            thread,
            time::Duration,
        };
        // An isolated loopback server stands in for Bluefin. No service
        // address is contacted and no real account is used.
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let session = Session {
            user: Uuid::from_u128(1),
            base: Url::parse(&format!("http://{}/root/", listener.local_addr().unwrap())).unwrap(),
            token: Uuid::new_v4().to_string(),
        };
        let token = session.token.clone();
        let key = Uuid::new_v4().to_string();
        let expected_key = key.clone();
        let server = thread::spawn(move || {
            let mut saved = snapshot();
            for (step, (method, path, code)) in [
                ("GET", "Bluefin/Capabilities", 200),
                ("GET", PATH, 200),
                ("GET", "Users", 200),
                ("PUT", PATH, 200),
                ("PUT", PATH, 200),
                ("PUT", PATH, 200),
                ("PUT", PATH, 409),
                ("PUT", PATH, 200),
                ("GET", PATH, 403),
            ]
            .into_iter()
            .enumerate()
            {
                let (mut stream, _) = listener.accept().unwrap();
                stream
                    .set_read_timeout(Some(Duration::from_secs(5)))
                    .unwrap();
                let mut reader = BufReader::new(&stream);
                let mut line = String::new();
                reader.read_line(&mut line).unwrap();
                assert_eq!(line.trim(), format!("{method} /root/{path} HTTP/1.1"));
                let mut length = 0;
                let mut authenticated = false;
                loop {
                    line.clear();
                    assert_ne!(reader.read_line(&mut line).unwrap(), 0);
                    if line == "\r\n" {
                        break;
                    }
                    assert!(!line.contains(&expected_key));
                    if let Some((k, v)) = line.split_once(':') {
                        if k.eq_ignore_ascii_case("content-length") {
                            length = v.trim().parse().unwrap();
                        }
                        if k.eq_ignore_ascii_case("authorization") {
                            authenticated = v.contains(&token);
                        }
                    }
                }
                assert!(authenticated);
                let mut bytes = vec![0; length];
                reader.read_exact(&mut bytes).unwrap();
                if method == "PUT" {
                    let body: Value = serde_json::from_slice(&bytes).unwrap();
                    assert_eq!(body["expectedRevision"], saved["revision"]);
                    assert_eq!(body["viewers"], snapshot()["viewers"]);
                    assert_eq!(body["sessionCatalog"], false);
                    assert!(
                        body.get("credentialConfigured").is_none()
                            && body.get("revision").is_none()
                    );
                    if step == 4 {
                        assert!(body["apiKey"] == expected_key);
                    } else {
                        assert!(body.get("apiKey").is_none());
                    }
                    assert_eq!(body["clearCredential"], step == 5);
                    if step <= 5 {
                        saved["revision"] = json!(saved["revision"].as_u64().unwrap() + 1);
                        saved["exposeToClients"] = body["exposeToClients"].clone();
                        saved["baseUrl"] = body["baseUrl"].clone();
                        saved["enabled"] = body["enabled"].clone();
                        saved["credentialConfigured"] = json!(step != 5);
                    }
                }
                let reply = match step {
                    0 => json!({"protocolVersion":1,"discovery":{"search":true,"requests":false}}),
                    2 => json!([{"Id":Uuid::from_u128(1).simple().to_string(),"Name":"Viewer"}]),
                    6 | 8 => json!({"message":expected_key}),
                    _ => saved.clone(),
                }
                .to_string();
                write!(stream, "HTTP/1.1 {code} Fixture\r\nContent-Length: {}\r\nConnection: close\r\nContent-Type: application/json\r\n\r\n{reply}", reply.len()).unwrap();
            }
        });
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap()
            .block_on(async {
                let owner = Owner::Library(session.clone(), true);
                assert_eq!(owner.access().await, Access::Search);
                let (mut config, users) = Config::load(&session).await.unwrap();
                assert_eq!(users.get(&session.user).unwrap(), "Viewer");
                config.clients = false;
                let mut config = config
                    .save(&session, Zeroizing::default(), false)
                    .await
                    .unwrap();
                config.address = "https://another.example".into();
                let mut config = config
                    .save(&session, Zeroizing::new(key.clone()), false)
                    .await
                    .unwrap();
                config.enabled = false;
                config.credential = false;
                let config = config
                    .save(&session, Zeroizing::default(), true)
                    .await
                    .unwrap();
                assert_eq!(config.revision, 44);
                let conflict = config
                    .clone()
                    .save(&session, Zeroizing::default(), false)
                    .await
                    .err()
                    .unwrap();
                assert!(conflict.contains("Reload") && !conflict.contains(&key));
                let mismatch = config
                    .save(&session, Zeroizing::default(), false)
                    .await
                    .err()
                    .unwrap();
                assert_eq!(mismatch, UNCERTAIN);
                let forbidden = Config::load(&session).await.err().unwrap();
                assert!(forbidden.contains("administrator") && !forbidden.contains(&key));
            });
        server.join().unwrap();
    }
}
