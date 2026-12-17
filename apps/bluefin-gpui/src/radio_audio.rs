//! Local-only radio effects. Playback must survive a missing AudioContext,
//! a closed audio route, and stations which only allow plain media playback.
use wasm_bindgen::JsValue;
use web_sys::{AnalyserNode, AudioContext, AudioContextState, HtmlVideoElement};

struct Signal {
    _input: web_sys::MediaElementAudioSourceNode,
    gain: web_sys::GainNode,
    channels: [AnalyserNode; 2],
}

pub(crate) struct RadioAudio {
    context: AudioContext,
    signal: std::cell::OnceCell<Option<Signal>>,
    last_noise: std::cell::Cell<f64>,
}

impl RadioAudio {
    pub fn open() -> Option<Self> {
        let context = AudioContext::new().ok()?;
        let audio = Self {
            context,
            signal: Default::default(),
            last_noise: std::cell::Cell::new(-1.),
        };
        audio.resume();
        Some(audio)
    }
    pub fn resume(&self) {
        if self.context.state() == AudioContextState::Suspended {
            let _ = self.context.resume();
        }
    }
    fn connect(&self, media: &HtmlVideoElement) -> Result<Signal, JsValue> {
        let c = &self.context;
        let gain = c.create_gain()?;
        gain.connect_with_audio_node(&c.destination())?;
        // Split after the two-channel speaker mix so mono broadcasts read
        // identically on both meters. The taps never feed the output twice.
        let split = c.create_channel_splitter_with_number_of_outputs(2)?;
        gain.connect_with_audio_node(&split)?;
        let channels = [c.create_analyser()?, c.create_analyser()?];
        for (index, meter) in channels.iter().enumerate() {
            meter.set_fft_size(1024);
            split.connect_with_audio_node_and_output(meter, index as u32)?;
        }
        // Only redirect the element once the entire playback path is ready.
        let input = c.create_media_element_source(media)?;
        if let Err(e) = input.connect_with_audio_node(&gain) {
            input.connect_with_audio_node(&c.destination())?;
            return Err(e);
        }
        Ok(Signal {
            _input: input,
            gain,
            channels,
        })
    }
    pub fn levels(&self, media: &HtmlVideoElement) -> Option<[f32; 2]> {
        if media.cross_origin().is_none()
            || media.ready_state() < 2
            || self.context.state() != AudioContextState::Running
        {
            return None;
        }
        let signal = self
            .signal
            .get_or_init(|| self.connect(media).ok())
            .as_ref()?;
        let mut samples = [0.; 1024];
        Some(signal.channels.each_ref().map(|meter| {
            meter.get_float_time_domain_data(&mut samples);
            super::receiver::instruments::rectified(&samples)
        }))
    }
    pub fn volume(&self, value: f32) -> bool {
        if let Some(Some(s)) = self.signal.get() {
            let _ = s
                .gain
                .gain()
                .set_target_at_time(value, self.context.current_time(), 0.012);
            return true;
        }
        false
    }
    pub fn static_burst(&self, volume: f32, am: bool, north_america: bool) -> Result<(), JsValue> {
        let c = &self.context;
        let now = c.current_time();
        if volume <= 0. || now - self.last_noise.get() < 0.06 {
            return Ok(());
        }
        self.last_noise.set(now);
        let rate = c.sample_rate();
        let mut samples = vec![0.; (rate * 0.118) as usize];
        let mut seed = (js_sys::Math::random() * u32::MAX as f64) as u32 | 1;
        super::receiver::instruments::hiss(
            &mut samples,
            &mut seed,
            rate,
            volume,
            am,
            north_america,
        );
        let noise = c.create_buffer(1, samples.len() as u32, rate)?;
        noise.copy_to_channel(&samples, 0)?;
        let src = c.create_buffer_source()?;
        src.set_buffer(Some(&noise));
        src.connect_with_audio_node(&c.destination())?;
        src.start()
    }
}

impl Drop for RadioAudio {
    fn drop(&mut self) {
        let _ = self.context.close();
    }
}
