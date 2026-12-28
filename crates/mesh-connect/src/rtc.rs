//! An authenticated LAN data channel is an additional iroh datagram path.
//! It carries ordinary encrypted QUIC packets, never application frames.
//! Registration is scoped to one installation and the authenticated remote ID.
use iroh::EndpointId;
use iroh::endpoint::transports::{
    CustomEndpoint, CustomSender, CustomTransport, RecvInfo, Transmit,
};
use iroh_base::CustomAddr;
use std::{
    collections::HashMap,
    io,
    sync::{Arc, Mutex},
    task::{Context, Poll},
};
use tokio::sync::mpsc;

#[cfg(all(feature = "rtc-server", not(target_arch = "wasm32")))]
mod native;
#[cfg(all(feature = "rtc-server", not(target_arch = "wasm32")))]
pub(crate) mod server;
#[cfg(all(feature = "browser", target_arch = "wasm32"))]
pub(crate) mod web;

const LABEL: &str = "bluefin-iroh-v1";
const MAX_SDP: usize = 16 * 1024;
const KIND: u64 = u64::from_be_bytes(*b"bfinrtc1");
const MAX_PATHS: usize = 32;
const QUEUE: usize = 256;
const DATAGRAM: usize = 1500;
pub(crate) fn address(id: EndpointId) -> CustomAddr {
    CustomAddr::from_parts(KIND, id.as_bytes())
}

type Datagram = (CustomAddr, Vec<u8>);
type Routes = Arc<Mutex<HashMap<CustomAddr, mpsc::Sender<Vec<u8>>>>>;

#[derive(Debug, Clone)]
pub(crate) struct Hub {
    routes: Routes,
    incoming: mpsc::Sender<Datagram>,
    reader: Arc<Mutex<Option<mpsc::Receiver<Datagram>>>>,
}

impl Hub {
    pub(crate) fn new() -> Self {
        let (incoming, reader) = mpsc::channel(QUEUE * 2);
        Self {
            routes: Default::default(),
            incoming,
            reader: Arc::new(Mutex::new(Some(reader))),
        }
    }

    pub(crate) fn active(&self, remote: EndpointId) -> bool {
        self.routes
            .lock()
            .is_ok_and(|r| r.contains_key(&address(remote)))
    }

    fn attach(&self, remote: EndpointId) -> io::Result<(Route, mpsc::Receiver<Vec<u8>>)> {
        let addr = address(remote);
        let mut routes = self.routes.lock().map_err(|_| io::ErrorKind::BrokenPipe)?;
        if routes.len() >= MAX_PATHS || routes.contains_key(&addr) {
            return Err(io::ErrorKind::AlreadyExists.into());
        }
        let (tx, outbound) = mpsc::channel(QUEUE);
        routes.insert(addr.clone(), tx);
        Ok((
            Route {
                routes: self.routes.clone(),
                addr,
            },
            outbound,
        ))
    }

    fn receive(&self, addr: &CustomAddr, data: Vec<u8>) {
        if !data.is_empty() && data.len() <= DATAGRAM {
            // UDP semantics. A slow path must never stall the other paths.
            let _ = self.incoming.try_send((addr.clone(), data));
        }
    }
}

struct Route {
    routes: Routes,
    addr: CustomAddr,
}
impl Drop for Route {
    fn drop(&mut self) {
        if let Ok(mut routes) = self.routes.lock() {
            routes.remove(&self.addr);
        }
    }
}

#[derive(Debug)]
struct Socket {
    sender: Arc<Sender>,
    reader: mpsc::Receiver<Datagram>,
    // Keep the input open until the endpoint is actually retired.
    _input: mpsc::Sender<Datagram>,
    addresses: n0_watcher::Watchable<Vec<CustomAddr>>,
}
#[derive(Debug)]
struct Sender(Routes);

impl CustomTransport for Hub {
    fn bind(&self) -> io::Result<Box<dyn CustomEndpoint>> {
        let reader = self
            .reader
            .lock()
            .map_err(|_| io::ErrorKind::BrokenPipe)?
            .take()
            .ok_or(io::ErrorKind::AddrInUse)?;
        Ok(Box::new(Socket {
            sender: Arc::new(Sender(self.routes.clone())),
            reader,
            _input: self.incoming.clone(),
            // Never publish a private path in a share code or discovery.
            addresses: n0_watcher::Watchable::new(Vec::new()),
        }))
    }
}
impl CustomSender for Sender {
    fn is_valid_send_addr(&self, addr: &CustomAddr) -> bool {
        addr.id() == KIND && addr.data().len() == 32
    }
    fn poll_send(
        &self,
        _: &mut Context<'_>,
        dst: &CustomAddr,
        _: Option<&CustomAddr>,
        tx: &Transmit<'_>,
    ) -> Poll<io::Result<()>> {
        self.enqueue(dst, tx.contents, tx.segment_size);
        Poll::Ready(Ok(()))
    }
}
impl Sender {
    fn enqueue(&self, dst: &CustomAddr, data: &[u8], segment: Option<usize>) {
        if let Ok(routes) = self.0.lock()
            && let Some(out) = routes.get(dst)
        {
            for pkt in data.chunks(segment.unwrap_or(data.len()).max(1)) {
                if pkt.len() <= DATAGRAM && out.try_send(pkt.to_vec()).is_err() {
                    break;
                }
            }
        }
    }
}

