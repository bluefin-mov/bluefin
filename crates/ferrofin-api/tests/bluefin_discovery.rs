//! Exercise discovery permission/body gates through the real HTTP router.
use axum::{
    body::{Body, to_bytes},
    http::{Request, StatusCode},
};
use bluefin_discovery::DiscoveryService;
use ferrofin_api::{
    create_router,
    test_support::{authed_fake_state_with_policy, elevated_fake_state, fake_state},
};
use ferrofin_model::users::UserPolicy;
use serde_json::{Value, json};
use tower::ServiceExt;

#[tokio::test]
async fn anonymous_nonadmin_and_api_key_cannot_use_viewer_discovery_or_admin_configuration() {
    let root = tempfile::tempdir().unwrap();
    let service = DiscoveryService::open(&root.path().join("private.json")).unwrap();
    for (state, path, status) in [
        (
            fake_state(),
            "/Bluefin/Discovery/Search?query=original",
            StatusCode::UNAUTHORIZED,
        ),
        (
            authed_fake_state_with_policy(UserPolicy::default()),
            "/Bluefin/Admin/Discovery",
            StatusCode::FORBIDDEN,
        ),
        (
            elevated_fake_state(),
            "/Bluefin/Discovery/Search?query=original",
            StatusCode::FORBIDDEN,
        ),
    ] {
        let response = create_router(state.with_discovery(service.clone()))
            .oneshot(Request::builder().uri(path).body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(response.status(), status, "{path}");
    }
}

#[tokio::test]
async fn session_catalog_capabilities_follow_the_current_request_and_viewer_grant() {
    use ferrofin_api::test_support::{
        authed_fake_state, authenticated_user_info, user_session_state_with_plugins,
    };

    let root = tempfile::tempdir().unwrap();
    let service = DiscoveryService::open(&root.path().join("private.json")).unwrap();
    let viewer_id = authenticated_user_info().user_id();
    let session = "fixture-current-catalog-session";
    // Capabilities are local. A reachable provider is neither required nor contacted.
    let settings = serde_json::from_value(json!({
        "expectedRevision": 0, "enabled": true, "exposeToClients": true,
        "baseUrl": "http://127.0.0.1:9876", "allowLocalHttp": true, "sessionCatalog": true,
        "viewers": [{"userId": viewer_id, "upstreamUserId": 7, "search": true, "requests": false}]
    }))
    .unwrap();
    service.save(settings).await.unwrap();
    let signed_in = user_session_state_with_plugins(fake_state().plugins.clone(), session);
    // The two requests have the same user ID. A previous successful lookup
    // must not authorize the next request when it has no session token.
    for (state, current) in [(signed_in, true), (authed_fake_state(), false)] {
        let response = create_router(state.with_discovery(service.clone()))
            .oneshot(
                Request::builder()
                    .uri("/Bluefin/Capabilities")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let bytes = to_bytes(response.into_body(), 65536).await.unwrap();
        assert!(!String::from_utf8_lossy(&bytes).contains(session));
        let caps: Value = serde_json::from_slice(&bytes).unwrap();
        if current {
            assert_eq!(caps["discovery"]["search"], true);
            assert_eq!(caps["discovery"]["requests"], false);
        } else {
            assert!(caps["discovery"].is_null());
        }
    }
}

#[tokio::test]
async fn admin_write_is_cas_write_only_and_unknown_request_fields_cannot_elevate() {
    let root = tempfile::tempdir().unwrap();
    let service = DiscoveryService::open(&root.path().join("private.json")).unwrap();
    let app = create_router(elevated_fake_state().with_discovery(service.clone()));
    let update = json!({"expectedRevision":0,"enabled":false,"exposeToClients":false,
        "baseUrl":"https://requests.example.com","allowLocalHttp":false,"apiKey":"fixture-private-key","viewers":[]});
    for (expected, status) in [(0, StatusCode::OK), (0, StatusCode::CONFLICT)] {
        let mut body = update.clone();
        body["expectedRevision"] = json!(expected);
        let response = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("PUT")
                    .uri("/Bluefin/Admin/Discovery")
                    .header("content-type", "application/json")
                    .body(Body::from(body.to_string()))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), status);
        let bytes = to_bytes(response.into_body(), 16384).await.unwrap();
        assert!(!String::from_utf8_lossy(&bytes).contains("fixture-private-key"));
    }
    let response = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/Bluefin/Admin/Discovery")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let snapshot: Value =
        serde_json::from_slice(&to_bytes(response.into_body(), 16384).await.unwrap()).unwrap();
    assert_eq!(snapshot["credentialConfigured"], true);
    assert!(snapshot.get("apiKey").is_none());
    let user =
        create_router(authed_fake_state_with_policy(UserPolicy::default()).with_discovery(service));
    let response=user.clone().oneshot(Request::builder().uri("/Bluefin/Discovery/Search?query=original&userId=00000000000000000000000000000001").body(Body::empty()).unwrap()).await.unwrap();
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    let response=user.oneshot(Request::builder().method("POST").uri("/Bluefin/Discovery/Requests").header("content-type","application/json").body(Body::from(json!({"actionId":"00000000-0000-0000-0000-000000000001","selections":[],"authorizedUseConfirmed":true,"userId":1,"ignoreQuota":true}).to_string())).unwrap()).await.unwrap();
    assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
}

