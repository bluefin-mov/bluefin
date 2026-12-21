//! A short locator only opens a review on both screens. The device claim
//! still goes through the normal durable, single-use invitation journal.
use super::*;
use bluefin_mesh_connect::native::device_link::web_match;
use std::{sync::Arc, time::Duration};
use tokio::{sync::oneshot, task::JoinHandle};

struct Review {
    digits: String,
    decision: oneshot::Sender<bool>,
}
#[derive(Default)]
struct Progress {
    review: Option<Review>,
    result: Option<Result<Option<String>>>,
}
struct Match {
    owner: [u8; 32],
    id: [u8; 16],
    progress: Arc<Mutex<Progress>>,
    task: JoinHandle<()>,
}
impl Drop for Match {
    fn drop(&mut self) {
        self.task.abort();
    }
}

static CURRENT: Mutex<Option<Match>> = Mutex::new(None);

async fn review(progress: Arc<Mutex<Progress>>, digits: String) -> bool {
    let (decision, answer) = oneshot::channel();
    if let Ok(mut p) = progress.lock() {
        p.review = Some(Review { digits, decision });
    } else {
        return false;
    }
    let confirmed = matches!(
        tokio::time::timeout(Duration::from_secs(22), answer).await,
        Ok(Ok(true))
    );
    if let Ok(mut p) = progress.lock() {
        p.review = None;
    }
    confirmed
}

fn poll(progress: &mut Progress, v: &Value) -> Result<Value> {
    if let Some(digits) = v.get("comparison").and_then(Value::as_str) {
        if !progress.review.as_ref().is_some_and(|r| r.digits == digits) {
            return Err(err("This comparison expired. Check the code again."));
        }
        let review = progress.review.take().ok_or_else(unavailable)?;
        review
            .decision
            .send(v["confirmed"] == true)
            .map_err(|_| unavailable())?;
    }
    if let Some(result) = &progress.result {
        return Ok(json!({"state":"matched","code":result.as_ref().map_err(Clone::clone)?}));
    }
    Ok(json!({"state":"waiting","comparison":progress.review.as_ref().map(|r| &r.digits)}))
}

pub(super) fn call(v: &Value, operation: &str, owner: [u8; 32], id: [u8; 16]) -> Result<Value> {
    let mut current = CURRENT.lock().map_err(|_| unavailable())?;
    if operation != "meshDeviceLinkMatchStart" {
        let job = current
            .as_ref()
            .filter(|j| (j.owner, j.id) == (owner, id))
            .ok_or_else(unavailable)?;
        if operation == "meshDeviceLinkMatchStop" {
            *current = None;
            return Ok(json!({"state":"stopped"}));
        }
        return poll(&mut *job.progress.lock().map_err(|_| unavailable())?, v);
    }
    let policy = mesh_connection::policy(v)?;
    let progress = Arc::new(Mutex::new(Progress::default()));
    let shared = progress.clone();
    let mut result = json!({"state":"waiting"});
    let invite = if let Some(handle) = v.get("handle").and_then(Value::as_str) {
        let active = ACTIVE.lock().map_err(|_| unavailable())?;
        let slot = active
            .as_ref()
            .filter(|s| s.owner == owner)
            .ok_or_else(unavailable)?;
        let Session::Open(host) = &slot.session else {
            return Err(unavailable());
        };
        let invite = host.invitation();
        if !matches!(slot.session.status()?.state, IssueState::Issued)
            || handle != mesh_connection::hex(&invite.invitation_id)
        {
            return Err(unavailable());
        }
        result["locator"] = json!(web_match::pairing_locator(invite).map_err(|_| unavailable())?);
        Some(invite.clone())
    } else {
        None
    };
    let code = if invite.is_none() {
        web_match::normalize_locator(text(v, "code")?).map_err(|_| unavailable())?
    } else {
        String::new()
    };
    // One visible review per installation. Closing the view aborts only its
    // own temporary listener, never a newer job or the underlying invitation.
    let task = mesh_connection::runtime()?.spawn(async move {
        let outcome = match invite {
            Some(invite) => {
                web_match::offer_matching(invite, policy, |digits| review(shared.clone(), digits))
                    .await
                    .map(|_| None)
            }
            None => {
                web_match::find_matching(&code, policy, |digits| review(shared.clone(), digits))
                    .await
                    .and_then(|i| i.to_code())
                    .map(Some)
            }
        };
        if let Ok(mut p) = shared.lock() {
            p.review = None;
            p.result = Some(outcome.map_err(|_| {
                err("Couldn’t match the screens. Check the code or use the QR or private link.")
            }));
        }
    });
    *current = Some(Match {
        owner,
        id,
        progress,
        task,
    });
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn comparison_must_match_the_pending_review_and_cannot_be_replayed() {
        let shared = Arc::new(Mutex::new(Progress::default()));
        let job = tokio::spawn(review(shared.clone(), "ABCD EFGH".into()));
        tokio::task::yield_now().await;
        let answer = json!({"comparison":"ABCD EFGH","confirmed":true});
        {
            let mut p = shared.lock().unwrap();
            assert!(poll(&mut p, &json!({"comparison":"OLD","confirmed":true})).is_err());
            assert_eq!(poll(&mut p, &json!({})).unwrap()["comparison"], "ABCD EFGH");
            poll(&mut p, &answer).unwrap();
            assert!(poll(&mut p, &answer).is_err());
        }
        assert!(job.await.unwrap());
    }
}
