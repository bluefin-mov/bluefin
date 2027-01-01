//! Disposable library owner, three installations, six real viewer sessions.
//! All grants come from the server. Provide BLUEFIN_TEST_FFMPEG and
//! BLUEFIN_TEST_FFPROBE for the generated silent tracks and color frames.
use super::*;
use uuid::Uuid;

const APPROVE: &str = "/Bluefin/Accounts/Mesh/DeviceAccess/Approve";
const WITHDRAW: &str = "/Bluefin/Accounts/Mesh/DeviceAccess/Withdraw";
const CHOICES: &str = "/Bluefin/Accounts/Mesh/DeviceAccess/Libraries";
const FRIEND: &str =
    "Share library with requests, playback transcoding, private storage and read-only invitations";
const LIST: &str = "/Items?Recursive=true&IncludeItemTypes=Movie,Audio,Episode&Limit=20";

// Indexes into the six grants below. All three share one music library.
const LISTENER: usize = 1;
const PARENT: usize = 2;
const CHILD: usize = 3;

struct Library {
    folder: Uuid,
    item: Uuid,
    audio: bool,
    prefix: Vec<u8>,
}

impl Library {
    fn stream(&self) -> String {
        let route = if self.audio { "Audio" } else { "Videos" };
        format!("/{route}/{}/stream?Static=true", self.item.simple())
    }

    fn history(&self) -> String {
        format!("/UserItems/{}/UserData", self.item.simple())
    }
}

fn id(value: &Value) -> Uuid {
    Uuid::parse_str(value.as_str().unwrap()).unwrap()
}

async fn collection(ctx: &HttpContext<'_>, kind: &str, path: &Path) -> Uuid {
    let mut url = reqwest::Url::parse(&format!("{}/Library/VirtualFolders", ctx.base)).unwrap();
    url.query_pairs_mut()
        .append_pair("name", kind)
        .append_pair("collectionType", kind)
        .append_pair("paths", path.to_str().unwrap())
        .append_pair("refreshLibrary", "false");
    expect_http(
        ctx.client,
        ctx.base,
        "POST",
        &format!("{}?{}", url.path(), url.query().unwrap()),
        ctx.admin,
        Value::Null,
        204,
    )
    .await;
    let folders = expect_http(
        ctx.client,
        ctx.base,
        "GET",
        url.path(),
        ctx.admin,
        Value::Null,
        200,
    )
    .await;
    id(&folders
        .as_array()
        .unwrap()
        .iter()
        .find(|f| f["Name"] == kind)
        .unwrap()["ItemId"])
}

async fn catalog(ctx: &HttpContext<'_>) -> (Vec<Library>, Vec<Uuid>) {
    let mut folders = Vec::new();
    let mut prefix = Vec::new();
    for (kind, file) in [
        ("movies", "Fixture Feature.mp4"),
        ("music", "Fixture Silence.wav"),
        ("tvshows", "Example/Season 01/Example S01E01.mp4"),
    ] {
        let root = ctx.root.join(kind);
        let path = root.join(file);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let mut fixture =
            std::process::Command::new(std::env::var_os("BLUEFIN_TEST_FFMPEG").unwrap());
        fixture.args([
            "-nostdin",
            "-v",
            "error",
            "-filter_threads",
            "1",
            "-f",
            "lavfi",
            "-i",
        ]);
        if kind == "music" {
            fixture.args([
                "anullsrc=r=48000:cl=stereo",
                "-t",
                "90",
                "-c:a",
                "pcm_s16le",
            ]);
        } else {
            fixture.args([
                "color=blue:s=320x180:r=12",
                "-t",
                "4",
                "-an",
                "-c:v",
                "mpeg4",
            ]);
        }
        assert!(
            fixture
                .args(["-threads", "1"])
                .arg(&path)
                .status()
                .unwrap()
                .success()
        );
        let mut head = vec![0; 64];
        std::fs::File::open(&path)
            .unwrap()
            .read_exact(&mut head)
            .unwrap();
        prefix.push(head);
        folders.push(collection(ctx, kind, &root).await);
    }
    let mut private = Vec::new();
    for kind in ["photos", "files"] {
        let path = ctx.root.join(kind);
        std::fs::create_dir(&path).unwrap();
        private.push(collection(ctx, kind, &path).await);
    }
    expect_http(
        ctx.client,
        ctx.base,
        "POST",
        "/Library/Refresh",
        ctx.admin,
        Value::Null,
        204,
    )
    .await;
    let page = tokio::time::timeout(DEADLINE, async {
        loop {
            let page = expect_http(
                ctx.client,
                ctx.base,
                "GET",
                LIST,
                ctx.admin,
                Value::Null,
                200,
            )
            .await;
            let items = page["Items"].as_array().unwrap();
            if items.len() == 3 {
                break page;
            }
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
    })
    .await
    .expect("expected a movie, audio and episode in the owner's index");
    let libraries = ["Movie", "Audio", "Episode"]
        .into_iter()
        .enumerate()
        .map(|(i, kind)| {
            let row = page["Items"]
                .as_array()
                .unwrap()
                .iter()
                .find(|v| v["Type"] == kind)
                .unwrap();
            Library {
                folder: folders[i],
                item: id(&row["Id"]),
                audio: i == 1,
                prefix: prefix[i].clone(),
            }
        })
        .collect();
    (libraries, private)
}

struct Person {
    key: DeviceIdentity,
    endpoint: PqcEndpoint,
}

impl Person {
    async fn new() -> Self {
        let key = DeviceIdentity::generate().unwrap();
        let endpoint = PqcEndpoint::client(&key).await.unwrap();
        Self { key, endpoint }
    }
}

// The host freezes the chosen folder before native review and serializes
// ApproveInput in declaration order. Verify that exact canonical digest.
#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct Decision {
    friend_access: bool,
    folder_id: Uuid,
    registration_id: String,
    request_id: String,
    recipient_fingerprint: String,
}

