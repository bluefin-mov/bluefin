//! Clients pin the library's ID in the sealed route descriptor. Resolve that
//! alias only inside the authenticated bridge, after checking signed requests.
use super::*;
use crate::handlers::bluefin_mesh_accounts::viewer::Viewer;
use uuid::Uuid;

impl Viewer {
    // Catalog queries use the narrowed account policy. Check explicit item
    // references before dispatch as well, including images, playback reports
    // and signed playback requests which use different router handlers.
    fn references(uri: &Uri, body: &[u8]) -> Result<Vec<Uuid>, ApiError> {
        let path = uri.path().to_ascii_lowercase();
        let parts: Vec<_> = path[1..].split('/').collect();
        let item = match parts.as_slice() {
            ["livetv", ..] | ["videos", "activeencodings"] | ["playlists", ..] => {
                return Err(denied());
            }
            [
                "users",
                _,
                "items" | "playeditems" | "favoriteitems",
                id,
                ..,
            ]
            | [
                "items" | "shows" | "videos" | "audio" | "useritems" | "userplayeditems"
                | "userfavoriteitems",
                id,
                ..,
            ] => Uuid::parse_str(id).ok(),
            _ => None,
        };
        let mut ids: Vec<_> = item.into_iter().collect();
        let mut add = |key: &str, value: &str| -> Result<(), ApiError> {
            let key = key.to_ascii_lowercase();
            if !matches!(
                key.as_str(),
                "parentid"
                    | "itemid"
                    | "ids"
                    | "seriesid"
                    | "seasonid"
                    | "startitemid"
                    | "adjacentto"
                    | "mediasourceid"
            ) {
                return Ok(());
            }
            for part in value.split(',') {
                let id = Uuid::parse_str(part).map_err(|_| denied())?;
                if id.is_nil() || (key == "mediasourceid" && item.is_some_and(|v| v != id)) {
                    return Err(denied());
                }
                if !ids.contains(&id) {
                    if ids.len() >= 32 {
                        return Err(denied());
                    }
                    ids.push(id);
                }
            }
            Ok(())
        };
        for (key, value) in url::form_urlencoded::parse(uri.query().unwrap_or("").as_bytes()) {
            add(&key, &value)?;
        }
        if !body.is_empty()
            && (path.ends_with("/playbackinfo") || path.starts_with("/sessions/playing"))
        {
            let value: Value = serde_json::from_slice(body).map_err(|_| malformed())?;
            for (key, value) in value.as_object().ok_or_else(malformed)? {
                if !value.is_null()
                    && (key.eq_ignore_ascii_case("itemId")
                        || key.eq_ignore_ascii_case("mediaSourceId"))
                {
                    add(key, value.as_str().ok_or_else(denied)?)?;
                }
            }
        }
        Ok(ids)
    }

