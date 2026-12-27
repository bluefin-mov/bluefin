//! Original Bluefin presentations of classic abstract rules, with generated boards.
use super::view::{MINT, MUTED, PANEL, WHITE, action, text};
use super::*;

pub(super) const TITLES: &[(&str, &str, &str)] = &[
    (
        "Harbor Lights",
        "Turn every harbor lamp on · Solo puzzle",
        "Turn every lamp on. Select flips a lamp and its immediate neighbors. Directions move the outline. Tap any lamp on touch screens. Select after solving advances to a new solvable round.",
    ),
    (
        "Signal Four",
        "Connect four counters · Play the computer or a friend",
        "Make a line of four across, down or diagonally. Left and Right choose a column. Select drops a counter. You are mint. Before the first move, press Down to choose Computer or Two players and Select to switch. Press Up to return to columns. Select after a result starts a new match.",
    ),
    (
        "Treasure Sweep",
        "Find safe harbor tiles · Solo deduction",
        "Reveal every safe tile. Numbers count neighboring reefs. The first reveal and its neighbors are safe. Select reveals a tile. Move below the bottom row and Select to switch between Reveal and Mark. Press Up to return to tiles. Mark flags suspected reefs. Directions move the outline. A reef ends the round.",
    ),
    (
        "Cargo Shift",
        "Put numbered cargo in order · Solo puzzle",
        "Arrange the numbers from 1 to 15, with the empty space at bottom right. Select a numbered tile beside the empty space to slide it. Directions move the outline. Tap tiles on touch screens. Every shuffle is solvable. Select after solving starts a new round.",
    ),
];

#[derive(Clone)]
struct Lamps {
    bits: u32,
    round: u32,
    moves: u32,
}
fn cross(i: usize) -> u32 {
    let mut bits = 1 << i;
    if i >= 5 {
        bits |= 1 << (i - 5);
    }
    if i < 20 {
        bits |= 1 << (i + 5);
    }
    if i % 5 > 0 {
        bits |= 1 << (i - 1);
    }
    if i % 5 < 4 {
        bits |= 1 << (i + 1);
    }
    bits
}
impl Lamps {
    const ALL: u32 = (1 << 25) - 1;
    fn new(round: u32) -> Self {
        let mut seed = round.wrapping_mul(7919).wrapping_add(31);
        let mut bits = Self::ALL;
        for _ in 0..(3 + round.min(12)) {
            bits ^= cross(boards::draw(&mut seed, 25) as usize);
        }
        if bits == Self::ALL {
            bits ^= cross(12);
        }
        Self {
            bits,
            round,
            moves: 0,
        }
    }
    fn play(&mut self, i: usize) {
        if i < 25 && self.bits != Self::ALL {
            self.bits ^= cross(i);
            self.moves += 1;
        }
    }
}

#[derive(Clone)]
struct Four {
    cells: [u8; 42],
    turn: u8,
    winner: u8,
    local: bool,
}
impl Four {
    fn new(local: bool) -> Self {
        Self {
            cells: [0; 42],
            turn: 1,
            winner: 0,
            local,
        }
    }
    fn place(&mut self, col: usize) -> bool {
        if col >= 7 || self.winner != 0 {
            return false;
        }
        let Some(row) = (0..6).rev().find(|&r| self.cells[r * 7 + col] == 0) else {
            return false;
        };
        self.cells[row * 7 + col] = self.turn;
        if self.line(self.turn) {
            self.winner = self.turn;
        } else if self.cells.iter().all(|&n| n != 0) {
            self.winner = 3;
        }
        self.turn = 3 - self.turn;
        true
    }
    fn line(&self, player: u8) -> bool {
        for y in 0..6i32 {
            for x in 0..7i32 {
                for (dx, dy) in [(1, 0), (0, 1), (1, 1), (-1, 1)] {
                    if (0..4).all(|n| {
                        let (xx, yy) = (x + n * dx, y + n * dy);
                        (0..7).contains(&xx)
                            && (0..6).contains(&yy)
                            && self.cells[(yy * 7 + xx) as usize] == player
                    }) {
                        return true;
                    }
                }
            }
        }
        false
    }
    fn cpu(&self) -> usize {
        let order = [3, 2, 4, 1, 5, 0, 6];
        for player in [2, 1] {
            for col in order {
                let mut trial = self.clone();
                trial.turn = player;
                if trial.place(col) && trial.winner == player {
                    return col;
                }
            }
        }
        // Avoid handing over an immediate win, and favor adjacent counters.
        order
            .into_iter()
            .filter(|&col| self.cells[col] == 0)
            .max_by_key(|&col| {
                let mut trial = self.clone();
                trial.turn = 2;
                trial.place(col);
                let threats = (0..7)
                    .filter(|&c| {
                        let mut t = trial.clone();
                        t.turn = 1;
                        t.place(c) && t.winner == 1
                    })
                    .count();
                let row = (0..6)
                    .rev()
                    .find(|&r| self.cells[r * 7 + col] == 0)
                    .unwrap();
                let friends = [col.checked_sub(1), (col < 6).then_some(col + 1)]
                    .into_iter()
                    .flatten()
                    .filter(|&c| self.cells[row * 7 + c] == 2)
                    .count();
                friends as i32 * 3 - threats as i32 * 100 - (col as i32 - 3).abs()
            })
            .unwrap_or(3)
    }
    fn play(&mut self, col: usize) {
        if self.place(col) && !self.local && self.winner == 0 {
            let c = self.cpu();
            self.place(c);
        }
    }
}

