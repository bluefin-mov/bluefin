//! Deterministic, input-independent rules. The renderer never supplies a score.
use serde_json::{Value, json};

pub fn seed() -> u32 {
    u32::from_le_bytes(uuid::Uuid::new_v4().as_bytes()[..4].try_into().unwrap())
}

pub fn draw(state: &mut u32, limit: u32) -> u32 {
    *state = state.wrapping_mul(1664525).wrapping_add(1013904223);
    (*state >> 8) % limit
}

pub fn step(i: usize, dir: usize) -> Option<usize> {
    match dir {
        0 if i >= 4 => Some(i - 4),
        1 if i < 12 => Some(i + 4),
        2 if i % 4 > 0 => Some(i - 1),
        3 if i % 4 < 3 => Some(i + 1),
        _ => None,
    }
}

fn rotate(n: u8) -> u8 {
    ((n & 1) << 3) | ((n & 8) >> 2) | ((n & 2) << 1) | ((n & 4) >> 2)
}

pub struct Light {
    seed: u32,
    turns: [u8; 16],
    pub pipes: [u8; 16],
    pub moves: u32,
}
impl Light {
    pub fn new(mut state: u32) -> Self {
        // Grow a tree from the central lamp, then scramble only by legal rotations.
        let seed = state;
        let mut pipes = [0; 16];
        let mut tree = vec![5];
        while tree.len() < 16 {
            let mut edges = Vec::new();
            for &i in &tree {
                for d in 0..4 {
                    if let Some(j) = step(i, d)
                        && !tree.contains(&j)
                    {
                        edges.push((i, d, j));
                    }
                }
            }
            let (i, d, j) = edges[draw(&mut state, edges.len() as u32) as usize];
            pipes[i] |= 1 << d;
            pipes[j] |= 1 << (d ^ 1);
            tree.push(j);
        }
        for p in &mut pipes {
            for _ in 0..draw(&mut state, 4) {
                *p = rotate(*p)
            }
        }
        let mut board = Self {
            seed,
            pipes,
            moves: 0,
            turns: [0; 16],
        };
        if board.lit() == u16::MAX {
            let p = board
                .pipes
                .iter_mut()
                .find(|p| p.count_ones() == 1)
                .unwrap();
            *p = rotate(*p);
        }
        board
    }
    pub fn turn(&mut self, i: usize) {
        self.pipes[i] = rotate(self.pipes[i]);
        self.turns[i] = (self.turns[i] + 1) % 4;
        self.moves = self.moves.saturating_add(1);
    }
    pub fn lit(&self) -> u16 {
        let mut lit = 1 << 5;
        let mut todo = vec![5];
        while let Some(i) = todo.pop() {
            for d in 0..4 {
                if let Some(j) = step(i, d)
                    && lit & (1 << j) == 0
                    && self.pipes[i] & (1 << d) != 0
                    && self.pipes[j] & (1 << (d ^ 1)) != 0
                {
                    lit |= 1 << j;
                    todo.push(j);
                }
            }
        }
        lit
    }
    pub fn save(&self) -> Value {
        json!([self.seed, self.moves, self.turns])
    }
    pub fn load(v: &Value) -> Option<Self> {
        let mut board = Self::new(serde_json::from_value(v[0].clone()).ok()?);
        let moves: u32 = serde_json::from_value(v[1].clone()).ok()?;
        let turns: [u8; 16] = serde_json::from_value(v[2].clone()).ok()?;
        for (i, n) in turns.into_iter().enumerate() {
            if n > 3 {
                return None;
            }
            for _ in 0..n {
                board.turn(i)
            }
        }
        if moves < board.moves || (moves - board.moves) % 4 != 0 {
            return None;
        }
        board.moves = moves;
        Some(board)
    }
}

pub struct Pairs {
    pub cards: [u8; 16],
    pub seen: u16,
    pub one: Option<usize>,
    pub miss: Option<usize>,
    pub player: usize,
    pub score: [u8; 2],
}
impl Pairs {
    pub fn new(mut state: u32) -> Self {
        let mut cards = std::array::from_fn(|i| (i % 8) as u8);
        for i in (1..16).rev() {
            cards.swap(i, draw(&mut state, i as u32 + 1) as usize);
        }
        Self {
            cards,
            seen: 0,
            one: None,
            miss: None,
            player: 0,
            score: [0; 2],
        }
    }
    pub fn flip(&mut self, i: usize) {
        if self.miss.take().is_some() {
            self.one = None;
            self.player ^= 1;
            return;
        }
        if self.seen & (1 << i) != 0 || self.one == Some(i) {
            return;
        }
        if let Some(j) = self.one {
            if self.cards[i] == self.cards[j] {
                self.seen |= (1 << i) | (1 << j);
                self.one = None;
                self.score[self.player] += 1;
            } else {
                self.miss = Some(i);
            }
        } else {
            self.one = Some(i)
        }
    }
}

