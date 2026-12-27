//! Original arcade rules. Coordinates are independent of rendering.
#[derive(Clone, Copy, Debug)]
pub(super) struct Brick {
    pub x: f64,
    pub y: f64,
    pub hp: u8,
    pub gift: bool,
}
#[derive(Clone, Copy, Debug)]
pub(super) struct Drop {
    pub x: f64,
    pub y: f64,
    pub kind: u8,
}
pub(super) struct Breaker {
    pub bricks: Vec<Brick>,
    pub drops: Vec<Drop>,
    pub x: f64,
    pub y: f64,
    pub vx: f64,
    pub vy: f64,
    pub paddle: f64,
    pub target: f64,
    pub score: u32,
    pub level: u32,
    pub lives: u8,
    pub active: bool,
    pub paused: bool,
    pub over: bool,
    pub wide: f64,
    pub slow: f64,
    random: u64,
    accumulator: f64,
}
fn random(seed: &mut u64, n: u32) -> u32 {
    *seed = seed
        .wrapping_mul(6364136223846793005)
        .wrapping_add(1442695040888963407);
    ((*seed >> 32) as u32) % n
}
impl Breaker {
    pub fn new(seed: u64) -> Self {
        let mut s = Self {
            bricks: vec![],
            drops: vec![],
            x: 50.,
            y: 122.,
            vx: 20.,
            vy: -52.,
            paddle: 50.,
            target: 50.,
            score: 0,
            level: 1,
            lives: 3,
            active: false,
            paused: false,
            over: false,
            wide: 0.,
            slow: 0.,
            random: seed,
            accumulator: 0.,
        };
        s.fill();
        s
    }
    fn fill(&mut self) {
        self.bricks.clear();
        for row in 0..5 {
            for col in 0..8 {
                if self.level % 3 == 2 && (row + col) % 5 == 0 {
                    continue;
                }
                self.bricks.push(Brick {
                    x: 3. + col as f64 * 12.,
                    y: 14. + row as f64 * 7.,
                    hp: if row < 2 && self.level > 1 { 2 } else { 1 },
                    gift: random(&mut self.random, 7) == 0,
                })
            }
        }
        self.drops.clear();
        self.wide = 0.;
        self.slow = 0.;
        self.accumulator = 0.;
        self.active = false;
        self.paused = false;
        self.x = self.paddle;
        self.y = 122.;
        self.vx = 20.;
        self.vy = -(51. + (self.level.min(10) as f64) * 2.);
    }
    pub fn half(&self) -> f64 {
        if self.wide > 0. { 15. } else { 10. }
    }
    pub fn steer(&mut self, d: f64) {
        self.point((self.target + d) / 100.)
    }
    pub fn point(&mut self, f: f64) {
        self.target = (f * 100.).clamp(self.half(), 100. - self.half());
        if !self.active {
            self.paddle = self.target;
            self.x = self.paddle
        }
    }
    pub fn start(&mut self) {
        if self.over {
            *self = Self::new(self.random)
        }
        self.active = !self.active;
        self.paused = !self.active;
        self.accumulator = 0.
    }
    pub fn tick(&mut self, ms: f64, buttons: u32) {
        if !self.active || self.over {
            return;
        }
        self.accumulator += ms.clamp(0., 100.) / 1000.;
        while self.accumulator >= 1. / 120. {
            self.accumulator -= 1. / 120.;
            self.step(1. / 120., buttons);
            if !self.active {
                self.accumulator = 0.;
                break;
            }
        }
    }
    fn step(&mut self, dt: f64, buttons: u32) {
        if buttons & 4 != 0 {
            self.steer(-100. * dt)
        }
        if buttons & 8 != 0 {
            self.steer(100. * dt)
        }
        self.paddle += (self.target - self.paddle).clamp(-125. * dt, 125. * dt);
        self.wide = (self.wide - dt).max(0.);
        self.slow = (self.slow - dt).max(0.);
        let pace = if self.slow > 0. { 0.72 } else { 1. };
        let ox = self.x;
        let oy = self.y;
        self.x += self.vx * dt * pace;
        self.y += self.vy * dt * pace;
        if self.x < 1.4 {
            self.x = 1.4;
            self.vx = self.vx.abs()
        }
        if self.x > 98.6 {
            self.x = 98.6;
            self.vx = -self.vx.abs()
        }
        if self.y < 2. {
            self.y = 2.;
            self.vy = self.vy.abs()
        }
        if self.vy > 0.
            && oy < 125.6
            && self.y >= 125.6
            && (self.x - self.paddle).abs() < self.half() + 1.4
        {
            self.y = 125.5;
            let angle = ((self.x - self.paddle) / self.half()).clamp(-0.92, 0.92) * 1.05;
            let speed = self.vx.hypot(self.vy).min(100.);
            self.vx = speed * angle.sin();
            self.vy = -speed * angle.cos();
        }
        for b in &mut self.bricks {
            if b.hp == 0 {
                continue;
            }
            if self.x + 1.4 > b.x
                && self.x - 1.4 < b.x + 10.5
                && self.y + 1.4 > b.y
                && self.y - 1.4 < b.y + 5.
            {
                if ox + 1.4 <= b.x || ox - 1.4 >= b.x + 10.5 {
                    self.vx = -self.vx;
                    self.x = ox
                } else {
                    self.vy = -self.vy;
                    self.y = oy
                }
                b.hp -= 1;
                self.score += 10;
                if b.hp == 0 && b.gift {
                    self.drops.push(Drop {
                        x: b.x + 5.,
                        y: b.y,
                        kind: random(&mut self.random, 3) as u8,
                    })
                }
                break;
            }
        }
        let half = self.half();
        for d in &mut self.drops {
            d.y += 25. * dt;
            if (d.y - 128.).abs() < 2. && (d.x - self.paddle).abs() < half + 2. {
                match d.kind {
                    0 => self.wide = 14.,
                    1 => self.slow = 12.,
                    _ => self.lives = (self.lives + 1).min(5),
                }
                d.y = 150.;
                self.score += 25
            }
        }
        self.drops.retain(|d| d.y < 143.);
        if self.y > 143. {
            self.lives = self.lives.saturating_sub(1);
            self.over = self.lives == 0;
            self.active = false;
            self.paused = false;
            self.x = self.paddle;
            self.y = 122.;
            self.vy = -self.vy.abs();
            self.wide = 0.;
            self.slow = 0.;
        }
        if self.bricks.iter().all(|b| b.hp == 0) {
            self.level += 1;
            self.score += 100;
            self.fill()
        }
    }
}
pub(super) struct Trail {
    pub body: Vec<(i32, i32)>,
    pub food: (i32, i32),
    pub dir: (i32, i32),
    next: (i32, i32),
    pub score: u32,
    pub active: bool,
    pub paused: bool,
    pub over: bool,
    random: u64,
    elapsed: f64,
}
impl Trail {
    pub fn new(seed: u64) -> Self {
        let mut s = Self {
            body: vec![(7, 10), (6, 10), (5, 10)],
            food: (0, 0),
            dir: (1, 0),
            next: (1, 0),
            score: 0,
            active: false,
            paused: false,
            over: false,
            random: seed,
            elapsed: 0.,
        };
        s.place();
        s
    }
    fn place(&mut self) {
        let free: Vec<_> = (0..20)
            .flat_map(|y| (0..16).map(move |x| (x, y)))
            .filter(|p| !self.body.contains(p))
            .collect();
        if free.is_empty() {
            self.over = true;
            self.active = false;
            return;
        }
        self.food = free[random(&mut self.random, free.len() as u32) as usize]
    }
    pub fn turn(&mut self, d: (i32, i32)) {
        if d.0 != -self.dir.0 || d.1 != -self.dir.1 {
            self.next = d
        }
    }
    pub fn start(&mut self) {
        if self.over {
            *self = Self::new(self.random)
        }
        self.active = !self.active;
        self.paused = !self.active;
        self.elapsed = 0.
    }
    pub fn tick(&mut self, ms: f64) {
        if !self.active {
            return;
        }
        self.elapsed += ms.clamp(0., 200.);
        let pace = (175. - self.score as f64 * 3.).max(80.);
        if self.elapsed < pace {
            return;
        }
        self.elapsed -= pace;
        self.dir = self.next;
        let h = (self.body[0].0 + self.dir.0, self.body[0].1 + self.dir.1);
        let eat = h == self.food;
        let len = self.body.len() - usize::from(!eat);
        if h.0 < 0 || h.0 >= 16 || h.1 < 0 || h.1 >= 20 || self.body[..len].contains(&h) {
            self.over = true;
            self.active = false;
            return;
        }
        self.body.insert(0, h);
        if eat {
            self.score += 1;
            self.place()
        } else {
            self.body.pop();
        }
    }
}
pub(super) struct Catcher {
    pub drops: Vec<Drop>,
    pub x: f64,
    pub target: f64,
    pub score: u32,
    pub lives: u8,
    pub active: bool,
    pub paused: bool,
    pub over: bool,
    pub time: f64,
    pub wave: u8,
    pub caught: u8,
    pub cleared: bool,
    spawn: f64,
    random: u64,
}
impl Catcher {
    pub fn new(seed: u64) -> Self {
        Self {
            drops: vec![],
            x: 50.,
            target: 50.,
            score: 0,
            lives: 3,
            active: false,
            paused: false,
            over: false,
            time: 0.,
            wave: 1,
            caught: 0,
            cleared: false,
            spawn: 0.,
            random: seed,
        }
    }
    pub fn start(&mut self) {
        if self.over || (self.cleared && self.wave == 5) {
            *self = Self::new(self.random)
        } else if self.cleared {
            self.wave += 1;
            self.caught = 0;
            self.cleared = false;
            self.drops.clear();
            self.spawn = 0.;
        }
        self.active = !self.active;
        self.paused = !self.active
    }
    pub fn steer(&mut self, d: f64) {
        self.target = (self.target + d).clamp(7., 93.)
    }
    pub fn point(&mut self, f: f64) {
        self.target = (f * 100.).clamp(7., 93.);
        if !self.active {
            self.x = self.target;
        }
    }
    pub fn tick(&mut self, ms: f64, buttons: u32) {
        if !self.active || self.over || self.cleared {
            return;
        }
        let dt = ms.clamp(0., 50.) / 1000.;
        self.time += dt;
        self.spawn -= dt;
        if buttons & 4 != 0 {
            self.steer(-95. * dt)
        }
        if buttons & 8 != 0 {
            self.steer(95. * dt)
        }
        self.x += (self.target - self.x).clamp(-130. * dt, 130. * dt);
        if self.spawn <= 0. {
            self.spawn = (0.85 - self.time * 0.004).max(0.34);
            self.drops.push(Drop {
                x: 8. + random(&mut self.random, 85) as f64,
                y: -5.,
                kind: if random(&mut self.random, 4) == 0 {
                    1
                } else {
                    0
                },
            })
        }
        for d in &mut self.drops {
            let old = d.y;
            d.y += (31. + (self.time * 0.65).min(45.)) * dt;
            if old < 126. && d.y >= 126. && (d.x - self.x).abs() < 9. {
                if d.kind == 0 {
                    self.score += 10;
                    self.caught += 1
                } else {
                    self.lives = self.lives.saturating_sub(1)
                }
                d.y = 160.;
            } else if d.y > 143. && d.kind == 0 {
                self.lives = self.lives.saturating_sub(1);
                d.y = 160.
            }
        }
        self.drops.retain(|d| d.y < 150.);
        if self.caught >= 6 && self.lives > 0 {
            self.cleared = true;
            self.active = false;
            self.paused = false;
            self.drops.clear();
        }
        if self.lives == 0 {
            self.over = true;
            self.active = false
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn breaker_fixed_steps_avoid_tunneling() {
        let mut b = Breaker::new(9);
        b.bricks = vec![Brick {
            x: 45.,
            y: 30.,
            hp: 2,
            gift: false,
        }];
        b.x = 50.;
        b.y = 38.;
        b.vx = 0.;
        b.vy = -90.;
        b.active = true;
        b.tick(100., 0);
        assert_eq!(b.bricks[0].hp, 1);
        assert!(b.vy > 0.);
        assert_eq!(b.score, 10)
    }
    #[test]
    fn paddle_edges_direct_bounce_and_loss_serves() {
        let mut b = Breaker::new(3);
        b.active = true;
        b.x = 57.;
        b.y = 125.;
        b.vx = 0.;
        b.vy = 60.;
        b.tick(30., 0);
        assert!(b.vy < 0. && b.vx > 0.);
        b.y = 144.;
        b.tick(10., 0);
        assert_eq!(b.lives, 2);
        assert!(!b.active);
        assert_eq!(b.y, 122.)
    }
    #[test]
    fn powerup_requires_paddle_contact() {
        let mut b = Breaker::new(1);
        b.active = true;
        b.drops = vec![Drop {
            x: 50.,
            y: 127.9,
            kind: 0,
        }];
        b.tick(10., 0);
        assert!(b.wide > 0.);
        assert_eq!(b.score, 25)
    }
    #[test]
    fn trail_prevents_reverse_and_eats() {
        let mut t = Trail::new(8);
        t.turn((-1, 0));
        assert_eq!(t.next, (1, 0));
        t.food = (8, 10);
        t.active = true;
        t.tick(180.);
        assert_eq!(t.body.len(), 4);
        assert_eq!(t.score, 1);
        assert!(!t.body.contains(&t.food));
    }
    #[test]
    fn trail_wall_and_restart() {
        let mut t = Trail::new(8);
        t.body = vec![(15, 10)];
        t.active = true;
        t.tick(180.);
        assert!(t.over);
        t.start();
        assert!(!t.over && t.active)
    }
    #[test]
    fn catching_and_missing_are_distinct() {
        let mut c = Catcher::new(4);
        c.active = true;
        c.drops = vec![Drop {
            x: 50.,
            y: 125.,
            kind: 0,
        }];
        c.tick(50., 0);
        assert_eq!(c.score, 10);
        assert_eq!(c.lives, 3);
        c.drops = vec![Drop {
            x: 10.,
            y: 142.9,
            kind: 0,
        }];
        c.tick(50., 0);
        assert_eq!(c.lives, 2)
    }
    #[test]
    fn paddle_can_be_positioned_before_serving_and_pause_freezes_play() {
        let mut b = Breaker::new(3);
        b.steer(-10.);
        assert_eq!((b.paddle, b.x), (40., 40.));
        b.start();
        b.tick(50., 0);
        b.start();
        assert!(b.paused && !b.active);
        let p = (b.x, b.y, b.lives);
        b.tick(100., 8);
        assert_eq!((b.x, b.y, b.lives), p);
        b.start();
        assert!(b.active && !b.paused);
        b.tick(50., 0);
        assert_ne!((b.x, b.y), (p.0, p.1));
    }
    #[test]
    fn six_catches_complete_a_wave_and_next_wave_retains_progress() {
        let mut c = Catcher::new(4);
        c.start();
        for _ in 0..6 {
            c.drops = vec![Drop {
                x: c.x,
                y: 125.,
                kind: 0,
            }];
            c.tick(50., 0);
        }
        assert!(c.cleared && !c.active && !c.over);
        assert_eq!((c.wave, c.caught, c.score, c.lives), (1, 6, 60, 3));
        c.tick(50., 0);
        assert_eq!(c.caught, 6);
        c.start();
        assert!(c.active && !c.cleared);
        assert_eq!((c.wave, c.caught, c.score, c.lives), (2, 0, 60, 3));
        c.wave = 5;
        c.caught = 5;
        c.drops = vec![Drop {
            x: c.x,
            y: 125.,
            kind: 0,
        }];
        c.tick(50., 0);
        assert!(c.cleared && !c.active);
        c.start();
        assert_eq!((c.wave, c.caught, c.score, c.lives), (1, 0, 0, 3));
        assert!(c.active && !c.cleared);
    }
    #[test]
    fn catcher_pause_does_not_lose_stars_or_lives() {
        let mut c = Catcher::new(4);
        c.start();
        c.drops = vec![Drop {
            x: 10.,
            y: 142.9,
            kind: 0,
        }];
        c.start();
        c.tick(50., 0);
        assert!(c.paused);
        assert_eq!(c.lives, 3);
        c.start();
        c.tick(50., 0);
        assert_eq!(c.lives, 2);
    }
    #[test]
    fn identical_seeds_produce_identical_levels() {
        let a = Breaker::new(19);
        let b = Breaker::new(19);
        assert!(
            a.bricks
                .iter()
                .zip(b.bricks.iter())
                .all(|(a, b)| a.x == b.x && a.y == b.y && a.hp == b.hp && a.gift == b.gift)
        );
    }
}