struct Grant<'a> {
    person: &'a Person,
    media: &'a Library,
    decision: Value,
    resolve: Value,
    session: String,
    viewer: Uuid,
    count: usize,
}

enum Access<'a> {
    Viewer,
    Friend,
    Guest(&'a Grant<'a>),
}

async fn approve_library<'a>(
    ctx: &HttpContext<'_>,
    address: &ServerAddress,
    person: &'a Person,
    media: &'a Library,
    n: u8,
    access: Access<'_>,
    private: &[Uuid],
) -> (Value, Value) {
    let register = json!({"version":1,"body":{"type":"device_access_register","device_label":"Viewer","request_id":vec![n;32]}});
    let requested = rpc(&person.endpoint, address, &register).await;
    assert_eq!(requested["body"]["type"], "device_access_registered");
    let reg: Vec<u8> =
        serde_json::from_value(requested["body"]["registration_id"].clone()).unwrap();
    let friend = matches!(access, Access::Friend);
    let input = Decision {
        friend_access: friend,
        folder_id: media.folder,
        registration_id: reg.iter().map(|b| format!("{b:02x}")).collect(),
        request_id: format!("{:02x}", n + 20).repeat(32),
        recipient_fingerprint: Sha256::digest(person.key.public_key())
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect(),
    };
    let decision = serde_json::to_value(&input).unwrap();
    let resolve = json!({"version":1,"body":{"type":"device_access_resolve","request_id":vec![n+40;32],"registration_id":reg}});
    let pending = rpc(&person.endpoint, address, &resolve).await;
    assert_eq!(pending["body"]["state"], "pending");
    let post = async |decision: &Value, status| match access {
        Access::Viewer | Access::Friend => {
            expect_http(
                ctx.client,
                ctx.base,
                "POST",
                APPROVE,
                ctx.admin,
                decision.clone(),
                status,
            )
            .await
        }
        Access::Guest(p) => {
            mesh_post_json(
                &p.person.endpoint,
                address,
                &p.session,
                APPROVE,
                decision.clone(),
                status,
            )
            .await
        }
    };
    // Excluded folders must be refused before they generate an approval.
    for folder in private {
        let mut denied = decision.clone();
        denied["folderId"] = json!(folder);
        post(&denied, 403).await;
    }
    assert_review_consumed(ctx.root).await;
    let prompt = post(&decision, 428).await;
    let action = if friend { FRIEND } else { "Share library" };
    approve_bytes(
        ctx.root,
        "POST",
        APPROVE,
        &serde_json::to_vec(&input).unwrap(),
        action,
        prompt,
    )
    .await;
    let approved = post(&decision, 200).await;
    assert_eq!(approved["state"], "approved");
    assert_eq!(approved["friendAccess"], friend);
    assert_eq!(id(&approved["folderId"]), media.folder);
    assert_review_consumed(ctx.root).await;
    (decision, resolve)
}