    pub(super) async fn check_items(
        self,
        state: &AppState,
        uri: &Uri,
        body: &[u8],
    ) -> Result<(), ApiError> {
        let ids = Self::references(uri, body)?;
        if !ids.is_empty() {
            let viewer = state
                .users
                .get_user_by_id(self.user)
                .await?
                .ok_or_else(denied)?;
            for id in ids {
                crate::handlers::items::require_visible_item(state, id, Some(&viewer))
                    .await
                    .map_err(|_| denied())?;
            }
        }
        Ok(())
    }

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
        body["BluefinFriendAccess"] = json!(self.friend_access);
        body["Id"] = json!(self.library.simple().to_string());
        serde_json::to_vec(&body).map_err(|_| malformed())
    }

    // A friend can play an eligible item in a browser that needs HLS.
    // This does not enable storage, general conversion, tuner or device APIs.
    pub(super) fn transcode(self, method: &Method, uri: &Uri) -> bool {
        self.friend_access
            && *method != Method::DELETE
            && playback_operation(method, uri)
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
            (&Method::GET, ["bluefin", "accounts", "mesh", "deviceaccess", "libraries"])
            | (&Method::POST, ["bluefin", "accounts", "mesh", "deviceaccess", "approve" | "withdraw"]) => {
                self.friend_access && uri.query().is_none()
            }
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
    impl Viewer {
        // Compare the sponsor and guest from the same live handoff.
        pub(crate) fn assert_guest_routes(self, friend: Self) {
            let item = Uuid::new_v4();
            for (method, path) in [
                (Method::POST, "/Bluefin/Discovery/Requests"),
                (Method::GET, "/Bluefin/Discovery/Requests/movie/1"),
                (Method::GET, "/Bluefin/Discovery/Requests/tv/1"),
            ] {
                let uri = path.parse().unwrap();
                assert!(friend.personal(&method, &uri));
                assert!(!self.personal(&method, &uri), "{method} {uri}");
            }
            for (method, path) in [
                (Method::POST, format!("/Items/{item}/PlaybackInfo")),
                (Method::GET, format!("/Videos/{item}/master.m3u8")),
                (Method::GET, format!("/Videos/{item}/main.m3u8")),
                (Method::GET, format!("/Videos/{item}/hls1/main/1.ts")),
                (Method::GET, format!("/Audio/{item}/stream.mp3")),
            ] {
                let uri = path.parse().unwrap();
                assert!(friend.transcode(&method, &uri));
                assert!(!self.transcode(&method, &uri), "{method} {uri}");
                assert!(!self.personal(&method, &uri), "{method} {uri}");
            }
        }
    }

    #[test]
    fn mesh_viewer_checks_explicit_references_even_for_signed_playback() {
        let first = Uuid::new_v4();
        let second = Uuid::new_v4();
        let stream = |source| {
            format!("/Videos/{first}/stream?Static=true&MediaSourceId={source}")
                .parse::<Uri>()
                .unwrap()
        };
        assert_eq!(
            Viewer::references(&stream(first), &[]).unwrap(),
            vec![first]
        );
        assert!(Viewer::references(&stream(second), &[]).is_err());
        assert!(Viewer::references(&"/LiveTv/Channels".parse().unwrap(), &[]).is_err());
        let playback = format!("/Items/{first}/PlaybackInfo").parse().unwrap();
        assert!(
            Viewer::references(
                &playback,
                json!({"MediaSourceId":second}).to_string().as_bytes()
            )
            .is_err()
        );
        let catalog = format!("/Items?ParentId={first}&Ids={second}")
            .parse()
            .unwrap();
        assert_eq!(
            Viewer::references(&catalog, &[]).unwrap(),
            vec![first, second]
        );
    }

    #[test]
    fn personal_routes_never_select_another_user_or_grant_library_management() {
        let mut v = Viewer {
            library: Uuid::new_v4(),
            folder: Uuid::new_v4(),
            user: Uuid::new_v4(),
            requests: false,
            friend_access: false,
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
        let info = format!("/Items/{item}/PlaybackInfo").parse().unwrap();
        assert!(!v.transcode(&Method::POST, &info));
        v.requests = true;
        assert!(!v.transcode(&Method::POST, &info));
        v.friend_access = true;
        assert!(v.transcode(&Method::POST, &info));
        for suffix in ["master.m3u8", "main.m3u8", "hls1/main/1.ts"] {
            let path = format!("/Videos/{item}/{suffix}").parse().unwrap();
            assert!(v.transcode(&Method::GET, &path));
        }
        for path in [
            "/Bluefin/Connect/Devices",
            "/Bluefin/Connect/Storage", "/LiveTv/Timers", "/System/Shutdown", "/Videos/ActiveEncodings",
        ] {
            for verb in [Method::GET, Method::POST, Method::DELETE] {
                let uri = path.parse().unwrap();
                assert!(!v.transcode(&verb, &uri) && !v.personal(&verb, &uri));
            }
        }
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
