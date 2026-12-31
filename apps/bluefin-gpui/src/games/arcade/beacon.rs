//! Beacon Sprint. Coordinates are in course units. Only the fixed step advances play.
type Block = (f32, f32, f32, f32);
type Point = (f32, f32);
#[derive(Clone, Copy)]
struct Route {
    name: &'static str,
    rocks: &'static [Block],
    gusts: &'static [Point],
    // x, y, vertical travel
    drones: &'static [(f32, f32, f32)],
    light: Point,
}
const fn roof(x: f32, y: f32, w: f32) -> Block {
    (x, y, w, 185. - y)
}
const ROUTES: &[Route] = &[
    Route {
        name: "First light",
        rocks: &[
            roof(0., 145., 106.),
            roof(140., 132., 71.),
            roof(243., 117., 77.),
        ],
        gusts: &[(119., 103.), (230., 88.)],
        drones: &[],
        light: (294., 103.),
    },
    Route {
        name: "Slate steps",
        rocks: &[
            roof(0., 152., 72.),
            roof(95., 124., 47.),
            roof(170., 94., 51.),
            roof(251., 67., 69.),
        ],
        gusts: &[(125., 99.), (198., 64.)],
        drones: &[],
        light: (288., 53.),
    },
    Route {
        name: "Red tide",
        rocks: &[roof(0., 146., 179.), roof(203., 133., 117.)],
        gusts: &[(78., 100.), (173., 101.), (256., 86.)],
        drones: &[(78., 139., 0.), (254., 126., 0.)],
        light: (302., 119.),
    },
    Route {
        name: "Crosswind",
        rocks: &[roof(0., 141., 71.), roof(201., 128., 119.)],
        gusts: &[(130., 102.), (243., 82.)],
        drones: &[(255., 121., 0.)],
        light: (297., 114.),
    },
    Route {
        name: "Chimney",
        rocks: &[
            roof(0., 155., 320.),
            (58., 0., 15., 115.),
            roof(114., 68., 49.),
            roof(210., 92., 110.),
        ],
        gusts: &[(94., 79.), (190., 43.)],
        drones: &[(252., 83., 9.)],
        light: (302., 78.),
    },
    Route {
        name: "High shelf",
        rocks: &[
            roof(0., 149., 80.),
            roof(119., 129., 39.),
            roof(196., 98., 40.),
            roof(270., 67., 50.),
        ],
        gusts: &[(107., 75.), (212., 59.)],
        drones: &[(173., 115., 20.), (252., 133., 12.)],
        light: (299., 53.),
    },
    Route {
        name: "Homeward",
        rocks: &[
            roof(0., 154., 320.),
            (0., 58., 76., 12.),
            (102., 77., 44., 10.),
            (185., 102., 50., 10.),
            roof(271., 125., 49.),
        ],
        gusts: &[(257., 80.), (124., 49.)],
        drones: &[(133., 147., 0.)],
        light: (30., 44.),
    },
    Route {
        name: "Slipstream",
        rocks: &[roof(0., 154., 67.), roof(253., 84., 67.)],
        gusts: &[(112., 106.), (181., 68.), (239., 48.)],
        drones: &[(153., 128., 25.), (216., 113., 20.)],
        light: (295., 70.),
    },
    Route {
        name: "Clock tower",
        rocks: &[
            roof(0., 150., 320.),
            (0., 72., 86., 10.),
            (135., 0., 16., 102.),
            roof(193., 55., 27.),
            (256., 91., 64., 12.),
        ],
        gusts: &[(172., 90.), (243., 36.)],
        drones: &[(92., 143., 0.), (273., 82., 8.)],
        light: (301., 77.),
    },
    Route {
        name: "Drift nets",
        rocks: &[
            roof(0., 140., 60.),
            roof(100., 112., 44.),
            roof(179., 140., 40.),
            roof(256., 107., 64.),
        ],
        gusts: &[(93., 85.), (182., 62.), (239., 82.)],
        drones: &[(73., 137., 21.), (177., 100., 22.), (235., 129., 19.)],
        light: (302., 93.),
    },
    Route {
        name: "Switchback",
        rocks: &[
            roof(0., 151., 320.),
            (0., 53., 53., 9.),
            (82., 73., 40., 11.),
            (171., 66., 53., 11.),
            roof(265., 116., 55.),
        ],
        gusts: &[(239., 76.), (139., 43.)],
        drones: &[(70., 144., 0.), (175., 144., 0.), (151., 79., 10.)],
        light: (25., 39.),
    },
    Route {
        name: "Dawn chorus",
        rocks: &[
            roof(0., 154., 90.),
            (37., 0., 14., 116.),
            roof(92., 75., 34.),
            roof(274., 64., 46.),
        ],
        gusts: &[(172., 41.), (228., 62.)],
        drones: &[(154., 107., 24.), (247., 100., 30.)],
        light: (300., 50.),
    },
];
const DT: f32 = 1. / 120.;
const R: f32 = 4.;
#[derive(Clone, Copy)]
pub(super) struct Courier {
    stage: usize,
    x: f32,
    y: f32,
    vx: f32,
    vy: f32,
    dir: i8,
    wall: i8,
    ground: u8,
    grip: u8,
    lock: u8,
    jump: u8,
    boost: bool,
    taken: u8,
    time: u32,
    carry: f64,
    wipe: u8,
    pub(super) active: bool,
    clear: bool,
    best: [u32; ROUTES.len()],
}
impl Courier {
    pub(super) fn new() -> Self {
        Self {
            stage: 0,
            x: 0.,
            y: 0.,
            vx: 0.,
            vy: 0.,
            dir: 0,
            wall: 0,
            ground: 0,
            grip: 0,
            lock: 0,
            jump: 0,
            boost: false,
            taken: 0,
            time: 0,
            carry: 0.,
            wipe: 0,
            active: false,
            clear: false,
            best: [0; ROUTES.len()],
        }
        .reset(0)
    }
    pub(super) fn at(self, stage: usize) -> Self {
        self.reset(if stage < ROUTES.len() { stage } else { 0 })
    }
    pub(super) fn next(&self) -> Option<usize> {
        self.clear.then_some((self.stage + 1) % ROUTES.len())
    }
    fn reset(self, stage: usize) -> Self {
        Self {
            stage,
            x: 20.,
            y: ROUTES[stage].rocks[0].1 - R,
            ground: 10,
            active: false,
            clear: false,
            dir: 0,
            vx: 0.,
            vy: 0.,
            lock: 0,
            wall: 0,
            grip: 0,
            jump: 0,
            boost: false,
            taken: 0,
            time: 0,
            wipe: 0,
            carry: 0.,
            ..self
        }
    }
    pub(super) fn key(&mut self, key: &str) {
        let leap = matches!(key, "up" | "enter" | "space");
        if self.clear {
            if leap {
                *self = self.reset((self.stage + 1) % ROUTES.len());
            }
            return;
        }
        if self.wipe != 0 {
            *self = self.reset(self.stage)
        }
        match key {
            "down" => self.dir = 0,
            "left" => self.dir = -1,
            "right" => self.dir = 1,
            _ if leap => {
                self.jump = 13;
                if !self.active {
                    self.dir = 1
                }
            }
            _ => return,
        }
        self.active = true;
    }
    fn drone(&self, i: usize) -> Point {
        let (x, y, h) = ROUTES[self.stage].drones[i];
        (
            x,
            y + h
                * ((self.time % 360) as f32 * (std::f32::consts::TAU / 360.) + i as f32 * 2.).sin(),
        )
    }
    pub(super) fn tick(&mut self, ms: f64) {
        if !self.active {
            return;
        }
        self.carry += ms.clamp(0., 100.) * 0.12;
        while self.carry >= 1. && self.active {
            self.carry -= 1.;
            self.step()
        }
    }
    fn step(&mut self) {
        if self.wipe > 0 {
            self.wipe -= 1;
            if self.wipe == 0 {
                *self = self.reset(self.stage)
            }
            return;
        }
        self.time += 1;
        let c = &ROUTES[self.stage];
        if self.jump > 0 && (self.ground > 0 || self.grip > 0 || self.boost) {
            if self.ground == 0 {
                if self.grip > 0 {
                    self.dir = -self.wall;
                    self.vx = 123. * self.dir as f32;
                    self.lock = 13;
                } else {
                    self.boost = false
                }
            }
            self.vy = -212.;
            self.jump = 0;
            self.ground = 0;
            self.grip = 0;
        }
        self.jump = self.jump.saturating_sub(1);
        self.ground = self.ground.saturating_sub(1);
        self.grip = self.grip.saturating_sub(1);
        if self.lock > 0 {
            self.lock -= 1
        } else {
            let a = if self.ground > 0 { 870. } else { 590. } * DT;
            self.vx += (110. * self.dir as f32 - self.vx).clamp(-a, a)
        }
        let mut side = 0;
        self.x += self.vx * DT;
        for &(x, y, w, h) in c.rocks {
            if self.y + R > y && self.y - R < y + h && self.x + R > x && self.x - R < x + w {
                if self.vx > 0. {
                    self.x = x - R;
                    side = 1
                } else if self.vx < 0. {
                    self.x = x + w + R;
                    side = -1
                }
                self.vx = 0.;
            }
        }
        if self.x < R {
            self.x = R;
            self.vx = 0.;
            side = -1
        }
        if self.x > 320. - R {
            self.x = 320. - R;
            self.vx = 0.;
            side = 1
        }
        if side != 0 {
            self.wall = side;
            self.grip = 9
        }
        self.vy = (self.vy + 465. * DT).min(if side != 0 { 50. } else { 285. });
        self.y += self.vy * DT;
        for &(x, y, w, h) in c.rocks {
            if self.x + R > x && self.x - R < x + w && self.y + R > y && self.y - R < y + h {
                if self.vy > 0. {
                    self.y = y - R;
                    self.ground = 10;
                } else if self.vy < 0. {
                    self.y = y + h + R;
                }
                self.vy = 0.;
            }
        }
        if self.y < R {
            self.y = R;
            self.vy = 0.
        }
        let near = |(x, y): Point, d: f32| (self.x - x).powi(2) + (self.y - y).powi(2) < d * d;
        if self.y > 184. || (0..c.drones.len()).any(|i| near(self.drone(i), 10.)) {
            self.wipe = 22;
            return;
        }
        for (i, &p) in c.gusts.iter().enumerate() {
            if self.taken & (1 << i) == 0 && near(p, 13.) {
                self.taken |= 1 << i;
                self.boost = true;
            }
        }
        if near(c.light, 15.) {
            self.active = false;
            self.clear = true;
            let b = &mut self.best[self.stage];
            if *b == 0 || self.time < *b {
                *b = self.time
            }
        }
    }
}
#[cfg(any(test, all(target_family = "wasm", feature = "static-site")))]
impl Courier {
    pub(super) fn paint_pocket(&self, screen: &mut super::pocket::Screen) {
        let route = &ROUTES[self.stage];
        let x = |v: f32| (v / 5.) as usize;
        let y = |v: f32| (v / 6.) as usize;
        for &(left, top, width, height) in route.rocks {
            screen.rect(x(left), y(top), x(width), y(height).max(1));
        }
        for (i, &(a, b)) in route.gusts.iter().enumerate() {
            if self.taken & (1 << i) == 0 {
                screen.rect(x(a), y(b), 1, 1);
            }
        }
        for i in 0..route.drones.len() {
            let (a, b) = self.drone(i);
            screen.rect(x(a) - 1, y(b), 3, 1);
            screen.rect(x(a), y(b) - 1, 1, 3);
        }
        let (a, b) = route.light;
        screen.rect(x(a), y(b) - 2, 1, 5);
        screen.rect(x(a), y(b) - 2, 3, 1);
        screen.rect(x(self.x - R), y(self.y - R), 2, 2);
        if self.clear {
            screen.rect(29, 2, 7, 1);
            screen.rect(32, 0, 1, 5);
        }
    }
}

