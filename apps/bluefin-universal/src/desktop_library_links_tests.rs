use super::*;
use std::sync::{Arc, Mutex};

struct Memory {
    value: Value,
    events: Arc<Mutex<Vec<String>>>,
}
impl Store for Memory {
    fn journal(&self) -> &Value {
        &self.value
    }
    fn commit(&mut self, value: Value) -> Result<()> {
        self.events.lock().unwrap().push("commit".into());
        self.value = value;
        Ok(())
    }
}
struct Fake {
    events: Arc<Mutex<Vec<String>>>,
    resolved: bool,
    fail_register: bool,
    expired: bool,
    denied: bool,
}
impl Port for Fake {
    fn installation(&mut self) -> Result<String> {
        Ok("12".repeat(32))
    }
    fn current_account(&mut self) -> Result<Option<Account>> {
        Ok(None)
    }
    fn call(&mut self, operation: &str, _: Value, _: Option<&str>) -> Result<Value> {
        self.events.lock().unwrap().push(operation.into());
        match operation {
            "meshLibraryLinkStop" => Ok(json!({})),
            "meshLibraryLinkListen" => Ok(json!({"listening":true})),
            "meshLibraryLinkStatus" => Ok(json!({"notices":[]})),
            "meshDeviceAccessRegister" if self.fail_register => Err("lost reply".into()),
            "meshDeviceAccessResolve" => Ok(if self.expired {
                json!({"kind":"expired"})
            } else if self.denied {
                json!({"kind":"denied"})
            } else if self.resolved {
                json!({"kind":"approved","session":{"from":"bound NAS"}})
            } else {
                json!({"kind":"pending"})
            }),
            "meshDeviceAccessSessionPrepare" => Ok(json!({"sessionId":"34".repeat(32)})),
            "meshLibraryLinkExchange" => Err("authorizer is sleeping".into()),
            _ => Err(format!("unexpected operation {operation}")),
        }
    }
    fn adopt(&mut self, _: &Value, _: &str) -> Result<bool> {
        self.events.lock().unwrap().push("adopt".into());
        Ok(true)
    }
}
fn fixture(registered: bool) -> (Memory, Fake, Context) {
    let events = Arc::new(Mutex::new(Vec::new()));
    let peer = Peer {
        endpoint_id: [8; 32],
        certificate_sha256: [9; 32],
    };
    let server = mesh_connect::ServerAddress {
        endpoint_id: [10; 32],
        server_certificate_sha256: [11; 32],
        service: "bluefin/connect/1".into(),
        relay_urls: vec![],
        direct_addresses: vec!["127.0.0.1:1234".parse().unwrap()],
    };
    let route = LibraryRoute::new(server, "owner".into(), "Library".into()).unwrap();
    let receiver = Receiver {
        peer,
        route,
        request_id: "56".repeat(32),
        revoke_request_id: "78".repeat(32),
        recipient_fingerprint: fingerprint(&"12".repeat(32)).unwrap(),
        device_label: "Test desktop".into(),
        registration_id: registered.then(|| "90".repeat(32)),
        short_code: registered.then(|| "ABCD-EFGH".into()),
        expires_at_unix_ms: None,
        session: None,
        state: ReceiveState::Pending,
    };
    let journal = Journal {
        version: 1,
        automatic_scope: None,
        receivers: vec![receiver],
        approvals: vec![],
        manual_approvals: vec![],
        handoffs: Default::default(),
        provisional: None,
        available: vec![],
        authorities: vec![],
    };
    let context = Context {
        seed: [2; 32],
        peers: vec![peer],
        routes: vec![PeerRoute {
            peer,
            relay_urls: vec![],
            direct_addresses: vec!["127.0.0.1:2345".parse().unwrap()],
        }],
        paused: false,
        pending: None,
    };
    (
        Memory {
            value: serde_json::to_value(journal).unwrap(),
            events: events.clone(),
        },
        Fake {
            events,
            resolved: true,
            fail_register: false,
            expired: false,
            denied: false,
        },
        context,
    )
}
#[test]
fn desktop_library_resume_resolves_and_adopts_before_contacting_sleeping_authorizer() {
    let (mut store, mut port, context) = fixture(true);
    let result = advance(&mut store, &mut port, &context).unwrap();
    assert_eq!(result.message, "Library ready.");
    let events = port.events.lock().unwrap();
    assert!(
        events
            .iter()
            .position(|v| v == "meshDeviceAccessResolve")
            .unwrap()
            < events.iter().position(|v| v == "adopt").unwrap()
    );
    assert!(!events.iter().any(|v| v == "meshLibraryLinkExchange"));
    assert_eq!(store.value["receivers"][0]["state"], "connected");
}
#[test]
fn desktop_library_lost_register_reply_reuses_persisted_identity_and_request() {
    let (mut store, mut port, context) = fixture(false);
    port.fail_register = true;
    let original = store.value.clone();
    assert!(advance(&mut store, &mut port, &context).is_err());
    assert_eq!(store.value, original);
    assert!(advance(&mut store, &mut port, &context).is_err());
    assert_eq!(store.value["receivers"][0]["requestId"], "56".repeat(32));
    assert_eq!(
        store.value["receivers"][0]["recipientFingerprint"],
        fingerprint(&"12".repeat(32)).unwrap()
    );
}
#[test]
fn desktop_library_forgetting_last_peer_retires_listener_even_without_pending_work() {
    let (mut store, mut port, mut context) = fixture(true);
    store.value = serde_json::to_value(Journal::default()).unwrap();
    context.peers.clear();
    context.routes.clear();
    advance(&mut store, &mut port, &context).unwrap();
    assert_eq!(*port.events.lock().unwrap(), ["meshLibraryLinkStop"]);
}

