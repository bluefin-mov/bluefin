use super::*;
use bluefin_universal::public_preferences::Preferences;
use gpui::MouseButton;

pub(crate) struct JumpControls {
    seconds: [u64; 2],
    pressed: Option<(bool, u64)>,
    serial: u64,
    editing: Option<(bool, String, bool)>,
    suppress: bool,
    error: String,
}
impl Default for JumpControls {
    fn default() -> Self {
        let p = Preferences::load().unwrap_or_default();
        Self {
            seconds: [
                p.jump_back_seconds.filter(|s| *s > 0).unwrap_or(10),
                p.jump_forward_seconds.filter(|s| *s > 0).unwrap_or(10),
            ],
            pressed: None,
            serial: 0,
            editing: None,
            suppress: false,
            error: String::new(),
        }
    }
}
impl JumpControls {
    pub(crate) fn seconds(&self, forward: bool) -> u64 {
        self.seconds[usize::from(forward)]
    }
    pub(crate) fn clear(&mut self) {
        self.pressed = None;
        self.editing = None;
        self.suppress = false;
        self.error.clear();
    }
    pub(crate) fn editing(&self) -> bool {
        self.editing.is_some()
    }
    fn begin(&mut self, forward: bool) -> u64 {
        self.serial = self.serial.wrapping_add(1);
        self.pressed = Some((forward, self.serial));
        self.suppress = false;
        self.serial
    }
    fn held(&mut self, forward: bool, serial: u64) -> bool {
        if self.pressed != Some((forward, serial)) {
            return false;
        }
        self.editing = Some((forward, self.seconds(forward).to_string(), true));
        self.error.clear();
        self.suppress = true;
        true
    }
    fn save(&mut self) {
        let Some((direction, text, _)) = &self.editing else {
            return;
        };
        let Some(seconds) = parse(text) else {
            self.error = "Enter a positive whole number of seconds.".into();
            return;
        };
        let result = Preferences::load().and_then(|mut p| {
            if *direction {
                p.jump_forward_seconds = Some(seconds)
            } else {
                p.jump_back_seconds = Some(seconds)
            }
            p.save()
        });
        match result {
            Ok(()) => {
                self.seconds[usize::from(*direction)] = seconds;
                self.editing = None;
                self.error.clear()
            }
            Err(e) => self.error = e,
        }
    }
}
fn parse(text: &str) -> Option<u64> {
    (!text.is_empty() && text.bytes().all(|c| c.is_ascii_digit()))
        .then(|| text.parse::<u64>().ok())
        .flatten()
        .filter(|n| *n > 0)
}
impl Bluefin {
    pub(crate) fn video_jump_key(&mut self, e: &KeyDownEvent, cx: &mut Context<Self>) -> bool {
        let Some((_, text, select_all)) = &mut self.jump_controls.editing else {
            return false;
        };
        let key = e.keystroke.key.as_str();
        match key {
            "escape" | "back" => self.jump_controls.editing = None,
            "enter" => self.jump_controls.save(),
            "backspace" => {
                if *select_all {
                    text.clear();
                    *select_all = false
                } else {
                    text.pop();
                }
            }
            "a" if e.keystroke.modifiers.platform || e.keystroke.modifiers.control => {
                *select_all = true
            }
            key if key.len() == 1 && key.as_bytes()[0].is_ascii_digit() => {
                if *select_all {
                    text.clear();
                    *select_all = false
                }
                if text.len() < 20 {
                    text.push_str(key)
                }
            }
            _ => {}
        }
        cx.notify();
        true
    }
    fn native_jump_button(
        &self,
        forward: bool,
        enabled: bool,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        let seconds = self.jump_controls.seconds(forward);
        let id = if forward { "advance" } else { "rewind" };
        native_button(
            id,
            &format!("{}{seconds}", if forward { "+" } else { "−" }),
            if forward {
                "Jump Forward. Hold to edit seconds."
            } else {
                "Jump Back. Hold to edit seconds."
            },
            enabled,
        )
        .when(enabled, |d| {
            d.on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _, w, cx| {
                    let serial = this.jump_controls.begin(forward);
                    w.focus(&this.focus, cx);
                    let timer = cx
                        .background_executor()
                        .timer(std::time::Duration::from_millis(600));
                    cx.spawn(async move |owner, cx| {
                        timer.await;
                        let _ = owner.update(cx, |this, cx| {
                            if this.jump_controls.held(forward, serial) {
                                cx.notify();
                            }
                        });
                    })
                    .detach();
                }),
            )
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _, _, _| {
                    this.jump_controls.pressed = None;
                }),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|this, _, _, _| {
                    this.jump_controls.pressed = None;
                }),
            )
            .on_click(cx.listener(move |this, _, _, cx| {
                if this.jump_controls.suppress {
                    this.jump_controls.suppress = false;
                    return;
                }
                if let Some(p) = &this.player {
                    p.jump(
                        this.jump_controls.seconds(forward) as f64 * if forward { 1. } else { -1. },
                    );
                }
                this.changed(cx);
            }))
        })
    }
    pub(crate) fn native_video_transport(
        &self,
        paused: bool,
        timed: bool,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let row = div().flex().items_center().gap_2().h(px(52.)).flex_none();
        let back = self.video_guide.adjacent(false).cloned();
        let next = self.video_guide.adjacent(true).cloned();
        let row = row
            .child(
                native_button("skip-back", "⏮", "Skip Back", back.is_some()).when_some(
                    back,
                    |d, item| {
                        d.on_click(cx.listener(move |this, _, w, cx| {
                            this.choose_episode(item.clone(), w, cx)
                        }))
                    },
                ),
            )
            .child(self.native_jump_button(false, timed, cx))
            .child(
                native_button(
                    "pause",
                    if paused { "▶" } else { "Ⅱ" },
                    if paused { "Play" } else { "Pause" },
                    true,
                )
                .on_click(cx.listener(|this, _, _, cx| {
                    if let Some(p) = &this.player {
                        p.toggle();
                    }
                    this.changed(cx);
                })),
            )
            .child(self.native_jump_button(true, timed, cx))
            .child(
                native_button("skip-forward", "⏭", "Skip Forward", next.is_some()).when_some(
                    next,
                    |d, item| {
                        d.on_click(cx.listener(move |this, _, w, cx| {
                            this.choose_episode(item.clone(), w, cx)
                        }))
                    },
                ),
            );
        let mut result = div().flex().flex_col().items_center().child(row);
        if let Some((forward, text, _)) = &self.jump_controls.editing {
            result = result.child(
                div()
                    .id("jump-seconds-editor")
                    .flex()
                    .flex_col()
                    .gap_2()
                    .p_3()
                    .rounded_lg()
                    .map(material::player_row)
                    .child(if *forward {
                        "Jump Forward seconds"
                    } else {
                        "Jump Back seconds"
                    })
                    .child(
                        div()
                            .id("jump-seconds-input")
                            .role(gpui::Role::TextInput)
                            .aria_label("Positive whole seconds")
                            .p_2()
                            .rounded_md()
                            .border_1()
                            .border_color(rgb(PERIWINKLE))
                            .child(text.clone()),
                    )
                    .child("Type seconds, then press Return or Save.")
                    .child(self.jump_controls.error.clone())
                    .child(
                        div()
                            .flex()
                            .gap_3()
                            .child(
                                native_button("jump-save", "Save", "Save duration", true)
                                    .w(px(70.))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.jump_controls.save();
                                        cx.notify();
                                    })),
                            )
                            .child(
                                native_button("jump-cancel", "Cancel", "Cancel", true)
                                    .w(px(70.))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.jump_controls.editing = None;
                                        cx.notify();
                                    })),
                            ),
                    ),
            );
        }
        result
    }
}
fn native_button(
    id: &'static str,
    label: &str,
    accessibility: &str,
    enabled: bool,
) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .size(px(44.))
        .flex_none()
        .rounded_full()
        .flex()
        .items_center()
        .justify_center()
        .text_sm()
        .role(gpui::Role::Button)
        .aria_label(if enabled {
            accessibility.to_owned()
        } else {
            format!("{accessibility}, unavailable")
        })
        .map(material::player_button)
        .opacity(if enabled { 1. } else { 0.35 })
        .when(enabled, |d| d.cursor_pointer())
        .child(label.to_owned())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_an_unreleased_current_hold_opens_editor_and_suppresses_jump() {
        let mut state = JumpControls::default();
        let old = state.begin(false);
        state.pressed = None;
        assert!(!state.held(false, old));
        assert!(state.editing.is_none());
        let current = state.begin(true);
        assert!(!state.held(false, old));
        assert!(!state.held(false, current));
        assert!(state.held(true, current));
        assert!(state.suppress);
        assert_eq!(state.editing.as_ref().map(|e| e.0), Some(true));
        state.pressed = None;
        assert!(!state.held(true, current));
    }

    #[test]
    fn arbitrary_jump_seconds_are_independent_positive_integers() {
        for n in [3, 11, 240, 3601, u64::MAX] {
            assert_eq!(parse(&n.to_string()), Some(n));
        }
        for bad in ["", "0", "-3", "1.5", "abc", "999999999999999999999999999"] {
            assert_eq!(parse(bad), None)
        }
        let p = Preferences {
            jump_back_seconds: Some(3),
            jump_forward_seconds: Some(240),
            ..Default::default()
        };
        let encoded = serde_json::to_vec(&p).unwrap();
        let decoded = Preferences::from_bytes(&encoded).unwrap();
        assert_eq!(decoded.jump_back_seconds, Some(3));
        assert_eq!(decoded.jump_forward_seconds, Some(240));
        let old = Preferences::from_bytes(b"{}").unwrap();
        assert_eq!(old.jump_back_seconds, None);
        assert_eq!(old.jump_forward_seconds, None);
    }
}
