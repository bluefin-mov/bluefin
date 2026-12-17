//! Temporary Connect service for interactive rooms. Never reads the
//! installation identity, consumes device links, or opens library sessions.
use super::*;
use base64_022::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use futures_util::future::select;
use subtle::ConstantTimeEq;
use zeroize::Zeroizing;

const SERVICE: &str = "bluefin/watch/1";
const MAX: usize = 16_384;
pub struct Meeting {
    endpoint: PqcEndpoint,
    remote: Option<ServerAddress>,
    key: Zeroizing<[u8; 32]>,
    media: [u8; 32],
}
pub struct Channel(PqcConnection);

impl Meeting {
    pub async fn open(relays: Vec<String>, code: Option<&str>, media: &str) -> Result<Self> {
        let identity = DeviceIdentity::generate()?;
        let mut key = Zeroizing::new([0; 32]);
        let (endpoint, remote) = if let Some(text) = code {
            let text = text
                .trim()
                .strip_prefix("bfw1-")
                .filter(|v| v.len() == 128)
                .ok_or(Error::InvalidCode)?;
            let bytes = Zeroizing::new(
                URL_SAFE_NO_PAD
                    .decode(text)
                    .map_err(|_| Error::InvalidCode)?,
            );
            if bytes.len() != 96 {
                return Err(Error::InvalidCode);
            }
            key.copy_from_slice(&bytes[64..]);
            let remote = ServerAddress {
                endpoint_id: bytes[..32].try_into().map_err(|_| Error::InvalidCode)?,
                server_certificate_sha256: bytes[32..64]
                    .try_into()
                    .map_err(|_| Error::InvalidCode)?,
                service: SERVICE.into(),
                relay_urls: relays.clone(),
                direct_addresses: Vec::new(),
            };
            remote.validate().map_err(|_| Error::InvalidCode)?;
            (
                PqcEndpoint::client_with_policy(&identity, RelayPolicy::allowlist(relays)?).await?,
                Some(remote),
            )
        } else {
            getrandom::fill(&mut *key).map_err(|_| Error::Randomness)?;
            let ep = PqcEndpoint::device_server(&identity, relays, SERVICE).await?;
            ep.ready_peer_address().await?;
            (ep, None)
        };
        let media = Sha256::new()
            .chain_update(b"bluefin/watch/media/1")
            .chain_update(&*key)
            .chain_update(media.as_bytes())
            .finalize()
            .into();
        Ok(Self {
            endpoint,
            remote,
            key,
            media,
        })
    }
    pub fn invitation(&self) -> Option<String> {
        if self.remote.is_some() {
            return None;
        }
        let mut bytes = Zeroizing::new([0u8; 96]);
        bytes[..32].copy_from_slice(&self.endpoint.endpoint_id());
        bytes[32..64].copy_from_slice(&self.endpoint.certificate_sha256());
        bytes[64..].copy_from_slice(&*self.key);
        Some(format!("bfw1-{}", URL_SAFE_NO_PAD.encode(&*bytes)))
    }
    pub async fn close(&self) {
        self.endpoint.close().await
    }
    pub async fn channel(&self) -> Result<Channel> {
        // The guest sends the bearer secret only after pinning the host.
        // Never send titles, URLs, paths or any device/profile information.
        let mut channel = if let Some(peer) = &self.remote {
            self.endpoint.connect_server(peer).await?
        } else {
            self.endpoint.incoming().await?.authenticate().await?
        };
        let proof = Zeroizing::new([self.key.as_slice(), &self.media].concat());
        if self.remote.is_some() {
            channel.send_frame(&proof).await?;
            if channel.receive_frame().await? != [1] {
                return Err(Error::InvalidMessage);
            }
        } else {
            let bytes = Zeroizing::new(
                timeout(Duration::from_secs(5), channel.receive_frame())
                    .await
                    .map_err(|_| Error::Timeout)??,
            );
            if !bool::from(proof.as_slice().ct_eq(bytes.as_slice())) {
                return Err(Error::Authentication);
            }
            channel.send_frame(&[1]).await?;
        }
        Ok(Channel(channel))
    }
}

impl Channel {
    /// Independent reads and writes avoid making each voice packet wait
    /// for a round trip. Closing either half releases the whole channel.
    pub async fn run(
        mut self,
        mut send: impl FnMut() -> Option<(Vec<u8>, u64)>,
        mut receive: impl FnMut(&[u8]) -> bool,
    ) {
        let (mut rx, mut tx) = tokio::io::split(&mut self.0.stream);
        let read = async {
            let mut buf = vec![0u8; MAX];
            let mut start = now_ms().unwrap_or(0);
            let mut frames = 0;
            loop {
                let Ok(Ok(n)) = timeout(Duration::from_secs(12), rx.read_u16()).await else {
                    break;
                };
                let n = n as usize;
                if n == 0 || n > MAX {
                    break;
                }
                if !matches!(
                    timeout(Duration::from_secs(5), rx.read_exact(&mut buf[..n])).await,
                    Ok(Ok(_))
                ) {
                    break;
                }
                let now = now_ms().unwrap_or(0);
                if now.saturating_sub(start) >= 1000 {
                    start = now;
                    frames = 0
                }
                frames += 1;
                if frames > 80 || !receive(&buf[..n]) {
                    break;
                }
            }
        };
        let write = async {
            while let Some((bytes, delay)) = send() {
                if bytes.is_empty() || bytes.len() > MAX {
                    break;
                }
                if !matches!(
                    timeout(Duration::from_secs(5), async {
                        tx.write_u16(bytes.len() as u16).await?;
                        tx.write_all(&bytes).await?;
                        tx.flush().await
                    })
                    .await,
                    Ok(Ok(()))
                ) {
                    break;
                }
                n0_future::time::sleep(Duration::from_millis(delay.clamp(25, 500))).await;
            }
        };
        futures_util::pin_mut!(read, write);
        let _ = select(read, write).await;
    }
}