async fn redeem<'a>(
    ctx: &HttpContext<'_>,
    address: &ServerAddress,
    person: &'a Person,
    media: &'a Library,
    n: u8,
    approval: (Value, Value),
) -> Grant<'a> {
    let (decision, resolve) = approval;
    let redeemed = rpc(&person.endpoint, address, &resolve).await;
    assert_eq!(redeemed["body"]["state"], "approved");
    let session = redeemed["body"]["session"]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let who = me(&person.endpoint, address, &session).await;
    assert_eq!(who["BluefinViewerCheck"], 1);
    assert_eq!(who["BluefinFriendAccess"], decision["friendAccess"]);
    for field in [
        "IsAdministrator",
        "EnableSharedDeviceControl",
        "EnableRemoteControlOfOtherUsers",
        "EnableContentDeletion",
        "EnableContentDownloading",
        "EnablePublicSharing",
        "EnableMediaConversion",
    ] {
        assert_eq!(
            who["Policy"][field], false,
            "viewer must not inherit {field}"
        );
    }
    let viewer: String =
        sqlx::query_scalar("SELECT ViewerId FROM BluefinScopedViewers WHERE SessionId=?")
            .bind(&session)
            .fetch_one(&mut read_database(ctx.root).await)
            .await
            .unwrap();
    let viewer = Uuid::parse_str(&viewer).unwrap();
    assert_ne!(viewer, id(&who["Id"]));
    eprintln!("verified session {n} with native review and a private viewer");
    Grant {
        person,
        media,
        decision,
        resolve,
        session,
        viewer,
        count: usize::from(n),
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "requires a retained candidate executable and its exact SHA-256 on loopback"]
async fn actual_binary_delegated_viewing_is_isolated_and_revocable() {
    assert!(std::env::var_os("BLUEFIN_TEST_RELAY_URL").is_none());
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let client = process_client();
    let mut process = Process::start(root, &[]).await;
    let base = process.base.clone();
    let auth = authenticate_admin(&client, &base).await;
    let admin = auth["AccessToken"].as_str().unwrap();
    let ctx = HttpContext {
        root,
        client: &client,
        base: &base,
        admin,
    };
    let mut address = issue(&ctx, "device_connect", auth["User"]["Id"].as_str())
        .await
        .server_address();
    assert!(address.relay_urls.is_empty());
    address.direct_addresses.retain(|a| a.ip().is_loopback());
    assert!(!address.direct_addresses.is_empty());
    let (media, private) = catalog(&ctx).await;
    eprintln!("owner indexed all three fixture types");
    // The owner approves two libraries for the first recipient, three
    // for the Friend, and delegates the remaining music-only viewer via
    // that Friend. The independent listener shares the exact same track.
    let independent = Person::new().await;
    let friend = Person::new().await;
    let guest = Person::new().await;
    let mut grants = Vec::new();
    for (person, lib) in [
        (&independent, 0),
        (&independent, 1),
        (&friend, 1),
        (&guest, 1),
        (&friend, 0),
        (&friend, 2),
    ] {
        let n = u8::try_from(grants.len() + 1).unwrap();
        let role = match grants.len() {
            PARENT => Access::Friend,
            CHILD => Access::Guest(&grants[PARENT]),
            _ => Access::Viewer,
        };
        let exclusions = match grants.len() {
            0 => private.as_slice(),
            // The owner holds other eligible libraries. Only the
            // explicit music grant may sponsor the guest's introduction.
            CHILD => &[media[0].folder, media[2].folder][..],
            _ => &[],
        };
        let approval =
            approve_library(&ctx, &address, person, &media[lib], n, role, exclusions).await;
        grants.push(redeem(&ctx, &address, person, &media[lib], n, approval).await);
    }
    // Leave a second approved handoff unclaimed. Withdrawing its parent
    // must invalidate it too, even though it has no viewer to disconnect.
    let (_, unclaimed) = approve_library(
        &ctx,
        &address,
        &guest,
        &media[1],
        7,
        Access::Guest(&grants[PARENT]),
        &[],
    )
    .await;
    assert_eq!(
        grants
            .iter()
            .map(|g| g.viewer)
            .collect::<std::collections::HashSet<_>>()
            .len(),
        6
    );
    let mut database = read_database(root).await;
    let linked: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM BluefinDeviceAccess c
          JOIN BluefinDeviceAccess p ON c.ParentSessionId=p.SessionId
          JOIN BluefinMeshSessions child ON child.Id=c.SessionId
          JOIN BluefinMeshSessions parent ON parent.Id=p.SessionId
          WHERE c.SessionId=? AND p.SessionId=? AND p.ParentSessionId IS NULL
          AND c.State='consumed' AND p.State='consumed'
          AND c.UserId=p.UserId AND c.FolderId=p.FolderId
          AND c.FriendAccess=0 AND p.FriendAccess=1
          AND child.DevicePublicKey!=parent.DevicePublicKey
          AND child.Expires<=parent.Expires AND child.Revoked=0 AND parent.Revoked=0)",
    )
    .bind(&grants[CHILD].session)
    .bind(&grants[PARENT].session)
    .fetch_one(&mut database)
    .await
    .unwrap();
    assert!(
        linked,
        "guest requires an active, scoped, time-bounded parent"
    );
    database.close().await.unwrap();
    matrix(&ctx, &address, &grants, &media).await;
    let denied = rpc(&guest.endpoint, &address, &unclaimed).await;
    assert_eq!(denied["body"]["state"], "denied");
    assert!(denied["body"].get("session").is_none());
    eprintln!("unredeemed invitation denied after Friend withdrawal");
    restart_process(&ctx, &mut process).await;
    for (i, grant) in grants.iter().enumerate() {
        if [0, PARENT, CHILD].contains(&i) {
            grant.retired(&address).await;
        } else {
            grant.live(&address).await;
        }
    }
    eprintln!(
        "withdrawals, remaining playback and independent histories verified after server restart"
    );
    drop(grants);
    for p in [independent, friend, guest] {
        p.endpoint.close().await;
    }
    process.stop_after_lifetimes(&client, admin, 2).await;
}