/// An isolated acquisition acceptance path. Bluefin's router, discovery service,
/// scoped Seerr adapter, scheduled library refresh, scanner, NFO reader, SQLite
/// repositories and search manager are real. Seerr approval, Radarr and the
/// download origin are deterministic loopback fixtures; this does not qualify
/// a deployed Seerr/arr service, an indexer or a real download client.
mod acquisition {
    use super::*;
    use axum::{
        Json, Router,
        extract::State,
        http::HeaderMap,
        routing::{get, post},
    };
    use ferrofin_api::{AppState, test_support::*};
    use ferrofin_core::{
        AggregateFolderStore, FerrofinItemCountService, FerrofinItemPersistenceService,
        FerrofinItemRepository, FerrofinLibraryManager, FerrofinPeopleRepository,
        FerrofinSearchManager, FerrofinTaskManager, FerrofinUserManager,
        FerrofinVirtualFolderManager, LibraryScanner, RefreshLibraryTask,
        file_system::FerrofinFileSystem,
        item_type_lookup::{IdDerivation, ItemTypeLookup},
    };
    use ferrofin_db::Database;
    use ferrofin_model::{
        configuration::{LibraryOptions, MediaPathInfo},
        entities::CollectionTypeOptions,
        tasks::{TaskCompletionStatus, TaskState},
    };
    use ferrofin_traits::{
        library::{LibraryManager, SearchManager, UserManager, VirtualFolderManager},
        persistence::ItemRepository,
        tasks::TaskManager,
    };
    use std::{
        path::PathBuf,
        sync::{
            Arc, OnceLock,
            atomic::{AtomicU64, Ordering},
        },
        time::Duration,
    };
    use tokio::sync::Mutex;
    use uuid::Uuid;

    const TITLE: &str = "Bluefin Original Test Pattern";
    const TMDB: u64 = 900_000_001;
    const SEERR_KEY: &str = "isolated-seerr-fixture-key";
    const APPROVER_KEY: &str = "isolated-approver-fixture-key";
    const ARR_KEY: &str = "isolated-radarr-fixture-key";
    // Original synthetic blue frame, generated for this test (no third-party
    // media): ffmpeg -f lavfi -i color=c=blue:s=16x16:r=5:d=0.2 -an
    // -c:v libx264 -pix_fmt yuv420p -map_metadata -1 -movflags +faststart.
    const ORIGINAL: &[u8] = include_bytes!("data/acquisition-original.mp4");