/// Each row has a safe lane reachable in one move from the previous safe lane.
pub struct Run {
    pub lane: usize,
    pub gates: [usize; 6],
    pub score: u32,
    pub lost: bool,
    pub running: bool,
    remaining: f64,
    state: u32,
}
impl Run {
    pub fn new(state: u32) -> Self {
        let mut run = Self {
            lane: 2,
            gates: [2; 6],
            score: 0,
            lost: false,
            running: false,
            remaining: 1100.,
            state,
        };
        for _ in 0..5 {
            run.advance()
        }
        run
    }
    pub(super) fn key(&mut self, key: &str) {
        match key {
            "enter" | "space" => {
                self.running = !self.running;
            }
            "left" | "a" => self.lane = self.lane.saturating_sub(1),
            "right" | "d" => self.lane = (self.lane + 1).min(4),
            _ => {
                if let Some(lane) = key
                    .strip_prefix("lane-")
                    .and_then(|v| v.parse::<usize>().ok())
                    .filter(|i| *i < 5)
                {
                    self.lane = lane;
                }
            }
        }
    }
    fn advance(&mut self) {
        self.gates.rotate_right(1);
        self.gates[0] = (self.gates[1] + draw(&mut self.state, 3) as usize).clamp(1, 5) - 1;
    }
    pub fn tick(&mut self, ms: f64) {
        if self.running && !self.lost {
            self.remaining -= ms;
            if self.remaining <= 0. {
                self.lost = self.lane != self.gates[5];
                if !self.lost {
                    self.score = self.score.saturating_add(1);
                    self.advance();
                    self.remaining += (1050. - self.score as f64 * 15.).max(350.);
                }
            }
        }
    }
}

pub struct Quiz {
    pub round: u8,
    pub question: String,
    pub choices: [u32; 4],
    pub correct: usize,
    pub scores: [u8; 5],
    pub host: Option<usize>,
    pub revealed: bool,
    state: u32,
}
impl Quiz {
    pub fn new(state: u32) -> Self {
        let mut q = Self {
            round: 0,
            question: String::new(),
            choices: [0; 4],
            correct: 0,
            scores: [0; 5],
            host: None,
            revealed: false,
            state,
        };
        q.next();
        q
    }
    pub fn next(&mut self) {
        self.round += 1;
        self.host = None;
        self.revealed = false;
        let a = draw(&mut self.state, 13) + 5;
        let b = draw(&mut self.state, 9) + 2;
        let c = draw(&mut self.state, 12) + 4;
        let n = match self.round % 3 {
            1 => {
                self.question = format!("{a} + {b} + {c}");
                a + b + c
            }
            2 => {
                self.question = format!("({a} × {b}) + {c}");
                a * b + c
            }
            _ => {
                // Keep the result positive, including the smallest operands.
                let b = b.min(a + c - 1);
                self.question = format!("({c} + {a}) − {b}");
                a + c - b
            }
        };
        self.correct = draw(&mut self.state, 4) as usize;
        self.choices = [n + 1, n + 3, n + 5, n.saturating_sub(1)];
        self.choices[self.correct] = n;
    }
    pub fn reveal(&mut self, guests: [u8; 4]) {
        if self.revealed {
            return;
        }
        self.revealed = true;
        self.scores[0] += u8::from(self.host == Some(self.correct));
        for (score, vote) in self.scores[1..].iter_mut().zip(guests) {
            *score += u8::from(vote as usize == self.correct + 1)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rotations_and_restoration() {
        for seed in 0..100 {
            let mut board = Light::new(seed);
            assert_ne!(board.lit(), u16::MAX);
            let initial = board.pipes;
            for i in 0..16 {
                for _ in 0..i {
                    board.turn(i)
                }
            }
            let restored = Light::load(&board.save()).unwrap();
            assert_eq!(restored.pipes, board.pipes);
            for i in 0..16 {
                for _ in 0..(4 - i % 4) {
                    board.turn(i)
                }
            }
            assert_eq!(initial, board.pipes);
            assert_eq!(board.pipes.iter().map(|p| p.count_ones()).sum::<u32>(), 30);
        }
        assert!(Light::load(&json!([5, 1, [45]])).is_none());
    }
    #[test]
    fn two_players() {
        let mut g = Pairs::new(44);
        g.flip(0);
        g.flip(0);
        assert_eq!(g.score, [0; 2]);
        g.flip(g.cards.iter().position(|v| *v != g.cards[0]).unwrap());
        assert!(g.miss.is_some());
        g.flip(1);
        for n in 0..8 {
            for i in 0..16 {
                if g.cards[i] == n {
                    g.flip(i)
                }
            }
        }
        assert_eq!((g.score, g.seen), ([0, 8], u16::MAX));
    }
    #[test]
    fn quiz_answers_are_unique_and_do_not_underflow() {
        for seed in 0..1024 {
            let mut q = Quiz::new(seed);
            for _ in 0..8 {
                let mut choices = q.choices;
                choices.sort();
                assert!(choices.windows(2).all(|pair| pair[0] < pair[1]));
                assert!((1..=200).contains(&q.choices[q.correct]));
                q.next();
            }
        }
    }
    #[test]
    fn fair_courses_and_quiz() {
        let mut run = Run::new(42);
        run.running = true;
        for _ in 0..1000 {
            assert!(run.gates[5].abs_diff(run.lane) <= 1);
            run.lane = run.gates[5];
            run.tick(1100.);
        }
        assert!(!run.lost);
        let mut q = Quiz::new(42);
        for _ in 0..8 {
            let mut v = q.choices;
            v.sort();
            assert!(v.windows(2).all(|p| p[0] != p[1]));
            q.reveal([1 + q.correct as u8, 0, 0, 0]);
            q.reveal([1; 4]);
            assert_eq!(q.scores, [0, q.round, 0, 0, 0]);
            q.next();
        }
    }
}
