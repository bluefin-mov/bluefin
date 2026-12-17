//! Voice is opt-in. One mono capture per member, one playback clock per
//! speaker. A late packet cannot create an ever-growing playout queue.
use super::*;
use party::{COUNT, Party};
use std::rc::Weak;
use wasm_bindgen_futures::JsFuture;
use web_sys::{
    AudioContext, AudioWorkletNode, MediaStream, MediaStreamAudioSourceNode, MediaStreamTrack,
    MessageEvent,
};

struct Capture(MediaStream);
impl Drop for Capture {
    fn drop(&mut self) {
        for track in self.0.get_tracks().iter() {
            if let Ok(t) = track.dyn_into::<MediaStreamTrack>() {
                t.stop()
            }
        }
    }
}
pub struct Mic {
    _capture: Capture,
    source: MediaStreamAudioSourceNode,
    node: AudioWorkletNode,
    _on_samples: Closure<dyn FnMut(MessageEvent)>,
}
impl Drop for Mic {
    fn drop(&mut self) {
        if let Ok(port) = self.node.port() {
            port.set_onmessage(None);
            let _ = port.post_message(&JsValue::NULL);
            port.close();
        }
        let _ = self.source.disconnect();
        let _ = self.node.disconnect();
    }
}
pub struct Voice {
    ctx: Option<AudioContext>,
    loaded: Cell<bool>,
    pub mic: RefCell<Option<Mic>>,
    next: [Cell<f64>; COUNT],
    pub requesting: Cell<bool>,
}
impl Drop for Voice {
    fn drop(&mut self) {
        self.mic.get_mut().take();
        if let Some(ctx) = self.ctx.take() {
            let _ = ctx.close();
        }
    }
}
impl Voice {
    pub fn new() -> Self {
        let ctx = AudioContext::new().ok();
        if let Some(c) = &ctx {
            let _ = c.resume();
        }
        Self {
            ctx,
            loaded: Cell::new(false),
            mic: Default::default(),
            next: Default::default(),
            requesting: Cell::new(false),
        }
    }
    pub fn stop(&self) {
        self.mic.borrow_mut().take();
        if let Some(ctx) = &self.ctx {
            let _ = ctx.suspend();
        }
    }
    pub fn listen(&self, id: usize, bytes: &[u8]) {
        let Some(ctx) = &self.ctx else { return };
        if bytes.is_empty() {
            return;
        }
        let now = ctx.current_time();
        let mut start = self.next[id].get();
        if start < now {
            start = now + 0.052
        }
        if start > now + 0.22 {
            return;
        }
        let Ok(b) = ctx.create_buffer(1, bytes.len() as u32, 16000.) else {
            return;
        };
        let data: Vec<_> = bytes
            .iter()
            .map(|b| {
                let a = (*b as f32 - 128.) / 127.;
                a * a.abs()
            })
            .collect();
        if b.copy_to_channel(&data, 0).is_err() {
            return;
        }
        let Ok(node) = ctx.create_buffer_source() else {
            return;
        };
        node.set_buffer(Some(&b));
        let _ = node.connect_with_audio_node(&ctx.destination());
        if node.start_with_when(start).is_ok() {
            self.next[id].set(start + b.duration())
        }
    }

    pub async fn open(&self, owner: Weak<Party>) -> Result<Mic, JsValue> {
        let ctx = self.ctx.as_ref().ok_or("audio")?;
        let _ = ctx.resume();
        let w = web_sys::window().ok_or("window")?;
        let constraints = web_sys::MediaStreamConstraints::new();
        constraints.set_audio_bool(true);
        let mic = w
            .navigator()
            .media_devices()?
            .get_user_media_with_constraints(&constraints)?;
        let capture = Capture(JsFuture::from(mic).await?.dyn_into()?);
        if !self.requesting.get() {
            return Err("cancelled".into());
        }
        if !self.loaded.get() {
            #[cfg(feature = "static-site")]
            let path = w
                .document()
                .and_then(|d| d.get_element_by_id("bluefin-theme"))
                .and_then(|tag| tag.get_attribute("href"))
                .and_then(|href| {
                    href.strip_suffix("/style.css")
                        .map(|p| format!("{p}/room-mic.js"))
                })
                .ok_or("module")?;
            #[cfg(not(feature = "static-site"))]
            let path = "./room-mic.js";
            JsFuture::from(ctx.audio_worklet()?.add_module(&path)?).await?;
            self.loaded.set(true);
        }
        let node = AudioWorkletNode::new(ctx, "bluefin-room-input")?;
        let source = ctx.create_media_stream_source(&capture.0)?;
        let step = ctx.sample_rate() / 16000.;
        let (mut phase, mut sum, mut count) = (0., 0., 0.);
        let on_samples = Closure::<dyn FnMut(MessageEvent)>::new(move |e: MessageEvent| {
            let Some(p) = owner.upgrade() else { return };
            if p.voice.mic.borrow().is_none() {
                return;
            }
            let input = js_sys::Float32Array::new(&e.data()).to_vec();
            let mut samples = Vec::with_capacity(512);
            for v in input {
                phase += 1.;
                sum += v;
                count += 1.;
                if phase >= step {
                    let a: f32 = (sum / count).clamp(-1., 1.);
                    samples.push((128. + 127. * a.signum() * a.abs().sqrt()).round() as u8);
                    phase -= step;
                    sum = 0.;
                    count = 0.;
                }
            }
            p.speak(&samples);
        });
        node.port()?
            .set_onmessage(Some(on_samples.as_ref().unchecked_ref()));
        source.connect_with_audio_node(&node)?;
        node.connect_with_audio_node(&ctx.destination())?;
        Ok(Mic {
            _capture: capture,
            source,
            node,
            _on_samples: on_samples,
        })
    }
}
