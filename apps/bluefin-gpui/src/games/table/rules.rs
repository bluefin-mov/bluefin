// Original Bluefin board game state. Chess legality comes from cozy-chess.
use cozy_chess::{Board, Color, GameStatus, Move, Piece, Square};
pub struct Chess {
    pub board: Board,
    pub selected: Option<usize>,
    pub promotion: Option<(usize, usize)>,
    pub promotion_choice: usize,
    pub message: String,
    pub ended: bool,
    history: Vec<u64>,
}
pub fn square(i: usize) -> Square {
    Square::ALL[i ^ 56]
}
pub fn index(s: Square) -> usize {
    (s as usize) ^ 56
}
impl Chess {
    pub fn new() -> Self {
        let board = Board::default();
        let hash = board.hash();
        Self {
            board,
            selected: None,
            promotion: None,
            promotion_choice: 0,
            message: String::new(),
            ended: false,
            history: vec![hash],
        }
    }
    pub fn side(&self) -> usize {
        usize::from(self.board.side_to_move() == Color::Black)
    }
    pub fn moves(&self, from: usize) -> Vec<Move> {
        let mut out = vec![];
        self.board.generate_moves(|moves| {
            out.extend(moves.into_iter().filter(|m| m.from == square(from)));
            false
        });
        out
    }
    pub fn target(&self, m: Move) -> usize {
        if self.board.piece_on(m.from) == Some(Piece::King)
            && self.board.color_on(m.to) == Some(self.board.side_to_move())
        {
            let row = index(m.from) / 8;
            row * 8
                + if m.to as usize > m.from as usize {
                    6
                } else {
                    2
                }
        } else {
            index(m.to)
        }
    }
    pub fn select(&mut self, i: usize) -> bool {
        if self.ended {
            return false;
        }
        if let Some(from) = self.selected {
            let moves: Vec<_> = self
                .moves(from)
                .into_iter()
                .filter(|m| self.target(*m) == i)
                .collect();
            if moves.iter().any(|m| m.promotion.is_some()) {
                self.promotion = Some((from, i));
                self.promotion_choice = 0;
                return false;
            }
            if let Some(m) = moves.first() {
                return self.apply(*m);
            }
        }
        self.selected =
            (self.board.color_on(square(i)) == Some(self.board.side_to_move())).then_some(i);
        self.message = if self.selected.is_some() {
            "Choose a highlighted destination".into()
        } else {
            "Select one of your pieces".into()
        };
        false
    }
    pub fn promote(&mut self) -> bool {
        let Some((from, to)) = self.promotion else {
            return false;
        };
        let piece =
            [Piece::Queen, Piece::Rook, Piece::Bishop, Piece::Knight][self.promotion_choice];
        let mv = self
            .moves(from)
            .into_iter()
            .find(|m| self.target(*m) == to && m.promotion == Some(piece));
        self.promotion = None;
        mv.is_some_and(|m| self.apply(m))
    }
    fn apply(&mut self, m: Move) -> bool {
        if self.board.try_play(m).is_err() {
            return false;
        }
        self.selected = None;
        self.history.push(self.board.hash());
        self.ended = self.board.status() != GameStatus::Ongoing;
        self.message = match self.board.status() {
            GameStatus::Won => "Checkmate".into(),
            GameStatus::Drawn => "Draw".into(),
            GameStatus::Ongoing => {
                if self.board.checkers().is_empty() {
                    String::new()
                } else {
                    "Check".into()
                }
            }
        };
        if !self.ended
            && self
                .history
                .iter()
                .filter(|h| **h == self.board.hash())
                .count()
                >= 3
        {
            self.ended = true;
            self.message = "Draw by repetition".into()
        }
        // Dead positions with only kings, or one minor piece.
        if !self.ended
            && self.board.occupied().len() <= 3
            && (self.board.pieces(Piece::Pawn)
                | self.board.pieces(Piece::Rook)
                | self.board.pieces(Piece::Queen))
            .is_empty()
        {
            self.ended = true;
            self.message = "Draw by insufficient material".into()
        }
        true
    }
}
pub struct Checkers {
    pub cells: [i8; 64],
    pub side: usize,
    pub selected: Option<usize>,
    pub forced: Option<usize>,
    pub message: String,
    pub ended: bool,
    quiet: u16,
    history: Vec<([i8; 64], usize)>,
}
impl Checkers {
    pub fn new() -> Self {
        let mut cells = [0; 64];
        for (i, c) in cells.iter_mut().enumerate() {
            if (i / 8 + i % 8) % 2 == 1 {
                if i / 8 < 3 {
                    *c = -1
                } else if i / 8 > 4 {
                    *c = 1
                }
            }
        }
        Self {
            cells,
            side: 0,
            selected: None,
            forced: None,
            message: String::new(),
            ended: false,
            quiet: 0,
            history: vec![(cells, 0)],
        }
    }
    fn own(&self, v: i8) -> bool {
        v != 0 && (v < 0) == (self.side == 1)
    }
    fn jumps(&self, i: usize) -> Vec<(usize, usize)> {
        let mut out = vec![];
        let v = self.cells[i];
        if !self.own(v) {
            return out;
        }
        for dy in [-1, 1] {
            if v.abs() == 1 && dy != if self.side == 0 { -1 } else { 1 } {
                continue;
            }
            for dx in [-1, 1] {
                let (x, y) = (i as i32 % 8, i as i32 / 8);
                let (a, b) = (x + dx * 2, y + dy * 2);
                if (0..8).contains(&a) && (0..8).contains(&b) {
                    let mid = ((y + dy) * 8 + x + dx) as usize;
                    let to = (b * 8 + a) as usize;
                    if self.cells[to] == 0 && self.cells[mid] != 0 && !self.own(self.cells[mid]) {
                        out.push((to, mid))
                    }
                }
            }
        }
        out
    }
    pub fn moves(&self, i: usize) -> Vec<usize> {
        if self.ended || !self.own(self.cells[i]) || self.forced.is_some_and(|f| f != i) {
            return vec![];
        }
        let captures = self.forced.is_some() || (0..64).any(|n| !self.jumps(n).is_empty());
        if captures {
            return self.jumps(i).into_iter().map(|(to, _)| to).collect();
        }
        let mut out = vec![];
        for dy in [-1, 1] {
            if self.cells[i].abs() == 1 && dy != if self.side == 0 { -1 } else { 1 } {
                continue;
            }
            for dx in [-1, 1] {
                let (x, y) = (i as i32 % 8 + dx, i as i32 / 8 + dy);
                if (0..8).contains(&x) && (0..8).contains(&y) {
                    let n = (y * 8 + x) as usize;
                    if self.cells[n] == 0 {
                        out.push(n)
                    }
                }
            }
        }
        out
    }
    pub fn select(&mut self, i: usize) -> bool {
        if self.ended {
            return false;
        }
        if let Some(from) = self.selected {
            if self.moves(from).contains(&i) {
                let jump = self.jumps(from).into_iter().find(|(to, _)| *to == i);
                let v = self.cells[from];
                self.cells[from] = 0;
                self.cells[i] = v;
                if let Some((_, mid)) = jump {
                    self.cells[mid] = 0
                }
                let crowned = v.abs() == 1 && (i / 8 == 0 || i / 8 == 7);
                if crowned {
                    self.cells[i] *= 2
                }
                self.quiet = if jump.is_some() || v.abs() == 1 {
                    0
                } else {
                    self.quiet + 1
                };
                if jump.is_some() && !crowned && !self.jumps(i).is_empty() {
                    self.forced = Some(i);
                    self.selected = Some(i);
                    self.message = "Continue the capture with this piece".into();
                    return false;
                }
                self.side ^= 1;
                self.forced = None;
                self.selected = None;
                self.ended = !(0..64).any(|n| !self.moves(n).is_empty());
                self.message = if self.ended {
                    format!("{} wins", if self.side == 0 { "Coral" } else { "Mint" })
                } else {
                    String::new()
                };
                self.history.push((self.cells, self.side));
                if !self.ended
                    && (self.quiet >= 80
                        || self
                            .history
                            .iter()
                            .filter(|p| **p == (self.cells, self.side))
                            .count()
                            >= 3)
                {
                    self.ended = true;
                    self.message = "Draw".into()
                }
                return true;
            }
        }
        if self.forced.is_none() {
            self.selected = (!self.moves(i).is_empty()).then_some(i)
        }
        false
    }
}
pub struct Siege {
    pub cells: [i8; 36],
    pub side: usize,
    pub selected: Option<usize>,
    pub message: String,
    pub ended: bool,
    pub turns: u16,
}
impl Siege {
    pub fn new(mut seed: u64) -> Self {
        let mut cells = [0; 36];
        for side in 0..2 {
            let mut units = [1, 2, 2, 2, 3, 3, 3, 4, 4, 4, 5, 5];
            for i in (1..12).rev() {
                seed ^= seed << 13;
                seed ^= seed >> 7;
                seed ^= seed << 17;
                units.swap(i, seed as usize % (i + 1))
            }
            for i in 0..12 {
                cells[if side == 0 { 24 + i } else { i }] =
                    units[i] * if side == 0 { 1 } else { -1 }
            }
        }
        Self {
            cells,
            side: 0,
            selected: None,
            message: "Protect your beacon. Scouts beat admirals.".into(),
            ended: false,
            turns: 0,
        }
    }
    pub fn own(&self, v: i8) -> bool {
        v != 0 && (v < 0) == (self.side == 1)
    }
    pub fn moves(&self, i: usize) -> Vec<usize> {
        if self.ended || !self.own(self.cells[i]) || self.cells[i].abs() == 1 {
            return vec![];
        }
        let mut out = vec![];
        for (dx, dy) in [(0, 1), (0, -1), (1, 0), (-1, 0)] {
            let (x, y) = (i as i32 % 6 + dx, i as i32 / 6 + dy);
            if (0..6).contains(&x) && (0..6).contains(&y) {
                let n = (y * 6 + x) as usize;
                if !self.own(self.cells[n]) && !matches!(n, 14 | 21) {
                    out.push(n)
                }
            }
        }
        out
    }
    pub fn select(&mut self, i: usize) -> bool {
        if self.ended {
            return false;
        }
        if let Some(from) = self.selected {
            if self.moves(from).contains(&i) {
                let (a, b) = (self.cells[from], self.cells[i]);
                self.cells[from] = 0;
                if b == 0 {
                    self.cells[i] = a;
                    self.message = "Choose your next move".into()
                } else {
                    let (x, y) = (a.abs(), b.abs());
                    if y == 1 {
                        self.cells[i] = a;
                        self.ended = true;
                        self.message = format!(
                            "{} captured the beacon",
                            if self.side == 0 { "Mint" } else { "Coral" }
                        )
                    } else {
                        let win = (x == 2 && y == 5) || (x > y && !(x == 5 && y == 2));
                        self.cells[i] = if x == y {
                            0
                        } else if win {
                            a
                        } else {
                            b
                        };
                        self.message = format!(
                            "{} met {}. {}",
                            unit(x),
                            unit(y),
                            if x == y {
                                "Both lost"
                            } else if win {
                                "Attacker won"
                            } else {
                                "Defender won"
                            }
                        );
                    }
                }
                self.selected = None;
                self.side ^= 1;
                self.turns += 1;
                if !self.ended && !(0..36).any(|n| !self.moves(n).is_empty()) {
                    self.ended = true;
                    self.message = format!(
                        "{} wins. Opponent has no moves",
                        if self.side == 0 { "Coral" } else { "Mint" }
                    )
                }
                if !self.ended && self.turns >= 300 {
                    self.ended = true;
                    self.message = "Draw after 300 moves".into()
                }
                return true;
            }
        }
        self.selected = (!self.moves(i).is_empty()).then_some(i);
        false
    }
}
pub fn unit(n: i8) -> &'static str {
    match n {
        1 => "Beacon",
        2 => "Scout",
        3 => "Cutter",
        4 => "Frigate",
        _ => "Admiral",
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn chess_fools_mate_and_rejects_illegal_moves() {
        let mut g = Chess::new();
        g.select(52);
        assert!(!g.select(20));
        assert_eq!(g.side(), 0);
        for (a, b) in [(53, 45), (12, 28), (54, 38), (3, 39)] {
            g.select(a);
            assert!(g.select(b))
        }
        assert!(g.ended);
        assert_eq!(g.message, "Checkmate");
        assert!(!g.select(60));
    }
    #[test]
    fn chess_draw_by_repetition() {
        let mut g = Chess::new();
        for _ in 0..2 {
            for (a, b) in [(62, 45), (6, 21), (45, 62), (21, 6)] {
                g.select(a);
                assert!(g.select(b))
            }
        }
        assert!(g.ended);
        assert_eq!(g.message, "Draw by repetition");
    }
    #[test]
    fn checkers_men_do_not_move_backwards() {
        let mut g = Checkers::new();
        g.cells = [0; 64];
        g.cells[35] = 1;
        g.cells[1] = -1;
        assert_eq!(g.moves(35), vec![26, 28]);
        g.cells[35] = 2;
        assert_eq!(g.moves(35), vec![26, 28, 42, 44]);
    }
    #[test]
    fn siege_reveals_objective_capture_and_keeps_reefs_blocked() {
        let mut g = Siege::new(41);
        g.cells = [0; 36];
        g.cells[8] = 2;
        g.cells[0] = 1;
        g.cells[2] = -1;
        g.cells[3] = -3;
        assert!(!g.moves(8).contains(&14));
        g.select(8);
        assert!(g.select(2));
        assert!(g.ended);
        assert!(g.message.contains("captured the beacon"));
    }
    #[test]
    fn chess_opening_and_en_passant() {
        let mut g = Chess::new();
        for (a, b) in [(52, 36), (8, 16), (36, 28), (11, 27), (28, 19)] {
            g.select(a);
            assert!(g.select(b))
        }
        assert_eq!(g.board.piece_on(square(27)), None);
        assert_eq!(g.board.piece_on(square(19)), Some(Piece::Pawn))
    }
    #[test]
    fn chess_castles_and_promotes() {
        let mut g = Chess::new();
        g.board = "r3k2r/8/8/8/8/8/8/R3K2R w KQkq - 0 1".parse().unwrap();
        g.select(60);
        assert!(g.select(62));
        assert_eq!(g.board.piece_on(square(61)), Some(Piece::Rook));
        g.board = "7k/P7/8/8/8/8/8/7K w - - 0 1".parse().unwrap();
        g.ended = false;
        g.select(8);
        assert!(!g.select(0));
        assert!(g.promotion.is_some());
        g.promotion_choice = 3;
        assert!(g.promote());
        assert_eq!(g.board.piece_on(square(0)), Some(Piece::Knight))
    }
    #[test]
    fn checkers_forced_capture_and_chain() {
        let mut g = Checkers::new();
        g.cells = [0; 64];
        g.cells[42] = 1;
        g.cells[35] = -1;
        g.cells[21] = -1;
        g.cells[56] = 1;
        assert!(g.moves(56).is_empty());
        g.select(42);
        assert!(!g.select(28));
        assert_eq!(g.forced, Some(28));
        assert!(g.select(14));
        assert_eq!(g.cells[35], 0);
        assert_eq!(g.cells[21], 0);
        assert_eq!(g.side, 1)
    }
    #[test]
    fn checkers_crown_ends_capture() {
        let mut g = Checkers::new();
        g.cells = [0; 64];
        g.cells[17] = 1;
        g.cells[10] = -1;
        g.select(17);
        assert!(g.select(3));
        assert_eq!(g.cells[3], 2);
        assert!(g.forced.is_none())
    }
    #[test]
    fn siege_beacon_and_scout() {
        let mut g = Siege::new(49);
        g.cells = [0; 36];
        g.cells[24] = 2;
        g.cells[18] = -5;
        g.cells[0] = -1;
        g.select(24);
        assert!(g.select(18));
        assert_eq!(g.cells[18], 2);
        assert_eq!(g.side, 1);
        assert!(g.ended)
    }
}
