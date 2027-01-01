use mesh_connect::{Error, protocol::ML_DSA_65_SIGNATURE_BYTES};
use serde_json::{Value, from_value, to_value};

// Both inputs are valid records from the same signer for different statements.
fn invalid_proofs(proof: &Value, other: &Value) -> [Value; 4] {
    let (ed, pq) = proof.as_array().unwrap().split_at(64);
    let (other_ed, other_pq) = other.as_array().unwrap().split_at(64);
    assert_eq!(pq.len(), ML_DSA_65_SIGNATURE_BYTES);
    [
        Value::Array(ed.to_vec()),
        Value::Array(pq.to_vec()),
        Value::Array([ed, other_pq].concat()),
        Value::Array([other_ed, pq].concat()),
    ]
}

#[cfg(feature = "native-account")]
#[test]
fn enrollment_and_revocation_require_both_signatures_before_advancing() {
    use mesh_connect::{
        account::authority::{Account, Action, Request, Role, Root},
        native::DeviceIdentity,
    };

    let (root, _) = Root::create().unwrap();
    let public = root.public().unwrap();
    let mut account = Account::new(public.clone(), public.id()).unwrap();
    let device = DeviceIdentity::generate().unwrap();
    let installation = DeviceIdentity::generate().unwrap();
    let enroll = |role| {
        let request = Request::prepare(account.head(), &device, &installation, role).unwrap();
        let id = request.device_id();
        let change = root
            .approve(&account, Action::Enroll(Box::new(request)))
            .unwrap();
        (id, to_value(change).unwrap())
    };
    let (id, enrollment) = enroll(Role::Player);
    let (_, alternate) = enroll(Role::Personal);

    let reject = |account: &mut Account, record: &Value, path: &str, other: &Value| {
        let head = account.head();
        let role = account.active_role(&id);
        for proof in invalid_proofs(record.pointer(path).unwrap(), other.pointer(path).unwrap()) {
            let mut wire = record.clone();
            *wire.pointer_mut(path).unwrap() = proof;
            let change = from_value(wire).unwrap();
            assert!(
                matches!(account.apply(&change), Err(Error::Authentication)),
                "{path}"
            );
            assert_eq!(account.head(), head);
            assert!(account.active_role(&id) == role);
        }
    };
    for path in [
        "/action/enroll/device_proof",
        "/action/enroll/installation_proof",
        "/proof",
    ] {
        reject(&mut account, &enrollment, path, &alternate);
    }
    account
        .apply(&from_value(enrollment.clone()).unwrap())
        .unwrap();
    assert!(account.active_role(&id) == Some(Role::Player));
    let revoke = to_value(root.approve(&account, Action::Revoke(id)).unwrap()).unwrap();
    reject(&mut account, &revoke, "/proof", &enrollment);
    account.apply(&from_value(revoke).unwrap()).unwrap();
    assert!(account.active_role(&id).is_none());
}

#[cfg(feature = "mesh-protocols")]
#[test]
fn release_requires_both_signatures_for_the_same_build() {
    use mesh_connect::native::mesh_runtime::updates::{
        Platform, Publisher, Release, ReleasePolicy, SignedRelease,
    };

    let publisher = Publisher::from_seed([23; 32]).unwrap();
    let policy = ReleasePolicy::new(publisher.pin().unwrap(), Platform::Web, 8).unwrap();
    let sign = |build| {
        let release = Release {
            platform: Platform::Web,
            build,
            bytes: 40,
            sha256: [11; 32],
        };
        to_value(publisher.sign(release, 20, 50).unwrap()).unwrap()
    };
    let release = sign(9);
    let other = sign(10);
    for proof in invalid_proofs(&release["proof"], &other["proof"]) {
        let mut wire = release.clone();
        wire["proof"] = proof;
        let manifest: SignedRelease = from_value(wire).unwrap();
        assert!(matches!(
            manifest.verify(&policy, 21),
            Err(Error::Authentication)
        ));
    }
    let valid: SignedRelease = from_value(release).unwrap();
    assert_eq!(valid.verify(&policy, 21).unwrap().build, 9);
}
