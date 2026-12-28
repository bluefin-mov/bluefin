//! Keep the browser objects on the owning JS thread. Only bounded ciphertext
//! queues cross into the Send + Sync iroh transport.
use super::{DATAGRAM, Hub, LABEL, MAX_SDP, accepts};
use crate::{Error, Result, ServerAddress, browser::PqcEndpoint};
use js_sys::{ArrayBuffer, Uint8Array};
use n0_future::time::{sleep, timeout};
use std::time::Duration;
use tokio::sync::mpsc;
use wasm_bindgen::{JsCast, closure::Closure};
use wasm_bindgen_futures::JsFuture;
use web_sys::{
    Event, MessageEvent, RtcDataChannel, RtcDataChannelInit, RtcDataChannelState,
    RtcDataChannelType, RtcPeerConnection, RtcSdpType, RtcSessionDescriptionInit,
};

struct Browser {
    pc: RtcPeerConnection,
    dc: RtcDataChannel,
}
impl Drop for Browser {
    fn drop(&mut self) {
        self.dc.set_onmessage(None);
        self.dc.set_onopen(None);
        self.dc.set_onclose(None);
        self.dc.set_onerror(None);
        self.dc.close();
        self.pc.close();
    }
}

impl Browser {
    fn new() -> Result<Self> {
        if !js_sys::Reflect::has(&js_sys::global(), &"RTCPeerConnection".into()).unwrap_or(false) {
            return Err(Error::Network);
        }
        let pc = RtcPeerConnection::new().map_err(|_| Error::Network)?;
        let settings = RtcDataChannelInit::new();
        settings.set_ordered(false);
        settings.set_max_retransmits(0);
        let dc = pc.create_data_channel_with_data_channel_dict(LABEL, &settings);
        dc.set_binary_type(RtcDataChannelType::Arraybuffer);
        Ok(Self { pc, dc })
    }

    async fn offer(&self) -> Result<String> {
        let offer: RtcSessionDescriptionInit = JsFuture::from(self.pc.create_offer())
            .await
            .map_err(|_| Error::Network)?
            .unchecked_into();
        let text = offer
            .get_sdp()
            .filter(|s| s.len() <= MAX_SDP)
            .ok_or(Error::InvalidFields)?;
        JsFuture::from(self.pc.set_local_description(&offer))
            .await
            .map_err(|_| Error::Network)?;
        // ICE-lite learns the source from a local connectivity check. Do not
        // send interface hints or require a public STUN or TURN service.
        Ok(text
            .lines()
            .filter(|s| !s.starts_with("a=candidate:") && *s != "a=end-of-candidates")
            .map(|s| format!("{s}\r\n"))
            .collect())
    }
}

pub(crate) async fn run(
    endpoint: &PqcEndpoint,
    hub: Hub,
    server: &ServerAddress,
    session: &str,
) -> Result<()> {
    let (tx, mut events) = mpsc::channel(4);
    let opened = tx.clone();
    let onopen = Closure::<dyn FnMut(Event)>::new(move |_| {
        let _ = opened.try_send(true);
    });
    let onstop = Closure::<dyn FnMut(Event)>::new(move |_| {
        let _ = tx.try_send(false);
    });
    let input = hub.clone();
    let remote =
        iroh::EndpointId::from_bytes(&server.endpoint_id).map_err(|_| Error::InvalidIdentity)?;
    let from = super::address(remote);
    let ondata = Closure::<dyn FnMut(MessageEvent)>::new(move |e: MessageEvent| {
        if let Ok(bytes) = e.data().dyn_into::<ArrayBuffer>()
            && (1..=DATAGRAM as u32).contains(&bytes.byte_length())
        {
            input.receive(&from, Uint8Array::new(&bytes).to_vec());
        }
    });
    // Drop JS object handlers before their Rust closures, including on cancellation.
    let browser = Browser::new()?;
    let dc = &browser.dc;
    dc.set_onmessage(Some(ondata.as_ref().unchecked_ref()));
    dc.set_onopen(Some(onopen.as_ref().unchecked_ref()));
    dc.set_onclose(Some(onstop.as_ref().unchecked_ref()));
    dc.set_onerror(Some(onstop.as_ref().unchecked_ref()));
    let mut channel = timeout(Duration::from_secs(18),async {
        let offer=browser.offer().await?;
        let mut channel = endpoint.connect_server(server).await?;
        let source=iroh::EndpointId::from_bytes(&endpoint.endpoint_id()).map_err(|_|Error::InvalidIdentity)?;
        let request=serde_json::json!({"version":crate::protocol::VERSION,"body":{"type":"lan_path_v1","binding":channel.binding(),
            "source":source.to_string(),"session_id":session,"offer":offer}});
        channel.send(&request).await?;
        let answer:String=channel.receive().await?;
        if !accepts(&answer){return Err(Error::InvalidFields);}
        let desc=RtcSessionDescriptionInit::new(RtcSdpType::Answer);
        desc.set_sdp(&answer);
        JsFuture::from(browser.pc.set_remote_description(&desc)).await.map_err(|_|Error::Network)?;
        if events.recv().await!=Some(true){return Err(Error::Network);}
        Ok(channel)
    }).await.map_err(|_|Error::Timeout)??;
    let (iroh, outer) = channel.path_handles();
    let (route, mut outbound) = hub.attach(remote).map_err(|_| Error::TooLarge)?;
    iroh.custom_path_changed(remote, route.addr.clone(), true)
        .await;
    // This signal only proposes a candidate. Noq validates it in the live
    // connection and decides when to move traffic. Keep the backup intact.
    let mut checks = 0;
    let mut tick = Box::pin(sleep(Duration::from_secs(1)));
    loop {
        tokio::select! {
            _ = outer.closed() => break,
            _ = events.recv() => break,
            _ = &mut tick => {
                if outer.paths().iter().any(|p|p.is_selected() && p.remote_addr().is_custom()) {
                    checks=0;
                } else {
                    checks+=1;
                    if checks>=10 {break;}
                }
                tick=Box::pin(sleep(Duration::from_secs(1)));
            }
            pkt = outbound.recv() => {
                let Some(pkt)=pkt else{break;};
                if dc.ready_state()!=RtcDataChannelState::Open {break;}
                if dc.buffered_amount()<512*1024 && dc.send_with_u8_array(&pkt).is_err() {break;}
            }
        }
    }
    iroh.custom_path_changed(remote, route.addr.clone(), false)
        .await;
    drop(route);
    channel.abort();
    Ok(())
}
