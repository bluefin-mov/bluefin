//! Passive LAN WebRTC endpoint. Signaling is authenticated by the existing PQ channel.
//! Each session owns its sockets, ICE/DTLS state and timers, with no detached tasks.

use std::future::poll_fn;
use std::io;
use std::net::{IpAddr, SocketAddr};
use std::task::Poll;
use std::time::{Duration, Instant};

use str0m::change::SdpOffer;
use str0m::channel::{ChannelConfig, Reliability};
use str0m::net::{Protocol, Receive};
use str0m::{Candidate, Event, IceConnectionState, Input, Output, Rtc};
use tokio::io::ReadBuf;
use tokio::net::UdpSocket;
use tokio::sync::{mpsc, oneshot};
use tokio::time::{sleep_until, timeout_at};

use super::{DATAGRAM, LABEL, MAX_SDP};

const MAX_SOCKETS: usize = 8;
const OPEN_TIMEOUT: Duration = Duration::from_secs(15);
const IDLE_TIMEOUT: Duration = Duration::from_secs(90);

pub(super) struct Session {
    rtc: Rtc,
    sockets: Vec<(SocketAddr, UdpSocket)>,
}

fn lan(ip: IpAddr) -> bool {
    matches!(ip, IpAddr::V4(v4) if v4.is_private())
}

fn valid_channel(config: &ChannelConfig) -> bool {
    config.label == LABEL
        && !config.ordered
        && config.reliability == Reliability::MaxRetransmits { retransmits: 0 }
}

fn invalid_offer() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "invalid LAN data channel offer")
}

fn passive_offer(sdp: &str) -> io::Result<SdpOffer> {
    if sdp.len() > MAX_SDP {
        return Err(invalid_offer());
    }
    // ICE-lite can learn a peer-reflexive address from the browser's authenticated
    // binding request. Never resolve mDNS or let SDP choose a packet destination.
    let mut filtered = String::with_capacity(sdp.len());
    for line in sdp.lines() {
        if line.starts_with("a=candidate:") || line == "a=end-of-candidates" {
            continue;
        }
        if line.starts_with("m=") && !line.ends_with(" UDP/DTLS/SCTP webrtc-datachannel") {
            return Err(invalid_offer());
        }
        filtered.push_str(line);
        filtered.push_str("\r\n");
    }
    let offer = SdpOffer::from_sdp_string(&filtered).map_err(|_| invalid_offer())?;
    let [media] = offer.media_lines.as_slice() else {
        return Err(invalid_offer());
    };
    if !media.typ.is_channel()
        || media.disabled
        || offer.session.ice_candidates().next().is_some()
        || media.ice_candidates().next().is_some()
    {
        return Err(invalid_offer());
    }
    Ok(offer)
}

pub(super) async fn answer(offer: &str) -> io::Result<(String, Session)> {
    let offer = passive_offer(offer)?;
    let mut rtc = Rtc::builder()
        .set_ice_lite(true)
        .set_sctp_max_message_size(DATAGRAM as u32)
        .build(Instant::now());
    let mut sockets: Vec<(SocketAddr, UdpSocket)> = Vec::new();
    for interface in if_addrs::get_if_addrs()? {
        let ip = interface.ip();
        if !interface.is_oper_up()
            || interface.is_p2p()
            || !lan(ip)
            || sockets.iter().any(|(addr, _)| addr.ip() == ip)
        {
            continue;
        }
        let Ok(socket) = UdpSocket::bind((ip, 0)).await else {
            continue;
        };
        let addr = socket.local_addr()?;
        let candidate = Candidate::host(addr, "udp").map_err(io::Error::other)?;
        if rtc.add_local_candidate(candidate).is_some() {
            sockets.push((addr, socket));
            if sockets.len() == MAX_SOCKETS {
                break;
            }
        }
    }
    if sockets.is_empty() {
        return Err(io::ErrorKind::AddrNotAvailable.into());
    }
    let answer = rtc
        .sdp_api()
        .accept_offer(offer)
        .map_err(|_| invalid_offer())?;
    // str0m advertises trickle by default. All our host candidates are final.
    let sdp = answer
        .to_sdp_string()
        .replace("a=ice-options:trickle\r\n", "a=end-of-candidates\r\n");
    Ok((sdp, Session { rtc, sockets }))
}

// Keep the receiving address so ICE replies go out on the same socket.
async fn receive(
    sockets: &[(SocketAddr, UdpSocket)],
    buf: &mut [u8],
) -> io::Result<(SocketAddr, SocketAddr, usize)> {
    poll_fn(|cx| {
        let mut read = ReadBuf::new(buf);
        for (local, socket) in sockets {
            if let Poll::Ready(source) = socket.poll_recv_from(cx, &mut read) {
                return Poll::Ready(Ok((source?, *local, read.filled().len())));
            }
        }
        Poll::Pending
    })
    .await
}

fn failed(_: str0m::RtcError) -> io::Error {
    io::Error::other("LAN data channel failed")
}