#[test]
fn desktop_library_forgotten_peer_cannot_resume_or_adopt_pending_access() {
    let (mut store, mut port, mut context) = fixture(true);
    context.peers.clear();
    advance(&mut store, &mut port, &context).unwrap();
    assert!(
        !port
            .events
            .lock()
            .unwrap()
            .iter()
            .any(|v| v == "meshDeviceAccessResolve" || v == "adopt")
    );
    assert_eq!(store.value["receivers"][0]["state"], "pending");
}

#[test]
fn desktop_manual_library_approval_is_durable_and_keeps_the_original_account_scope() {
    struct Authorizer {
        events: Arc<Mutex<Vec<String>>>,
        route: LibraryRoute,
        scope: String,
        lose_reply: bool,
        requests: Vec<Value>,
    }
    impl Port for Authorizer {
        fn installation(&mut self) -> Result<String> {
            panic!("manual approval needs no recipient identity")
        }
        fn current_account(&mut self) -> Result<Option<Account>> {
            Ok(Some(Account {
                scope: self.scope.clone(),
                route: self.route.clone(),
            }))
        }
        fn call(&mut self, operation: &str, input: Value, scope: Option<&str>) -> Result<Value> {
            if operation == "meshLibraryLinkStop" {
                return Ok(json!({}));
            }
            assert_eq!(operation, "meshDeviceAccessApprove");
            assert_eq!(scope, Some(self.scope.as_str()));
            self.events.lock().unwrap().push("approve".into());
            self.requests.push(input.clone());
            if self.lose_reply {
                Err("reply lost after approval".into())
            } else {
                Ok(
                    json!({"state":"approved","registrationId":input["registrationId"],"recipientFingerprint":input["recipientFingerprint"]}),
                )
            }
        }
        fn adopt(&mut self, _: &Value, _: &str) -> Result<bool> {
            panic!("manual issuer never adopts")
        }
    }
    let (mut store, _, mut context) = fixture(true);
    let route = saved(&store).unwrap().receivers[0].route.clone();
    store.value = serde_json::to_value(Journal::default()).unwrap();
    context.peers.clear();
    context.routes.clear();
    let approval = ManualApproval {
        route: route.clone(),
        registration_id: "ab".repeat(32),
        recipient_fingerprint: "cd".repeat(32),
        request_id: "ef".repeat(32),
        issuer_scope: "original account session".into(),
        approved: false,
    };
    retain_manual(&mut store, approval.clone()).unwrap();
    let durable = store.value.clone();
    let mut port = Authorizer {
        events: store.events.clone(),
        route,
        scope: approval.issuer_scope.clone(),
        lose_reply: true,
        requests: vec![],
    };
    assert!(advance(&mut store, &mut port, &context).is_err());
    assert_eq!(store.value, durable);
    port.scope = "another account session".into();
    advance(&mut store, &mut port, &context).unwrap();
    assert_eq!(
        port.requests.len(),
        1,
        "account replacement cannot adopt saved approval authority"
    );
    port.scope = approval.issuer_scope.clone();
    port.lose_reply = false;
    advance(&mut store, &mut port, &context).unwrap();
    assert_eq!(port.requests.len(), 2);
    assert_eq!(
        port.requests[0], port.requests[1],
        "lost reply retries the saved exact operation"
    );
    assert_eq!(store.value["manualApprovals"][0]["approved"], true);
    let events = port.events.lock().unwrap();
    assert_eq!(
        events.first().unwrap(),
        "commit",
        "the approval intent precedes any network effect"
    );
}

