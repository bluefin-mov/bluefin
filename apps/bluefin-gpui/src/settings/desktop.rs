//! GPUI controls for the shared Rust remote session.
use super::{Field, Op, Row};
use bluefin_universal::remote::{Session, Target};
use zeroize::{Zeroize, Zeroizing};
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Input {
    Link,
    Name,
    Password,
}
#[derive(Default)]
pub(super) struct Panel {
    link: String,
    name: String,
    password: Zeroizing<String>,
    session: Option<Session>,
    image: Option<std::sync::Arc<gpui::RenderImage>>,
}
impl Panel {
    pub(super) fn rows(&self, out: &mut Vec<Row>) {
        for (label, field) in [
            ("Moonlight Web Desktop link", Input::Link),
            ("Gateway username", Input::Name),
            ("Gateway password", Input::Password),
        ] {
            let text = if field == Input::Password {
                if self.password.is_empty() {
                    String::new()
                } else {
                    "••••••••".into()
                }
            } else {
                self.value(field)
            };
            out.push(Row::action(label, &text, Op::Edit(Field::Desktop(field))));
        }
        let origin = Target::parse(&self.link)
            .map(|t| t.origin().to_owned())
            .unwrap_or_else(|_| "Enter a trusted HTTPS stream link".into());
        out.push(Row::action("Connect to desktop", &origin, Op::OpenRemote));
        out.push(Row::text(
            "Moonlight Web",
            "Pair Sunshine first and enable WebSocket streaming on the gateway.",
        ));
    }
    pub(super) fn value(&self, i: Input) -> String {
        match i {
            Input::Link => self.link.clone(),
            Input::Name => self.name.clone(),
            Input::Password => self.password.to_string(),
        }
    }
    pub(super) fn edit(&mut self, i: Input, value: String) {
        match i {
            Input::Link => {
                self.password.zeroize();
                self.link = value.trim().to_owned()
            }
            Input::Name => self.name = value,
            Input::Password => self.password = Zeroizing::new(value),
        }
    }
    pub(super) fn connect(&mut self) -> Result<(), &'static str> {
        self.session = Some(Session::connect(
            &self.link,
            self.name.clone(),
            std::mem::take(&mut self.password),
        )?);
        Ok(())
    }
}

use super::{Bluefin, Context, ObjectFit, StyledImage, Window, div, img, px, rgb};
use gpui::prelude::*;
impl Bluefin {
    fn end_desktop(&mut self, w: &mut Window, note: &str) {
        let d = &mut self.settings.desktop;
        d.session = None;
        if let Some(image) = d.image.take() {
            let _ = w.drop_image(image);
        }
        self.settings.note = note.into();
    }
    pub(crate) fn remote_input(
        &mut self,
        e: &gpui::KeyDownEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let d = &self.settings.desktop;
        let Some(s) = &d.session else { return false };
        let k = e.keystroke.key.as_str();
        if k == "escape" {
            self.end_desktop(w, "Disconnected.");
            cx.notify();
            return true;
        }
        if d.image.is_none() {
            return true;
        }
        let m = &e.keystroke.modifiers;
        let vk = match k {
            "enter" => 13,
            "space" => 32,
            "left" => 37,
            "up" => 38,
            "right" => 39,
            "down" => 40,
            "backspace" => 8,
            "tab" => 9,
            "delete" => 46,
            _ if k.len() == 1 && k.as_bytes()[0].is_ascii_alphanumeric() => {
                k.as_bytes()[0].to_ascii_uppercase()
            }
            _ => return true,
        };
        let mods = m.shift as u8 | ((m.control as u8) << 1) | ((m.alt as u8) << 2);
        s.key(vk, mods);
        true
    }
    pub(crate) fn remote_surface(
        &mut self,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<gpui::Div> {
        let d = &mut self.settings.desktop;
        let session = d.session.as_mut()?;
        let frame = match session.poll(w.is_window_active()) {
            Ok(frame) => frame,
            Err(message) => {
                self.end_desktop(w, message);
                return None;
            }
        };
        if let Some(frame) = frame {
            if let Some(pixels) =
                image::RgbaImage::from_raw(frame.size[0] as u32, frame.size[1] as u32, frame.rgba)
            {
                if let Some(old) = d.image.replace(crate::image_for(pixels)) {
                    let _ = w.drop_image(old);
                }
            }
        }
        w.request_animation_frame();
        let mut body = div()
            .flex_1()
            .w_full()
            .min_h_0()
            .flex()
            .items_center()
            .justify_center();
        if let Some(image) = d.image.clone() {
            body = body
                .child(img(image).size_full().object_fit(ObjectFit::Contain))
                .on_mouse_down(
                    gpui::MouseButton::Left,
                    cx.listener(|this, e: &gpui::MouseDownEvent, w, _| {
                        let Some(s) = &this.settings.desktop.session else {
                            return;
                        };
                        let size = w.viewport_size();
                        let width = f32::from(size.width);
                        let height = f32::from(size.height) - 54.;
                        let scale = (width / 1280.).min(height / 720.);
                        if scale <= 0. {
                            return;
                        }
                        let x = (f32::from(e.position.x) - width / 2.) / scale + 640.;
                        let y = (f32::from(e.position.y) - 54. - height / 2.) / scale + 360.;
                        if (0.0..1280.).contains(&x) && (0.0..720.).contains(&y) {
                            s.click(x as u16, y as u16);
                        }
                    }),
                );
        } else {
            body = body.child("Connecting to desktop…");
        }
        let header = div()
            .h(px(54.))
            .flex_none()
            .px_4()
            .flex()
            .justify_between()
            .items_center()
            .child(session.host().to_owned())
            .child(
                self.button("disconnect-remote", "Disconnect", 0xf2f6ff)
                    .on_click(cx.listener(|this, _, w, cx| {
                        this.end_desktop(w, "Disconnected.");
                        cx.notify();
                    })),
            );
        Some(
            div()
                .size_full()
                .flex()
                .flex_col()
                .bg(rgb(0x071828))
                .text_color(rgb(0xf2f6ff))
                .track_focus(&self.focus)
                .on_key_down(cx.listener(Self::key))
                .child(header)
                .child(body),
        )
    }
}

#[test]
fn changing_gateway_erases_previous_password() {
    let mut panel = Panel::default();
    panel.edit(Input::Password, "temporary".into());
    panel.edit(
        Input::Link,
        "https://desk.example.org/stream.html?hostId=0&appId=1".into(),
    );
    assert!(panel.password.is_empty());
}
