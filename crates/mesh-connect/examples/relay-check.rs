//! Single disposable peer for the operator-initiated Connect relay check.
//! Never accept an account, invitation, media request, or application frame.
use mesh_connect::native::{DeviceIdentity, PqcEndpoint};
use std::{io::Write, time::Duration};

#[tokio::main(flavor = "current_thread")]
async fn main() {
    let relays: Vec<String> = serde_json::from_str(
        &std::env::var("BLUEFIN_MESH_PROBE_APPROVED_RELAYS").expect("approved relay policy"),
    )
    .unwrap();
    assert!(!relays.is_empty());
    let server = PqcEndpoint::server(
        &DeviceIdentity::generate().unwrap(),
        "127.0.0.1:0".parse().unwrap(),
        relays,
        "bluefin/connect/1",
    )
    .await
    .unwrap();
    let mut address = server.server_address().unwrap();
    address.direct_addresses.clear();
    println!("{}", serde_json::to_string(&address).unwrap());
    std::io::stdout().flush().unwrap();
    let result = tokio::time::timeout(Duration::from_secs(55), async {
        let connection = server.accept().await.unwrap();
        while !connection.is_closed() {
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
    })
    .await;
    server.close().await;
    result.expect("fixture did not finish");
}