impl Grant<'_> {
    async fn idle(&self, addr: &ServerAddress) -> PqcConnection {
        let mut conn = self.person.endpoint.connect_server(addr).await.unwrap();
        self.verify_viewer(&mut conn).await;
        conn
    }

    async fn verify_viewer(&self, conn: &mut PqcConnection) {
        conn.send(&control(conn, &self.session)).await.unwrap();
        let (status, bytes) = read_control_response(conn).await;
        assert_eq!(status, 200);
        let who: Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(who["BluefinViewerCheck"], 1);
        assert_eq!(who["Policy"]["EnableAllFolders"], false);
        let [selected] = who["Policy"]["EnabledFolders"]
            .as_array()
            .unwrap()
            .as_slice()
        else {
            panic!("viewer must have exactly one folder")
        };
        assert_eq!(id(selected), self.media.folder);
    }

    async fn get(&self, addr: &ServerAddress, path: &str) -> Value {
        let (status, body) = mesh_get(&self.person.endpoint, addr, &self.session, path, None).await;
        assert_eq!(status, 200);
        serde_json::from_slice(&body).unwrap()
    }

    // Verify a good request over this exact authenticated connection before
    // requiring the bridge to close it or return an explicit denial.
    async fn refused(&self, addr: &ServerAddress, path: &str, media: bool) {
        let mut peer = self.idle(addr).await;
        let mut req = control(&peer, &self.session);
        req["body"]["request"]["path"] = json!(path);
        if media {
            req["body"]["type"] = json!("media");
            req["body"]["request"]["headers"] = json!([["range", "bytes=0-63"]]);
        }
        peer.send(&req).await.unwrap();
        match peer.receive::<Value>().await {
            Ok(head) => {
                assert_eq!(head["body"]["type"], "response_head");
                assert!(
                    matches!(head["body"]["status"].as_u64(), Some(401 | 403))
                        || (media && head["body"]["status"] == 404),
                    "expected route refusal, got {}",
                    head["body"]["status"]
                );
            }
            Err(MeshError::Closed | MeshError::Network) => assert_closed(&peer).await,
            Err(e) => panic!("unexpected refusal error: {e:?}"),
        }
        peer.close().await;
    }

    async fn play(&self, addr: &ServerAddress) {
        let items = self.get(addr, LIST).await;
        let [shown] = items["Items"].as_array().unwrap().as_slice() else {
            panic!("expected one item in this grant")
        };
        assert_eq!(id(&shown["Id"]), self.media.item);
        for _ in 0..self.count {
            let mut conn = self.person.endpoint.connect_server(addr).await.unwrap();
            let mut msg = control(&conn, &self.session);
            msg["body"]["request"] = json!({"method":"POST","path":"/Sessions/Playing","headers":[["content-type","application/json"]],
                "body":serde_json::to_vec(&json!({"ItemId":self.media.item,"PlayMethod":"DirectPlay"})).unwrap()});
            conn.send(&msg).await.unwrap();
            let (status, bytes) = read_control_response(&mut conn).await;
            assert_eq!(status, 204, "playback start");
            assert!(bytes.is_empty());
            conn.close().await;
        }
        self.live(addr).await;
    }

    async fn live(&self, addr: &ServerAddress) {
        let (status, bytes) = mesh_get(
            &self.person.endpoint,
            addr,
            &self.session,
            &self.media.stream(),
            Some("bytes=0-63"),
        )
        .await;
        assert_eq!(status, 206);
        assert_eq!(bytes, self.media.prefix);
        let saved = self.get(addr, &self.media.history()).await;
        assert_eq!(saved["PlayCount"], self.count);
        assert_eq!(id(&saved["ItemId"]), self.media.item);
    }

    async fn retired(&self, addr: &ServerAddress) {
        let denied = rpc(&self.person.endpoint, addr, &self.resolve).await;
        assert_eq!(denied["body"]["state"], "denied");
        assert!(denied["body"].get("session").is_none());
        let mut conn = self.person.endpoint.connect_server(addr).await.unwrap();
        conn.send(&control(&conn, &self.session)).await.unwrap();
        assert!(matches!(
            conn.receive::<Value>().await,
            Err(MeshError::Network | MeshError::Closed)
        ));
        assert_closed(&conn).await;
        conn.close().await;
    }
}