// Scene geometry lives in a single GPUI canvas. No textures or per-tile views.
use super::*;
impl Courier {
    pub(super) fn view(self, width: f32, height: f32, cx: &mut Context<Bluefin>) -> gpui::Div {
        let c = &ROUTES[self.stage];
        let w = (width - 26.)
            .min((height - 111.).max(108.) * 1.777778)
            .min(1280.)
            .max(160.);
        let s = w / 320.;
        let compact = width < 520.;
        let status = if self.clear {
            if self.stage + 1 == ROUTES.len() {
                "All mail delivered!   ·   Jump to replay".into()
            } else {
                format!(
                    "Delivered!   {:.2} s   ·   Jump for next",
                    self.time as f32 / 120.
                )
            }
        } else if self.wipe > 0 {
            "Try again…".into()
        } else if self.boost {
            "Air jump ready   ·   Jump again in midair".into()
        } else if self.grip > 0 && self.ground == 0 {
            "Jump to kick off the wall".into()
        } else if !self.active && self.best[self.stage] > 0 {
            format!(
                "Best   {:.2} s    ·    Jump to start",
                self.best[self.stage] as f32 / 120.
            )
        } else if !self.active {
            match self.stage {
                2 => "Leap over the red drones.",
                3 | 7 => "Catch an updraft for another jump in midair.",
                4 | 8 | 11 => "Jump against a wall, then jump to kick away.",
                6 | 10 => "Climb back to the lighthouse on the left.",
                _ if cfg!(target_os = "tvos") => {
                    "Left or Right to run   ·   Select to jump   ·   Down to stop"
                }
                _ => "Tap a direction to run. Jump to the lighthouse.",
            }
            .to_string()
        } else {
            format!(
                "{:.1} s   ·   {} / {} updrafts",
                self.time as f32 / 120.,
                self.taken.count_ones(),
                c.gusts.len()
            )
        };
        let button = |id: &'static str,
                      label: &'static str,
                      key: &'static str,
                      bright: bool,
                      cx: &mut Context<Bluefin>| {
            div()
                .id(id)
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(16.))
                .h(px(if compact { 48. } else { 50. }))
                .w(px(if compact { (width - 49.) / 4. } else { 95. }))
                .cursor_pointer()
                .bg(rgb(if bright { MINT } else { 0x1d4259 }))
                .text_color(rgb(if bright { 0x07314a } else { WHITE }))
                .font_weight(FontWeight::BOLD)
                .text_size(px(if compact { 15. } else { 18. }))
                .child(label)
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |app, _, _, cx| app.game_key(key, cx)),
                )
        };
        let field = gpui::canvas(
            |_, _, _| (),
            move |area, _, win, _| {
                let mut paint = |x: f32, y: f32, w: f32, h: f32, r: f32, color: u32| {
                    let rect = gpui::Bounds::new(
                        area.origin + gpui::point(px(x * s), px(y * s)),
                        gpui::size(px(w * s), px(h * s)),
                    );
                    win.paint_quad(
                        gpui::fill(rect, rgb(color))
                            .corner_radii(gpui::Corners::all(px(r.min(w / 2.).min(h / 2.) * s))),
                    );
                };
                // Sunset over the harbor. The skyline and water share the course frame.
                for (i, ink) in [
                    0x30285c, 0x4b3a78, 0x735081, 0xa15e86, 0xd47887, 0xf39682, 0xffb67e, 0xffca87,
                    0xfeb883,
                ]
                .into_iter()
                .enumerate()
                {
                    paint(0., 20. * i as f32, 320., 20.2, 0., ink);
                }
                let sun = if self.stage % 2 == 0 { 233. } else { 85. };
                paint(sun - 23., 65., 46., 46., 23., 0xffd19b);
                paint(sun - 19., 69., 38., 38., 19., 0xffedbf);
                for i in 0..12 {
                    let x = (i * 91 % 293) as f32;
                    let y = 8. + (i * 37 % 68) as f32;
                    paint(x, y, 1., 1., 1., 0xffefcd);
                    if i % 3 == 0 {
                        paint(x + 2., y + 3., 24., 1.5, 1., 0xe79e9f);
                    }
                }
                for i in 0..20 {
                    let x = i as f32 * 16.;
                    let y = 101. + ((i * 71 + 13 * self.stage) % 49) as f32;
                    paint(x, y, 16., 164. - y, 0., 0x884e70);
                    paint(x + 5., y - 6., 4., 6., 0., 0x884e70);
                    for j in 0..3 {
                        paint(x + 2. + 4. * j as f32, y + 4., 1.5, 3., 0., 0xffba88);
                    }
                    let base = 127. + (i * 31 % 25) as f32;
                    paint(x, base, 16., 164. - base, 0., 0x49325d);
                    paint(x + 2., base - 3., 10., 4., 0., 0x49325d);
                }
                paint(0., 163., 320., 17., 0., 0x353763);
                for i in 0..22 {
                    paint(
                        (i * 71 % 311) as f32,
                        164. + (i * 31 % 15) as f32,
                        8.,
                        1.,
                        0.,
                        0x9d6591,
                    );
                }
                for &(x, y, w, h) in c.rocks {
                    paint(x, y, w, h, 2., 0x0a1c32);
                    paint(x + 1., y + 1., w - 2., h - 3., 2., 0x183951);
                    paint(x, y, w, 5., 1.5, 0x187378);
                    paint(x, y, w, 2., 1., 0x6bd6b7);
                    for i in 0..(w as u32 / 12) {
                        let xx = x + i as f32 * 12. + 2.;
                        paint(
                            xx,
                            y + 5.,
                            5.,
                            (h - 6.).min(3. + (i * 7 % 12) as f32),
                            1.,
                            0x145165,
                        );
                    }
                }
                for (i, &(x, y)) in c.gusts.iter().enumerate() {
                    if self.taken & (1 << i) == 0 {
                        paint(x - 5., y - 5., 10., 10., 5., 0x61dfff);
                        paint(x - 4., y - 4., 8., 8., 4., 0x186894);
                        paint(x - 0.75, y - 3., 1.5, 6., 0.5, WHITE);
                        paint(x - 2.5, y - 1.5, 5., 1.5, 0.5, WHITE);
                    }
                }
                for i in 0..c.drones.len() {
                    let (x, y) = self.drone(i);
                    for j in 0..8 {
                        let a = j as f32 * std::f32::consts::FRAC_PI_4;
                        paint(
                            x + 6. * a.cos() - 1.5,
                            y + 6. * a.sin() - 1.5,
                            3.,
                            3.,
                            1.,
                            0xff816f,
                        )
                    }
                    paint(x - 6., y - 6., 12., 12., 6., 0xe34464);
                    paint(x - 4., y - 4., 8., 8., 4., 0x811f49);
                    paint(x - 2., y - 1., 4., 2., 1., 0xffb390);
                }
                let (lx, ly) = c.light;
                // A striped harbor beacon marks the delivery.
                paint(lx - 5., ly, 10., 14., 0.5, WHITE);
                paint(lx - 5., ly + 4., 10., 5., 0., 0xe85552);
                paint(lx - 9., ly - 1., 18., 2., 0.5, 0x162846);
                paint(lx - 6., ly - 12., 12., 11., 1., 0x192644);
                paint(
                    lx - 4.,
                    ly - 11.,
                    8.,
                    9.,
                    1.,
                    if self.clear { MINT } else { 0xffe376 },
                );
                paint(lx - 8., ly - 14., 16., 3., 1., 0x192644);
                paint(lx - 5., ly - 17., 10., 3., 1., 0xff6960);
                paint(lx - 1., ly - 20., 2., 3., 1., 0xffe376);
                let x = self.x;
                let y = self.y;
                let face = if self.dir < 0 { -1. } else { 1. };
                if self.wipe == 0 {
                    let wake = if self.active && self.dir != 0 {
                        (self.time as f32 * 0.21).sin()
                    } else {
                        0.
                    };
                    let stride = if self.ground > 0 { wake * 1.3 } else { 1. };
                    paint(x - 2.5 - stride, y + 1., 2.5, 3.5, 0.8, 0x0c1328);
                    paint(x + stride, y + 1., 2.5, 3.5, 0.8, 0x0c1328);
                    paint(x - 3., y - 3., 6., 5.5, 1., 0x172643);
                    paint(x - face * 3. - 2., y - 3., 3.5, 4.5, 1., 0xe0a043);
                    paint(
                        x - 4.,
                        y - 8.5,
                        8.,
                        7.,
                        2.8,
                        if self.boost { 0x49e5fc } else { 0x101831 },
                    );
                    paint(x - 2.5 + face, y - 6., 5., 2., 0.6, 0xffdeb5);
                    paint(x - 0.5 + 2. * face, y - 6., 1., 1.5, 0., 0x102746);
                    paint(x - 4., y - 3., 8., 1.8, 0.7, 0xff513f);
                    for j in 1..=4 {
                        paint(
                            x - face * (3. + j as f32 * 1.9) - 1.,
                            y - 3. + (j as f32 * 1.1 + self.time as f32 * 0.14).sin(),
                            2.3,
                            1.6,
                            0.4,
                            0xff6547,
                        );
                    }
                }
            },
        )
        .w(px(w))
        .h(px(180. * s))
        .flex_none();
        div()
            .flex()
            .flex_col()
            .items_center()
            .gap_2()
            .child(div().flex().flex_none().gap_2().items_center().child(text(
                format!("{:02} / {}   {}", self.stage + 1, ROUTES.len(), c.name),
                if compact { 15. } else { 19. },
                MINT,
            )))
            .child(
                div()
                    .id("beacon-sea")
                    .rounded(px(10.))
                    .overflow_hidden()
                    .flex_none()
                    .child(field)
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|app, _, _, cx| app.game_key("enter", cx)),
                    ),
            )
            .child(text(status, if compact { 13. } else { 17. }, WHITE))
            .when(!cfg!(target_os = "tvos"), |d| {
                d.child(
                    div()
                        .flex()
                        .flex_none()
                        .gap_2()
                        .child(button("beacon-left", "Left", "left", false, cx))
                        .child(button("beacon-stop", "Stop", "down", false, cx))
                        .child(button("beacon-right", "Right", "right", false, cx))
                        .child(button(
                            "beacon-jump",
                            if self.clear { "Next" } else { "Jump" },
                            "enter",
                            true,
                            cx,
                        )),
                )
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn all_routes_reachable_with_remote_presses() {
        // Each character represents 100 ms. Dots coast with no input.
        let paths = [
            "r........j........j......",
            "j.........j......j......",
            "j...............j.........",
            "r.....j........j.........",
            "r.....lj..j.j........j........",
            "r..jlrlr......j.......j...",
            "j........j.....j.......j.....",
            "r....j......j..j.........",
            "j.......lr..jl..j.j..........",
            "r....j..j..........j.....",
            "lj.j......jrl.",
            "r...lj..j......j.........j...",
        ];
        assert_eq!(paths.len(), ROUTES.len());
        let mut d = Courier::new();
        for (stage, path) in paths.into_iter().enumerate() {
            assert_eq!(d.stage, stage);
            for b in path.bytes() {
                if b != b'.' {
                    d.key(match b {
                        b'l' => "left",
                        b'r' => "right",
                        b'j' => "enter",
                        _ => panic!(),
                    })
                }
                d.tick(100.);
                assert_eq!(d.wipe, 0, "{}", ROUTES[stage].name);
            }
            assert!(d.clear, "{}", ROUTES[stage].name);
            d.key("enter");
        }
        assert_eq!(d.stage, 0);
    }
    #[test]
    fn same_motion_across_refresh_rates_and_retry_after_a_fall() {
        let mut d = Courier::new().at(usize::MAX);
        d.key("right");
        let mut e = d;
        for _ in 0..75 {
            d.tick(8.);
        }
        for _ in 0..30 {
            e.tick(20.);
        }
        assert!((d.x - e.x).abs() < 1.);
        for _ in 0..30 {
            d.tick(100.);
        }
        assert!(!d.active);
        assert_eq!(d.x, 20.);
    }
}
