//! Main-thread-only console bridge. Swift copies the samples before returning.
unsafe extern "C" {
    fn bluefin_tv_console_start() -> bool;
    fn bluefin_tv_console_audio(samples: *const f32, count: usize);
    fn bluefin_tv_console_clear();
    fn bluefin_tv_console_stop();
    fn bluefin_tv_console_pad() -> u32;
    fn bluefin_tv_console_active(active: bool);
}
pub(super) fn active(value: bool) {
    unsafe { bluefin_tv_console_active(value) }
}
pub(super) fn buttons() -> u32 {
    unsafe { bluefin_tv_console_pad() }
}
pub(super) struct GameAudio;
impl GameAudio {
    pub(super) fn new() -> Option<Self> {
        unsafe { bluefin_tv_console_start() }.then_some(Self)
    }
    pub(super) fn queue(&self, samples: &[f32]) {
        for chunk in samples.chunks(2048) {
            unsafe { bluefin_tv_console_audio(chunk.as_ptr(), chunk.len()) }
        }
    }
    pub(super) fn clear(&self) {
        unsafe { bluefin_tv_console_clear() }
    }
}
impl Drop for GameAudio {
    fn drop(&mut self) {
        unsafe { bluefin_tv_console_stop() }
    }
}
