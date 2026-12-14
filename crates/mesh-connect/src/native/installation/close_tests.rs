use super::*;
use std::time::Duration;

async fn local_lease(seed: u8, service: &str) -> Arc<Lease> {
    acquire(
        iroh::SecretKey::from_bytes(&[seed; 32]),
        &RelayPolicy::direct_only(),
        Some("127.0.0.1:0".parse().unwrap()),
        false,
        Some(service),
    )
    .await
    .unwrap()
}

/// Closing a view may cancel its task after retirement but before the pending
/// receiver lock is released. The transport still has to finish closing.
#[tokio::test]
async fn cancelled_last_lease_close_finishes_without_a_second_caller() {
    let lease = local_lease(174, "bluefin/close-cancellation/1").await;
    let endpoint = lease.endpoint();
    let pending = lease.incoming.lock().await;
    let closing = lease.clone();
    let task = tokio::spawn(async move { closing.close().await });
    tokio::time::timeout(Duration::from_secs(1), async {
        while !lease.is_closed() {
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("close must retire the lease before waiting");
    task.abort();
    assert!(task.await.unwrap_err().is_cancelled());
    drop(pending);

    let closed = tokio::time::timeout(Duration::from_secs(2), async {
        while !endpoint.is_closed() {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await;
    // Release the deliberately leaked endpoint on the red implementation too.
    endpoint.close().await;
    assert!(
        closed.is_ok(),
        "caller cancellation abandoned installation cleanup"
    );
}

#[tokio::test]
async fn cancelled_service_close_preserves_other_installation_owners() {
    let first = local_lease(175, "bluefin/close-first/1").await;
    let other = local_lease(175, "bluefin/close-other/1").await;
    let endpoint = other.endpoint();
    let pending = first.incoming.lock().await;
    let closing = first.clone();
    let task = tokio::spawn(async move { closing.close().await });
    tokio::time::timeout(Duration::from_secs(1), async {
        while !first.is_closed() {
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
    task.abort();
    assert!(task.await.unwrap_err().is_cancelled());
    drop(pending);
    first.close().await;
    assert!(!other.is_closed(), "one service must not close its sibling");
    assert!(!endpoint.is_closed());
    other.close().await;
    assert!(endpoint.is_closed());
}
