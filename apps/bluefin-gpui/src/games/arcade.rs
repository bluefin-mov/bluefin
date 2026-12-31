//! Bluefin's original arcade games. All graphics are generated geometry.
use super::view::{MINT, MUTED, WHITE, action, text};
use super::*;
use gpui::{MouseButton, MouseDownEvent, MouseMoveEvent, TouchDragEvent, TouchPhase};
mod beacon;
mod model;
#[cfg(any(test, all(target_family = "wasm", feature = "static-site")))]
mod pocket;
use model::{Breaker, Catcher, Trail};

enum Game {
    Sprint(beacon::Courier),
    Break(Breaker),
    Trail(Trail),
    Catch(Catcher),
}
pub(super) struct Arcade {
    game: Game,
}
impl Arcade {
    pub(super) fn courier(stage: usize) -> Self {
        Self {
            game: Game::Sprint(beacon::Courier::new().at(stage)),
        }
    }
    pub(super) fn is_courier(&self) -> bool {
        matches!(self.game, Game::Sprint(_))
    }
    pub(super) fn next_beacon_stage(&self) -> Option<usize> {
        if let Game::Sprint(d) = &self.game {
            d.next()
        } else {
            None
        }
    }
    pub(super) fn new(kind: usize, seed: u64) -> Self {
        Self {
            game: match kind {
                1 => Game::Trail(Trail::new(seed)),
                2 => Game::Catch(Catcher::new(seed)),
                _ => Game::Break(Breaker::new(seed)),
            },
        }
    }
    pub(super) fn running(&self) -> bool {
        match &self.game {
            Game::Sprint(d) => d.active,
            Game::Break(b) => b.active,
            Game::Trail(t) => t.active,
            Game::Catch(c) => c.active,
        }
    }
    pub(super) fn key(&mut self, key: &str) {
        let enter = matches!(key, "enter" | "space");
        match &mut self.game {
            Game::Sprint(d) => d.key(key),
            Game::Break(b) => {
                if enter {
                    b.start()
                } else if key == "left" {
                    b.steer(-10.)
                } else if key == "right" {
                    b.steer(10.)
                }
            }
            Game::Trail(t) => {
                if enter {
                    t.start()
                } else {
                    match key {
                        "up" => t.turn((0, -1)),
                        "down" => t.turn((0, 1)),
                        "left" => t.turn((-1, 0)),
                        "right" => t.turn((1, 0)),
                        _ => {}
                    }
                }
            }
            Game::Catch(c) => {
                if enter {
                    c.start()
                } else if key == "left" {
                    c.steer(-12.)
                } else if key == "right" {
                    c.steer(12.)
                }
            }
        }
    }
    pub(super) fn tick(&mut self, delta_ms: f64, buttons: u32) {
        match &mut self.game {
            Game::Sprint(d) => d.tick(delta_ms),
            Game::Break(b) => b.tick(delta_ms, buttons),
            Game::Trail(t) => t.tick(delta_ms),
            Game::Catch(c) => c.tick(delta_ms, buttons),
        }
    }
    fn point(&mut self, f: f64) {
        match &mut self.game {
            Game::Break(b) => b.point(f),
            Game::Catch(c) => c.point(f),
            _ => {}
        }
    }
    pub(super) fn view(
        &self,
        width: f32,
        height: f32,
        _cursor: usize,
        cx: &mut Context<Bluefin>,
    ) -> gpui::Div {
        let (status, instruction, _over, active) = match &self.game {
            Game::Sprint(d) => return d.view(width, height, cx),
            Game::Break(b) => (
                format!(
                    "Level {}    {} points    {} lives",
                    b.level, b.score, b.lives
                ),
                "Left / Right moves the paddle. Select serves or pauses. On touch screens, drag the paddle. Bounce off its edges to aim. Green widens it, blue slows the ball, pink adds a life.",
                b.over,
                b.active,
            ),
            Game::Trail(t) => (
                format!("{} pearls    {} / 320 cells", t.score, t.body.len()),
                "Directions steer your trail. Select starts, pauses or resumes. Collect gold pearls. Avoid the walls and your own trail. You cannot turn straight back.",
                t.over,
                t.active,
            ),
            Game::Catch(c) => (
                format!(
                    "Wave {} / 5    {} / 6 stars    {} points    {} lives",
                    c.wave, c.caught, c.score, c.lives
                ),
                "Left / Right moves the basket. Select starts or pauses. On touch screens, drag the basket. Catch six gold stars per wave. Avoid purple rocks. A missed star costs a life.",
                c.over || (c.cleared && c.wave == 5),
                c.active,
            ),
        };
        let (banner, start_label) = match &self.game {
            Game::Sprint(_) => unreachable!(),
            Game::Break(b) if b.over => ("Out of lives", "Play again"),
            Game::Trail(t) if t.over && t.body.len() == 320 => {
                ("Every pearl collected!", "Play again")
            }
            Game::Trail(t) if t.over => ("Trail ended", "Play again"),
            Game::Catch(c) if c.cleared && c.wave == 5 => {
                ("All five waves complete!", "Play again")
            }
            Game::Catch(c) if c.over => ("Out of lives", "Play again"),
            Game::Catch(c) if c.cleared => ("Wave complete", "Next wave"),
            Game::Break(b) if b.paused => ("Paused", "Resume"),
            Game::Trail(t) if t.paused => ("Paused", "Resume"),
            Game::Catch(c) if c.paused => ("Paused", "Resume"),
            Game::Break(_) if !active => ("Move the paddle, then serve", "Serve"),
            _ if !active => ("Select Start when ready", "Start"),
            _ => ("", "Pause"),
        };
        let trail = matches!(self.game, Game::Trail(_));
        let available = (height - 230.).max(130.);
        let h = available.min((width - 42.).max(150.) * 1.4).min(620.);
        let w = h / 1.4;
        let scale = w / 100.;
        let mut field = div()
            .relative()
            .flex_none()
            .w(px(w))
            .h(px(h))
            .rounded(px(14.))
            .overflow_hidden()
            .bg(rgb(0x071d30))
            .border_1()
            .border_color(rgb(0x35627b));
        // A faint grid provides depth while preserving the playfield boundaries.
        for y in 1..10 {
            field = field.child(rect(0., y as f64 * 14., 100., 0.14, 0x143149, scale));
        }
        match &self.game {
            Game::Sprint(_) => unreachable!(),
            Game::Break(b) => {
                for brick in b.bricks.iter().filter(|b| b.hp > 0) {
                    field = field.child(rect(
                        brick.x,
                        brick.y,
                        10.5,
                        5.,
                        if brick.hp > 1 {
                            0xd5b4ff
                        } else {
                            [0x85f2cc, 0x87bffa, 0xf5cb77, 0xff9e9c, 0xb2a4fa]
                                [((brick.y - 14.) / 7.) as usize % 5]
                        },
                        scale,
                    ));
                    if brick.hp > 1 {
                        field = field.child(rect(
                            brick.x + 1.,
                            brick.y + 1.,
                            8.5,
                            0.5,
                            0x654c91,
                            scale,
                        ));
                    }
                }
                for drop in &b.drops {
                    field = field.child(orb(
                        drop.x,
                        drop.y,
                        2.2,
                        match drop.kind {
                            0 => 0x85f2cc,
                            1 => 0x8ebfff,
                            _ => 0xffb3d4,
                        },
                        scale,
                    ));
                }
                field = field
                    .child(rect(
                        b.paddle - b.half(),
                        127.,
                        b.half() * 2.,
                        2.8,
                        if b.wide > 0. { 0xffb3d4 } else { MINT },
                        scale,
                    ))
                    .child(orb(b.x, b.y, 1.55, WHITE, scale));
                if b.slow > 0. {
                    field = field.child(rect(4., 135., (b.slow / 12.) * 22., 0.8, 0x8ebfff, scale));
                }
                if b.wide > 0. {
                    field =
                        field.child(rect(74., 135., (b.wide / 14.) * 22., 0.8, 0xffb3d4, scale));
                }
            }
            Game::Trail(t) => {
                let cw = 100. / 16.;
                let ch = 140. / 20.;
                for (i, (x, y)) in t.body.iter().enumerate() {
                    field = field.child(rect(
                        *x as f64 * cw + 0.5,
                        *y as f64 * ch + 0.5,
                        cw - 1.,
                        ch - 1.,
                        if i == 0 { WHITE } else { MINT },
                        scale,
                    ));
                }
                field = field.child(orb(
                    t.food.0 as f64 * cw + cw / 2.,
                    t.food.1 as f64 * ch + ch / 2.,
                    2.1,
                    0xf5cb77,
                    scale,
                ));
            }
            Game::Catch(c) => {
                for drop in &c.drops {
                    field = field.child(if drop.kind == 0 {
                        star(drop.x, drop.y, scale)
                    } else {
                        rect(drop.x - 3., drop.y - 3., 6., 6., 0xb4a1ff, scale)
                    });
                }
                field = field
                    .child(rect(c.x - 7., 128., 14., 3., MINT, scale))
                    .child(rect(c.x - 8., 124., 2., 4., MINT, scale))
                    .child(rect(c.x + 6., 124., 2., 4., MINT, scale));
            }
        }
        if !active {
            field = field.child(
                div()
                    .absolute()
                    .top(px(h * 0.43))
                    .left_0()
                    .w_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(
                        text(banner, (w * 0.065).clamp(16., 25.), WHITE)
                            .font_weight(FontWeight::BOLD)
                            .px_3()
                            .py_2()
                            .rounded_full()
                            .bg(rgba(0x071d30dc)),
                    ),
            );
        }
        if !trail {
            let owner = cx.weak_entity();
            field = field.child(
                gpui::canvas(
                    |_, _, _| (),
                    move |bounds, _, window, _| {
                        let mouse = owner.clone();
                        window.on_mouse_event(move |event: &MouseDownEvent, phase, _, cx| {
                            if phase != gpui::DispatchPhase::Bubble
                                || event.button != MouseButton::Left
                                || !bounds.contains(&event.position)
                            {
                                return;
                            }
                            let f =
                                ((event.position.x - bounds.origin.x) / bounds.size.width) as f64;
                            let _ = mouse.update(cx, |app, cx| {
                                if let Some(Play::Arcade(a)) = &mut app.games.play {
                                    a.point(f)
                                }
                                cx.notify();
                            });
                        });
                        let pointer = owner.clone();
                        window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
                            if phase != gpui::DispatchPhase::Bubble
                                || event.pressed_button != Some(MouseButton::Left)
                                || !bounds.contains(&event.position)
                            {
                                return;
                            }
                            let f =
                                ((event.position.x - bounds.origin.x) / bounds.size.width) as f64;
                            let _ = pointer.update(cx, |app, cx| {
                                if let Some(Play::Arcade(a)) = &mut app.games.play {
                                    a.point(f)
                                }
                                cx.notify();
                            });
                        });
                        let touch = owner.clone();
                        window.on_mouse_event(move |event: &TouchDragEvent, phase, window, cx| {
                            if phase != gpui::DispatchPhase::Bubble
                                || !bounds.contains(&event.start_position)
                            {
                                return;
                            }
                            if event.phase == TouchPhase::Started {
                                window.prevent_default();
                            }
                            if matches!(
                                event.phase,
                                TouchPhase::Started | TouchPhase::Moved | TouchPhase::Ended
                            ) {
                                let f = ((event.position.x - bounds.origin.x) / bounds.size.width)
                                    as f64;
                                let _ = touch.update(cx, |app, cx| {
                                    if let Some(Play::Arcade(a)) = &mut app.games.play {
                                        a.point(f)
                                    }
                                    cx.notify();
                                });
                            }
                        });
                    },
                )
                .absolute()
                .inset_0(),
            );
        }
        let controls = div()
            .flex()
            .items_center()
            .justify_center()
            .gap_2()
            .child(action("arcade-left", "Left", false, "left", cx))
            .child(action("arcade-start", start_label, true, "enter", cx))
            .child(action("arcade-right", "Right", false, "right", cx));
        let mut out = div()
            .flex()
            .flex_col()
            .items_center()
            .gap_2()
            .flex_none()
            .child(
                text(status, 16., MINT)
                    .max_w(px((width - 32.).max(180.)))
                    .text_center(),
            )
            .child(field)
            .child(controls);
        if trail {
            out = out.child(
                div()
                    .flex()
                    .gap_2()
                    .child(action("trail-up", "Up", false, "up", cx))
                    .child(action("trail-down", "Down", false, "down", cx)),
            );
        }
        out.child(
            text(instruction, 14., MUTED)
                .max_w(px((width - 40.).min(560.)))
                .text_center(),
        )
    }
}
fn rect(x: f64, y: f64, w: f64, h: f64, color: u32, s: f32) -> gpui::Div {
    div()
        .absolute()
        .left(px(x as f32 * s))
        .top(px(y as f32 * s))
        .w(px(w as f32 * s))
        .h(px(h as f32 * s))
        .rounded(px((s * 0.7).max(1.)))
        .bg(rgb(color))
}
fn orb(x: f64, y: f64, r: f64, color: u32, s: f32) -> gpui::Div {
    rect(x - r, y - r, r * 2., r * 2., color, s).rounded_full()
}
fn star(x: f64, y: f64, s: f32) -> gpui::Div {
    let art = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 20 20"><path d="M10 0l3 7 7 3-7 3-3 7-3-7-7-3 7-3z" fill="black"/></svg>"#;
    div()
        .absolute()
        .left(px((x - 3.) as f32 * s))
        .top(px((y - 3.) as f32 * s))
        .size(px(6. * s))
        .child(
            gpui::svg()
                .data(art.as_bytes())
                .size_full()
                .text_color(rgb(0xf5cb77)),
        )
}
