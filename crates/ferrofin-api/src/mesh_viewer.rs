//! Clients pin the library's ID in the sealed route descriptor. Resolve that
//! alias only inside the authenticated bridge, after checking signed requests.
use super::*;
use crate::handlers::bluefin_mesh_accounts::viewer::Viewer;
use uuid::Uuid;

impl Viewer {
    fn resolve(self, id: &str) -> Result<String, ApiError> {
        let parsed = Uuid::parse_str(id).map_err(|_| denied())?;
        if parsed != self.library && parsed != self.user {
            return Err(denied());
        }
        Ok(self.user.simple().to_string())
    }

    pub(super) fn route(self, input: &mut HttpRequest, uri: &Uri) -> Result<Uri, ApiError> {
        let mut parts = uri.path().split('/').collect::<Vec<_>>();
        let user;
        if parts.len() >= 3
            && parts[1].eq_ignore_ascii_case("users")
            && !parts[2].eq_ignore_ascii_case("me")
        {
            user = self.resolve(parts[2])?;
            parts[2] = &user;
        }
        let mut path = parts.join("/");
        if let Some(query) = uri.query() {
            let mut params = url::form_urlencoded::Serializer::new(String::new());
            let mut seen = false;
            for (key, value) in url::form_urlencoded::parse(query.as_bytes()) {
                if key.eq_ignore_ascii_case("userid") {
                    if seen {
                        return Err(denied());
                    }
                    seen = true;
                    params.append_pair(&key, &self.resolve(&value)?);
                } else {
                    params.append_pair(&key, &value);
                }
            }
            path.push('?');
            path.push_str(&params.finish());
        }
        if uri.path().to_ascii_lowercase().ends_with("/playbackinfo") && !input.body.is_empty() {
            let mut body: Value = serde_json::from_slice(&input.body).map_err(|_| malformed())?;
            let mut seen = false;
            for (name, field) in body.as_object_mut().ok_or_else(malformed)? {
                if name.eq_ignore_ascii_case("userid") {
                    if seen {
                        return Err(denied());
                    }
                    seen = true;
                    *field = Value::String(self.resolve(field.as_str().ok_or_else(denied)?)?);
                }
            }
            input.body = serde_json::to_vec(&body).map_err(|_| malformed())?;
        }
        path.parse().map_err(|_| malformed())
    }

    // Return the pinned ID only in the route identity check. The name, policy
    // and settings are those of the authenticated viewer, never the sponsor.
    pub(super) fn me(self, bytes: &[u8]) -> Result<Vec<u8>, ApiError> {
        let mut body: Value = serde_json::from_slice(bytes).map_err(|_| denied())?;
        if body["Id"].as_str().and_then(|id| Uuid::parse_str(id).ok()) != Some(self.user) {
            return Err(denied());
        }
        body["BluefinViewerCheck"] = json!(1);
        body["Id"] = json!(self.library.simple().to_string());
        serde_json::to_vec(&body).map_err(|_| malformed())
    }

    pub(super) fn personal(self, method: &Method, uri: &Uri) -> bool {
        let path = uri.path().to_ascii_lowercase();
        let parts = path[1..].split('/').collect::<Vec<_>>();
        match (method, parts.as_slice()) {
            (
                &Method::POST,
                ["sessions", "playing"] | ["sessions", "playing", "progress" | "stopped"],
            ) => uri.query().is_none(),
            (
                &Method::POST | &Method::DELETE,
                ["users", id, "playeditems" | "favoriteitems", item],
            ) => self.resolve(id).is_ok() && Uuid::parse_str(item).is_ok(),
            (&Method::POST | &Method::GET, ["useritems", id, "userdata"])
            | (&Method::POST | &Method::DELETE, ["userplayeditems" | "userfavoriteitems", id]) => {
                Uuid::parse_str(id).is_ok()
            }
            (&Method::GET, ["useritems", "resume"]) => true,
            (&Method::POST, ["users", id, "configuration"]) => self.resolve(id).is_ok(),
            (&Method::PUT, ["sports", "api", "v1", "preferences"]) => true,
            (&Method::GET, ["sports", "api", "v1", "preferences"]) => true,
            _ => self.discovery(method, uri),
        }
    }

    pub(super) fn discovery(self, method: &Method, uri: &Uri) -> bool {
        let path = uri.path().to_ascii_lowercase();
        let parts = path[1..].split('/').collect::<Vec<_>>();
        self.requests
            && matches!(
                (method, parts.as_slice()),
                (
                    &Method::GET,
                    ["bluefin", "discovery", "search"]
                        | ["bluefin", "discovery", "actions", _]
                        | ["bluefin", "discovery", "requests", "tv" | "movie", _]
                ) | (&Method::POST, ["bluefin", "discovery", "requests"])
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn personal_routes_never_select_another_user_or_grant_library_management() {
        let mut v = Viewer {
            library: Uuid::new_v4(),
            user: Uuid::new_v4(),
            requests: false,
            storage: false,
        };
        let mut input = HttpRequest {
            method: "POST".into(),
            path: String::new(),
            headers: vec![],
            body: serde_json::to_vec(&json!({"UserId":v.library})).unwrap(),
            json_body: None,
        };
        let item = Uuid::new_v4();
        let path = format!("/Items/{item}/PlaybackInfo?UserId={}&Limit=25", v.library);
        let uri = v.route(&mut input, &path.parse().unwrap()).unwrap();
        assert!(uri.query().unwrap().contains(&v.user.simple().to_string()));
        let body: Value = serde_json::from_slice(&input.body).unwrap();
        assert_eq!(body["UserId"], v.user.simple().to_string());
        for path in [
            format!("/Users/{item}/Items"),
            format!("/Items?userId={item}"),
            format!("/Items?UserId={}&userId={item}", v.library),
        ] {
            assert!(v.route(&mut input, &path.parse().unwrap()).is_err());
        }
        let request = "/Bluefin/Discovery/Requests".parse().unwrap();
        assert!(!v.personal(&Method::POST, &request));
        v.requests = true;
        assert!(v.personal(&Method::POST, &request));
        assert!(v.personal(
            &Method::POST,
            &"/Sessions/Playing/Progress".parse().unwrap()
        ));
        for path in [
            "/LiveTv/Timers",
            "/Users/New",
            "/Bluefin/Admin/Discovery",
            "/System/Configuration",
        ] {
            assert!(!v.personal(&Method::POST, &path.parse().unwrap()));
        }
    }
}
