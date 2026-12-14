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
            "meshDeviceAccessResolve" => Ok(if self.resolved {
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
        receivers: vec![receiver],
        approvals: vec![],
        manual_approvals: vec![],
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
        },
        context,
    )
}
#[test]
fn desktop_library_resume_resolves_and_adopts_before_contacting_sleeping_authorizer() {
    let (mut store, mut port, context) = fixture(true);
    let result = advance(&mut store, &mut port, &context).unwrap();
    assert_eq!(
        result.message,
        "Library access is saved. Connecting to your library."
    );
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
            self.requests.push(input);
            if self.lose_reply {
                Err("reply lost after approval".into())
            } else {
                Ok(json!({"state":"approved"}))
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