#[test]
fn desktop_library_expired_pending_renews_before_any_new_network_effect_but_denied_stays_terminal()
{
    let (mut store, mut port, context) = fixture(true);
    port.resolved = false;
    port.expired = true;
    let original = saved(&store).unwrap().receivers[0].clone();
    advance(&mut store, &mut port, &context).unwrap();
    let next = saved(&store).unwrap().receivers[0].clone();
    assert!(next.state == ReceiveState::Pending && next.registration_id.is_none());
    assert_ne!(next.request_id, original.request_id);
    assert_ne!(next.revoke_request_id, original.revoke_request_id);
    assert_eq!(next.route.route_id, original.route.route_id);
    assert_eq!(next.recipient_fingerprint, original.recipient_fingerprint);
    port.expired = false;
    port.fail_register = true;
    assert!(advance(&mut store, &mut port, &context).is_err());
    assert_eq!(
        saved(&store).unwrap().receivers[0].request_id,
        next.request_id
    );
    let (mut denied, mut denied_port, context) = fixture(true);
    denied_port.resolved = false;
    denied_port.denied = true;
    advance(&mut denied, &mut denied_port, &context).unwrap();
    let requests = denied_port
        .events
        .lock()
        .unwrap()
        .iter()
        .filter(|event| event.as_str() == "meshDeviceAccessResolve")
        .count();
    advance(&mut denied, &mut denied_port, &context).unwrap();
    assert_eq!(
        denied_port
            .events
            .lock()
            .unwrap()
            .iter()
            .filter(|event| event.as_str() == "meshDeviceAccessResolve")
            .count(),
        requests
    );
    assert!(saved(&denied).unwrap().receivers[0].state == ReceiveState::Denied);
}
struct Scoped {
    scope: String,
    route: LibraryRoute,
    notice: Option<RegistrationNotice>,
    events: Arc<Mutex<Vec<String>>>,
    exchanges: Vec<Value>,
    fail_verification: bool,
}
impl Port for Scoped {
    fn installation(&mut self) -> Result<String> {
        Ok("12".repeat(32))
    }
    fn current_account(&mut self) -> Result<Option<Account>> {
        Ok(Some(Account {
            scope: self.scope.clone(),
            route: self.route.clone(),
        }))
    }
    fn call(&mut self, operation: &str, input: Value, scope: Option<&str>) -> Result<Value> {
        self.events.lock().unwrap().push(operation.into());
        match operation {
            "meshLibraryLinkStop" => Ok(json!({})),
            "meshLibraryLinkListen" => {
                assert_eq!(input["routingLibraries"], json!([self.route]));
                if self.scope == "replacement" {
                    assert_eq!(input["offers"], json!([]));
                }
                Ok(json!({}))
            }
            "meshLibraryLinkStatus" => Ok(
                json!({"notices":self.notice.clone().into_iter().collect::<Vec<_>>(),"available":[]}),
            ),
            "meshDeviceAccessApprove" => {
                assert_eq!(scope, Some("original"));
                Ok(
                    json!({"state":"approved","registrationId":input["registrationId"],"recipientFingerprint":input["recipientFingerprint"]}),
                )
            }
            "meshDeviceAccessWithdraw" => {
                assert_eq!(scope, Some("original"));
                Ok(
                    json!({"state":"removed","registrationId":input["registrationId"],"recipientFingerprint":input["recipientFingerprint"]}),
                )
            }
            "meshLibraryLinkAcknowledge" => Ok(json!({})),
            "meshLibraryVerify" if self.fail_verification => Err("offline".into()),
            "meshLibraryVerify" => {
                assert_eq!(scope, Some(self.scope.as_str()));
                Ok(json!({"Items":[]}))
            }
            "meshLibraryLinkExchange" => {
                self.exchanges.push(input);
                Ok(json!({"routes":[self.route],"acknowledged":[]}))
            }
            _ => Err(format!("unexpected operation {operation}")),
        }
    }
    fn adopt(&mut self, _: &Value, _: &str) -> Result<bool> {
        panic!("availability never creates a duplicate session")
    }
}
#[test]
fn desktop_library_late_notice_uses_original_persisted_consent_and_commits_before_acknowledging() {
    let (mut store, _, mut context) = fixture(true);
    let route = saved(&store).unwrap().receivers[0].route.clone();
    store.value = serde_json::to_value(Journal::default()).unwrap();
    let operation = crate::library_handoff::operation([31; 16]);
    let installation = mesh_connect::native::DeviceIdentity::from_seed(context.seed)
        .unwrap()
        .listener_endpoint_id()
        .unwrap();
    local(
        &mut store,
        LocalAction::Capture {
            operation: operation.clone(),
            installation,
            consent: Some(("original".into(), route.clone())),
        },
    )
    .unwrap();
    local(
        &mut store,
        LocalAction::Bind {
            operation: operation.clone(),
            installation,
            peer: context.peers[0],
            provisional: None,
        },
    )
    .unwrap();
    let mut port = Scoped {
        scope: "replacement".into(),
        route: route.clone(),
        events: store.events.clone(),
        exchanges: vec![],
        fail_verification: false,
        notice: Some(RegistrationNotice {
            peer: context.peers[0],
            route,
            request_id: "21".repeat(32),
            registration_id: "22".repeat(32),
            recipient_fingerprint: "23".repeat(32),
        }),
    };
    advance(&mut store, &mut port, &context).unwrap();
    assert!(
        !store
            .events
            .lock()
            .unwrap()
            .iter()
            .any(|event| event == "meshDeviceAccessApprove")
    );
    port.scope = "original".into();
    advance(&mut store, &mut port, &context).unwrap();
    assert!(
        saved(&store)
            .unwrap()
            .handoffs
            .ready(&operation, installation, context.peers[0])
            .unwrap()
    );
    let events = store.events.lock().unwrap();
    let ack = events
        .iter()
        .position(|event| event == "meshLibraryLinkAcknowledge")
        .unwrap();
    assert_eq!(
        events[ack - 1],
        "commit",
        "durable approval and original consent precede final library acknowledgement"
    );
    drop(events);
    let peer = context.peers[0];
    context.peers.clear();
    context.routes.clear();
    port.scope = "replacement".into();
    advance(&mut store, &mut port, &context).unwrap();
    assert!(
        !saved(&store).unwrap().approvals[0].withdrawn,
        "another account cannot withdraw original authority"
    );
    port.scope = "original".into();
    advance(&mut store, &mut port, &context).unwrap();
    assert!(saved(&store).unwrap().approvals[0].withdrawn);
    assert!(
        !saved(&store)
            .unwrap()
            .handoffs
            .ready(&operation, installation, peer)
            .unwrap()
    );
}
#[test]
fn desktop_library_existing_account_verifies_before_signed_availability_and_never_enrolls_twice() {
    let (mut store, _, context) = fixture(true);
    let route = saved(&store).unwrap().receivers[0].route.clone();
    store.value = serde_json::to_value(Journal::default()).unwrap();
    let mut port = Scoped {
        scope: "original".into(),
        route,
        notice: None,
        events: store.events.clone(),
        exchanges: vec![],
        fail_verification: true,
    };
    assert!(advance(&mut store, &mut port, &context).is_err());
    assert!(saved(&store).unwrap().available.is_empty());
    assert!(
        port.exchanges
            .iter()
            .all(|input| input["availableRoutes"] == json!([]))
    );
    port.fail_verification = false;
    advance(&mut store, &mut port, &context).unwrap();
    assert_eq!(saved(&store).unwrap().available.len(), 1);
    assert!(
        port.exchanges.last().unwrap()["availableRoutes"]
            .as_array()
            .unwrap()
            .len()
            == 1
    );
    assert!(
        !store
            .events
            .lock()
            .unwrap()
            .iter()
            .any(|event| event == "meshDeviceAccessRegister")
    );
    let events = store.events.lock().unwrap();
    let verified = events
        .iter()
        .rposition(|event| event == "meshLibraryVerify")
        .unwrap();
    assert_eq!(events[verified + 1], "commit");
    assert_eq!(events[verified + 2], "meshLibraryLinkExchange");
}

