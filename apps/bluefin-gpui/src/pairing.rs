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
    #[cfg(target_family = "wasm")]
    screen: Option<std::rc::Rc<connect::ConnectScreen>>,
    #[cfg(target_family = "wasm")]
    discard_result: bool,
    pub view: View,
    pub code: Zeroizing<String>,
    pub error: String,
    pub qr: Option<Arc<RenderImage>>,
    rendered: Option<([u8; 32], bool)>,
    pub comparison: Option<String>,
    pub expanded: bool,
    pub preparing: bool,
    #[cfg(target_family = "wasm")]
    pub device_only: Option<bool>,
    // Feedback for this screen only. A receipt is never a cached permission.
    #[cfg(target_family = "wasm")]
    pub browser_approval: Option<String>,
    pub duration: Option<u64>,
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
    #[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
    pub fn dismiss_browser_review(&mut self) {
        self.owner.dismiss_browser_review();
        self.refresh = true;
    }

    #[cfg(not(test))]
    pub fn open(&mut self) {
        #[cfg(target_family = "wasm")]
        {
            self.screen
                .get_or_insert_with(|| std::rc::Rc::new(connect::ConnectScreen::entered()));
        }
        self.action(Action::Status);
    }
    fn clear_invitation(&mut self) {
        self.view.invitation = None;
        self.view.short = None;
        self.comparison = None;
        self.qr = None;
        self.rendered = None;
        self.expanded = false;
    }
    pub fn remaining_minutes(&self) -> Option<u64> {
        let invite = self.view.invitation.as_ref()?;
        let now = chrono::Utc::now().timestamp_millis() as u64;
        Some(
            invite
                .expires_at_unix_ms
                .saturating_sub(now)
                .div_ceil(60_000),
        )
    }
    pub fn action(&mut self, action: Action) {
        self.error.clear();
        #[cfg(target_family = "wasm")]
        let action = match action {
            Action::Show(t) if self.device_only.unwrap_or(self.view.automatic.is_none()) => {
                Action::ShowDeviceOnly(t)
            }
            Action::Claim(code) if self.device_only.unwrap_or(self.view.automatic.is_none()) => {
                Action::ClaimDeviceOnly(code)
            }
            other => other,
        };
        let hiding = matches!(action, Action::Hide);
        if hiding {
            self.clear_invitation();
            #[cfg(target_family = "wasm")]
            if self.preparing {
                self.preparing = false;
                if let Some(screen) = self.screen.replace(Default::default()) {
                    screen.close();
                }
                if matches!(
                    self.after_status,
                    Some(Action::Show(_) | Action::ShowDeviceOnly(_) | Action::ShowViewer(..))
                ) {
                    self.after_status = None;
                    return;
                }
                // The active operation unwinds its own journal. If it had
                // already completed, retire the result without showing it.
                self.after_status = Some(Action::Hide);
                return;
            }
        }
        #[cfg(not(target_family = "wasm"))]
        {
            match self.owner.update(action) {
                Ok(view) => self.view = view,
                Err(err) => self.error = err,
            }
            // The controller's immediate snapshot can predate its queued retire.
            if hiding {
                self.clear_invitation();
            }
        }
        #[cfg(target_family = "wasm")]
        if self.job.is_none() {
            match &action {
                Action::JoinBrowser { request, .. } => {
                    self.browser_approval = Some(request.clone());
                }
                Action::Status => {}
                _ => self.browser_approval = None,
            }
            self.view.busy = !matches!(action, Action::Status);
            self.preparing = matches!(action, Action::Show(_) | Action::ShowDeviceOnly(_) | Action::ShowViewer(..));
            let operation = connect::Devices::on_screen(
                action,
                super::host::persistent_connect(),
                self.screen.clone(),
            );
            self.job = Some(instance::run(operation));
        } else if !matches!(action, Action::Status)
            && !self.view.busy
            && self.after_status.is_none()
        {
            // A background refresh must never eat an explicit tap. Retain one
            // action only, never replaying duplicate approval presses.
            self.preparing = matches!(action, Action::Show(_) | Action::ShowDeviceOnly(_) | Action::ShowViewer(..));
            self.after_status = Some(action);
        }
    }
    #[cfg(all(target_family = "wasm", feature = "static-site"))]
    pub fn checking(&self) -> bool {
        self.job.is_some()
    }
    #[cfg(target_family = "wasm")]
    pub fn retiring(&self) -> bool {
        matches!(self.after_status, Some(Action::Hide))
    }
    pub fn close(&mut self) {
        #[cfg(target_family = "wasm")]
        {
            self.device_only = None;
            self.browser_approval = None;
            // A user-approved action queued behind a status read belongs to
            // the profile, not to this screen. A QR still being created must
            // never become a live invitation after its owner navigated away.
            if !matches!(
                self.after_status,
                Some(
                    Action::Claim(_)
                        | Action::ClaimDeviceOnly(_)
                        | Action::StopSharing(_)
                        | Action::LibraryAccess(..)
                        | Action::Forget(_)
                        | Action::Resume
                        | Action::CancelPending
                        | Action::ClearExpired
                )
            ) {
                self.after_status =
                    (self.retiring() || (self.preparing && self.view.busy)).then_some(Action::Hide);
            }
            if let Some(screen) = self.screen.take() {
                screen.close();
            }
            // Dispatch temporarily owns the encrypted journal across awaits.
            // Let it finish, then request a fresh view on the next visit.
            self.discard_result = self.job.is_some();
        }
        self.clear_invitation();
        self.preparing = false;
        self.refresh = false;
        self.view = View::default();
        self.error.clear();
        self.code = Zeroizing::default();
        self.duration = None;
    }
    pub fn tick(&mut self, visible: bool, cx: &mut Context<super::Bluefin>) {
        #[cfg(target_family = "wasm")]
        if let Some(result) = self.job.as_ref().and_then(instance::Job::poll) {
            self.job = None;
            self.view.busy = false;
            self.preparing = false;
            if std::mem::take(&mut self.discard_result) {
                self.refresh = true;
            } else {
                match result {
                    Ok(view) => {
                        self.browser_approval = self.browser_approval.take().filter(|key| {
                            view.devices.iter().any(|d| d.browser_request.as_ref() == Some(key))
                        });
                        self.view = view;
                    }
                    Err(err) => {
                        self.browser_approval = None;
                        self.error = err;
                    }
                }
            }
            if let Some(next) = self.after_status.take() {
                self.action(next);
            }
        }
        if std::mem::take(&mut self.refresh) && self.error.is_empty() {
            self.action(Action::Status);
        }
        if !visible {
            self.clear_invitation();
        } else if !cfg!(all(target_family = "wasm", feature = "static-site")) {
            self.update_image();
        }
        if !self.refresh_scheduled && (self.error.is_empty() || self.view.invitation.is_some()) {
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

    fn update_image(&mut self) {
        if !self.view.issuing || self.remaining_minutes().is_none_or(|m| m == 0) {
            self.clear_invitation();
            return;
        }
        let Some(invite) = &self.view.invitation else {
            return;
        };
        let id = invite.invitation_id;
        if self.rendered.is_none_or(|(old, _)| old != id) {
            self.expanded = true;
            self.comparison = connect::comparison_code(invite);
        }
        let key = (id, self.expanded);
        if self.rendered == Some(key) {
            return;
        }
        self.rendered = Some(key);
        self.qr = connect::invitation_pixels(invite, self.expanded)
            .ok()
            .and_then(|(side, bytes)| image::RgbImage::from_raw(side, side, bytes))
            .map(|img| {
                let mut pixels = image::DynamicImage::ImageRgb8(img).into_rgba8();
                if !self.expanded {
                    // The stationary SVG supplies the fin and both waves.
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
        if self.qr.is_none() {
            self.error = "This QR could not be drawn. Try a new invitation.".into();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn issued() -> Pairing {
        let mut pairing = Pairing::default();
        pairing.view.issuing = true;
        pairing.view.invitation = Some(serde_json::from_value(serde_json::json!({
            "authority_id": vec![1; 32], "authority_generation": 1, "authority_epoch": vec![2; 32],
            "endpoint_id": vec![1; 32], "server_certificate_sha256": vec![3; 32],
            "invitation_id": vec![4; 32], "secret": vec![5; 32],
            "expires_at_unix_ms": chrono::Utc::now().timestamp_millis() + 1800000,
            "service": "bluefin/device-link/2", "intent": "login", "account_hint": null,
            "relay_urls": ["https://relay.example/"], "direct_addresses": []
        })).unwrap());
        pairing
    }

    #[test]
    fn first_frame_is_scannable_and_reuses_the_issued_invitation() {
        use image::ImageEncoder;
        let mut pairing = issued();
        pairing.update_image();
        assert!(pairing.expanded);
        let image = pairing.qr.clone().unwrap();
        let mut png = Vec::new();
        // The scan view is positive monochrome, so BGRA equals RGBA.
        image::codecs::png::PngEncoder::new(&mut png)
            .write_image(
                image.as_bytes(0).unwrap(),
                image.size(0).width.into(),
                image.size(0).height.into(),
                image::ExtendedColorType::Rgba8,
            )
            .unwrap();
        let decoded = bluefin_universal::desktop_device_links::image(&png).unwrap();
        let invitation = pairing.view.invitation.as_ref().unwrap();
        assert!(decoded == invitation.to_code().unwrap());
        let link = connect::private_device_link(&invitation, 0).unwrap();
        assert_eq!(
            link,
            format!("https://bluefin.mov/#bluefin-connect={decoded}")
        );
        assert!(connect::private_device_link(&invitation, invitation.expires_at_unix_ms).is_none());
        let comparison = pairing.comparison.as_deref().unwrap();
        assert!(connect::compare_received(&link).as_deref() == Some(comparison));
        assert!(connect::device_code(comparison).is_err());
        assert!(pairing.view.short.is_none());
        pairing.update_image();
        assert!(Arc::ptr_eq(&image, pairing.qr.as_ref().unwrap()));
    }

    #[test]
    fn expiry_receipt_and_exit_remove_the_image_and_both_codes() {
        for state in ["expired", "claimed", "closed"] {
            let mut pairing = issued();
            pairing.update_image();
            pairing.view.short = Some("ABCD-EF01".into());
            match state {
                "expired" => pairing.view.invitation.as_mut().unwrap().expires_at_unix_ms = 1,
                "claimed" => pairing.view.invitation = None,
                _ => pairing.close(),
            }
            pairing.update_image();
            assert!(pairing.view.invitation.is_none());
            assert!(pairing.qr.is_none() && pairing.rendered.is_none());
            assert!(pairing.comparison.is_none() && pairing.view.short.is_none());
        }
    }

    #[test]
    fn comparison_requires_a_complete_live_invitation() {
        let mut pairing = issued();
        let invitation = pairing.view.invitation.as_mut().unwrap();
        let valid = invitation.to_code().unwrap();
        assert!(connect::compare_received(&valid).is_some());
        invitation.expires_at_unix_ms = 1;
        assert!(connect::compare_received(&invitation.to_code().unwrap()).is_none());
        assert!(connect::compare_received("ABCD-EF01").is_none());
        assert!(connect::compare_received(&valid[..valid.len() - 1]).is_none());
    }
    #[test]
    fn short_code_or_complete_invitation_only() {
        assert_eq!(connect::device_code("abCd-ef01").unwrap(), "ABCDEF01");
        assert!(connect::device_code("ABCD").is_err());
        assert!(connect::device_code("https://example.org/login").is_err());
        assert!(connect::device_code(&"A".repeat(4096)).is_err());
    }
}
