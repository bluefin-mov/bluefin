//! Forge interoperability fixture. Only synthetic records in a private
//! temporary directory. No connection to the user's account or storage.
use mesh_connect::{
    account::{
        authority::{Action, Request, Role, ledger::Ledger},
        vault::VaultKey,
    },
    native::DeviceIdentity,
};
use std::io::{self, BufRead, Read, Write};
fn main() {
    let owner = DeviceIdentity::generate().unwrap();
    let work = tempfile::tempdir().unwrap();
    let (mut log, _) = Ledger::create(
        &work.path().join("ledger"),
        VaultKey::generate().unwrap(),
        &owner,
    )
    .unwrap();
    println!("{}", serde_json::to_string(&log.checkpoint()).unwrap());
    io::stdout().flush().unwrap();
    let mut messages = io::stdin().lock().take(512 * 1024).lines();
    let mut read =
        || -> Request { serde_json::from_str(&messages.next().unwrap().unwrap()).unwrap() };
    let first = read();
    let again = read();
    let independent = read();
    // Freeze a synthetic paired identity for the test. Real native consent
    // requires the installation from the authenticated pairing channel.
    let paired = first.installation_id();
    let device = first.device_id();
    assert_ne!(independent.installation_id(), paired);
    assert!(log.approve_browser(independent, paired).is_err());
    assert_eq!(again.installation_id(), paired);
    assert_eq!(again.device_id(), device);
    let change = log.approve_browser(again, paired).unwrap();
    let at = log.commit(&change).unwrap();
    assert!(log.approve_browser(first, paired).is_err());
    let earlier = log.history(3).unwrap();
    assert!(
        log.history(3)
            .unwrap()
            .verify(at)
            .unwrap()
            .active_role(&device)
            == Some(Role::Browser)
    );
    let revoke = log.approve(Action::Revoke(device)).unwrap();
    let after = log.commit(&revoke).unwrap();
    assert!(earlier.verify(after).is_err());
    assert!(
        log.history(3)
            .unwrap()
            .verify(after)
            .unwrap()
            .active_role(&device)
            .is_none()
    );
    println!(
        "Verified browser request on native Ledger, unrelated profile denied, Browser role only, replay denied and revocation enforced."
    );
}
