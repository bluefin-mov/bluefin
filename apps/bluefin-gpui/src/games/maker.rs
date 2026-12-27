//! A bounded data-only puzzle format and its editor. Levels contain no executable code.
use super::view::{MINT, MUTED, PANEL, WHITE, action, text};
use super::*;
const SIDE: usize = 8;
const CELLS: usize = SIDE * SIDE;
const LIMIT: usize = 4096;
const TYPES: [u8; 5] = [b'.', b'#', b'*', b'S', b'E'];

pub(super) struct Maker {
    title: String,
    cells: [u8; CELLS],
    focus: usize,
    cursor: usize,
    edit: bool,
    player: usize,
    collected: u64,
    moves: u32,
    won: bool,
    tool: usize,
    undo: Vec<[u8; CELLS]>,
    redo: Vec<[u8; CELLS]>,
}
impl Maker {
    pub(super) fn new() -> Self {
        let rows = [
            "S..#...*", ".#.#.#..", ".#...#..", ".###.#.#", "...*.#..", ".#.###..", ".#......",
            "*.....#E",
        ];
        let mut cells = [b'.'; CELLS];
        for (y, row) in rows.iter().enumerate() {
            cells[y * SIDE..(y + 1) * SIDE].copy_from_slice(row.as_bytes());
        }
        Self {
            title: "My lighthouse maze".into(),
            cells,
            focus: 0,
            cursor: 0,
            edit: true,
            player: 0,
            collected: 0,
            moves: 0,
            won: false,
            tool: 1,
            undo: Vec::new(),
            redo: Vec::new(),
        }
    }
    pub(super) fn parse(bytes: &[u8]) -> Option<Self> {
        let board = Self::draft(bytes)?;
        board.valid().then_some(board)
    }
    /// Drafts may be unfinished. They are never played without validation.
    pub(super) fn draft(bytes: &[u8]) -> Option<Self> {
        if bytes.len() > LIMIT {
            return None;
        }
        let value: Value = serde_json::from_slice(bytes).ok()?;
        let obj = value.as_object()?;
        if obj.len() != 4
            || !obj
                .keys()
                .all(|k| ["version", "kind", "title", "rows"].contains(&k.as_str()))
            || value["version"].as_u64()? != 1
            || value["kind"].as_str()? != "bluefin-maze"
        {
            return None;
        }
        let title = value["title"].as_str()?;
        if title.trim().is_empty()
            || title.chars().count() > 48
            || title.chars().any(|c| {
                c.is_control() || matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
            })
        {
            return None;
        }
        let rows = value["rows"].as_array()?;
        if rows.len() != SIDE {
            return None;
        }
        let mut cells = [b'.'; CELLS];
        for (y, row) in rows.iter().enumerate() {
            let row = row.as_str()?.as_bytes();
            if row.len() != SIDE || !row.iter().all(|c| TYPES.contains(c)) {
                return None;
            }
            cells[y * SIDE..(y + 1) * SIDE].copy_from_slice(row);
        }
        Some(Self {
            title: title.into(),
            cells,
            ..Self::new()
        })
    }
    pub(super) fn encode(&self) -> String {
        let rows: Vec<_> = self
            .cells
            .chunks(SIDE)
            .map(|r| String::from_utf8(r.to_vec()).unwrap())
            .collect();
        json!({"version":1,"kind":"bluefin-maze","title":self.title,"rows":rows}).to_string()
    }
    pub(super) fn solvable(&self) -> bool {
        self.valid()
    }
    pub(super) fn title(&self) -> &str {
        &self.title
    }
    pub(super) fn play(&mut self) {
        self.test();
    }
    pub(super) fn editing(&self) -> bool {
        self.edit
    }
    pub(super) fn valid(&self) -> bool {
        self.problem().is_none()
    }
    fn problem(&self) -> Option<&'static str> {
        if self.cells.iter().filter(|&&c| c == b'S').count() != 1
            || self.cells.iter().filter(|&&c| c == b'E').count() != 1
        {
            return Some("Place exactly one Start and one Exit.");
        }
        if !self.cells.contains(&b'*') {
            return Some("Add at least one gem to collect.");
        }
        let start = self.cells.iter().position(|&c| c == b'S').unwrap();
        let mut seen = 1u64 << start;
        let mut todo = vec![start];
        while let Some(i) = todo.pop() {
            for d in 0..4 {
                if let Some(j) = neighbor(i, d)
                    && self.cells[j] != b'#'
                    && seen & (1u64 << j) == 0
                {
                    seen |= 1u64 << j;
                    todo.push(j);
                }
            }
        }
        if self
            .cells
            .iter()
            .enumerate()
            .any(|(i, &c)| matches!(c, b'*' | b'E') && seen & (1u64 << i) == 0)
        {
            Some("Open a path from Start to every gem and the Exit.")
        } else {
            None
        }
    }
    fn remember(&mut self) {
        if self.undo.len() == 64 {
            self.undo.remove(0);
        }
        self.undo.push(self.cells);
        self.redo.clear();
    }
    fn set_tile(&mut self, next: u8) {
        if self.focus >= CELLS || self.cells[self.focus] == next {
            return;
        }
        self.remember();
        if matches!(next, b'S' | b'E') {
            for c in &mut self.cells {
                if *c == next {
                    *c = b'.';
                }
            }
        }
        self.cells[self.focus] = next;
    }
    // Cycle is also available to callers that provide a single editing key.
    fn paint(&mut self) {
        if self.focus < CELLS {
            let old = self.cells[self.focus];
            self.set_tile(TYPES[(TYPES.iter().position(|&c| c == old).unwrap() + 1) % TYPES.len()]);
        }
    }
    fn undo(&mut self, redo: bool) {
        let (from, to) = if redo {
            (&mut self.redo, &mut self.undo)
        } else {
            (&mut self.undo, &mut self.redo)
        };
        if let Some(cells) = from.pop() {
            to.push(self.cells);
            self.cells = cells;
        }
    }
    fn toolbar_action(&mut self) -> &'static str {
        match self.focus {
            64..=68 => {
                self.tool = self.focus - 64;
                ""
            }
            69 => "maker-test",
            70 => "maker-save",
            71 => "maker-export",
            72 => "maker-undo",
            73 => "maker-redo",
            74 => "maker-new",
            _ => "",
        }
    }
    pub(super) fn selected_action(&self) -> Option<&'static str> {
        if !self.edit {
            return None;
        }
        match self.focus {
            70 => Some("maker-save"),
            71 => Some(if cfg!(target_os = "tvos") {
                "how-to"
            } else {
                "maker-export"
            }),
            _ => None,
        }
    }
    fn test(&mut self) {
        if !self.valid() {
            self.edit = true;
            self.focus = 69;
            return;
        }
        self.edit = false;
        self.player = self.cells.iter().position(|&c| c == b'S').unwrap();
        self.collected = 0;
        self.moves = 0;
        self.won = false;
    }
    fn remaining(&self) -> usize {
        self.cells
            .iter()
            .enumerate()
            .filter(|(i, c)| **c == b'*' && self.collected & (1u64 << i) == 0)
            .count()
    }
    fn walk(&mut self, d: usize) {
        if self.won {
            return;
        }
        if let Some(j) = neighbor(self.player, d)
            && self.cells[j] != b'#'
        {
            self.player = j;
            self.moves = self.moves.saturating_add(1);
            if self.cells[j] == b'*' {
                self.collected |= 1u64 << j;
            }
            self.won = self.cells[j] == b'E' && self.remaining() == 0;
        }
    }
    pub(super) fn key(&mut self, key: &str) {
        if key == "maker-toggle" {
            if self.edit {
                self.test();
            } else {
                self.edit = true;
                self.focus = self.player;
            }
            return;
        }
        if key == "maker-test" {
            self.test();
            return;
        }
        if key == "maker-edit" {
            self.edit = true;
            self.focus = self.player;
            return;
        }
        if self.edit && matches!(key, "maker-undo" | "maker-redo" | "u" | "r") {
            self.undo(matches!(key, "maker-redo" | "r"));
            return;
        }
        if self.edit && key == "maker-new" {
            let example = Self::new().cells;
            if self.cells != example {
                self.remember();
                self.cells = example;
            }
            return;
        }
        if self.edit {
            if let Some(tool) = key
                .strip_prefix("maker-tool-")
                .and_then(|s| s.parse::<usize>().ok())
                .filter(|&i| i < TYPES.len())
            {
                self.tool = tool;
                return;
            }
        }
        if key == "maker-cycle" {
            if !self.edit {
                return;
            }
            self.focus = self.cursor;
            self.paint();
            return;
        }
        if let Some(i) = key
            .strip_prefix("maker-cell-")
            .and_then(|s| s.parse::<usize>().ok())
            .filter(|&i| i < CELLS)
        {
            if self.edit {
                self.focus = i;
                self.cursor = i;
                self.set_tile(TYPES[self.tool]);
            } else if let Some(d) = (0..4).find(|&d| neighbor(self.player, d) == Some(i)) {
                self.walk(d);
            }
            return;
        }
        let dir = ["up", "down", "left", "right"]
            .iter()
            .position(|&s| s == key);
        if self.edit {
            if let Some(d) = dir {
                if self.focus >= CELLS {
                    let (first, count) = if self.focus < 69 {
                        (64, 5)
                    } else if self.focus < 72 {
                        (69, 3)
                    } else {
                        (72, 3)
                    };
                    self.focus = match d {
                        0 if first == 64 => 56 + self.cursor % 8,
                        0 => {
                            if first == 72 {
                                69 + self.focus - first
                            } else {
                                64 + self.tool
                            }
                        }
                        1 if first == 64 => 69,
                        1 if first == 69 => 72 + self.focus - first,
                        2 => first + (self.focus - first + count - 1) % count,
                        3 => first + (self.focus - first + 1) % count,
                        _ => self.focus,
                    };
                } else if d == 1 && self.focus >= 56 {
                    self.focus = 64 + self.tool;
                } else {
                    self.focus = neighbor(self.focus, d).unwrap_or(self.focus);
                }
                if self.focus < CELLS {
                    self.cursor = self.focus;
                }
            } else if matches!(key, "enter" | "space") {
                if self.focus < CELLS {
                    self.set_tile(TYPES[self.tool]);
                } else {
                    let action = self.toolbar_action();
                    if !action.is_empty() {
                        self.key(action);
                    }
                }
            }
        } else if let Some(d) = dir {
            self.walk(d);
        } else if matches!(key, "enter" | "space") {
            if self.won {
                self.edit = true;
                self.focus = 64;
            } else {
                self.test();
            }
        }
    }
    pub(super) fn view(&self, width: f32, height: f32, cx: &mut Context<Bluefin>) -> gpui::Div {
        let compact = self.edit && width < 500. && height < 540.;
        let reserve = if self.edit {
            if compact { 210. } else { 310. }
        } else {
            220.
        };
        let board = (width - 24.).min(height - reserve).min(440.).max(128.);
        let cell = board / SIDE as f32;
        let status = if self.edit {
            self.problem().map(str::to_owned).unwrap_or_else(|| {
                if compact {
                    "Ready to play"
                } else {
                    "Ready to play. Collect every gem, then reach E."
                }
                .into()
            })
        } else if self.won {
            format!(
                "Maze complete in {} moves! Select to edit again.",
                self.moves
            )
        } else {
            format!(
                "{} gems left   ·   {} moves   ·   Walk to the Exit after collecting all gems",
                self.remaining(),
                self.moves
            )
        };
        let mut grid = div()
            .flex()
            .flex_col()
            .flex_none()
            .rounded(px(8.))
            .overflow_hidden();
        for y in 0..SIDE {
            let mut row = div().flex().flex_none();
            for x in 0..SIDE {
                let i = y * SIDE + x;
                let c = self.cells[i];
                let mut label = match c {
                    b'#' => "",
                    b'*' => "◆",
                    b'S' => "S",
                    b'E' => "E",
                    _ => "",
                };
                if !self.edit && c == b'*' && self.collected & (1u64 << i) != 0 {
                    label = "";
                }
                if !self.edit && self.player == i {
                    label = "●";
                }
                let selected = self.edit && self.focus == i;
                row = row.child(
                    div()
                        .id(("maker-cell", i))
                        .w(px(cell))
                        .h(px(cell))
                        .flex_none()
                        .flex()
                        .items_center()
                        .justify_center()
                        .bg(rgb(if c == b'#' {
                            0x37516a
                        } else if selected {
                            0x2b6580
                        } else {
                            0x102638
                        }))
                        .border_2()
                        .border_color(rgb(if selected { MINT } else { PANEL }))
                        .text_color(rgb(if !self.edit && self.player == i {
                            MINT
                        } else if c == b'*' {
                            0xffd77b
                        } else {
                            WHITE
                        }))
                        .text_size(px((cell * 0.46).min(25.)))
                        .cursor_pointer()
                        .child(label)
                        .on_click(cx.listener(move |app, _, _, cx| {
                            app.game_key(&format!("maker-cell-{i}"), cx)
                        })),
                );
            }
            grid = grid.child(row);
        }
        let mut controls = div().flex().flex_col().gap_2().items_center();
        if self.edit {
            for actions in [
                [
                    (69, "maker-play", "Play test", "maker-test"),
                    (70, "maker-save", "Save", "maker-save"),
                    (71, "maker-share", "Share", "maker-export"),
                ],
                [
                    (72, "maker-undo", "Undo", "maker-undo"),
                    (73, "maker-redo", "Redo", "maker-redo"),
                    (74, "maker-example", "Example", "maker-new"),
                ],
            ] {
                let mut row = div().flex().gap_2().items_center();
                for (i, id, label, key) in actions {
                    let (label, key) = if i == 71 && cfg!(target_os = "tvos") {
                        ("Help", "how-to")
                    } else {
                        (label, key)
                    };
                    let enabled = match i {
                        72 => !self.undo.is_empty(),
                        73 => !self.redo.is_empty(),
                        _ => true,
                    };
                    row = row.child(
                        action(id, label, self.focus == i, key, cx).opacity(if enabled {
                            1.
                        } else {
                            0.45
                        }),
                    );
                }
                controls = controls.child(row);
            }
        } else {
            controls = controls.child(
                div()
                    .flex()
                    .gap_2()
                    .child(action("maker-edit", "Edit", self.won, "maker-edit", cx))
                    .child(action("maker-retry", "Restart", false, "maker-test", cx)),
            );
        }
        let mut palette = div().flex().gap(px(4.)).items_center();
        for (i, label) in ["Floor", "Wall", "Gem", "Start", "Exit"]
            .into_iter()
            .enumerate()
        {
            palette = palette.child(
                div()
                    .id(("maker-tool", i))
                    .w(px(((width - 32.) / 5.).min(82.)))
                    .h(px(44.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(8.))
                    .border_2()
                    .border_color(rgb(if self.focus == 64 + i {
                        WHITE
                    } else if self.tool == i {
                        MINT
                    } else {
                        PANEL
                    }))
                    .bg(rgb(if self.tool == i { 0x176b60 } else { PANEL }))
                    .text_color(rgb(WHITE))
                    .text_size(px(14.))
                    .cursor_pointer()
                    .child(label)
                    .on_click(cx.listener(move |app, _, _, cx| {
                        app.game_key(&format!("maker-tool-{i}"), cx)
                    })),
            );
        }
        let mut result = div()
            .w(px(width.max(160.)))
            .flex()
            .flex_col()
            .items_center()
            .gap_2()
            .when(!compact, |d| {
                d.child(
                    text(self.title.clone(), 18., WHITE)
                        .w(px(board))
                        .text_center(),
                )
            })
            .when(self.edit, |d| d.child(palette))
            .child(grid)
            .when(!compact, |d| {
                d.child(text("S Start   E Exit   ◆ Gem", 12., MUTED))
            })
            .child(
                text(
                    status,
                    13.,
                    if self.edit && !self.valid() {
                        0xffc18c
                    } else {
                        MINT
                    },
                )
                .w(px((width - 32.).min(480.)))
                .text_center(),
            )
            .child(controls);
        if self.edit && !compact {
            result = result.child(
                text(
                    format!(
                        "Paint {} · Tap a square or move and Select",
                        ["floor", "walls", "gems", "Start", "Exit"][self.tool]
                    ),
                    12.,
                    MUTED,
                )
                .w(px((width - 24.).min(480.)))
                .text_center(),
            );
        } else if !self.edit {
            result = result.child(
                div()
                    .flex()
                    .gap_2()
                    .child(action("maker-left", "←", false, "left", cx))
                    .child(action("maker-up", "↑", false, "up", cx))
                    .child(action("maker-down", "↓", false, "down", cx))
                    .child(action("maker-right", "→", false, "right", cx)),
            );
        }
        result
    }
}
fn neighbor(i: usize, d: usize) -> Option<usize> {
    match d {
        0 if i >= SIDE => Some(i - SIDE),
        1 if i < CELLS - SIDE => Some(i + SIDE),
        2 if i % SIDE > 0 => Some(i - 1),
        3 if i % SIDE < SIDE - 1 => Some(i + 1),
        _ => None,
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sample_is_solvable_and_round_trips_without_progress() {
        let mut m = Maker::new();
        assert!(m.valid());
        m.test();
        assert!(!m.editing());
        m.walk(3);
        let b = Maker::parse(m.encode().as_bytes()).unwrap();
        assert!(b.editing());
        assert_eq!(b.cells, m.cells);
        assert_eq!(b.moves, 0);
    }
    #[test]
    fn unreachable_gem_is_rejected_and_draft_survives() {
        let mut m = Maker::new();
        m.cells = [b'#'; 64];
        m.cells[0] = b'S';
        m.cells[1] = b'E';
        m.cells[63] = b'*';
        assert!(!m.valid());
        assert!(Maker::parse(m.encode().as_bytes()).is_none());
        assert!(Maker::draft(m.encode().as_bytes()).is_some());
        m.test();
        assert!(m.editing());
    }
    #[test]
    fn move_collect_exit_and_retry() {
        let mut m = Maker::new();
        m.cells = [b'#'; 64];
        m.cells[0] = b'S';
        m.cells[1] = b'*';
        m.cells[2] = b'E';
        m.test();
        m.key("left");
        assert_eq!(m.moves, 0);
        m.key("right");
        assert_eq!(m.remaining(), 0);
        m.key("right");
        assert!(m.won);
        m.key("left");
        assert_eq!(m.player, 2);
        m.key("maker-test");
        assert!(!m.won);
        assert_eq!(m.remaining(), 1);
        assert_eq!(m.player, 0);
    }
    #[test]
    fn remote_toolbar_and_unique_markers() {
        let mut m = Maker::new();
        m.focus = 56;
        m.key("down");
        assert_eq!(m.focus, 65);
        m.key("down");
        assert_eq!(m.focus, 69);
        m.key("enter");
        assert!(!m.edit);
        m.key("maker-edit");
        m.focus = 2;
        m.paint();
        m.paint();
        m.paint();
        assert_eq!(m.cells[2], b'S');
        assert_eq!(m.cells.iter().filter(|&&c| c == b'S').count(), 1);
    }
    #[test]
    fn painting_is_idempotent_and_moving_markers_is_undoable() {
        let mut m = Maker::new();
        let original = m.cells;
        m.key("maker-tool-3");
        m.key("maker-cell-2");
        assert_eq!(m.cells[2], b'S');
        assert_eq!(m.cells[0], b'.');
        assert_eq!(m.undo.len(), 1);
        m.key("maker-cell-2");
        assert_eq!(m.undo.len(), 1);
        m.key("maker-undo");
        assert_eq!(m.cells, original);
        m.key("maker-redo");
        assert_eq!(m.cells[2], b'S');
        m.key("maker-undo");
        m.key("maker-tool-2");
        m.key("maker-cell-2");
        assert!(m.redo.is_empty());
        assert_eq!(m.cells[2], b'*');
    }
    #[test]
    fn every_toolbar_action_is_reachable_and_returns_to_the_board() {
        let mut m = Maker::new();
        m.focus = 56;
        m.key("down");
        assert_eq!(m.focus, 65);
        m.key("right");
        m.key("enter");
        assert_eq!(m.tool, 2);
        m.key("down");
        assert_eq!(m.focus, 69);
        m.key("right");
        assert_eq!(m.selected_action(), Some("maker-save"));
        m.key("right");
        assert_eq!(
            m.selected_action(),
            Some(if cfg!(target_os = "tvos") {
                "how-to"
            } else {
                "maker-export"
            })
        );
        m.key("down");
        assert_eq!(m.focus, 74);
        m.key("up");
        assert_eq!(m.focus, 71);
        m.key("up");
        assert_eq!(m.focus, 66);
        m.key("up");
        assert_eq!(m.focus, 56);
    }
    #[test]
    fn history_stays_bounded_and_example_can_be_undone() {
        let mut m = Maker::new();
        for i in 0..200 {
            m.focus = 2;
            m.tool = i % 3;
            m.set_tile(TYPES[m.tool]);
        }
        assert!(m.undo.len() <= 64);
        let modified = m.cells;
        m.key("maker-new");
        assert_eq!(m.cells, Maker::new().cells);
        m.key("maker-undo");
        assert_eq!(m.cells, modified);
        for _ in 0..200 {
            m.key("maker-undo");
        }
        assert!(m.redo.len() <= 64);
        for _ in 0..200 {
            m.key("maker-redo");
        }
        assert_eq!(m.cells, Maker::new().cells);
        assert!(m.undo.len() <= 64);
    }
    #[test]
    fn file_boundary_rejects_unknown_fields_invalid_dimensions_and_code() {
        let m = Maker::new();
        let mut v: Value = serde_json::from_str(&m.encode()).unwrap();
        v["script"] = json!("alert(1)");
        assert!(Maker::parse(v.to_string().as_bytes()).is_none());
        v.as_object_mut().unwrap().remove("script");
        v["rows"][0] = json!("........x");
        assert!(Maker::parse(v.to_string().as_bytes()).is_none());
        assert!(Maker::parse(&vec![b' '; 4097]).is_none());
        for i in 0..64 {
            assert!(neighbor(i, 2).is_none_or(|j| i / 8 == j / 8));
            assert!(neighbor(i, 3).is_none_or(|j| i / 8 == j / 8));
        }
    }
}

impl Games {
    pub(super) fn add_level(&mut self, i: usize, name: &str, data: String) {
        self.rows.push(tile(
            &format!("maze-{i}"),
            &format!("{name} · {}", i + 1),
            "Collect every gem, then find the exit. Open to play or edit.",
        ));
        self.personal.push(Personal::Level(data));
    }
    pub(super) fn save_level(&mut self) {
        let Some(Play::Maker(m)) = &self.play else {
            return;
        };
        if !m.solvable() {
            return;
        }
        let data = m.encode();
        let name = m.title().to_owned();
        if self.levels.contains(&data) {
            self.notice = "This maze is already saved in My games.".into();
        } else if self.levels.len() >= 24 || self.personal.len() >= 5000 {
            self.notice = "Library full. You can keep up to 24 mazes here.".into();
        } else {
            let i = self.levels.len();
            self.levels.push(data.clone());
            if let Some(index) = self
                .personal
                .iter()
                .position(|g| matches!(g,Personal::Level(d) if d==&data))
            {
                self.sources.pin(index);
            } else {
                self.add_level(i, &name, data);
            }
            self.notice = "Saved in My games on this device.".into();
            self.persist();
        }
        self.pause = Some(0);
    }
}

#[cfg(target_family = "wasm")]
#[wasm_bindgen::prelude::wasm_bindgen(module = "/game-controls.js")]
extern "C" {
    fn exportMaze(data: &str) -> bool;
}
impl Bluefin {
    pub(super) fn game_option(&mut self, i: usize, cx: &mut Context<Self>) {
        #[cfg(not(target_os = "tvos"))]
        if self.games.options().get(i) == Some(&"Export level")
            && let Some(Play::Maker(m)) = &self.games.play
            && m.solvable()
        {
            let data = m.encode();
            self.games.pause = Some(0);
            #[cfg(target_family = "wasm")]
            {
                self.games.notice = if exportMaze(&data) {
                    "Export requested. Import the .bluefin-level file in My games."
                } else {
                    "Export unavailable here. Use Save in My games."
                }
                .into();
            }
            #[cfg(not(target_family = "wasm"))]
            {
                let Some(ticket) = self.games.access.begin(true) else {
                    return;
                };
                let dialog =
                    cx.prompt_for_new_path(std::path::Path::new("."), Some("maze.bluefin-level"));
                cx.spawn(async move |this, cx| {
                    let chosen = dialog.await;
                    let Ok(Some(write_ticket)) = this.update(cx, |app, _| {
                        let active = app.shelf == Shelf::Games
                            && matches!(app.games.play, Some(Play::Maker(_)));
                        if !app.games.access.complete(ticket, active)
                            || !matches!(chosen, Ok(Ok(Some(_))))
                        {
                            return None;
                        }
                        app.games.access.begin(active)
                    }) else {
                        return;
                    };
                    let Ok(Ok(Some(mut path))) = chosen else {
                        return;
                    };
                    path.set_extension("bluefin-level");
                    let result = cx
                        .background_executor()
                        .spawn(async move {
                            use std::io::Write;
                            std::fs::OpenOptions::new()
                                .create_new(true)
                                .write(true)
                                .open(path)
                                .and_then(|mut file| file.write_all(data.as_bytes()))
                        })
                        .await;
                    let _ = this.update(cx, |app, cx| {
                        let active = app.shelf == Shelf::Games
                            && matches!(app.games.play, Some(Play::Maker(_)));
                        if !app.games.access.complete(write_ticket, active) {
                            return;
                        }
                        app.games.notice = if result.is_ok() {
                            "Level exported. Import it from My games."
                        } else {
                            "Could not export. Choose a new filename in a writable folder."
                        }
                        .into();
                        cx.notify();
                    });
                })
                .detach();
            }
            return;
        }
        self.games.pause_action(i);
    }
}
