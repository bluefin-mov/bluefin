use super::*;

const MINT: u32 = 0x85f2cc;
const WHITE: u32 = 0xf3f8ff;
const MUTED: u32 = 0xb5c9de;
const PANEL: u32 = 0x16334b;
const COLORS: [u32; 8] = [
    MINT, 0xffaf81, 0xb4a5ff, 0x84d9ff, 0xf8da7f, 0xff99c7, 0xb7ea87, 0xf4f6ff,
];

fn text(label: impl Into<gpui::SharedString>, size: f32, color: u32) -> gpui::Div {
    div()
        .text_size(px(size))
        .line_height(px(size * 1.3))
        .text_color(rgb(color))
        .child(label.into())
}
fn action(
    id: &'static str,
    label: impl Into<gpui::SharedString>,
    primary: bool,
    key: &'static str,
    cx: &mut Context<Bluefin>,
) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .px_4()
        .h(px(44.))
        .rounded_full()
        .font_weight(FontWeight::SEMIBOLD)
        .text_size(px(16.))
        .text_color(rgb(if primary { NAVY } else { WHITE }))
        .bg(rgb(if primary { MINT } else { PANEL }))
        .cursor_pointer()
        .hover(|d| d.opacity(0.82))
        .child(label.into())
        .on_click(cx.listener(move |app, _, _, cx| app.game_key(key, cx)))
}
fn cover(index: usize, s: f32) -> gpui::Div {
    let (start, end, art) = match index {
        0 => (
            0x006961,
            0x103553,
            "M0 12h22v20h20V0M0 44h22v20M42 32h22M42 45v19M15 32h14M22 25v14",
        ),
        1 => (
            0x943462,
            0x43246b,
            "M10 13h19v31H10zM35 20h19v31H35zM15 28l5-6 5 6-5 6zM40 35l5-6 5 6-5 6z",
        ),
        2 => (
            0x6048b2,
            0x152965,
            "M10 18h18M19 9v18M38 11l16 16M54 11L38 27M10 45h18M38 40h16M38 50h16",
        ),
        3 => (
            0x0e689f,
            0x142664,
            "M7 8l-7 46M57 8l7 46M17 12h12M45 12h5M13 24h7M36 24h17M23 54l9-18 9 18-9-3z",
        ),
        _ => (
            0x485978,
            0x172943,
            "M9 10h46v36H9zM21 54h22M32 46v8M16 27h12M22 21v12M39 31h1M47 24h1",
        ),
    };
    let svg = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64"><path d="{art}" stroke="black" stroke-width="3" fill="none" stroke-linecap="round" stroke-linejoin="round"/></svg>"#
    );
    div()
        .flex_none()
        .size(px(s))
        .rounded(px(s * 0.2))
        .overflow_hidden()
        .bg(linear_gradient(
            145.,
            linear_color_stop(rgb(start), 0.),
            linear_color_stop(rgb(end), 1.),
        ))
        .child(
            gpui::svg()
                .data(svg.as_bytes())
                .size_full()
                .text_color(rgb(COLORS[index.min(4)])),
        )
}
fn pipe(size: f32, bits: u8, lit: bool, source: bool) -> gpui::Div {
    let color = if lit { MINT } else { 0x7393ac };
    let w = (size * 0.085).max(4.);
    let half = size * 0.5;
    let mut tile = div().relative().size(px(size));
    for (i, (x, y, dx, dy)) in [
        (half - w / 2., 0., w, half),
        (half - w / 2., half, w, half),
        (0., half - w / 2., half, w),
        (half, half - w / 2., half, w),
    ]
    .into_iter()
    .enumerate()
    {
        if bits & (1 << i) != 0 {
            tile = tile.child(
                div()
                    .absolute()
                    .left(px(x))
                    .top(px(y))
                    .w(px(dx))
                    .h(px(dy))
                    .bg(rgb(color)),
            );
        }
    }
    let radius = if source { w * 1.8 } else { w };
    tile.child(
        div()
            .absolute()
            .left(px(half - radius))
            .top(px(half - radius))
            .size(px(radius * 2.))
            .rounded_full()
            .bg(rgb(if source { 0xffd781 } else { color })),
    )
}
impl Bluefin {
    pub(crate) fn games_page(
        &self,
        width: f32,
        insets: Option<(gpui::Pixels, gpui::Pixels)>,
        ink: u32,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let g = &self.games;
        let wide = width > 660.;
        let touch = search_input::touch_first();
        let primary = if self.television {
            "Remote"
        } else if touch {
            "Touch"
        } else {
            "Keyboard"
        };
        let controls = if g.pad.status & 128 != 0 {
            format!("{primary}  +  Controller connected")
        } else if self.television {
            "Remote ready  ·  Pair a controller in Settings".into()
        } else {
            format!("{primary}  ·  Press a gamepad button to connect")
        };
        let secondary = if ink == NAVY { 0x405470 } else { MUTED };
        let mut header = div().flex().flex_col().gap_1().flex_none().px_1().py_2();
        if !self.browse_header() {
            header = header.child(
                text("Games", if wide { 34. } else { 26. }, ink).font_weight(FontWeight::BOLD),
            )
        }
        header = header.child(text(controls, 15., secondary));
        if g.sharing() {
            header = header.child(text(
                "Screen shared  ·  Use the controls here. Turn-based games work best.",
                15.,
                secondary,
            ))
        }
        if !g.notice.is_empty() {
            header = header.child(text(g.notice.clone(), 15., secondary))
        }
        let mut page = div()
            .id("games")
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .min_w_0()
            .gap_2()
            .px_2()
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .when_some(insets, |d, (a, b)| d.pt(a).pb(b))
            .child(header);
        let n = g.rows.len();
        for i in 0..=g.last_row() {
            let selected = !cfg!(target_os = "tvos") && !self.in_menu && self.selected == i;
            let mut row = div()
                .id(("game", i))
                .flex()
                .items_center()
                .flex_none()
                .gap_3()
                .p_3()
                .rounded(px(18.))
                .border_2()
                .border_color(if selected {
                    rgb(if ink == NAVY { 0x147d77 } else { MINT })
                } else {
                    rgba(0)
                })
                .bg(if selected {
                    rgba(0x3aa6a825)
                } else {
                    rgba((ink << 8) | 14)
                })
                .cursor_pointer()
                .hover(|d| d.bg(rgba(0x7297bb30)))
                .on_click(cx.listener(move |app, _, _, cx| app.launch_game(i, cx)));
            let (title, hint, tag) = if i < n {
                let t = &g.rows[i];
                let play = if i == 0 && g.saved != Value::Null {
                    "Resume"
                } else if i == 1 {
                    "2 players"
                } else if i == 2 {
                    "1–5 players"
                } else {
                    "Play"
                };
                let inputs = if self.television {
                    "Remote or controller"
                } else if touch {
                    "Touch or controller"
                } else {
                    "Keyboard, mouse or controller"
                };
                let tag = if i >= BUILTINS {
                    g.personal_status(i)
                } else if g.sharing() && i == 3 {
                    format!("Slower pace  ·  {inputs}")
                } else {
                    format!("{play}  ·  {inputs}")
                };
                row = row.child(cover(i, if wide { 84. } else { 58. }));
                let hint = if !CONNECT && i == 2 {
                    "Eight quick sums. Beat your last score.".into()
                } else if !CONNECT && i >= BUILTINS {
                    "CHIP-8  ·  Hex keypad".into()
                } else {
                    t.description.clone()
                };
                let tag = if !CONNECT && i == 2 {
                    format!("Solo  ·  {inputs}")
                } else {
                    tag
                };
                (t.title.clone(), hint, tag)
            } else if i == n {
                (
                    if g.pad.status & 256 != 0 {
                        "Sharing detected"
                    } else if g.shared {
                        "Mirroring on"
                    } else {
                        "Using AirPlay or casting?"
                    }
                    .into(),
                    if g.pad.status & 256 != 0 {
                        "Keep playing on this device."
                    } else if g.shared {
                        "Select to turn off shared-screen tips."
                    } else {
                        "Show shared-screen tips for this device."
                    }
                    .into(),
                    String::new(),
                )
            } else if CONNECT && i == n + 1 {
                ("Play from a phone".into(),"Open a private Connect room. Run your own CHIP-8 game on a phone and play it here.".into(),"Phone required  ·  Game files stay on the phone".into())
            } else if i == n + 1 + usize::from(CONNECT) {
                ("Add games".into(),if cfg!(target_family="wasm"){"Choose your own CHIP-8 files (.ch8)."}else{"Choose NES, CHIP-8, Steam shortcuts or manifests, emulator files or Moonlight profiles."}.into(),"Only add games you have permission to use. Session only.".into())
            } else if i + 1 == g.last_row()
                && !cfg!(any(target_family = "wasm", target_os = "tvos"))
            {
                #[cfg(not(any(target_family = "wasm", target_os = "tvos")))]
                {
                    if g.library.remembered {
                        ("Forget remembered folder".into(), "Stop loading this folder on future launches. Current games stay until you close Bluefin.".into(), "Stored only on this device".into())
                    } else {
                        ("Remember this folder".into(), "Choose Add a folder first. Remember it to reload games next time you open Games.".into(), "Optional  ·  Stored only on this device".into())
                    }
                }
                #[cfg(any(target_family = "wasm", target_os = "tvos"))]
                unreachable!()
            } else if i == g.last_row() {
                (
                    "Play from a PC".into(),
                    "Pair a computer or choose a game in Moonlight.".into(),
                    "Moonlight and an authorized host required".into(),
                )
            } else {
                (
                    "Add a folder".into(),
                    "Choose a Steam steamapps folder or your own game directory.".into(),
                    "Up to 64 games  ·  No subfolders  ·  Session only".into(),
                )
            };
            let mut copy = div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w_0()
                .gap_1()
                .child(
                    text(title, if wide { 22. } else { 18. }, ink)
                        .font_weight(FontWeight::SEMIBOLD)
                        .line_clamp(2)
                        .text_ellipsis(),
                )
                .child(text(hint, if wide { 16. } else { 14. }, secondary));
            if !tag.is_empty() {
                copy = copy.child(
                    text(
                        tag,
                        if wide { 15. } else { 13. },
                        if ink == NAVY { 0x0a675e } else { MINT },
                    )
                    .font_weight(FontWeight::SEMIBOLD),
                )
            }
            page = page.child(row.child(copy));
        }
        page
    }
    fn game_grid(&self, s: f32, cx: &mut Context<Self>) -> gpui::Div {
        let g = &self.games;
        let mut grid = div().flex().flex_col().gap(px(4.)).flex_none();
        let lit = match g.play.as_ref() {
            Some(Play::Light(b)) => b.lit(),
            _ => 0,
        };
        for y in 0..4 {
            let mut row = div().flex().gap(px(4.));
            for i in y * 4..y * 4 + 4 {
                let focus = i == g.cursor;
                let mut cell = div()
                    .id(("game-cell", i))
                    .flex()
                    .items_center()
                    .justify_center()
                    .size(px(s))
                    .flex_none()
                    .rounded(px(s * 0.14))
                    .bg(rgb(PANEL))
                    .border_2()
                    .border_color(if focus { rgb(WHITE) } else { rgba(0) })
                    .cursor_pointer()
                    .hover(|d| d.border_color(rgb(MINT)))
                    .on_click(cx.listener(move |app, _, _, cx| {
                        app.games.cursor = i;
                        app.game_key("enter", cx)
                    }));
                cell = match g.play.as_ref().unwrap() {
                    Play::Light(b) => cell
                        .when(lit & (1 << i) != 0, |d| d.bg(rgb(0x145451)))
                        .child(pipe(s - 4., b.pipes[i], lit & (1 << i) != 0, i == 5)),
                    Play::Pairs(b) => {
                        let shown = b.one == Some(i) || b.miss == Some(i) || b.seen & (1 << i) != 0;
                        let card = b.cards[i] as usize;
                        if shown {
                            cell.bg(rgb(COLORS[card]))
                                .child(text(
                                    format!("{}", (b'A' + card as u8) as char),
                                    s * 0.46,
                                    NAVY,
                                ))
                                .when(b.seen & (1 << i) != 0, |d| d.opacity(0.55))
                        } else {
                            cell.child(fin(s * 0.57, WHITE))
                        }
                    }
                    Play::Chip(_) | Play::Display => {
                        cell.child(text(format!("{:X}", chip::KEYS[i]), s * 0.5, WHITE))
                    }
                    _ => unreachable!(),
                };
                row = row.child(cell);
            }
            grid = grid.child(row);
        }
        grid
    }
    fn course(&self, r: &Run, s: f32, cx: &mut Context<Self>) -> gpui::Div {
        let mut grid = div().flex().flex_col().gap(px(4.)).flex_none();
        for y in 0..7 {
            let mut row = div().flex().gap(px(4.));
            for x in 0..5 {
                let mut lane = div()
                    .w(px(s))
                    .h(px(s * 0.65))
                    .rounded(px(7.))
                    .flex()
                    .justify_center()
                    .items_center()
                    .bg(rgb(if y == 6 {
                        PANEL
                    } else if r.gates[y] == x {
                        0x145451
                    } else {
                        0x2e4a65
                    }));
                if y == 6 && x == r.lane {
                    lane = lane
                        .bg(rgb(if r.lost { 0xff946a } else { MINT }))
                        .child(fin(s * 0.6, NAVY))
                }
                if y < 6 && r.gates[y] != x {
                    lane = lane.child(
                        div()
                            .rounded_full()
                            .w(px(s * 0.6))
                            .h(px(s * 0.13))
                            .bg(rgb(0x8eafcc)),
                    )
                }
                row = row.child(lane)
            }
            grid = grid.child(row)
        }
        grid.child(
            div()
                .flex()
                .justify_center()
                .gap_2()
                .mt_1()
                .child(action("run-left", "Left", false, "left", cx))
                .child(action(
                    "run-start",
                    if r.lost {
                        "Retry"
                    } else if r.running {
                        "Hold"
                    } else {
                        "Start"
                    },
                    true,
                    "enter",
                    cx,
                ))
                .child(action("run-right", "Right", false, "right", cx)),
        )
    }
    fn answers(&self, q: &Quiz, s: f32, cx: &mut Context<Self>) -> gpui::Div {
        let mut board = div()
            .flex()
            .flex_col()
            .items_center()
            .gap_2()
            .child(text(q.question.clone(), s * 0.6, WHITE).font_weight(FontWeight::SEMIBOLD));
        for y in 0..2 {
            let mut row = div().flex().gap_2();
            for i in y * 2..y * 2 + 2 {
                let chosen = q.host == Some(i);
                let correct = q.revealed && q.correct == i;
                let label = format!("{}   {}", (b'A' + i as u8) as char, q.choices[i]);
                let tile = div()
                    .id(("answer", i))
                    .flex()
                    .justify_center()
                    .items_center()
                    .cursor_pointer()
                    .h(px(s))
                    .w(px(s * 1.72))
                    .rounded(px(14.))
                    .border_2()
                    .border_color(if self.games.cursor == i {
                        rgb(WHITE)
                    } else {
                        rgba(0)
                    })
                    .bg(rgb(if correct {
                        MINT
                    } else if chosen {
                        0x47618b
                    } else {
                        PANEL
                    }))
                    .child(
                        text(label, s * 0.38, if correct { NAVY } else { WHITE })
                            .font_weight(FontWeight::SEMIBOLD),
                    )
                    .on_click(cx.listener(move |app, _, _, cx| {
                        if let Some(Play::Quiz(q)) = app.games.play.as_mut()
                            && !q.revealed
                        {
                            app.games.cursor = i;
                            q.host = Some(i);
                            cx.notify()
                        }
                    }));
                row = row.child(tile)
            }
            board = board.child(row);
        }
        if q.revealed {
            board = board.child(text(
                if self.games.room.is_some() {
                    format!(
                        "Host {}   A {}   B {}   C {}   D {}",
                        q.scores[0], q.scores[1], q.scores[2], q.scores[3], q.scores[4]
                    )
                } else {
                    format!("Score  {} / {}", q.scores[0], q.round)
                },
                16.,
                MINT,
            ))
        }
        if q.host.is_some() {
            board = board.child(action(
                "quiz-next",
                if q.revealed {
                    if q.round == 8 {
                        "Play again"
                    } else {
                        "Next round"
                    }
                } else {
                    "Reveal answer"
                },
                true,
                "enter",
                cx,
            ))
        }
        board
    }
    pub(crate) fn game_screen(&self, w: &Window, cx: &mut Context<Self>) -> gpui::Div {
        let g = &self.games;
        let area = visible_area(w);
        let (width, height): (f32, f32) = (area.size.width.into(), area.size.height.into());
        let tv = self.television;
        let tight = height < 490.;
        let side = width > 680. && width > height;
        let size = ((width - 44.) / 4.)
            .min((height - if tight { 106. } else { 190. }) / 4.)
            .clamp(39., 126.);
        let play = g.play.as_ref().unwrap();
        let title = match play {
            Play::Display => "Play from a phone".to_string(),
            #[cfg(not(any(target_family = "wasm", target_os = "tvos")))]
            Play::Computer { .. } => "Play from a PC".to_string(),
            _ => g.rows[g.index].title.clone(),
        };
        let mut root = div()
            .size_full()
            .bg(linear_gradient(
                160.,
                linear_color_stop(rgb(0x112f47), 0.),
                linear_color_stop(rgb(0x061321), 1.),
            ))
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::key))
            .flex()
            .flex_col()
            .text_color(rgb(WHITE))
            .when(cfg!(target_family = "wasm"), |d| d.font_family("Inter"))
            .pt(area.origin.y)
            .pl(area.origin.x);
        #[cfg(not(any(target_family = "wasm", target_os = "tvos")))]
        if matches!(play, Play::Nes(_)) {
            root = root.on_key_up(cx.listener(|app, event: &gpui::KeyUpEvent, _, _| {
                if let Some(Play::Nes(game)) = &mut app.games.play {
                    game.key(&event.keystroke.key, false)
                }
            }));
        }
        let mut content = div()
            .id("playfield")
            .flex()
            .flex_col()
            .items_center()
            .gap_2()
            .overflow_y_scroll()
            .w(area.size.width)
            .h(area.size.height)
            .flex_none()
            .px_3()
            .py_2();
        if let Some(i) = g.pause {
            let mut menu = div()
                .flex()
                .flex_col()
                .items_center()
                .gap_2()
                .flex_none()
                .my_auto()
                .child(
                    text("Paused", if tight { 22. } else { 30. }, WHITE)
                        .font_weight(FontWeight::BOLD),
                );
            for (j, name) in g.options().into_iter().enumerate() {
                menu = menu.child(
                    div()
                        .id(("game-option", j))
                        .flex_none()
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded_full()
                        .bg(rgb(if i == j { MINT } else { PANEL }))
                        .w(px(228.))
                        .h(px(46.))
                        .cursor_pointer()
                        .child(text(name, 18., if i == j { NAVY } else { WHITE }))
                        .on_click(cx.listener(move |app, _, _, cx| {
                            app.games.pause_action(j);
                            cx.notify();
                        })),
                );
            }
            #[cfg(not(any(target_family = "wasm", target_os = "tvos")))]
            if matches!(play, Play::Nes(_)) {
                menu = menu
                    .child(text(
                        "TetaNES 1.0.0  ·  Last console resumes this session",
                        14.,
                        MINT,
                    ))
                    .child(
                        div()
                            .id("engine-license")
                            .w(px((width - 48.).clamp(220., 600.)))
                            .max_h(px(110.))
                            .overflow_y_scroll()
                            .child(text(include_str!("TETANES-LICENSE-MIT"), 13., MUTED)),
                    );
            }
            if g.can_invite() {
                menu = menu.child(
                    text(
                        if matches!(play, Play::Chip(_)) {
                            "Connect shares this game screen and keypad with one phone."
                        } else {
                            "Up to four phones can answer over Bluefin Connect."
                        },
                        14.,
                        MUTED,
                    )
                    .max_w(px(290.))
                    .text_center(),
                )
            }
            return root.child(content.child(menu));
        }
        let (status, help) = match play {
            Play::Light(b) => (
                format!(
                    "{} / 16 lit   ·   {} {}",
                    b.lit().count_ones(),
                    b.moves,
                    if b.moves == 1 { "turn" } else { "turns" }
                ),
                "Rotate each tile to connect it to the gold light.",
            ),
            Play::Pairs(b) => (
                format!("Player 1   {}      Player 2   {}", b.score[0], b.score[1]),
                if b.miss.is_some() {
                    "No match. Select to pass the turn."
                } else if b.player == 0 {
                    "Player 1, pick a pair."
                } else {
                    "Player 2, pick a pair."
                },
            ),
            Play::Run(b) => (
                format!("{} gates   ·   Best {}", b.score, g.best),
                if g.sharing() {
                    "Slower pace for screen sharing"
                } else {
                    "Aim for the gap nearest your fin."
                },
            ),
            Play::Quiz(q) => (
                format!("Round {} / 8", q.round),
                if q.revealed {
                    "Correct answer in green"
                } else if q.host.is_some() && g.room.is_none() {
                    "Select again to reveal the answer."
                } else if q.host.is_some() {
                    "Wait for all phones before revealing."
                } else {
                    if CONNECT {
                        "Pick the answer. Invite phones from Menu."
                    } else {
                        "Choose the correct answer."
                    }
                },
            ),
            Play::Display => (
                "Bluefin Connect".into(),
                "Choose a CHIP-8 game on your phone. Keep the page open.",
            ),
            Play::Chip(b) => (
                (if b.sound > 0 {
                    "CHIP-8  ·  Pulse"
                } else {
                    "CHIP-8"
                })
                .into(),
                "Tap a key or press 0–9 and A–F.",
            ),
            #[cfg(not(any(target_family = "wasm", target_os = "tvos")))]
            Play::Nes(game) => (
                if game.sound() {
                    "NES".into()
                } else {
                    "NES  ·  Audio unavailable".into()
                },
                if g.pad.status & 128 != 0 {
                    "D-pad to move  ·  A / B  ·  Start / Select  ·  Y for menu"
                } else {
                    "Arrows to move  ·  X / Z for A / B  ·  Enter to start  ·  Space to select  ·  Esc for menu"
                },
            ),
            #[cfg(not(any(target_family = "wasm", target_os = "tvos")))]
            Play::Computer { installed } => (
                if *installed {
                    "Open Moonlight?"
                } else {
                    "Set up Moonlight"
                }
                .into(),
                "Use your own computer running Sunshine. Only stream games you have permission to play.",
            ),
            #[cfg(not(any(target_family = "wasm", target_os = "tvos")))]
            Play::External => (
                "Open another app?".into(),
                "Controls and saves are managed outside Bluefin.",
            ),
        };
        let heading = div()
            .w_full()
            .flex_none()
            .flex()
            .items_center()
            .justify_between()
            .gap_2()
            .child(
                text(title.clone(), if tv { 28. } else { 19. }, WHITE)
                    .flex_1()
                    .min_w_0()
                    .font_weight(FontWeight::BOLD)
                    .truncate(),
            )
            .child(action(
                "game-menu",
                if matches!(play, Play::Chip(_) | Play::Quiz(_))
                    && g.room.is_none()
                    && g.can_invite()
                    && width > 460.
                {
                    "Menu  ·  Invite phones"
                } else {
                    "Menu"
                },
                false,
                "escape",
                cx,
            ));
        content = content.child(heading);
        let mut body = div()
            .flex()
            .flex_col()
            .items_center()
            .flex_none()
            .gap_2()
            .child(
                text(status, if tv { 24. } else { 16. }, MINT).font_weight(FontWeight::SEMIBOLD),
            );
        let done = g.finished();
        if !tight && !done {
            body = body.child(text(help, if tv { 20. } else { 15. }, MUTED).text_center())
        }
        body = match play {
            Play::Light(_) | Play::Pairs(_) => body.child(self.game_grid(size, cx)),
            Play::Run(r) => body.child(
                self.course(
                    r,
                    ((width - 46.) / 5.)
                        .min((height - if tight { 175. } else { 244. }) / 4.55)
                        .clamp(26., 100.),
                    cx,
                ),
            ),
            Play::Quiz(q) => body.child(self.answers(q, size.min(92.), cx)),
            Play::Display if g.image.is_none() => body,
            Play::Chip(_) | Play::Display => {
                let display = (width - if side { 284. } else { 36. })
                    .min(if side {
                        (height - 157.) * 2.
                    } else {
                        height * 0.53
                    })
                    .clamp(160., 570.);
                let keys = if side {
                    ((height - 184.) / 4.).clamp(38., 56.)
                } else {
                    ((height - display / 2. - 190.) / 4.).clamp(40., 62.)
                };
                let mut panel = div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .when(!side, |d| d.flex_col());
                if let Some(frame) = &g.image {
                    panel = panel.child(img(frame.clone()).w(px(display)).h(px(display / 2.)))
                }
                body.child(panel.child(self.game_grid(keys, cx)))
            }
            #[cfg(not(any(target_family = "wasm", target_os = "tvos")))]
            Play::Nes(_) => {
                let h = (height - if tight { 123. } else { 154. })
                    .min((width - 32.) * 240. / 256.)
                    .max(120.);
                if let Some(frame) = &g.image {
                    body.child(img(frame.clone()).w(px(h * 256. / 240.)).h(px(h)))
                } else {
                    body
                }
            }
            #[cfg(not(any(target_family = "wasm", target_os = "tvos")))]
            Play::Computer { installed } => body
                .child(text(
                    if *installed {
                        "Choose your paired PC and game in Moonlight."
                    } else {
                        "Install Moonlight on this device and pair it with your PC."
                    },
                    17.,
                    WHITE,
                ))
                .child(action(
                    "open-pc",
                    if *installed {
                        "Open Moonlight"
                    } else {
                        "Visit Moonlight website"
                    },
                    true,
                    "enter",
                    cx,
                ))
                .child(action("cancel-pc", "Cancel", false, "escape", cx)),
            #[cfg(not(any(target_family = "wasm", target_os = "tvos")))]
            Play::External => body
                .child(text(g.rows[g.index].description.clone(), 18., WHITE))
                .child(action("handoff", "Open", true, "enter", cx))
                .child(action("cancel-handoff", "Cancel", false, "escape", cx)),
        };
        if done && !matches!(play, Play::Quiz(_)) {
            let msg = match play {
                Play::Light(_) => "All lights connected",
                Play::Pairs(b) => match b.score[0].cmp(&b.score[1]) {
                    std::cmp::Ordering::Equal => "Tie game",
                    std::cmp::Ordering::Greater => "Player 1 wins",
                    _ => "Player 2 wins",
                },
                Play::Chip(_) => "Stopped. Check CHIP-8 compatibility.",
                #[cfg(not(any(target_family = "wasm", target_os = "tvos")))]
                Play::Nes(_) => "Program stopped. Open your emulator from Menu.",
                _ => "End of run",
            };
            body = body.child(text(msg, 18., MINT));
            if !matches!(play, Play::Run(_)) {
                body = body.child(action("replay", "Play again", true, "enter", cx))
            }
        }
        let mut stage = div()
            .flex()
            .flex_none()
            .gap_3()
            .items_center()
            .my_auto()
            .when(!side, |d| d.flex_col())
            .child(body);
        if let Some(room) = &g.room
            && !(matches!(play, Play::Display) && g.image.is_some())
        {
            let mut invite =
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .items_center()
                    .child(text(room.label(), 16., MINT));
            if let Some(qr) = &room.qr {
                invite = invite
                    .child(img(qr.clone()).size(px(if tv { 244. } else { 180. })))
                    .child(text("Scan to join  ·  Keep this private", 14., WHITE))
            }
            stage = stage.child(invite);
        }
        root = root.child(content.child(stage));
        root
    }
}
