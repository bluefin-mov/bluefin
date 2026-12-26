//! Bluefin tabletop games with local pass-and-play and optional Connect partners.
//! Chess rules use cozy-chess 0.3.4, MIT, copyright 2021 analog-hors.
//! Full upstream license is shipped in table/COZY-CHESS-LICENSE-MIT.
use super::view::{MINT, MUTED, PANEL, WHITE, text};
use super::*;
mod rules;
use cozy_chess::{Color, Piece};
use rules::{Checkers, Chess, Siege};
enum Board {
    Chess(Chess),
    Checkers(Checkers),
    Siege(Siege),
}
pub(super) struct Table {
    board: Board,
    curtain: bool,
    remote: bool,
}
impl Table {
    pub(super) fn new(kind: usize, seed: u64) -> Self {
        Self {
            board: match kind {
                0 => Board::Chess(Chess::new()),
                1 => Board::Checkers(Checkers::new()),
                _ => Board::Siege(Siege::new(seed)),
            },
            curtain: kind >= 2,
            remote: false,
        }
    }
    pub(super) fn set_remote(&mut self, remote: bool) {
        self.remote = remote;
        if remote {
            self.curtain = false
        }
    }
    pub(super) fn remote_board(&self) -> Option<([u8; 64], bool)> {
        let mut cells = [b'.'; 64];
        match &self.board {
            Board::Chess(g) => {
                for (i, c) in cells.iter_mut().enumerate() {
                    if let Some(p) = g.board.piece_on(rules::square(i)) {
                        let ch = match p {
                            Piece::Pawn => b'p',
                            Piece::Knight => b'n',
                            Piece::Bishop => b'b',
                            Piece::Rook => b'r',
                            Piece::Queen => b'q',
                            Piece::King => b'k',
                        };
                        *c = if g.board.color_on(rules::square(i)) == Some(Color::White) {
                            ch.to_ascii_uppercase()
                        } else {
                            ch
                        }
                    }
                }
                Some((cells, g.side() == 1 && !g.ended))
            }
            Board::Checkers(g) => {
                for (i, c) in cells.iter_mut().enumerate() {
                    let p = g.cells[i];
                    *c = match p {
                        1 => b'C',
                        2 => b'K',
                        -1 => b'c',
                        -2 => b'k',
                        _ => b'.',
                    }
                }
                Some((cells, g.side == 1 && !g.ended))
            }
            _ => None,
        }
    }
    fn size(&self) -> usize {
        if matches!(self.board, Board::Siege(_)) {
            6
        } else {
            8
        }
    }
    fn side(&self) -> usize {
        match &self.board {
            Board::Chess(g) => g.side(),
            Board::Checkers(g) => g.side,
            Board::Siege(g) => g.side,
        }
    }
    pub(super) fn finished(&self) -> bool {
        self.ended()
    }
    pub(super) fn promotion_pending(&self) -> bool {
        matches!(&self.board,Board::Chess(g) if g.promotion.is_some())
    }
    pub(super) fn selection(&self) -> Option<usize> {
        match &self.board {
            Board::Chess(g) => g.selected,
            Board::Checkers(g) => g.selected,
            Board::Siege(g) => g.selected,
        }
    }
    fn ended(&self) -> bool {
        match &self.board {
            Board::Chess(g) => g.ended,
            Board::Checkers(g) => g.ended,
            Board::Siege(g) => g.ended,
        }
    }
    pub(super) fn key(&mut self, key: &str, cursor: &mut usize) {
        if self.curtain {
            if matches!(key, "enter" | "space") {
                self.curtain = false
            }
            return;
        }
        if let Board::Chess(g) = &mut self.board {
            if g.promotion.is_some() {
                match key {
                    "left" | "up" => g.promotion_choice = (g.promotion_choice + 3) % 4,
                    "right" | "down" => g.promotion_choice = (g.promotion_choice + 1) % 4,
                    "enter" | "space" => {
                        g.promote();
                        self.curtain = false
                    }
                    "q" | "r" | "b" | "n" => {
                        g.promotion_choice =
                            ["q", "r", "b", "n"].iter().position(|s| *s == key).unwrap();
                        g.promote();
                        self.curtain = false
                    }
                    _ => {}
                }
                return;
            }
        }
        let n = self.size();
        *cursor = (*cursor).min(n * n - 1);
        let x = *cursor % n;
        let y = *cursor / n;
        match key {
            "up" if y > 0 => *cursor -= n,
            "down" if y + 1 < n => *cursor += n,
            "left" if x > 0 => *cursor -= 1,
            "right" if x + 1 < n => *cursor += 1,
            "enter" | "space" => {
                let next = match &mut self.board {
                    Board::Chess(g) => g.select(*cursor),
                    Board::Checkers(g) => g.select(*cursor),
                    Board::Siege(g) => g.select(*cursor),
                };
                if next && !self.ended() {
                    self.curtain = !self.remote && matches!(self.board, Board::Siege(_))
                }
            }
            _ => {}
        }
    }
    pub(super) fn view(
        &self,
        width: f32,
        height: f32,
        cursor: usize,
        cx: &mut Context<Bluefin>,
    ) -> gpui::Div {
        let n = self.size();
        let title = match &self.board {
            Board::Chess(_) => "Chess",
            Board::Checkers(_) => "Checkers",
            Board::Siege(_) => "Signal Siege",
        };
        let side = self.side();
        let player = match &self.board {
            Board::Chess(_) => {
                if side == 0 {
                    "White"
                } else {
                    "Black"
                }
            }
            _ => {
                if side == 0 {
                    "Mint"
                } else {
                    "Coral"
                }
            }
        };
        let color = if side == 0 { MINT } else { 0xffaf81 };
        let mut page = div()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap_2()
            .w_full()
            .min_h_0();
        if self.curtain {
            return page
                .child(text(title, 30., WHITE))
                .child(text(format!("Pass the controls to {player}"), 24., color))
                .child(text(
                    if matches!(self.board, Board::Siege(_)) {
                        "Other player, look away before continuing."
                    } else {
                        "Two people take turns on this screen."
                    },
                    16.,
                    MUTED,
                ))
                .child(
                    div()
                        .id("table-ready")
                        .px_6()
                        .py_3()
                        .rounded_full()
                        .bg(rgb(MINT))
                        .cursor_pointer()
                        .child(text("Ready to play", 20., NAVY))
                        .on_click(cx.listener(|app, _, _, cx| app.game_key("enter", cx))),
                );
        }
        if let Board::Chess(g) = &self.board {
            if g.promotion.is_some() {
                let mut choices = div().flex().gap_2();
                for (i, label) in ["Queen", "Rook", "Bishop", "Knight"]
                    .into_iter()
                    .enumerate()
                {
                    choices = choices.child(
                        div()
                            .id(("promotion", i))
                            .p_3()
                            .rounded(px(10.))
                            .bg(rgb(if i == g.promotion_choice { MINT } else { PANEL }))
                            .cursor_pointer()
                            .child(text(
                                label,
                                18.,
                                if i == g.promotion_choice { NAVY } else { WHITE },
                            ))
                            .on_click(cx.listener(move |app, _, _, cx| {
                                app.game_key(["q", "r", "b", "n"][i], cx)
                            })),
                    );
                }
                return page
                    .child(text("Promote your pawn", 24., WHITE))
                    .child(choices)
                    .child(text("Choose Queen, Rook, Bishop or Knight", 15., MUTED));
            }
        }
        let message = match &self.board {
            Board::Chess(g) => &g.message,
            Board::Checkers(g) => &g.message,
            Board::Siege(g) => &g.message,
        };
        let status = if self.ended() {
            match &self.board {
                Board::Chess(g) if g.board.status() == cozy_chess::GameStatus::Won => format!(
                    "{} wins by checkmate",
                    if side == 0 { "Black" } else { "White" }
                ),
                _ => message.clone(),
            }
        } else {
            format!("{player} to move")
        };
        page = page.child(text(status, 22., color));
        if !message.is_empty() && !self.ended() {
            page = page.child(text(message.clone(), 14., MUTED))
        }
        let s = ((width - 40.) / n as f32)
            .min((height - 176.) / n as f32)
            .min(76.)
            .max(21.);
        let selected = match &self.board {
            Board::Chess(g) => g.selected,
            Board::Checkers(g) => g.selected,
            Board::Siege(g) => g.selected,
        };
        let destinations = selected
            .map(|i| match &self.board {
                Board::Chess(g) => g.moves(i).iter().map(|m| g.target(*m)).collect(),
                Board::Checkers(g) => g.moves(i),
                Board::Siege(g) => g.moves(i),
            })
            .unwrap_or_default();
        let mut grid = div().flex().flex_col().flex_none();
        for y in 0..n {
            let mut row = div().flex().flex_none();
            for x in 0..n {
                let i = y * n + x;
                let reef = n == 6 && matches!(i, 14 | 21);
                let mut cell = div()
                    .id(("table-cell", i))
                    .relative()
                    .flex_none()
                    .size(px(s))
                    .flex()
                    .items_center()
                    .justify_center()
                    .border_2()
                    .border_color(rgb(if i == cursor {
                        WHITE
                    } else if selected == Some(i) {
                        0xf8da7f
                    } else {
                        if (x + y) % 2 == 0 { 0x2e4a65 } else { 0x143047 }
                    }))
                    .bg(rgb(if reef {
                        0x386c81
                    } else if selected == Some(i) {
                        0x426149
                    } else if destinations.contains(&i) {
                        0x25675e
                    } else if (x + y) % 2 == 0 {
                        0x2e4a65
                    } else {
                        0x143047
                    }))
                    .cursor_pointer()
                    .on_click(cx.listener(move |app, _, _, cx| {
                        app.games.cursor = i;
                        app.game_key("enter", cx)
                    }));
                match &self.board {
                    Board::Chess(g) => {
                        if let Some(piece) = g.board.piece_on(rules::square(i)) {
                            let white = g.board.color_on(rules::square(i)) == Some(Color::White);
                            cell = cell.child(chess_piece(
                                piece,
                                s * 0.78,
                                if white { 0xe5f5ed } else { 0xffb58c },
                            ));
                        }
                    }
                    Board::Checkers(g) => {
                        let p = g.cells[i];
                        if p != 0 {
                            cell = cell.child(
                                div()
                                    .size(px(s * 0.68))
                                    .rounded_full()
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .border_2()
                                    .border_color(rgb(WHITE))
                                    .bg(rgb(if p > 0 { MINT } else { 0xffaf81 }))
                                    .when(p.abs() == 2, |d| d.child(text("K", s * 0.38, NAVY))),
                            );
                        }
                    }
                    Board::Siege(g) => {
                        let p = g.cells[i];
                        if reef {
                            cell = cell.child(text("~", s * 0.52, 0xa8dae2))
                        } else if p != 0 {
                            let own = g.own(p);
                            let label = if own || g.ended {
                                match p.abs() {
                                    1 => "B",
                                    2 => "1",
                                    3 => "2",
                                    4 => "3",
                                    _ => "4",
                                }
                            } else {
                                "?"
                            };
                            cell = cell.child(
                                div()
                                    .size(px(s * 0.73))
                                    .rounded(px(8.))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .bg(rgb(if p > 0 { MINT } else { 0xffaf81 }))
                                    .child(text(label, s * 0.42, NAVY)),
                            );
                        }
                    }
                }
                if destinations.contains(&i) {
                    cell = cell.child(
                        div()
                            .absolute()
                            .bottom(px(3.))
                            .right(px(3.))
                            .size(px(6.))
                            .rounded_full()
                            .bg(rgb(MINT)),
                    )
                }
                row = row.child(cell);
            }
            grid = grid.child(row)
        }
        page = page.child(grid);
        let help = if self.ended() {
            "Menu → Restart to play again"
        } else {
            match &self.board {
                Board::Chess(_) => {
                    "Select a piece, then a highlighted square. Castling uses the king's destination."
                }
                Board::Checkers(_) => {
                    "Captures are required. Keep jumping with the same piece. Kings move both ways."
                }
                Board::Siege(_) => {
                    "B beacon · 1 scout · 2 cutter · 3 frigate · 4 admiral. Higher wins, scout beats admiral."
                }
            }
        };
        page.child(
            div()
                .max_w(px((s * n as f32).max(280.)))
                .child(text(help, 13., MUTED)),
        )
    }
}
fn chess_piece(piece: Piece, size: f32, color: u32) -> gpui::Div {
    // Original geometric silhouettes. No glyph or third-party artwork.
    let art = match piece {
        Piece::Pawn => {
            r#"<circle cx="24" cy="13" r="7"/><path d="M20 23h8l4 14H16zM12 39h24v5H12z"/>"#
        }
        Piece::Rook => {
            r#"<path d="M10 6h7v7h5V6h5v7h5V6h6v13l-6 4v14H16V23l-6-4zM11 39h26v5H11z"/>"#
        }
        Piece::Knight => {
            r##"<path d="M14 37l5-12-8 3-3-6L22 7l8 2 7 16-3 12zM10 39h28v5H10z"/><circle cx="23" cy="16" r="2" fill="#143047"/>"##
        }
        Piece::Bishop => {
            r##"<path d="M24 4c-15 11-11 17-3 23l-5 10h16l-5-10c8-6 12-12-3-23zM11 39h26v5H11z"/><path d="M28 10l-7 9" fill="none" stroke="#143047" stroke-width="3"/>"##
        }
        Piece::Queen => {
            r#"<path d="M8 13l8 8 8-14 8 14 8-8-7 23H15zM10 39h28v5H10z"/><circle cx="8" cy="10" r="3"/><circle cx="24" cy="5" r="3"/><circle cx="40" cy="10" r="3"/>"#
        }
        Piece::King => {
            r#"<path d="M21 3h6v6h6v5h-6v7h-6v-7h-6V9h6zM13 24h22l-4 13H17zM10 39h28v5H10z"/>"#
        }
    };
    let svg = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 48 48" fill="black">{art}</svg>"#
    );
    div().size(px(size)).child(
        gpui::svg()
            .data(svg.as_bytes())
            .size_full()
            .text_color(rgb(color)),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn public_boards_start_immediately_and_private_game_hides_the_next_side() {
        let mut chess = Table::new(0, 12);
        let mut cursor = 52;
        assert!(!chess.curtain);
        chess.key("enter", &mut cursor);
        assert_eq!(chess.selection(), Some(52));
        cursor = 36;
        chess.key("enter", &mut cursor);
        assert!(!chess.curtain);
        assert!(chess.remote_board().unwrap().1);
        let checkers = Table::new(1, 12);
        assert!(!checkers.curtain);
        let mut siege = Table::new(2, 12);
        assert!(siege.curtain);
        siege.key("enter", &mut cursor);
        assert!(!siege.curtain);
        let from = match &siege.board {
            Board::Siege(g) => (0..36).find(|i| !g.moves(*i).is_empty()).unwrap(),
            _ => unreachable!(),
        };
        let to = match &siege.board {
            Board::Siege(g) => g.moves(from)[0],
            _ => unreachable!(),
        };
        cursor = from;
        siege.key("enter", &mut cursor);
        cursor = to;
        siege.key("enter", &mut cursor);
        assert!(siege.curtain);
        assert!(siege.remote_board().is_none());
    }
    #[test]
    fn remote_boards_use_host_white_and_guest_black() {
        let mut g = Table::new(0, 3);
        g.set_remote(true);
        let (cells, guest) = g.remote_board().unwrap();
        assert!(!guest);
        assert_eq!(cells[0], b'r');
        assert_eq!(cells[60], b'K');
        let mut cursor = 52;
        g.key("enter", &mut cursor);
        cursor = 36;
        g.key("enter", &mut cursor);
        let (cells, guest) = g.remote_board().unwrap();
        assert!(guest);
        assert_eq!(cells[36], b'P');
        assert_eq!(cells[52], b'.');
        assert!(!g.curtain);
    }
}
