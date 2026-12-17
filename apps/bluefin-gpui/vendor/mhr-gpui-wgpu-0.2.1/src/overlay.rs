//! Optional one-frame drawing on the existing surface and device. A browser
//! event loop has one window. Never retain a frame or encoder after present.
use std::cell::Cell;
use wgpu::{CommandEncoder, Device, Queue, TextureView};
type Paint = Box<dyn FnOnce(&Device, &Queue, &mut CommandEncoder, &TextureView)>;
thread_local! {
    static CONTEXT: std::cell::RefCell<Option<crate::WgpuContext>> = const {std::cell::RefCell::new(None)};
    static READY: Cell<bool> = const { Cell::new(false) };
    static NEXT: Cell<Option<Paint>> = const { Cell::new(None) };
}
pub fn available() -> bool {
    READY.get()
}
pub fn draw(paint: Paint) {
    NEXT.set(Some(paint));
}
pub(crate) fn encode(
    device: &Device,
    queue: &Queue,
    encoder: &mut CommandEncoder,
    frame: &TextureView,
) {
    READY.set(true);
    if let Some(paint) = NEXT.take() {
        paint(device, queue, encoder, frame);
    }
}

/// Reuse the device selected and validated by the main browser surface.
pub fn attach(context: &crate::WgpuContext) {
    CONTEXT.set(
        matches!(context.backend(), crate::WgpuBackend::BrowserWebGpu).then(|| context.clone()),
    );
}
pub fn shared() -> Option<crate::WgpuContext> {
    CONTEXT.with_borrow(|c| c.as_ref().filter(|c| !c.device_lost()).cloned())
}