async fn assert_closed(conn: &PqcConnection) {
    tokio::time::timeout(Duration::from_secs(5), async {
        while !conn.is_closed() {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("peer was not retired");
}

async fn check_sessions(ctx: &HttpContext<'_>, grants: &[Grant<'_>], removed: &[usize]) {
    let sessions = expect_http(
        ctx.client,
        ctx.base,
        "GET",
        "/Sessions",
        ctx.admin,
        Value::Null,
        200,
    )
    .await;
    for (i, g) in grants.iter().enumerate() {
        let present = sessions.as_array().unwrap().iter().any(|s| {
            if s["UserId"].as_str().and_then(|u| Uuid::parse_str(u).ok()) != Some(g.viewer)
                || !s["NowPlayingItem"].is_object()
            {
                return false;
            }
            assert_eq!(
                id(&s["NowPlayingItem"]["Id"]),
                g.media.item,
                "wrong Now Playing item"
            );
            true
        });
        assert_eq!(present, !removed.contains(&i), "Now playing for grant {i}");
    }
}

async fn withdraw(ctx: &HttpContext<'_>, grant: &Grant<'_>) {
    let reply = reviewed(
        ctx,
        "POST",
        WITHDRAW,
        grant.decision.clone(),
        "Withdraw library access",
        200,
    )
    .await;
    assert_eq!(reply["state"], "removed");
}

async fn matrix(
    ctx: &HttpContext<'_>,
    addr: &ServerAddress,
    grants: &[Grant<'_>],
    media: &[Library],
) {
    use futures_util::future::join_all;
    join_all(grants.iter().map(|g| g.play(addr))).await;
    check_sessions(ctx, grants, &[]).await;
    eprintln!("six concurrent starts, exact media prefixes and distinct play counts 1 through 6");
    let child = &grants[CHILD];
    let choices = grants[PARENT].get(addr, CHOICES).await;
    assert_eq!(choices["allowFriendAccess"], false);
    assert_eq!(choices["libraries"].as_array().unwrap().len(), 1);
    assert_eq!(id(&choices["libraries"][0]["folderId"]), child.media.folder);
    for path in ["/Bluefin/Discovery/Search", "/Bluefin/Connect/Storage"] {
        child.refused(addr, path, false).await;
    }
    for (index, g) in grants.iter().enumerate() {
        if index != PARENT {
            g.refused(addr, CHOICES, false).await;
        }
        for path in [
            "/Bluefin/Connect/Devices",
            "/Bluefin/Accounts/Settings",
            "/System/Configuration",
        ] {
            g.refused(addr, path, false).await;
        }
        for other in media {
            if g.media.folder != other.folder {
                g.refused(addr, &other.stream(), true).await;
            }
        }
    }
    assert_review_consumed(ctx.root).await;
    eprintln!(
        "six viewer policies, 18 admin/device route denials, 12 other-folder denials and empty approval inbox verified"
    );
    let mut idle = join_all(grants.iter().map(|g| g.idle(addr))).await;
    for (target, removed) in [(0, &[0usize][..]), (PARENT, &[0usize, PARENT, CHILD][..])] {
        if target == PARENT {
            // Start three simultaneous streams of the same track. Only
            // the independent viewer's transfer may finish after withdrawal.
            let connections = join_all(
                [LISTENER, PARENT, CHILD].map(|i| grants[i].person.endpoint.connect_server(addr)),
            )
            .await;
            let active = join_all(
                connections
                    .into_iter()
                    .zip([LISTENER, PARENT, CHILD])
                    .map(|(c, i)| Stream::begin(c.unwrap(), &grants[i])),
            )
            .await;
            withdraw(ctx, &grants[target]).await;
            tokio::time::timeout(
                Duration::from_secs(25),
                join_all(
                    active
                        .into_iter()
                        .zip(["independent", "friend", "guest"])
                        .map(|(r, viewer)| r.finish(viewer)),
                ),
            )
            .await
            .expect("three active transfers must settle");
            eprintln!("independent 16 MiB range completed, Friend and guest transfers interrupted");
        } else {
            withdraw(ctx, &grants[target]).await;
        }
        for (i, (g, conn)) in grants.iter().zip(&mut idle).enumerate() {
            if removed.contains(&i) {
                assert_closed(conn).await;
                g.retired(addr).await;
            } else {
                g.verify_viewer(conn).await;
                g.live(addr).await;
            }
        }
        check_sessions(ctx, grants, removed).await;
        eprintln!("{} viewers removed, others still active", removed.len());
    }
    for mut conn in idle {
        conn.close().await;
    }
}

// Hold back the reader after the first record. There may be bytes in flight
// when the owner withdraws. Require a transport close strictly before the
// requested range completes. A timeout or an ordinary EOF is a failure.
const RANGE: usize = 16 * 1024 * 1024;
struct Stream {
    conn: PqcConnection,
    bytes: usize,
}
impl Stream {
    async fn begin(mut conn: PqcConnection, grant: &Grant<'_>) -> Self {
        let mut input = control(&conn, &grant.session);
        input["body"]["type"] = json!("media");
        input["body"]["request"]["path"] = json!(grant.media.stream());
        input["body"]["request"]["headers"] = json!([
            ["range", format!("bytes=0-{}", RANGE - 1)],
            ["accept", bluefin_mesh_connect::protocol::COMPACT_ACCEPT]
        ]);
        conn.send(&input).await.unwrap();
        let head: Value = conn.receive().await.unwrap();
        assert_eq!(head["body"]["type"], "response_head");
        assert_eq!(head["body"]["status"], 206);
        let first = conn.receive_response_part(true).await.unwrap().unwrap();
        assert!(first.starts_with(&grant.media.prefix));
        assert!(first.len() < RANGE);
        Self {
            conn,
            bytes: first.len(),
        }
    }

    async fn finish(mut self, viewer: &str) {
        let live = viewer == "independent";
        let mut data = Vec::new();
        loop {
            match self.conn.receive_response_part_into(true, &mut data).await {
                Ok(Some(bytes)) => {
                    self.bytes += bytes.len();
                    assert!(self.bytes <= RANGE);
                }
                Ok(None) => {
                    assert!(live, "withdrawn stream reached an ordinary end");
                    assert_eq!(self.bytes, RANGE);
                    break;
                }
                Err(MeshError::Network | MeshError::Closed) => {
                    assert!(!live, "an unrelated stream was interrupted");
                    assert_closed(&self.conn).await;
                    assert!(self.bytes < RANGE);
                    eprintln!(
                        "retired {viewer} stream received {} of {RANGE} requested bytes in total",
                        self.bytes
                    );
                    break;
                }
                Err(e) => panic!("invalid streaming outcome {e:?}"),
            }
        }
        self.conn.close().await;
    }
}
