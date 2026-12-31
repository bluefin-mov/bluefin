//! One decoded frame between a serial Connect worker and the UI thread.
use super::{Picture, Surface};
use std::sync::{Arc, Mutex, Weak};

#[derive(Default)]
pub enum Update {
    #[default]
    Unchanged,
    Frame(Picture),
    /// Remove the old texture. The display cannot be reused for a new call.
    Closed,
}

pub struct Display(Arc<Mutex<Update>>);

impl Display {
    /// Take the newest complete frame. Never holds the lock during an upload.
    pub fn take(&self) -> Update {
        let mut state = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if matches!(*state, Update::Closed) {
            Update::Closed
        } else {
            std::mem::take(&mut *state)
        }
    }
}

struct Upload<F: FnMut()> {
    state: Weak<Mutex<Update>>,
    wake: F,
}

impl<F: FnMut()> Surface for Upload<F> {
    fn present(&mut self, picture: Picture) -> bool {
        let Some(display) = self.state.upgrade() else {
            return false;
        };
        let old = {
            let Ok(mut state) = display.lock() else {
                return false;
            };
            std::mem::replace(&mut *state, Update::Frame(picture))
        };
        drop(display);
        // Coalesce wakeups as well as pictures when the UI falls behind.
        if matches!(old, Update::Unchanged) {
            (self.wake)();
        }
        self.state.strong_count() != 0
    }

    fn clear(&mut self) {
        if let Some(display) = std::mem::take(&mut self.state).upgrade() {
            *display.lock().unwrap_or_else(|e| e.into_inner()) = Update::Closed;
            (self.wake)();
        }
    }
}

impl<F: FnMut()> Drop for Upload<F> {
    fn drop(&mut self) {
        self.clear();
    }
}

/// Keep the display on the UI thread. Give the surface to `renderer` on the
/// worker. The wake function should schedule a repaint and return immediately.
/// On UI departure revoke the call even if no pictures are currently arriving.
/// This surface acknowledges decode and handoff, independently of scan-out.
pub fn latest(wake: impl FnMut()) -> (Display, impl Surface) {
    let display = Display(Arc::default());
    let surface = Upload {
        state: Arc::downgrade(&display.0),
        wake,
    };
    (display, surface)
}