#[test]
fn desktop_library_secondary_removal_is_committed_before_revoke_and_resumes_exact_request() {
    struct Removing {
        requests: Vec<Value>,
        fail: bool,
    }
    impl Port for Removing {
        fn installation(&mut self) -> Result<String> {
            Ok("12".repeat(32))
        }
        fn current_account(&mut self) -> Result<Option<Account>> {
            Ok(None)
        }
        fn call(&mut self, operation: &str, input: Value, _: Option<&str>) -> Result<Value> {
            assert_eq!(operation, "meshRevoke");
            self.requests.push(input);
            if self.fail {
                Err("reply lost".into())
            } else {
                Ok(json!({"kind":"revoked"}))
            }
        }
        fn adopt(&mut self, _: &Value, _: &str) -> Result<bool> {
            panic!("removed access never adopts")
        }
    }
    let (mut store, _, _) = fixture(true);
    let mut journal = saved(&store).unwrap();
    let route = journal.receivers[0].route.clone();
    journal.receivers[0].session = Some(json!({"sessionId":"34".repeat(32)}));
    journal.receivers[0].state = ReceiveState::Connected;
    commit(&mut store, &journal).unwrap();
    local(
        &mut store,
        LocalAction::RemoveSession {
            session_id: "34".repeat(32),
            server: route.server_address,
            user: route.user_id,
            retired: false,
        },
    )
    .unwrap();
    assert_eq!(store.value["receivers"][0]["state"], "removing");
    let mut port = Removing {
        requests: vec![],
        fail: true,
    };
    let mut journal = saved(&store).unwrap();
    assert!(finish_removals(&mut store, &mut port, &mut journal).is_err());
    assert_eq!(store.value["receivers"][0]["state"], "removing");
    port.fail = false;
    let mut reopened = saved(&store).unwrap();
    finish_removals(&mut store, &mut port, &mut reopened).unwrap();
    assert_eq!(port.requests.len(), 2);
    assert_eq!(port.requests[0], port.requests[1]);
    assert_eq!(store.value["receivers"][0]["state"], "denied");
    assert!(store.value["receivers"][0]["session"].is_null());
}

