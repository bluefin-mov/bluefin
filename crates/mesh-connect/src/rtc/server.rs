use super::{Hub, MAX_SDP, QUEUE, native};
use crate::{Error, Result, native::PqcConnection};
use tokio::sync::{mpsc, oneshot};

pub(crate) async fn serve(
    channel: &mut PqcConnection,
    hub: Hub,
    outer: iroh::endpoint::Connection,
    offer: &str,
) -> Result<()> {
    let remote = outer.remote_id();
    if offer.is_empty() || offer.len() > MAX_SDP || hub.active(remote) {
        return Err(Error::InvalidFields);
    }
    let (route, outbound) = hub.attach(remote).map_err(|_| Error::TooLarge)?;
    let (answer, session) = native::answer(offer).await.map_err(|_| Error::Network)?;
    if answer.len() > MAX_SDP {
        return Err(Error::TooLarge);
    }
    channel.send(&answer).await?;
    let (tx, mut rx) = mpsc::channel(QUEUE);
    let (notify, ready) = oneshot::channel();
    let driver = session.run(notify, outbound, tx);
    tokio::pin!(driver);
    tokio::select! {
        _ = outer.closed() => return Ok(()),
        _ = &mut driver => return Err(Error::Network),
        opened = ready => opened.map_err(|_| Error::Network)?,
    }
    loop {
        tokio::select! {
            _ = outer.closed() => return Ok(()),
            ended = &mut driver => return ended.map_err(|_| Error::Network),
            packet = rx.recv() => match packet {
                Some(data) => hub.receive(&route.addr, data),
                None => return Ok(()),
            }
        }
    }
}