#[derive(Clone)]
struct Sweep {
    reefs: u64,
    seen: u64,
    flags: u64,
    ready: bool,
    lost: bool,
    mark: bool,
    seed: u32,
}
fn neighbors(i: usize) -> impl Iterator<Item = usize> {
    let (x, y) = ((i % 6) as i32, (i / 6) as i32);
    (-1..=1).flat_map(move |dy| {
        (-1..=1).filter_map(move |dx| {
            let (xx, yy) = (x + dx, y + dy);
            ((dx != 0 || dy != 0) && (0..6).contains(&xx) && (0..6).contains(&yy))
                .then_some((yy * 6 + xx) as usize)
        })
    })
}
impl Sweep {
    const ALL: u64 = (1u64 << 36) - 1;
    fn new(seed: u32) -> Self {
        Self {
            reefs: 0,
            seen: 0,
            flags: 0,
            ready: false,
            lost: false,
            mark: false,
            seed,
        }
    }
    fn count(&self, i: usize) -> u32 {
        neighbors(i).filter(|&n| self.reefs & (1 << n) != 0).count() as u32
    }
    fn won(&self) -> bool {
        self.ready && !self.lost && self.seen | self.reefs == Self::ALL
    }
    fn play(&mut self, i: usize) {
        if i >= 36 || self.lost || self.won() {
            return;
        }
        if self.mark {
            if self.seen & (1 << i) == 0 {
                self.flags ^= 1 << i;
            }
            return;
        }
        if self.flags & (1 << i) != 0 {
            return;
        }
        if !self.ready {
            let safe = neighbors(i).fold(1u64 << i, |a, n| a | (1 << n));
            while self.reefs.count_ones() < 7 {
                let b = 1u64 << boards::draw(&mut self.seed, 36);
                if safe & b == 0 {
                    self.reefs |= b;
                }
            }
            self.ready = true;
        }
        if self.reefs & (1 << i) != 0 {
            self.lost = true;
            return;
        }
        let mut todo = vec![i];
        while let Some(n) = todo.pop() {
            let bit = 1 << n;
            if self.seen & bit != 0 || self.flags & bit != 0 {
                continue;
            }
            self.seen |= bit;
            if self.count(n) == 0 {
                todo.extend(neighbors(n).filter(|&j| self.reefs & (1 << j) == 0));
            }
        }
    }
}

#[derive(Clone)]
struct Cargo {
    cells: [u8; 16],
    moves: u32,
    round: u32,
}
impl Cargo {
    fn solved(&self) -> bool {
        self.cells[..15]
            .iter()
            .enumerate()
            .all(|(i, &v)| v as usize == i + 1)
    }
    fn new(round: u32) -> Self {
        let mut s = Self {
            cells: std::array::from_fn(|i| ((i + 1) % 16) as u8),
            moves: 0,
            round,
        };
        let mut seed = round.wrapping_mul(173).wrapping_add(41);
        let mut last = 16;
        for _ in 0..(12 + round.min(20) * 3) {
            let empty = s.cells.iter().position(|&v| v == 0).unwrap();
            let choices: Vec<_> = (0..16)
                .filter(|&i| i != last && Self::beside(i, empty))
                .collect();
            let i = choices[boards::draw(&mut seed, choices.len() as u32) as usize];
            s.cells.swap(i, empty);
            last = empty;
        }
        if s.solved() {
            s.cells.swap(14, 15);
        }
        s
    }
    fn beside(a: usize, b: usize) -> bool {
        (a % 4).abs_diff(b % 4) + (a / 4).abs_diff(b / 4) == 1
    }
    fn play(&mut self, i: usize) {
        if i >= 16 || self.solved() {
            return;
        }
        let empty = self.cells.iter().position(|&v| v == 0).unwrap();
        if Self::beside(i, empty) {
            self.cells.swap(i, empty);
            self.moves += 1;
        }
    }
}