#[test]
fn desktop_library_approved_receipt_replays_original_intent_after_interrupted_commit() {
    let (mut store, _, context) = fixture(true);
    let route = saved(&store).unwrap().receivers[0].route.clone();
    let operation = crate::library_handoff::operation([51; 16]);
    let installation = mesh_connect::native::DeviceIdentity::from_seed(context.seed)
        .unwrap()
        .listener_endpoint_id()
        .unwrap();
    let notice = RegistrationNotice {
        peer: context.peers[0],
        route: route.clone(),
        request_id: "52".repeat(32),
        registration_id: "53".repeat(32),
        recipient_fingerprint: "54".repeat(32),
    };
    let mut journal = Journal::default();
    journal
        .handoffs
        .capture(
            operation.clone(),
            installation,
            Some(("original".into(), route.clone())),
        )
        .unwrap();
    journal
        .handoffs
        .bind(&operation, installation, notice.peer)
        .unwrap();
    journal
        .handoffs
        .authorize_notice(
            installation,
            notice.peer,
            &route,
            "original",
            &notice.recipient_fingerprint,
        )
        .unwrap();
    journal.approvals.push(Approval {
        notice: notice.clone(),
        request_id: "55".repeat(32),
        issuer_scope: "original".into(),
        approved: true,
        handoff_operation: Some(operation.clone()),
        withdrawn: false,
        superseded: false,
    });
    commit(&mut store, &journal).unwrap();
    assert!(
        !journal
            .handoffs
            .ready(&operation, installation, notice.peer)
            .unwrap()
    );
    let mut port = Scoped {
        scope: "original".into(),
        route,
        notice: None,
        events: store.events.clone(),
        exchanges: vec![],
        fail_verification: false,
    };
    advance(&mut store, &mut port, &context).unwrap();
    assert!(
        saved(&store)
            .unwrap()
            .handoffs
            .ready(&operation, installation, notice.peer)
            .unwrap()
    );
    let events = port.events.lock().unwrap();
    assert!(
        !events
            .iter()
            .any(|event| event == "meshDeviceAccessApprove")
    );
    assert!(
        events
            .iter()
            .any(|event| event == "meshLibraryLinkAcknowledge")
    );
}

