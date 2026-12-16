//! Connect is a device operation. Only a separately approved library can
//! become a media session. Never infer library permissions from a peer link.
use super::image_for;
#[cfg(target_family = "wasm")]
use super::instance;
use bluefin_universal::connect::{self, Action, View};
use gpui::{Context, RenderImage};
use std::sync::Arc;
use zeroize::Zeroizing;

#[derive(Default)]
pub struct Pairing {
    #[cfg(not(target_family = "wasm"))]
    owner: connect::Devices,
    #[cfg(target_family = "wasm")]
    job: Option<instance::Job<View>>,
    #[cfg(target_family = "wasm")]
    after_status: Option<Action>,
    pub view: View,
    pub code: Zeroizing<String>,
    pub error: String,
    pub qr: Option<Arc<RenderImage>>,
    rendered: Option<([u8; 32], bool, bool)>,
    pub expanded: bool,
    pub preparing: bool,
    refresh_scheduled: bool,
    refresh: bool,
}

pub fn native_handoff() -> bool {
    if cfg!(target_os = "tvos") {
        return true;
    }
    #[cfg(target_family = "wasm")]
    if let Some(window) = web_sys::window() {
        return window.location().protocol().as_deref() == Ok("bluefin-gpui:")
            || window
                .document()
                .and_then(|doc| doc.document_element())
                .and_then(|e| e.get_attribute("data-bluefin-android"))
                .as_deref()
                == Some("true");
    }
    false
}

pub fn handoff() -> bool {
    #[cfg(target_os = "tvos")]
    {
        unsafe extern "C" {
            fn bluefin_tv_connect() -> bool;
        }
        if unsafe { bluefin_tv_connect() } {
            return true;
        }
    }
    #[cfg(target_family = "wasm")]
    if native_handoff() {
        if let Some(window) = web_sys::window()
            && let Ok(event) = web_sys::Event::new("bluefin-connect")
        {
            let _ = window.dispatch_event(&event);
        }
        return true;
    }
    false
}

impl Pairing {
    pub fn action(&mut self, action: Action) {
        self.error.clear();
        if matches!(action, Action::Show | Action::Hide) {
            self.preparing = cfg!(target_family = "wasm") && matches!(action, Action::Show);
            self.expanded = false;
        }
        #[cfg(not(target_family = "wasm"))]
        match self.owner.update(action) {
            Ok(view) => self.view = view,
            Err(err) => self.error = err,
        }
        #[cfg(target_family = "wasm")]
        if self.job.is_none() {
            self.view.busy = !matches!(action, Action::Status);
            #[cfg(feature = "static-site")]
            let operation = connect::Devices::browser(action, true);
            #[cfg(not(feature = "static-site"))]
            let operation = connect::Devices::update(action);
            self.job = Some(instance::run(operation));
        } else if !matches!(action, Action::Status)
            && !self.view.busy
            && self.after_status.is_none()
        {
            // A background refresh must never eat an explicit tap. Retain one
            // action only, never replaying duplicate approval presses.
            self.after_status = Some(action);
        }
    }
    #[cfg(all(target_family = "wasm", feature = "static-site"))]
    pub fn checking(&self) -> bool {
        self.job.is_some()
    }
    pub fn close(&mut self) {
        #[cfg(target_family = "wasm")]
        {
            self.after_status = None;
        }
        self.qr = None;
        self.preparing = false;
        self.rendered = None;
        self.expanded = false;
        self.view = View::default();
        self.error.clear();
        self.code = Zeroizing::default();
    }
    pub fn tick(&mut self, dark: bool, cx: &mut Context<super::Bluefin>) {
        #[cfg(target_family = "wasm")]
        if let Some(result) = self.job.as_ref().and_then(instance::Job::poll) {
            self.job = None;
            self.view.busy = false;
            self.preparing = false;
            match result {
                Ok(view) => self.view = view,
                Err(err) => self.error = err,
            }
            if let Some(next) = self.after_status.take() {
                self.action(next);
            }
        }
        if std::mem::take(&mut self.refresh) && self.error.is_empty() {
            self.action(Action::Status);
        }
        let key = self
            .view
            .invitation
            .as_ref()
            .map(|invite| (invite.invitation_id, dark, self.expanded));
        if key != self.rendered {
            self.rendered = key;
            self.qr = self
                .view
                .invitation
                .as_ref()
                .and_then(|invite| {
                    connect::render_invitation(invite, dark && self.expanded, self.expanded).ok()
                })
                .and_then(|png| image::load_from_memory(&png).ok())
                .map(|img| {
                    let mut pixels = img.to_rgba8();
                    // The light export has one uniform paper color inside and
                    // outside the mark. Retain only its dark data modules. The
                    // stationary SVG underneath supplies the fin and both waves
                    // at the display's native resolution, even in dark mode.
                    if !self.expanded {
                        for p in pixels.pixels_mut() {
                            p.0 = if p.0[..3] == [6, 23, 39] {
                                let [_, r, g, b] = super::NAVY.to_be_bytes();
                                [r, g, b, 255]
                            } else {
                                [0; 4]
                            };
                        }
                    }
                    image_for(pixels)
                });
            if key.is_some() && self.qr.is_none() {
                self.error = "This QR could not be drawn. Try a new invitation.".into();
            }
        }
        if !self.refresh_scheduled && self.error.is_empty() {
            self.refresh_scheduled = true;
            let delay = cx
                .background_executor()
                .timer(std::time::Duration::from_millis(1150));
            cx.spawn(async move |this, cx| {
                delay.await;
                let _ = this.update(cx, |this, cx| {
                    this.settings.pairing.refresh_scheduled = false;
                    this.settings.pairing.refresh = true;
                    this.changed(cx);
                });
            })
            .detach();
        }
        #[cfg(target_family = "wasm")]
        if let Some(job) = &mut self.job {
            job.notify_on_completion(cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn short_code_or_complete_invitation_only() {
        assert_eq!(connect::device_code("abCd-ef01").unwrap(), "ABCDEF01");
        assert!(connect::device_code("ABCD").is_err());
        assert!(connect::device_code("https://example.org/login").is_err());
        assert!(connect::device_code(&"A".repeat(4096)).is_err());
    }
}