    struct Provider {
        base: OnceLock<String>,
        library: PathBuf,
        viewer_id: String,
        request: Mutex<Vec<Value>>,
        arr: Mutex<Vec<Value>>,
        // Seerr media status: 1 unknown, 2 pending, 3 processing, 5 available.
        status: AtomicU64,
        downloads: AtomicU64,
    }
    impl Provider {
        fn scoped(&self, headers: &HeaderMap) {
            assert_eq!(headers.get("x-api-key").unwrap(), SEERR_KEY);
            assert_eq!(headers.get("x-api-user").unwrap(), "7");
            assert!(!headers.contains_key("authorization"));
        }
        fn movie(&self) -> PathBuf {
            self.library
                .join(format!("{TITLE} (2026)"))
                .join(format!("{TITLE} (2026).mp4"))
        }
    }

    async fn identity(State(p): State<Arc<Provider>>, headers: HeaderMap) -> Json<Value> {
        p.scoped(&headers);
        Json(json!({"id":7,"permissions":32,"jellyfinUserId":p.viewer_id}))
    }
    async fn catalog(State(p): State<Arc<Provider>>, headers: HeaderMap) -> Json<Value> {
        p.scoped(&headers);
        Json(json!({"page":1,"totalPages":1,"results":[{
            "id":TMDB,"mediaType":"movie","title":TITLE,"releaseDate":"2026-12-15",
            "overview":"Original synthetic media, authorized for this isolated test.",
            "mediaInfo":{"status":p.status.load(Ordering::SeqCst)}
        }]}))
    }
    async fn progress(State(p): State<Arc<Provider>>, headers: HeaderMap) -> Json<Value> {
        p.scoped(&headers);
        let status = p.status.load(Ordering::SeqCst);
        Json(json!({"id":TMDB, "mediaInfo":{"status":status, "requests":[
            {"id":5,"requestedBy":{"id":7},"status":if status==2 {1} else {2}},
            {"id":6,"requestedBy":{"id":8},"status":3}],
            "downloadStatus":[{"status":"downloading","size":1000,"sizeLeft":300,
                "timeLeft":"00:00:30","downloadId":"fixture-private"}]}}))
    }