#[test]
fn desktop_library_fresh_receiver_keeps_both_sources_after_first_adoption_and_restart() {
    struct TwoSources {
        inner: Fake,
        primary: Option<(String, LibraryRoute)>,
        adopted: Vec<(String, String)>,
        routes: Vec<LibraryRoute>,
    }
    impl Port for TwoSources {
        fn installation(&mut self) -> Result<String> {
            self.inner.installation()
        }
        fn current_account(&mut self) -> Result<Option<Account>> {
            Ok(self.primary.as_ref().map(|(scope, route)| Account {
                scope: scope.clone(),
                route: route.clone(),
            }))
        }
        fn call(&mut self, operation: &str, input: Value, scope: Option<&str>) -> Result<Value> {
            self.inner.call(operation, input, scope)
        }
        fn adopt(&mut self, session: &Value, request: &str) -> Result<bool> {
            let route = self
                .routes
                .iter()
                .find(|route| route.route_id == session["route"])
                .unwrap()
                .clone();
            self.adopted.push((request.into(), route.route_id.clone()));
            if self.primary.is_none() {
                self.primary = Some(("first-own-session".into(), route));
            }
            Ok(true)
        }
    }
    let (mut store, fake, context) = fixture(true);
    let mut journal = saved(&store).unwrap();
    let mut first = journal.receivers[0].clone();
    first.session = Some(json!({"sessionId":"34".repeat(32),"route":first.route.route_id}));
    first.state = ReceiveState::Connecting;
    let mut second = first.clone();
    second.route = LibraryRoute::new(
        second.route.server_address.clone(),
        "other-account".into(),
        "Other library".into(),
    )
    .unwrap();
    second.request_id = "aa".repeat(32);
    second.revoke_request_id = "bb".repeat(32);
    second.registration_id = Some("cc".repeat(32));
    second.session = Some(json!({"sessionId":"dd".repeat(32),"route":second.route.route_id}));
    journal.receivers = vec![first.clone(), second.clone()];
    commit(&mut store, &journal).unwrap();
    let mut port = TwoSources {
        inner: fake,
        primary: None,
        adopted: vec![],
        routes: vec![first.route.clone(), second.route.clone()],
    };
    advance(&mut store, &mut port, &context).unwrap();
    assert!(saved(&store).unwrap().receivers[0].state == ReceiveState::Connected);
    assert!(saved(&store).unwrap().receivers[1].state == ReceiveState::Connecting);
    // Reopen only the durable journal; the first source is already selected.
    let mut reopened = Memory {
        value: store.value.clone(),
        events: store.events.clone(),
    };
    advance(&mut reopened, &mut port, &context).unwrap();
    assert!(
        saved(&reopened)
            .unwrap()
            .receivers
            .iter()
            .all(|r| r.state == ReceiveState::Connected)
    );
    assert_eq!(
        port.adopted,
        vec![
            (first.request_id, first.route.route_id.clone()),
            (second.request_id, second.route.route_id)
        ]
    );
    assert_eq!(port.primary.unwrap().1.route_id, first.route.route_id);
    assert!(
        !port
            .inner
            .events
            .lock()
            .unwrap()
            .iter()
            .any(|event| event == "meshDeviceAccessRegister")
    );
}

#[test]
fn existing_link_can_be_shared_once_or_automatically_for_one_account() {
    let (mut store, _, context) = fixture(false);
    let installation = context.seed;
    let peer = context.peers[0];
    let route = saved(&store).unwrap().receivers[0].route.clone();
    let owner = |scope: &str| Authority {
        scope: scope.to_string(),
        route: route.clone(),
        credential: Value::Null,
    };
    let capture = |store: &mut Memory, scope: &str| {
        local(
            store,
            LocalAction::CaptureMany {
                operation: crate::library_handoff::operation(*uuid::Uuid::new_v4().as_bytes()),
                installation,
                primary: Some(owner(scope)),
                source_ids: vec![],
            },
        )
        .unwrap();
        saved(store)
            .unwrap()
            .handoffs
            .intents
            .last()
            .unwrap()
            .consent
            .is_some()
    };
    assert!(!capture(&mut store, "library"));
    for automatic in [None, Some(true), Some(true)] {
        local(
            &mut store,
            LocalAction::Sharing {
                owner: owner("library"),
                installation,
                peers: vec![peer],
                automatic,
            },
        )
        .unwrap();
        let journal = saved(&store).unwrap();
        assert_eq!(journal.automatic_scope.is_some(), automatic.is_some());
        assert_eq!(
            journal
                .handoffs
                .intents
                .iter()
                .filter(|i| i.peer == Some(peer))
                .count(),
            1
        );
    }
    assert!(capture(&mut store, "library"));
    assert!(!capture(&mut store, "different"));
}