impl CustomEndpoint for Socket {
    // poll_send splits each batch by segment_size. Do not disable UDP
    // batching on unrelated native paths that share this endpoint.
    fn max_transmit_segments(&self) -> std::num::NonZeroUsize {
        std::num::NonZeroUsize::new(64).unwrap()
    }
    fn watch_local_addrs(&self) -> n0_watcher::Direct<Vec<CustomAddr>> {
        self.addresses.watch()
    }
    fn create_sender(&self) -> Arc<dyn CustomSender> {
        self.sender.clone()
    }
    fn poll_recv(
        &mut self,
        cx: &mut Context<'_>,
        bufs: &mut [io::IoSliceMut<'_>],
        metas: &mut [noq_udp::RecvMeta],
        infos: &mut [RecvInfo],
    ) -> Poll<io::Result<usize>> {
        let mut n = 0;
        while n < bufs.len() {
            match self.reader.poll_recv(cx) {
                Poll::Ready(Some((addr, data))) => {
                    let len = data.len();
                    if len > bufs[n].len() {
                        continue;
                    }
                    bufs[n][..len].copy_from_slice(&data);
                    infos[n] = RecvInfo::new(addr, None);
                    metas[n].len = len;
                    metas[n].stride = len;
                    metas[n].ecn = None;
                    n += 1;
                }
                Poll::Ready(None) => return Poll::Ready(Err(io::ErrorKind::BrokenPipe.into())),
                Poll::Pending => break,
            }
        }
        if n == 0 {
            Poll::Pending
        } else {
            Poll::Ready(Ok(n))
        }
    }
}

#[cfg(any(test, all(feature = "browser", target_arch = "wasm32")))]
// Do not hand ICE arbitrary Internet or DNS destinations, even from a
// paired host. Accept the single passive data transport emitted by Bluefin.
fn accepts(sdp: &str) -> bool {
    use std::net::Ipv4Addr;
    if sdp.len() > MAX_SDP
        || !sdp.is_ascii()
        || sdp
            .lines()
            .any(|line| line.contains(['\r', '\0']) || line.trim_start() != line)
    {
        return false;
    }
    let mut media = 0;
    let mut candidates = 0;
    for line in sdp.lines() {
        if line.starts_with("m=") {
            if !line.starts_with("m=application ")
                || !line.ends_with(" UDP/DTLS/SCTP webrtc-datachannel")
            {
                return false;
            }
            media += 1;
        }
        if line.starts_with("a=remote-candidates:") {
            return false;
        }
        if line.starts_with("a=candidate:") {
            let row: Vec<_> = line.split_ascii_whitespace().collect();
            if row.len() < 8
                || row[1] != "1"
                || !row[2].eq_ignore_ascii_case("udp")
                || !row[4].parse::<Ipv4Addr>().is_ok_and(|ip| ip.is_private())
                || !row[5].parse::<u16>().is_ok_and(|port| port >= 1024)
                || row[6] != "typ"
                || row[7] != "host"
            {
                return false;
            }
            candidates += 1;
        }
    }
    media == 1 && (1..=8).contains(&candidates) && sdp.lines().any(|line| line == "a=ice-lite")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn browser_only_accepts_private_udp_data_channels() {
        let answer = "v=0\r\na=ice-lite\r\nm=application 9 UDP/DTLS/SCTP webrtc-datachannel\r\na=candidate:1 1 udp 1 192.168.5.6 32230 typ host\r\n";
        assert!(accepts(answer));
        for (part, replacement) in [
            ("192.168.5.6", "192.0.2.1"),
            ("192.168.5.6", "localhost"),
            ("192.168.5.6", "127.0.0.1"),
            ("udp", "tcp"),
            ("32230", "80"),
            ("host", "relay"),
            ("application", "audio"),
            ("a=ice-lite", ""),
        ] {
            assert!(!accepts(&answer.replace(part, replacement)));
        }
        assert!(!accepts(&answer.repeat(2)));
        assert!(!accepts(&format!(
            "{answer}a=remote-candidates:1 192.0.2.1 12345\r\n"
        )));
    }

    #[test]
    fn path_is_exclusive_and_released_on_drop() {
        let hub = Hub::new();
        let remote = iroh::SecretKey::from_bytes(&[7; 32]).public();
        let (guard, mut queue) = hub.attach(remote).unwrap();
        assert!(hub.active(remote));
        assert!(hub.attach(remote).is_err());
        let socket = hub.bind().unwrap();
        assert!(hub.bind().is_err());
        assert!(socket.max_transmit_segments().get() > 1);
        let sender = Sender(hub.routes.clone());
        sender.enqueue(&guard.addr, &[1, 2, 3, 4, 5], Some(2));
        for expected in [&[1, 2][..], &[3, 4], &[5]] {
            assert_eq!(queue.try_recv().unwrap(), expected);
        }
        drop(guard);
        assert!(queue.is_closed());
        assert!(!hub.active(remote));
        assert!(hub.attach(remote).is_ok());
    }
}
