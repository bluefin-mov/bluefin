//! Local-only radio effects. Playback must survive a missing AudioContext,
//! a closed audio route, and stations which only allow plain media playback.
use wasm_bindgen::JsValue;
use web_sys::{AnalyserNode, AudioContext, AudioContextState, HtmlVideoElement};

struct Signal {
    _input: web_sys::MediaElementAudioSourceNode,
    gain: web_sys::GainNode,
    level: std::cell::Cell<f32>,
    channels: std::cell::OnceCell<Option<[AnalyserNode; 2]>>,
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
    fn connect(&self, media: &HtmlVideoElement, level: f32) -> Result<Signal, JsValue> {
        let c = &self.context;
        let gain = c.create_gain()?;
        // Mix mono to both speakers before the analyser split. A silent
        // channel of a stereo broadcast must remain silent.
        gain.set_channel_count(2);
        gain.set_channel_count_mode(web_sys::ChannelCountMode::Explicit);
        gain.gain().set_value(level);
        gain.connect_with_audio_node(&c.destination())?;
        let input = c.create_media_element_source(media)?;
        if let Err(e) = input.connect_with_audio_node(&gain) {
            input.connect_with_audio_node(&c.destination())?;
            return Err(e);
        }
        Ok(Signal {
            _input: input,
            gain,
            level: std::cell::Cell::new(level),
            channels: Default::default(),
        })
    }
    // Route the knob independently of meter visibility and reduced motion.
    // A CORS-restricted station must stay on the native output. Redirecting
    // its element to Web Audio would silence the broadcast.
    pub fn mixer(&self, media: &HtmlVideoElement, level: f32) -> bool {
        if self.signal.get().is_none() {
            if (media.cross_origin().is_none() && !media.current_src().starts_with("blob:"))
                || media.ready_state() < 2
                || self.context.state() != AudioContextState::Running
            {
                return false;
            }
            let _ = self.signal.set(self.connect(media, level).ok());
            if self.signal.get().is_some_and(Option::is_some) {
                // A station may have started on the native volume path while
                // buffering. Apply the dial once, never to both gain stages.
                if media.volume() != 1. {
                    media.set_volume(1.);
                }
            }
        }
        let Some(Some(signal)) = self.signal.get() else {
            return false;
        };
        if signal.level.get() != level {
            if signal
                .gain
                .gain()
                .set_target_at_time(level, self.context.current_time(), 0.012)
                .is_err()
            {
                signal.gain.gain().set_value(level);
            }
            signal.level.set(level);
        }
        true
    }
    fn taps(&self, signal: &Signal) -> Result<[AnalyserNode; 2], JsValue> {
        let split = self
            .context
            .create_channel_splitter_with_number_of_outputs(2)?;
        let channels = [
            self.context.create_analyser()?,
            self.context.create_analyser()?,
        ];
        for (index, meter) in channels.iter().enumerate() {
            meter.set_fft_size(1024);
            split.connect_with_audio_node_and_output(meter, index as u32)?;
        }
        signal.gain.connect_with_audio_node(&split)?;
        Ok(channels)
    }
    pub fn levels(&self) -> Option<[f32; 2]> {
        let signal = self.signal.get()?.as_ref()?;
        let channels = signal
            .channels
            .get_or_init(|| self.taps(signal).ok())
            .as_ref()?;
        let mut samples = [0.; 1024];
        Some(channels.each_ref().map(|meter| {
            meter.get_float_time_domain_data(&mut samples);
            super::receiver::instruments::broadcast_level(&samples)
        }))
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