impl Session {
    pub(super) async fn run(
        self,
        ready: oneshot::Sender<()>,
        mut outbound: mpsc::Receiver<Vec<u8>>,
        inbound: mpsc::Sender<Vec<u8>>,
    ) -> io::Result<()> {
        let Self { mut rtc, sockets } = self;
        let mut ready = Some(ready);
        let mut channel = None;
        let mut deadline = Instant::now() + OPEN_TIMEOUT;
        // Wire packets include transport overhead beyond the application datagram.
        let mut wire = [0; 2048];
        while rtc.is_alive() && Instant::now() < deadline {
            let wake = match rtc.poll_output().map_err(failed)? {
                Output::Timeout(at) => at,
                Output::Transmit(packet) => {
                    if packet.proto == Protocol::Udp
                        && lan(packet.destination.ip())
                        && let Some((_, socket)) =
                            sockets.iter().find(|(addr, _)| *addr == packet.source)
                    {
                        timeout_at(
                            deadline.into(),
                            socket.send_to(&packet.contents, packet.destination),
                        )
                        .await??;
                    }
                    continue;
                }
                Output::Event(Event::ChannelOpen(id, _)) => {
                    let Some(signal) = ready.take() else {
                        // One DCEP stream per authenticated session.
                        return Ok(());
                    };
                    let Some(dc) = rtc.channel(id) else {
                        return Ok(());
                    };
                    if !dc.config().is_some_and(valid_channel) || signal.send(()).is_err() {
                        return Ok(());
                    }
                    channel = Some(id);
                    deadline = Instant::now() + IDLE_TIMEOUT;
                    continue;
                }
                Output::Event(Event::ChannelData(msg)) => {
                    if channel != Some(msg.id)
                        || !msg.binary
                        || !(1..=DATAGRAM).contains(&msg.data.len())
                    {
                        return Ok(());
                    }
                    // Queue saturation is packet loss. Never block the ICE/DTLS loop.
                    if let Err(mpsc::error::TrySendError::Closed(_)) = inbound.try_send(msg.data) {
                        return Ok(());
                    }
                    deadline = Instant::now() + IDLE_TIMEOUT;
                    continue;
                }
                Output::Event(
                    Event::ChannelClose(_)
                    | Event::IceConnectionStateChange(IceConnectionState::Disconnected),
                ) => return Ok(()),
                Output::Event(_) => continue,
            };
            tokio::select! {
                _ = inbound.closed() => return Ok(()),
                _ = sleep_until(wake.min(deadline).into()) => {
                    rtc.handle_input(Input::Timeout(Instant::now())).map_err(failed)?;
                }
                packet = receive(&sockets, &mut wire) => {
                    let (source, dest, len) = packet?;
                    if !lan(source.ip()) || source.port() < 1024 {
                        continue;
                    }
                    if let Ok(recv) = Receive::new(Protocol::Udp, source, dest, &wire[..len]) {
                        let input = Input::Receive(Instant::now(), recv);
                        if rtc.accepts(&input) {
                            rtc.handle_input(input).map_err(failed)?;
                        }
                    }
                }
                packet = outbound.recv(), if channel.is_some() => {
                    let Some(data) = packet else { return Ok(()) };
                    let Some(mut dc) = channel.and_then(|id| rtc.channel(id)) else { return Ok(()) };
                    if (1..=DATAGRAM).contains(&data.len()) && dc.write(true, &data).map_err(failed)? {
                        deadline = Instant::now() + IDLE_TIMEOUT;
                    }
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_private_ipv4_is_eligible() {
        for addr in ["10.0.0.1", "172.16.0.1", "192.168.1.1"] {
            assert!(lan(addr.parse().unwrap()));
        }
        for addr in [
            "0.0.0.0",
            "127.0.0.1",
            "169.254.1.1",
            "192.0.2.1",
            "224.0.0.1",
            "255.255.255.255",
            "::1",
            "fe80::1",
        ] {
            assert!(!lan(addr.parse().unwrap()));
        }
    }

    #[test]
    fn only_the_unordered_datagram_channel_is_accepted() {
        let mut config = ChannelConfig {
            label: LABEL.into(),
            ordered: false,
            reliability: Reliability::MaxRetransmits { retransmits: 0 },
            ..Default::default()
        };
        assert!(valid_channel(&config));
        config.ordered = true;
        assert!(!valid_channel(&config));
        config.ordered = false;
        config.reliability = Reliability::Reliable;
        assert!(!valid_channel(&config));
        config.reliability = Reliability::MaxRetransmits { retransmits: 0 };
        config.label.clear();
        assert!(!valid_channel(&config));
    }

    #[test]
    fn offer_uses_only_a_single_data_section_and_no_signaled_addresses() {
        let mut rtc = Rtc::new(Instant::now());
        let mut change = rtc.sdp_api();
        change.add_channel(LABEL.into());
        let (offer, _) = change.apply().unwrap();
        let sdp = offer.to_sdp_string();
        let with_candidates = format!(
            "{sdp}a=candidate:1 1 udp 1234 192.0.2.1 5678 typ relay\r\n\
            a=candidate:2 1 udp 1234 example.local 1234 typ host\r\na=end-of-candidates\r\n"
        );
        let filtered = passive_offer(&with_candidates).unwrap();
        assert!(!filtered.to_sdp_string().contains("a=candidate:"));
        assert!(passive_offer(&format!("{sdp}m=audio 9 UDP/TLS/RTP/SAVPF 111\r\n")).is_err());
        assert!(passive_offer(&format!("{sdp}{}", "x".repeat(MAX_SDP))).is_err());
    }
}