enum State {
    Lamps(Lamps),
    Four(Four),
    Sweep(Sweep),
    Cargo(Cargo),
}
pub(super) struct Extra {
    state: State,
    cursor: usize,
}
impl Extra {
    pub(super) fn new(index: usize) -> Self {
        Self {
            state: match index {
                0 => State::Lamps(Lamps::new(1)),
                1 => State::Four(Four::new(false)),
                2 => State::Sweep(Sweep::new(boards::seed())),
                _ => State::Cargo(Cargo::new(1)),
            },
            cursor: 0,
        }
    }
    pub(super) fn running(&self) -> bool {
        false
    }
    pub(super) fn tick(&mut self, _ms: f64) {}
    pub(super) fn key(&mut self, key: &str) {
        if key == "extra-mode" {
            match &mut self.state {
                State::Four(b) if b.cells.iter().all(|&n| n == 0) => b.local = !b.local,
                State::Sweep(b) if !b.lost && !b.won() => b.mark = !b.mark,
                _ => {}
            }
            return;
        }
        let (w, n) = match &self.state {
            State::Lamps(_) => (5, 25),
            State::Four(_) => (7, 7),
            State::Sweep(_) => (6, 36),
            State::Cargo(_) => (4, 16),
        };
        let chosen = key
            .strip_prefix("extra-cell-")
            .and_then(|s| s.parse::<usize>().ok())
            .filter(|&i| i < n);
        if let Some(i) = chosen {
            self.cursor = i;
        }
        let mode_available = match &self.state {
            State::Four(b) => b.cells.iter().all(|&v| v == 0),
            State::Sweep(b) => !b.lost && !b.won(),
            _ => false,
        };
        if self.cursor == n {
            if matches!(key, "enter" | "space") && mode_available {
                self.key("extra-mode");
                return;
            }
            if key == "up" || !mode_available {
                self.cursor = n.saturating_sub(w);
            }
            return;
        }
        if key == "down" && self.cursor + w >= n && mode_available {
            self.cursor = n;
            return;
        }
        let select = matches!(key, "enter" | "space") || chosen.is_some();
        if select {
            match &mut self.state {
                State::Lamps(b) if b.bits == Lamps::ALL => *b = Lamps::new(b.round + 1),
                State::Lamps(b) => b.play(self.cursor),
                State::Four(b) if b.winner != 0 => *b = Four::new(b.local),
                State::Four(b) => b.play(self.cursor),
                State::Sweep(b) if b.lost || b.won() => *b = Sweep::new(boards::seed()),
                State::Sweep(b) => b.play(self.cursor),
                State::Cargo(b) if b.solved() => *b = Cargo::new(b.round + 1),
                State::Cargo(b) => b.play(self.cursor),
            }
            return;
        }
        self.cursor = match key {
            "left" if self.cursor % w > 0 => self.cursor - 1,
            "right" if self.cursor % w < w - 1 => self.cursor + 1,
            "up" if self.cursor >= w => self.cursor - w,
            "down" if self.cursor + w < n => self.cursor + w,
            _ => self.cursor,
        };
    }
    pub(super) fn view(&self, width: f32, height: f32, cx: &mut Context<Bluefin>) -> gpui::Div {
        let (cols, rows, index, status) = match &self.state {
            State::Lamps(b) => (
                5,
                5,
                0,
                if b.bits == Lamps::ALL {
                    "Harbor lit! Select for the next round.".into()
                } else {
                    format!(
                        "Round {} · {} moves · {} / 25 lamps",
                        b.round,
                        b.moves,
                        b.bits.count_ones()
                    )
                },
            ),
            State::Four(b) => (
                7,
                6,
                1,
                match b.winner {
                    1 => "Mint wins! Select for another match.".into(),
                    2 => "Coral wins! Select for another match.".into(),
                    3 => "A draw! Select for another match.".into(),
                    _ => {
                        if b.local {
                            format!(
                                "{} to play · Two players",
                                if b.turn == 1 { "Mint" } else { "Coral" }
                            )
                        } else {
                            "Your turn · Playing the computer".into()
                        }
                    }
                },
            ),
            State::Sweep(b) => (
                6,
                6,
                2,
                if b.lost {
                    "Reef found! Select to try a new harbor.".into()
                } else if b.won() {
                    "All safe tiles found! Select for a new harbor.".into()
                } else {
                    format!(
                        "7 reefs · {} flags · {} mode",
                        b.flags.count_ones(),
                        if b.mark { "Mark" } else { "Reveal" }
                    )
                },
            ),
            State::Cargo(b) => (
                4,
                4,
                3,
                if b.solved() {
                    "Cargo sorted! Select for the next round.".into()
                } else {
                    format!("Round {} · {} moves", b.round, b.moves)
                },
            ),
        };
        let size = ((width - 36. - (cols - 1) as f32 * 3.) / cols as f32)
            .min((height - 154.).max(170.) / rows as f32)
            .min(72.)
            .max(22.);
        let mut grid = div().flex().flex_col().gap(px(3.)).flex_none();
        for y in 0..rows {
            let mut row = div().flex().gap(px(3.));
            for x in 0..cols {
                let i = y * cols + x;
                let (label, fill, ink) = match &self.state {
                    State::Lamps(b) => {
                        if b.bits & (1 << i) != 0 {
                            ("●".into(), 0x166553, 0xf9e3a6)
                        } else {
                            ("○".into(), PANEL, MUTED)
                        }
                    }
                    State::Four(b) => {
                        let v = b.cells[i];
                        (
                            if v == 0 { "·" } else { "●" }.into(),
                            PANEL,
                            match v {
                                1 => MINT,
                                2 => 0xffa28e,
                                _ => MUTED,
                            },
                        )
                    }
                    State::Sweep(b) => {
                        if b.lost && b.reefs & (1 << i) != 0 {
                            ("!".into(), 0x7c3446, WHITE)
                        } else if b.flags & (1 << i) != 0 {
                            ("F".into(), 0x584733, 0xffdd8b)
                        } else if b.seen & (1 << i) != 0 {
                            let n = b.count(i);
                            (
                                if n == 0 { "·".into() } else { n.to_string() },
                                0x21495a,
                                if n > 0 { WHITE } else { MUTED },
                            )
                        } else {
                            ("?".into(), PANEL, MUTED)
                        }
                    }
                    State::Cargo(b) => {
                        if b.cells[i] == 0 {
                            (String::new(), 0x0a2133, MUTED)
                        } else {
                            (
                                b.cells[i].to_string(),
                                if b.cells[i] as usize == i + 1 {
                                    0x166553
                                } else {
                                    PANEL
                                },
                                WHITE,
                            )
                        }
                    }
                };
                let focus = if index == 1 {
                    x == self.cursor
                } else {
                    i == self.cursor
                };
                let target = if index == 1 { x } else { i };
                row = row.child(
                    div()
                        .id(("extra-cell", i))
                        .size(px(size - 3.))
                        .flex_none()
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(px(7.))
                        .bg(rgb(fill))
                        .text_color(rgb(ink))
                        .text_size(px(size * 0.43))
                        .font_weight(FontWeight::SEMIBOLD)
                        .border_2()
                        .border_color(if focus { rgb(WHITE) } else { rgba(0) })
                        .cursor_pointer()
                        .hover(|d| d.border_color(rgb(MINT)))
                        .child(label)
                        .on_click(cx.listener(move |app, _, _, cx| {
                            app.game_key(&format!("extra-cell-{target}"), cx)
                        })),
                );
            }
            grid = grid.child(row);
        }
        let mut page = div()
            .flex()
            .flex_col()
            .items_center()
            .gap_2()
            .w_full()
            .child(text(status, 16., MINT))
            .child(grid);
        if let State::Four(b) = &self.state {
            if b.cells.iter().all(|&n| n == 0) {
                page = page.child(action(
                    "extra-mode",
                    if b.local {
                        "Two players · Switch to computer"
                    } else {
                        "Computer · Switch to two players"
                    },
                    self.cursor == if index == 1 { 7 } else { 36 },
                    "extra-mode",
                    cx,
                ));
            }
        }
        if let State::Sweep(b) = &self.state {
            if !b.lost && !b.won() {
                page = page.child(action(
                    "extra-mode",
                    if b.mark {
                        "Marking · Switch to reveal"
                    } else {
                        "Revealing · Switch to mark"
                    },
                    self.cursor == if index == 1 { 7 } else { 36 },
                    "extra-mode",
                    cx,
                ));
            }
        }
        page.child(
            text(
                [
                    "Select a lamp to flip it and its neighbors. Light them all.",
                    "Choose a column and drop a counter. Make a line of four.",
                    "Numbers count nearby reefs. Reveal every safe tile.",
                    "Slide a tile into the gap. Sort 1 to 15 with the gap last.",
                ][index],
                if width < 500. { 14. } else { 16. },
                MUTED,
            )
            .max_w(px((width - 42.).clamp(210., 470.)))
            .text_center(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn remote_reaches_modes_and_pointer_cells_work() {
        let mut four = Extra::new(1);
        four.key("down");
        assert_eq!(four.cursor, 7);
        four.key("enter");
        assert!(matches!(four.state, State::Four(Four { local: true, .. })));
        four.key("up");
        four.key("extra-cell-3");
        if let State::Four(b) = &four.state {
            assert_eq!(b.cells[38], 1);
            assert_eq!(b.turn, 2);
        }
        four.key("extra-cell-500");
        assert_eq!(four.cursor, 3);
        let mut sweep = Extra::new(2);
        for _ in 0..6 {
            sweep.key("down");
        }
        assert_eq!(sweep.cursor, 36);
        sweep.key("enter");
        sweep.key("up");
        sweep.key("enter");
        if let State::Sweep(b) = &sweep.state {
            assert!(b.mark);
            assert_eq!(b.flags, 1 << 30);
            assert!(!b.ready);
        }
    }
    #[test]
    fn computer_matches_finish_and_safe_sweep_can_lose() {
        for first in 0..7 {
            let mut b = Four::new(false);
            b.play(first);
            for _ in 0..42 {
                if b.winner != 0 {
                    break;
                }
                let c = (0..7).find(|&i| b.cells[i] == 0).unwrap();
                b.play(c);
            }
            assert_ne!(b.winner, 0);
        }
        let mut b = Sweep::new(1);
        b.play(0);
        let reef = (0..36).find(|&i| b.reefs & (1 << i) != 0).unwrap();
        b.play(reef);
        assert!(b.lost);
        let old = b.seen;
        b.play(35);
        assert_eq!(old, b.seen);
    }
    #[test]
    fn lamp_crosses_are_reversible_and_new_rounds_unsolved() {
        for round in 1..40 {
            let mut b = Lamps::new(round);
            assert_ne!(b.bits, Lamps::ALL);
            let before = b.bits;
            b.bits ^= cross(12);
            b.bits ^= cross(12);
            assert_eq!(b.bits, before);
            assert_eq!(cross(0).count_ones(), 3);
            assert_eq!(cross(12).count_ones(), 5);
        }
    }
    #[test]
    fn four_detects_lines_blocks_threats_and_refuses_full_columns() {
        let mut b = Four::new(true);
        for c in [0, 1, 0, 1, 0, 2, 0] {
            assert!(b.place(c));
        }
        assert_eq!(b.winner, 1);
        assert!(!b.place(3));
        let mut b = Four::new(true);
        for c in [0, 6, 1, 6, 2] {
            b.place(c);
        }
        assert_eq!(b.cpu(), 3);
        let mut b = Four::new(true);
        for _ in 0..6 {
            assert!(b.place(0));
        }
        assert!(!b.place(0));
        let mut b = Four::new(true);
        for c in [0, 0, 1, 1, 2, 2, 3] {
            b.place(c);
        }
        assert_eq!(b.winner, 1);
    }
    #[test]
    fn sweep_opening_is_safe_flags_protect_and_all_safe_tiles_win() {
        for start in 0..36 {
            let mut b = Sweep::new(start as u32 + 1);
            b.play(start);
            assert!(!b.lost);
            assert_eq!(b.count(start), 0);
            assert_eq!(b.reefs.count_ones(), 7);
            let reef = (0..36).find(|&i| b.reefs & (1 << i) != 0).unwrap();
            b.mark = true;
            b.play(reef);
            b.mark = false;
            b.play(reef);
            assert!(!b.lost);
            for i in 0..36 {
                if b.reefs & (1 << i) == 0 {
                    b.play(i);
                }
            }
            assert!(b.won());
        }
    }
    #[test]
    fn cargo_shuffle_preserves_tiles_and_legal_moves() {
        for round in 1..40 {
            let mut b = Cargo::new(round);
            assert!(!b.solved());
            let mut sorted = b.cells;
            sorted.sort();
            assert_eq!(sorted, std::array::from_fn(|i| i as u8));
            let empty = b.cells.iter().position(|&v| v == 0).unwrap();
            let neighbor = (0..16).find(|&i| Cargo::beside(i, empty)).unwrap();
            let before = b.cells;
            b.play(neighbor);
            assert_eq!(b.cells[neighbor], 0);
            assert_eq!(b.moves, 1);
            b.play(empty);
            assert_eq!(b.cells, before);
        }
    }
}
