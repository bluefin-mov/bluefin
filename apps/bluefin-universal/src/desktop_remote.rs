//! Exclusive Remote surface for the standalone egui desktop client.
use crate::remote::{Session, Target};
use eframe::egui::{self, Key};
use zeroize::{Zeroize, Zeroizing};

#[derive(Default)]
pub(super) struct View {
    link: String,
    name: String,
    password: Zeroizing<String>,
    session: Option<Session>,
    texture: Option<egui::TextureHandle>,
    note: &'static str,
}

impl View {
    pub fn show(&mut self, ctx: &egui::Context, playing: bool) -> bool {
        if ctx.input(|i| i.key_pressed(Key::Escape) || !i.focused) {
            return false;
        }
        egui::CentralPanel::default()
            .show(ctx, |ui| {
                // Keep any retiring library decoder serviced while the view is open.
                crate::gl_video::callback(
                    ui,
                    egui::Rect::from_min_size(ui.min_rect().min, egui::vec2(1., 1.)),
                    false,
                );
                if playing {
                    self.session = None;
                    self.texture = None;
                    ui.heading("Remote");
                    ui.label("Close playback before opening Remote.");
                    return !ui.button("Done").clicked();
                }
                let Some(session) = &mut self.session else {
                    return self.form(ui);
                };
                if ui
                    .horizontal(|ui| {
                        ui.label(session.host());
                        ui.button("Disconnect").clicked()
                    })
                    .inner
                {
                    return false;
                }
                match session.poll(true) {
                    Ok(Some(frame)) => {
                        let image =
                            egui::ColorImage::from_rgba_premultiplied(frame.size, &frame.rgba);
                        if let Some(texture) = &mut self.texture {
                            texture.set(image, egui::TextureOptions::LINEAR);
                        } else {
                            self.texture = Some(ctx.load_texture(
                                "remote",
                                image,
                                egui::TextureOptions::LINEAR,
                            ));
                        }
                    }
                    Err(error) => {
                        self.note = error;
                        self.texture = None;
                        self.session = None;
                        ctx.request_repaint();
                        return true;
                    }
                    Ok(None) => {}
                }
                ctx.request_repaint();
                let Some(texture) = &self.texture else {
                    ui.label("Connecting to desktop…");
                    return true;
                };
                let size = ui.available_size();
                let scale = (size.x / 1280.).min(size.y / 720.);
                if scale <= 0. {
                    return true;
                }
                let rect = egui::Rect::from_center_size(
                    ui.available_rect_before_wrap().center(),
                    egui::vec2(1280., 720.) * scale,
                );
                let response = ui.put(
                    rect,
                    egui::Image::new(texture)
                        .fit_to_exact_size(rect.size())
                        .sense(egui::Sense::click()),
                );
                if response.clicked()
                    && let Some(point) = response.interact_pointer_pos()
                {
                    let position = (point - rect.min) / scale;
                    session.click(position.x as u16, position.y as u16);
                }
                ctx.input(|i| {
                    for event in &i.events {
                        let egui::Event::Key {
                            key,
                            pressed: true,
                            modifiers,
                            ..
                        } = event
                        else {
                            continue;
                        };
                        let code = match key {
                            Key::Enter => 13,
                            Key::Space => 32,
                            Key::ArrowLeft => 37,
                            Key::ArrowUp => 38,
                            Key::ArrowRight => 39,
                            Key::ArrowDown => 40,
                            Key::Backspace => 8,
                            Key::Tab => 9,
                            Key::Delete => 46,
                            _ => {
                                let bytes = key.name().as_bytes();
                                if bytes.len() != 1 || !bytes[0].is_ascii_alphanumeric() {
                                    continue;
                                }
                                bytes[0].to_ascii_uppercase()
                            }
                        };
                        session.key(
                            code,
                            modifiers.shift as u8
                                | ((modifiers.ctrl as u8) << 1)
                                | ((modifiers.alt as u8) << 2),
                        );
                    }
                });
                true
            })
            .inner
    }
    fn form(&mut self, ui: &mut egui::Ui) -> bool {
        egui::ScrollArea::vertical().show(ui, |ui| {
            ui.heading("Remote");
            ui.label("Use your own computer. Only transmit content you have permission to share. Respect service terms and capture restrictions.");
            ui.label("Moonlight Web Desktop link");
            if ui.text_edit_singleline(&mut self.link).changed() {
                self.password.zeroize();
                self.note = "";
            }
            let target = Target::parse(self.link.trim());
            match &target {
                Ok(t) => ui.label(format!("Verify the gateway before signing in to {}", t.origin())),
                Err(error) => ui.label(*error),
            };
            ui.label("Gateway username");
            if egui::TextEdit::singleline(&mut self.name)
                .id(egui::Id::new("remote-username")).show(ui).response.changed()
            {
                self.password.zeroize();
                self.note = "";
            }
            ui.label("Gateway password");
            // Masking alone leaves the plaintext recoverable via Undo across views.
            egui::TextEdit::singleline(&mut *self.password)
                .id(egui::Id::new("remote-password"))
                .password(true)
                .show(ui)
                .state
                .clear_undoer();
            if ui.add_enabled(target.is_ok(), egui::Button::new("Connect to desktop")).clicked() {
                match Session::connect(self.link.trim(), self.name.clone(), std::mem::take(&mut self.password)) {
                    Ok(session) => { self.session = Some(session); ui.ctx().request_repaint(); }
                    Err(error) => self.note = error,
                }
            }
            ui.label(self.note);
            ui.label("Enable WebSocket streaming on your paired gateway. Escape disconnects. Lock the computer separately.");
            !ui.button("Done").clicked()
        }).inner
    }
}

#[test]
fn remote_password_cannot_be_restored_by_undo_after_disconnect() {
    let ctx = egui::Context::default();
    let show = |view: &mut View, events| {
        let input = egui::RawInput {
            events,
            ..Default::default()
        };
        let _ = ctx.run(input, |ctx| {
            ctx.memory_mut(|m| m.request_focus(egui::Id::new("remote-password")));
            view.show(ctx, false);
        });
    };
    let mut previous = View::default();
    previous.password.push_str("disposable");
    show(&mut previous, vec![]);
    drop(previous);
    let mut next = View::default();
    show(
        &mut next,
        vec![egui::Event::Key {
            key: Key::Z,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::COMMAND,
        }],
    );
    assert!(next.password.is_empty());
}

#[test]
fn remote_username_change_clears_password() {
    let ctx = egui::Context::default();
    let mut view = View::default();
    view.password.push_str("disposable");
    let input = egui::RawInput {
        events: vec![egui::Event::Text("other".into())],
        ..Default::default()
    };
    let _ = ctx.run(input, |ctx| {
        ctx.memory_mut(|m| m.request_focus(egui::Id::new("remote-username")));
        view.show(ctx, false);
    });
    assert_eq!(view.name, "other");
    assert!(view.password.is_empty());
}
