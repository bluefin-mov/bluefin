//! The invited browser owns the simulation. A title is chosen locally, never
//! decoded from a packet. The existing display channel carries only 64×32 bits.
use super::super::{Run, chip::FONT, controller::arcade_keys, seed};
use super::{Arcade, Game};

enum Model {
    Reef(Run),
    Arcade(Arcade),
}

#[cfg_attr(target_family = "wasm", wasm_bindgen::prelude::wasm_bindgen)]
pub struct PocketArcade(Model);

#[cfg_attr(target_family = "wasm", wasm_bindgen::prelude::wasm_bindgen)]
impl PocketArcade {
    pub fn choose(title: &str) -> Option<Self> {
        Some(Self(match title {
            "reef" => Model::Reef(Run::new(seed())),
            "prism" => Model::Arcade(Arcade::new(0, seed().into())),
            "current" => Model::Arcade(Arcade::new(1, seed().into())),
            "stars" => Model::Arcade(Arcade::new(2, seed().into())),
            "beacon" => Model::Arcade(Arcade::courier(0)),
            _ => return None,
        }))
    }

    pub fn step(&mut self, elapsed: f64, mask: u16) -> Vec<u8> {
        let mut screen = Screen([0; 32]);
        match &mut self.0 {
            Model::Reef(run) => {
                if run.lost && mask & (1 << 5) != 0 {
                    *run = Run::new(seed());
                }
                for key in arcade_keys(mask) {
                    run.key(key);
                }
                run.tick(elapsed);
                for (row, &gap) in run.gates.iter().enumerate() {
                    for lane in 0..5 {
                        if lane != gap {
                            screen.rect(2 + lane * 9, 1 + row * 5, 8, 1);
                        }
                    }
                }
                let x = 4 + run.lane * 9;
                screen.rect(x + 1, 27, 2, 1);
                screen.rect(x, 28, 4, 2);
                screen.hud(run.score, 0, run.running && !run.lost, run.lost);
            }
            Model::Arcade(arcade) => {
                for key in arcade_keys(mask) {
                    arcade.key(key);
                }
                arcade.tick(elapsed, 0);
                screen.paint(&arcade.game);
            }
        }
        let mut frame = Vec::with_capacity(257);
        frame.push(3);
        for row in screen.0 {
            frame.extend_from_slice(&row.to_be_bytes());
        }
        frame
    }
}

pub(super) struct Screen([u64; 32]);
impl Screen {
    pub(super) fn rect(&mut self, x: usize, y: usize, w: usize, h: usize) {
        let end = (x + w).min(64);
        if x >= end || y >= 32 {
            return;
        }
        for row in &mut self.0[y..(y + h).min(32)] {
            *row |= (u64::MAX >> x) & (u64::MAX << (64 - end));
        }
    }

    fn hud(&mut self, score: u32, lives: u8, active: bool, over: bool) {
        self.rect(47, 0, 1, 32);
        for (i, place) in [100, 10, 1].into_iter().enumerate() {
            let d = ((score / place) % 10) as usize;
            for (y, bits) in FONT[d * 5..][..5].iter().enumerate() {
                self.0[2 + y] |= u64::from(*bits >> 4) << (11 - 5 * i);
            }
        }
        for i in 0..usize::from(lives.min(5)) {
            self.rect(49 + i * 3, 10, 2, 2);
        }
        if over {
            for i in 0..7 {
                self.rect(52 + i, 20 + i, 1, 1);
                self.rect(58 - i, 20 + i, 1, 1);
            }
        } else if !active {
            for i in 0..5 {
                self.rect(54 + i, 19 + i, 1, 9 - 2 * i);
            }
        }
    }

    fn paint(&mut self, game: &Game) {
        let x = |v: f64| (v * 0.46) as usize;
        let y = |v: f64| (v * 0.225) as usize;
        match game {
            Game::Sprint(c) => c.paint_pocket(self),
            Game::Break(b) => {
                for brick in b.bricks.iter().filter(|b| b.hp > 0) {
                    self.rect(x(brick.x), y(brick.y), 4, 1);
                }
                for drop in &b.drops {
                    self.rect(x(drop.x), y(drop.y), 1, 2);
                }
                self.rect(x(b.paddle - b.half()), y(127.), x(2. * b.half()), 1);
                self.rect(x(b.x), y(b.y), 2, 1);
                self.hud(b.score, b.lives, b.active, b.over);
            }
            Game::Trail(t) => {
                for &(col, row) in &t.body {
                    self.rect(7 + col as usize * 2, 6 + row as usize, 2, 1);
                }
                self.rect(7 + t.food.0 as usize * 2, 6 + t.food.1 as usize, 1, 1);
                self.rect(5, 4, 36, 1);
                self.rect(5, 27, 36, 1);
                self.rect(5, 5, 1, 22);
                self.rect(40, 5, 1, 22);
                self.hud(t.score, 0, t.active, t.over);
            }
            Game::Catch(c) => {
                for d in &c.drops {
                    if d.y < 0. {
                        continue;
                    }
                    let (x, y) = (x(d.x), y(d.y));
                    if d.kind == 0 {
                        self.rect(x - 1, y + 1, 3, 1);
                        self.rect(x, y, 1, 3);
                    } else {
                        self.rect(x - 1, y, 3, 3);
                    }
                }
                let left = x(c.x - 7.);
                self.rect(left, 30, 7, 1);
                self.rect(left, 28, 1, 2);
                self.rect(left + 6, 28, 1, 2);
                self.hud(c.score, c.lives, c.active, c.over);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn selection_runs_each_real_model_and_produces_only_display_pixels() {
        for title in ["reef", "prism", "current", "stars", "beacon"] {
            let mut game = PocketArcade::choose(title).unwrap();
            let idle = game.step(0., 0);
            assert_eq!(idle.len(), 257);
            assert_eq!(idle[0], 3);
            assert!(idle[1..].iter().any(|b| *b != 0));
            assert_eq!(idle, game.step(50., 0x8001));
            game.step(0., (1 << 6) | (1 << 5));
            match &game.0 {
                Model::Reef(run) => assert!(run.running && run.lane == 3),
                Model::Arcade(arcade) => assert!(arcade.running()),
            }
            let mut advanced = false;
            let first = game.step(0., 0);
            for _ in 0..30 {
                advanced |= first != game.step(50., 0);
            }
            assert!(advanced, "{title}");
        }
        for invalid in ["", "exit", "chip", "https://example.org", "chess"] {
            assert!(PocketArcade::choose(invalid).is_none());
        }
    }
}