    async fn request(
        State(p): State<Arc<Provider>>,
        headers: HeaderMap,
        Json(body): Json<Value>,
    ) -> (StatusCode, Json<Value>) {
        p.scoped(&headers);
        assert_eq!(
            body,
            json!({"mediaType":"movie","mediaId":TMDB,"is4k":false})
        );
        p.request.lock().await.push(body);
        p.status.store(2, Ordering::SeqCst);
        (
            StatusCode::CREATED,
            Json(json!({"id":77,"status":1,"requestedBy":{"id":7},"apiKey":SEERR_KEY})),
        )
    }
    async fn approve(State(p): State<Arc<Provider>>, headers: HeaderMap) -> Json<Value> {
        assert_eq!(headers.get("x-api-key").unwrap(), APPROVER_KEY);
        assert_eq!(
            p.status.load(Ordering::SeqCst),
            2,
            "approval requires an actual pending request"
        );
        p.status.store(3, Ordering::SeqCst);
        // Seerr, not Bluefin or its viewer, selects the arr server, profile,
        // root folder and search-on-add policy.
        let response = reqwest::Client::new()
            .post(format!("{}/api/v3/movie", p.base.get().unwrap()))
            .header("X-Api-Key", ARR_KEY)
            .json(&json!({"tmdbId":TMDB,"title":TITLE,"year":2026,
                "qualityProfileId":1,"rootFolderPath":p.library,"monitored":true,
                "addOptions":{"searchForMovie":true}}))
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::CREATED);
        Json(json!({"id":77,"status":2}))
    }
    async fn arr_add(
        State(p): State<Arc<Provider>>,
        headers: HeaderMap,
        Json(body): Json<Value>,
    ) -> (StatusCode, Json<Value>) {
        assert_eq!(headers.get("x-api-key").unwrap(), ARR_KEY);
        assert!(!headers.contains_key("x-api-user"));
        assert_eq!(body["tmdbId"], TMDB);
        assert_eq!(body["rootFolderPath"], p.library.to_string_lossy().as_ref());
        assert_eq!(body["qualityProfileId"], 1);
        assert_eq!(body["addOptions"]["searchForMovie"], true);
        p.arr.lock().await.push(body);
        // The download origin is fixed by this fixture. No catalog identity or
        // client input can select a remote media URL or destination path.
        let response = reqwest::Client::new()
            .get(format!("{}/original.mp4", p.base.get().unwrap()))
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(response.headers()["content-type"], "video/mp4");
        let bytes = response.bytes().await.unwrap();
        assert_eq!(
            bytes.as_ref(),
            ORIGINAL,
            "the downloaded media must match the original fixture exactly"
        );
        let movie = p.movie();
        tokio::fs::create_dir_all(movie.parent().unwrap())
            .await
            .unwrap();
        let staging = movie.with_extension("mp4.part");
        tokio::fs::write(&staging, bytes).await.unwrap();
        tokio::fs::rename(&staging, &movie).await.unwrap();
        tokio::fs::write(movie.with_extension("nfo"), format!(
            "<movie><title>{TITLE}</title><year>2026</year><uniqueid type=\"tmdb\" default=\"true\">{TMDB}</uniqueid><plot>Original synthetic media authorized for this test.</plot></movie>"
        )).await.unwrap();
        (
            StatusCode::CREATED,
            Json(json!({"id":91,"tmdbId":TMDB,"hasFile":true})),
        )
    }
    async fn media(
        State(p): State<Arc<Provider>>,
        headers: HeaderMap,
    ) -> ([(&'static str, &'static str); 1], &'static [u8]) {
        assert!(
            !headers.contains_key("x-api-key"),
            "provider credentials cannot travel to the media origin"
        );
        assert!(!headers.contains_key("authorization"));
        p.downloads.fetch_add(1, Ordering::SeqCst);
        ([("content-type", "video/mp4")], ORIGINAL)
    }

    struct Host {
        base: String,
        task: tokio::task::JoinHandle<()>,
    }
    impl Drop for Host {
        fn drop(&mut self) {
            self.task.abort();
        }
    }
    async fn serve(router: Router) -> Host {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let task = tokio::spawn(async move {
            axum::serve(listener, router).await.unwrap();
        });
        Host { base, task }
    }

    // Authentication and unrelated managers are isolated fakes. Media scanning,
    // persistence, request policy and search use production implementations.
    struct FixtureAuth(Arc<ferrofin_db::entities::users::UserEntity>);
    #[async_trait::async_trait]
    impl ferrofin_traits::net::AuthService for FixtureAuth {
        async fn authenticate(
            &self,
            _: &ferrofin_traits::net::RequestContext,
        ) -> Result<ferrofin_traits::options::AuthorizationInfo, ferrofin_traits::error::ServiceError>
        {
            Ok(ferrofin_traits::options::AuthorizationInfo {
                is_authenticated: true,
                user: Some(Arc::clone(&self.0)),
                ..Default::default()
            })
        }
    }
    fn client_state(
        library: Arc<dyn LibraryManager>,
        search: Arc<dyn SearchManager>,
        users: Arc<dyn UserManager>,
        viewer: Arc<ferrofin_db::entities::users::UserEntity>,
    ) -> AppState {
        AppState::new(
            library,
            users,
            Arc::new(FakeUserViews),
            Arc::new(FakeUserData),
            Arc::new(FakeMediaSources),
            Arc::new(FakeSessions),
            Arc::new(FakeSystem),
            Arc::new(FakeAppHost),
            Arc::new(FakeConfig),
            Arc::new(FakeProviders),
            Arc::new(FakeMusic),
            Arc::new(FakeSimilarItems),
            search,
            Arc::new(FakeDto),
            Arc::new(FakeAuthContext),
            Arc::new(FixtureAuth(viewer)),
            Arc::new(FakeQuickConnect),
            Arc::new(FakePlaylists),
            Arc::new(FakeCollections),
            Arc::new(FakeTvSeries),
            Arc::new(FakeSubtitles),
            Arc::new(FakeLyrics),
            Arc::new(FakeMediaSegments),
            Arc::new(FakeTrickplay),
            Arc::new(FakeDevices),
            Arc::new(FakeClientEventLogger),
            Arc::new(FakeApiKeys),
            Arc::new(FakeLocalization),
            Arc::new(FakeDisplayPreferences),
            Arc::new(FakeActivity),
            Arc::new(FakeFileSystem),
            Arc::new(FakeTasks),
        )
    }
    async fn json_response(response: reqwest::Response, status: StatusCode) -> Value {
        assert_eq!(response.status(), status);
        let text = response.text().await.unwrap();
        for secret in [SEERR_KEY, ARR_KEY, APPROVER_KEY] {
            assert!(!text.contains(secret));
        }
        serde_json::from_str(&text).unwrap()
    }
    async fn hints(client: &reqwest::Client, base: &str) -> Value {
        json_response(
            client
                .get(format!("{base}/Search/Hints"))
                .query(&[("searchTerm", TITLE), ("includeItemTypes", "Movie")])
                .send()
                .await
                .unwrap(),
            StatusCode::OK,
        )
        .await
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn approved_request_downloads_original_media_then_real_scan_makes_it_searchable() {
        let root = tempfile::tempdir().unwrap();
        let db = Database::connect_in_memory().await.unwrap();
        db.run_migrations().await.unwrap();
        let users: Arc<dyn UserManager> = Arc::new(FerrofinUserManager::new(db.clone()));
        let viewer = Arc::new(users.create_user("acquisition-viewer").await.unwrap());
        users
            .update_policy(
                Uuid::parse_str(&viewer.id).unwrap(),
                &UserPolicy {
                    enable_all_folders: true,
                    enable_media_playback: true,
                    enable_content_downloading: true,
                    ..UserPolicy::default()
                },
            )
            .await
            .unwrap();
        let media_root = root.path().join("movies");
        tokio::fs::create_dir(&media_root).await.unwrap();
        let p = Arc::new(Provider {
            base: OnceLock::new(),
            library: media_root.clone(),
            viewer_id: viewer.id.clone(),
            request: Mutex::new(vec![]),
            arr: Mutex::new(vec![]),
            status: AtomicU64::new(1),
            downloads: AtomicU64::new(0),
        });
        let upstream = serve(
            Router::new()
                .route("/api/v1/auth/me", get(identity))
                .route("/api/v1/search", get(catalog))
                .route("/api/v1/movie/{id}", get(progress))
                .route("/api/v1/request", post(request))
                .route("/api/v1/request/77/approve", post(approve))
                .route("/api/v3/movie", post(arr_add))
                .route("/original.mp4", get(media))
                .with_state(Arc::clone(&p)),
        )
        .await;
        p.base.set(upstream.base.clone()).unwrap();
        let service = DiscoveryService::open(&root.path().join("discovery.json")).unwrap();
        service.save(serde_json::from_value(json!({
            "expectedRevision":0,"enabled":true,"exposeToClients":true,
            "baseUrl":upstream.base,"allowLocalHttp":true,"apiKey":SEERR_KEY,
            "viewers":[{"userId":viewer.id,"upstreamUserId":7,"search":true,"requests":true}]
        })).unwrap()).await.unwrap();

        let roots = AggregateFolderStore::new(
            db.clone(),
            IdDerivation::LegacyLowercase,
            root.path().join("root"),
            root.path().join("data"),
        )
        .ensure()
        .await
        .unwrap();
        let persistence = Arc::new(FerrofinItemPersistenceService::new(db.clone()));
        let folders: Arc<dyn VirtualFolderManager> = Arc::new(
            FerrofinVirtualFolderManager::new(root.path().join("root/default"))
                .with_item_store(persistence.clone())
                .with_physical_root(db.clone(), roots.aggregate),
        );
        folders
            .add_virtual_folder(
                "Original fixture movies",
                Some(CollectionTypeOptions::movies),
                &LibraryOptions {
                    path_infos: vec![MediaPathInfo {
                        path: media_root.to_string_lossy().into_owned(),
                    }],
                    ..LibraryOptions::default()
                },
            )
            .await
            .unwrap();
        let items: Arc<dyn ItemRepository> = Arc::new(
            FerrofinItemRepository::new(db.clone(), Arc::new(ItemTypeLookup::new()))
                .with_root_ids(roots),
        );
        let scanner = Arc::new(
            LibraryScanner::new(
                folders,
                Arc::new(FerrofinFileSystem::new()),
                persistence.clone(),
            )
            .with_items(Arc::clone(&items))
            .with_root_folder(roots.aggregate),
        );
        let visibility = Arc::new(ferrofin_core::item_visibility::ItemVisibility::new(
            db.clone(),
            Arc::clone(&items),
            Arc::new(ferrofin_core::LocalizationManager::new("US")),
            root.path().join("data").to_string_lossy().into_owned(),
        ));
        let library: Arc<dyn LibraryManager> = Arc::new(
            FerrofinLibraryManager::new(
                Arc::clone(&items),
                Arc::new(FerrofinItemCountService::new(db.clone())),
                persistence,
                Arc::new(FerrofinPeopleRepository::new(db)),
            )
            .with_scanner(scanner)
            .with_visibility(visibility),
        );
        let search: Arc<dyn SearchManager> = Arc::new(FerrofinSearchManager::new(
            Arc::clone(&items),
            Arc::clone(&users),
        ));
        let client_host = serve(create_router(
            client_state(Arc::clone(&library), search, users, viewer).with_discovery(service),
        ))
        .await;
        let tasks = Arc::new(FerrofinTaskManager::new());
        tasks.register(Arc::new(RefreshLibraryTask::new(Arc::clone(&library))));
        let admin_host = serve(create_router(
            elevated_state_with_library_monitor_and_tasks(
                library,
                Arc::new(ferrofin_traits::stubs::NoopLibraryMonitor),
                tasks.clone(),
            ),
        ))
        .await;
        let client = reqwest::Client::new();
        let discover = format!(
            "{}/Bluefin/Discovery/Search?query=Bluefin%20Original",
            client_host.base
        );
        let first =
            json_response(client.get(&discover).send().await.unwrap(), StatusCode::OK).await;
        assert_eq!(first["results"][0]["title"], TITLE);
        assert_eq!(first["results"][0]["availability"], "unknown");
        let action = first["results"][0]["actions"][0]["id"].as_str().unwrap();
        json_response(
            client
                .get(format!(
                    "{}/Bluefin/Discovery/Actions/{action}",
                    client_host.base
                ))
                .send()
                .await
                .unwrap(),
            StatusCode::OK,
        )
        .await;
        let request_url = format!("{}/Bluefin/Discovery/Requests", client_host.base);
        let status_url = format!("{request_url}/movie/{TMDB}");
        let mut body = json!({"actionId":action,"selections":[],"authorizedUseConfirmed":false});
        assert_eq!(
            client
                .post(&request_url)
                .json(&body)
                .send()
                .await
                .unwrap()
                .status(),
            StatusCode::BAD_REQUEST
        );
        assert!(p.request.lock().await.is_empty());
        body["authorizedUseConfirmed"] = json!(true);
        for _ in 0..2 {
            let receipt = json_response(
                client.post(&request_url).json(&body).send().await.unwrap(),
                StatusCode::OK,
            )
            .await;
            assert_eq!(receipt["status"], "submitted");
            assert!(receipt["message"].as_str().unwrap().contains("approval"));
        }
        assert_eq!(
            p.request.lock().await.len(),
            1,
            "retrying a completed ticket cannot duplicate acquisition"
        );
        assert!(
            p.arr.lock().await.is_empty(),
            "request submission must not bypass approval"
        );
        assert!(!p.movie().exists());
        assert_eq!(
            hints(&client, &client_host.base).await["SearchHints"],
            json!([])
        );
        let pending =
            json_response(client.get(&discover).send().await.unwrap(), StatusCode::OK).await;
        assert_eq!(pending["results"][0]["availability"], "requested");
        assert_eq!(pending["results"][0]["actions"], json!([]));
        let report = json_response(
            client.get(&status_url).send().await.unwrap(),
            StatusCode::OK,
        )
        .await;
        assert_eq!(report["stage"], "pending");
        assert!(report["percent"].is_null());

        json_response(
            client
                .post(format!("{}/api/v1/request/77/approve", upstream.base))
                .header("X-Api-Key", APPROVER_KEY)
                .send()
                .await
                .unwrap(),
            StatusCode::OK,
        )
        .await;
        let report = json_response(
            client.get(&status_url).send().await.unwrap(),
            StatusCode::OK,
        )
        .await;
        assert_eq!(report["stage"], "downloading");
        assert_eq!(report["percent"], 70.0);
        assert_eq!(report["secondsRemaining"], 30);
        assert!(!report.to_string().contains("fixture-private"));
        assert_eq!(p.arr.lock().await.len(), 1);
        assert_eq!(p.downloads.load(Ordering::SeqCst), 1);
        assert_eq!(tokio::fs::read(p.movie()).await.unwrap(), ORIGINAL);
        assert_eq!(
            hints(&client, &client_host.base).await["SearchHints"],
            json!([]),
            "a downloaded file must not fabricate an imported library item"
        );
        assert_eq!(
            client
                .post(format!("{}/Library/Refresh", client_host.base))
                .send()
                .await
                .unwrap()
                .status(),
            StatusCode::FORBIDDEN
        );
        assert_eq!(
            client
                .post(format!("{}/Library/Refresh", admin_host.base))
                .send()
                .await
                .unwrap()
                .status(),
            StatusCode::NO_CONTENT
        );
        let task_id = ferrofin_traits::tasks::task_id_for_key("RefreshLibrary");
        tokio::time::timeout(Duration::from_secs(20), async {
            loop {
                let task = tasks.get_task(&task_id).await.unwrap().unwrap();
                if task.state == TaskState::Idle
                    && let Some(result) = task.last_execution_result
                {
                    assert_eq!(result.status, TaskCompletionStatus::Completed);
                    break;
                }
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        })
        .await
        .expect("the production scheduled scanner must finish");
        let found = hints(&client, &client_host.base).await;
        assert_eq!(found["SearchHints"].as_array().unwrap().len(), 1);
        assert_eq!(found["SearchHints"][0]["Name"], TITLE);
        assert_eq!(found["SearchHints"][0]["Type"], "Movie");
        assert!(
            found["SearchHints"][0]["Id"]
                .as_str()
                .is_some_and(|id| Uuid::parse_str(id).is_ok())
        );
        let item_id = found["SearchHints"][0]["Id"].as_str().unwrap();
        let file_url = format!("{}/Items/{item_id}/File", client_host.base);
        let downloaded = client.get(&file_url).send().await.unwrap();
        assert_eq!(downloaded.status(), StatusCode::OK);
        assert_eq!(downloaded.bytes().await.unwrap().as_ref(), ORIGINAL);
        let range = client
            .get(&file_url)
            .header("Range", "bytes=0-31")
            .send()
            .await
            .unwrap();
        assert_eq!(range.status(), StatusCode::PARTIAL_CONTENT);
        assert_eq!(range.bytes().await.unwrap().as_ref(), &ORIGINAL[..32]);
        // Seerr can mark availability after its library sync has observed that
        // production search now contains the imported file; download alone did
        // not establish it. The sync service itself remains a fixture boundary.
        p.status.store(5, Ordering::SeqCst);
        let report = json_response(
            client.get(&status_url).send().await.unwrap(),
            StatusCode::OK,
        )
        .await;
        assert_eq!(report["stage"], "ready");
        let available =
            json_response(client.get(&discover).send().await.unwrap(), StatusCode::OK).await;
        assert_eq!(available["results"][0]["availability"], "available");
        assert_eq!(available["results"][0]["actions"], json!([]));
        tasks.shutdown().await;
        eprintln!(
            "acquisition acceptance: HTTP discovery → viewer-scoped Seerr request → separate approval → Radarr receipt → {} original MP4 bytes over HTTP → production RefreshLibrary task/NFO/SQLite import → one production Search/Hints Movie; no live providers",
            ORIGINAL.len()
        );
    }
}
