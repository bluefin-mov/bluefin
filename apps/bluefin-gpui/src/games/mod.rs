//! Shared GPUI games shelf. Active play owns input until the host exits.
use super::*;
mod boards;
mod chip;
mod import;
#[cfg(not(any(target_family = "wasm", target_os = "tvos")))]
mod library;
#[cfg(not(any(target_family = "wasm", target_os = "tvos")))]
mod nes;
mod room;
mod view;
use boards::{Light, Pairs, Quiz, Run, seed};
use import::Personal;
use serde_json::{Value, json};

const BUILTINS: usize = 4;
const CONNECT: bool = cfg!(not(target_family = "wasm")) || cfg!(feature = "static-site");

// A 2x expansion preserves crisp cell boundaries through GPUI's bilinear
// sampler while keeping the atlas upload at 32 KiB per changed frame.
fn display(frame: [u8; 256]) -> Arc<RenderImage> {
    let mut out = image::RgbaImage::new(128, 64);
    for (src, dst) in frame
        .chunks_exact(8)
        .zip(out.as_mut().chunks_exact_mut(1024))
    {
        let (row, copy) = dst.split_at_mut(512);
        for (x, pair) in row.chunks_exact_mut(8).enumerate() {
            // RenderImage consumes BGRA.
            let p = if src[x / 8] & (128 >> (x % 8)) != 0 {
                [206, 252, 138, 255]
            } else {
                [30, 17, 7, 255]
            };
            pair[..4].copy_from_slice(&p);
            pair[4..].copy_from_slice(&p);
        }
        copy.copy_from_slice(row);
    }
    Arc::new(RenderImage::new([image::Frame::new(out)]))
}
const CATALOG: [(&str, &str, &str); BUILTINS] = [
    (
        "lightwell",
        "Lightwell",
        "Rotate the pipes to light all 16 tiles.",
    ),
    (
        "pairs",
        "Tide Pairs",
        "Two players take turns matching hidden cards.",
    ),
    (
        "soundings",
        "Soundings",
        if CONNECT {
            "Eight quick sums. Play solo or invite up to four phones."
        } else {
            "Eight quick sums. Play solo."
        },
    ),
    (
        "reef",
        "Reef Run",
        "Steer through the gaps as the current speeds up.",
    ),
];
const ACTIONS: [&str; 6] = ["up", "down", "left", "right", "enter", "escape"];
fn tile(id: &str, title: &str, hint: &str) -> Tile {
    Tile {
        id: format!("game-{id}"),
        title: title.into(),
        description: hint.into(),
        credit: "Games".into(),
        subtitle: hint.into(),
        source: "bluefin-games".into(),
        source_title: "Games".into(),
        source_url: String::new(),
        category: "Games".into(),
        shelf: Shelf::Games,
        action: Action::Play,
        parent: None,
        preview: None,
        plan: Value::Null,
        countries: vec![],
    }
}

enum Play {
    Display,
    Light(Light),
    Pairs(Pairs),
    Quiz(Quiz),
    Run(Run),
    Chip(Box<chip::Machine>),
    #[cfg(not(any(target_family = "wasm", target_os = "tvos")))]
    External,
    #[cfg(not(any(target_family = "wasm", target_os = "tvos")))]
    Nes(Box<nes::Console>),
    #[cfg(not(any(target_family = "wasm", target_os = "tvos")))]
    Computer {
        installed: bool,
    },
}
#[derive(Default)]
struct Pad {
    status: u32,
    repeat: f64,
    scheduled: bool,
    sample: Option<u32>,
    #[cfg(any(target_os = "linux", target_os = "windows", target_os = "macos"))]
    device: Option<Option<bluefin_universal::gamepad::Gamepad>>,
}
#[cfg(target_family = "wasm")]
#[wasm_bindgen::prelude::wasm_bindgen(module = "/game-controls.js")]
extern "C" {
    fn controllers() -> u32;
    fn playing(active: bool);
}
impl Pad {
    fn read(&mut self) -> u32 {
        #[cfg(target_os = "tvos")]
        {
            unsafe extern "C" {
                fn bluefin_tv_game_controls() -> u32;
            }
            // SAFETY: the Swift host reports availability on the main thread.
            unsafe { bluefin_tv_game_controls() }
        }
        #[cfg(target_family = "wasm")]
        {
            controllers()
        }
        #[cfg(any(target_os = "linux", target_os = "windows", target_os = "macos"))]
        {
            self.device
                .get_or_insert_with(bluefin_universal::gamepad::Gamepad::new)
                .as_mut()
                .map_or(0, |p| p.poll())
        }
        #[cfg(not(any(
            target_os = "linux",
            target_os = "windows",
            target_os = "macos",
            target_family = "wasm",
            target_os = "tvos"
        )))]
        {
            0
        }
    }
    fn edge(&mut self, status: u32, now: f64) -> Option<&'static str> {
        let old = std::mem::replace(&mut self.status, status);
        let edge = status & !old & 63;
        if edge != 0 {
            self.repeat = now + 340.;
            return Some(ACTIONS[edge.trailing_zeros() as usize]);
        }
        if status & 15 != 0 && now >= self.repeat {
            self.repeat = now + 140.;
            return Some(ACTIONS[status.trailing_zeros() as usize]);
        }
        None
    }
}
pub(super) struct Games {
    pub(super) rows: Vec<Tile>,
    personal: Vec<Personal>,
    #[cfg(not(any(target_family = "wasm", target_os = "tvos")))]
    library: library::Library,
    play: Option<Play>,
    index: usize,
    cursor: usize,
    pause: Option<usize>,
    shared: bool,
    pad: Pad,
    last: f64,
    room: Option<room::Room>,
    image: Option<Arc<RenderImage>>,
    uploaded: Option<Arc<RenderImage>>,
    invitation: Option<Arc<RenderImage>>,
    #[cfg(not(any(target_family = "wasm", target_os = "tvos")))]
    suspended: Option<(usize, Box<nes::Console>)>,
    saved: Value,
    best: u32,
    notice: String,
}
impl Default for Games {
    fn default() -> Self {
        let saved = if cfg!(test) {
            Value::Null
        } else {
            host::game_save().unwrap_or_default()
        };
        let best = serde_json::from_value(saved[1].clone()).unwrap_or_default();
        let saved = Light::load(&saved[0]).map_or(Value::Null, |board| board.save());
        Self {
            rows: CATALOG
                .iter()
                .map(|(id, title, hint)| tile(id, title, hint))
                .collect(),
            personal: Vec::new(),
            #[cfg(not(any(target_family = "wasm", target_os = "tvos")))]
            library: Default::default(),
            play: None,
            index: 0,
            cursor: 0,
            pause: None,
            shared: false,
            pad: Default::default(),
            last: 0.,
            room: None,
            image: None,
            uploaded: None,
            invitation: None,
            #[cfg(not(any(target_family = "wasm", target_os = "tvos")))]
            suspended: None,
            saved,
            best,
            notice: String::new(),
        }
    }
}
impl Games {
    fn personal_status(&self, index: usize) -> String {
        match &self.personal[index - BUILTINS] {
            Personal::Chip(_) => "Play here  ·  No controller required",
            #[cfg(not(any(target_family = "wasm", target_os = "tvos")))]
            Personal::Steam(_) => "Steam required  ·  Controls vary by game",
            #[cfg(not(any(target_family = "wasm", target_os = "tvos")))]
            Personal::Emulator(_) => "External emulator required",
            #[cfg(not(any(target_family = "wasm", target_os = "tvos")))]
            Personal::Moonlight(profile) => {
                if profile.available() {
                    "Open Moonlight  ·  Paired PC required"
                } else {
                    "Setup required  ·  Install Moonlight"
                }
            }
            #[cfg(not(any(target_family = "wasm", target_os = "tvos")))]
            Personal::Nes(..) => {
                if self.suspended.as_ref().is_some_and(|(i, _)| *i == index) {
                    "Resume here  ·  Session only"
                } else {
                    "Play here  ·  Session only"
                }
            }
        }
        .into()
    }
    fn last_row(&self) -> usize {
        self.rows.len()
            + usize::from(CONNECT)
            + usize::from(!cfg!(target_os = "tvos"))
            + 3 * usize::from(!cfg!(any(target_family = "wasm", target_os = "tvos")))
    }
    // RenderImage has a new atlas key per frame. Retire exactly the previous
    // key on replacement, exit, and navigation away, even without a next frame.
    pub(super) fn sync_image(&mut self, w: &mut Window) {
        fn retire(
            w: &mut Window,
            previous: &mut Option<Arc<RenderImage>>,
            current: Option<&Arc<RenderImage>>,
        ) {
            if previous
                .as_ref()
                .zip(current)
                .is_some_and(|(a, b)| Arc::ptr_eq(a, b))
            {
                return;
            }
            if let Some(old) = previous.take() {
                let _ = w.drop_image(old);
            }
            *previous = current.cloned();
        }
        retire(w, &mut self.uploaded, self.image.as_ref());
        retire(
            w,
            &mut self.invitation,
            self.room.as_ref().and_then(|room| room.qr.as_ref()),
        );
    }
    // Idle menus and remote screens legitimately receive no frames for
    // several seconds. Only a local simulation can fall behind its clock.
    fn simulating(&self) -> bool {
        match &self.play {
            Some(Play::Chip(vm)) => !vm.stopped,
            Some(Play::Run(run)) => run.running && !run.lost,
            #[cfg(not(any(target_family = "wasm", target_os = "tvos")))]
            Some(Play::Nes(game)) => !game.stopped,
            _ => false,
        }
    }
    fn time_sensitive(&self) -> bool {
        match self.play.as_ref() {
            Some(Play::Chip(_) | Play::Run(_) | Play::Display) => true,
            #[cfg(not(any(target_family = "wasm", target_os = "tvos")))]
            Some(Play::Nes(_)) => true,
            _ => false,
        }
    }
    fn pause(&mut self) {
        self.pause = Some(0);
        #[cfg(not(any(target_family = "wasm", target_os = "tvos")))]
        if let Some(Play::Nes(game)) = &mut self.play {
            game.silence()
        }
    }

    #[cfg(target_os = "tvos")]
    pub(super) fn control_description(&self) -> String {
        if let Some(i) = self.pause {
            format!("game-paused-{i}")
        } else {
            format!("game-cell-{}", self.cursor)
        }
    }
    pub(super) fn active(&self) -> bool {
        self.play.is_some()
    }
    fn persist(&mut self) {
        if !cfg!(test) && !host::save_game(json!([self.saved, self.best])) {
            self.notice = "Progress available in this session only".into()
        }
    }
    pub(super) fn release_controller(&mut self) {
        #[cfg(any(target_os = "linux", target_os = "windows", target_os = "macos"))]
        {
            self.pad.device = None;
            self.pad.sample = None;
        }
    }
    pub(super) fn leave(&mut self) {
        #[cfg(not(any(target_family = "wasm", target_os = "tvos")))]
        if let Some(Play::Nes(mut game)) = self.play.take() {
            game.suspend();
            if !game.stopped {
                self.suspended = Some((self.index, game));
            }
        }
        self.play = None;
        self.image = None;
        self.room = None;
        self.pause = None;
        self.last = 0.;
        #[cfg(target_family = "wasm")]
        playing(false);
    }
    fn sharing(&self) -> bool {
        self.shared || self.pad.status & 256 != 0
    }
    fn can_invite(&self) -> bool {
        CONNECT && matches!(self.play, Some(Play::Quiz(_) | Play::Chip(_)))
    }
    fn options(&self) -> Vec<&'static str> {
        let mut items = vec!["Resume"];
        if !matches!(self.play, Some(Play::Display)) {
            items.push("Restart")
        }
        if self.can_invite() {
            items.push(if self.room.is_some() {
                "Close room"
            } else {
                "Invite phones"
            })
        }
        #[cfg(not(any(target_family = "wasm", target_os = "tvos")))]
        if matches!(self.play, Some(Play::Nes(_))) {
            items.push("Open in emulator")
        }
        items.push("Exit game");
        items
    }
    fn start(&mut self, index: usize, restart: bool) {
        self.pause = None;
        self.image = None;
        self.index = index;
        self.cursor = 0;
        self.last = 0.;
        self.play = Some(match index {
            0 => {
                self.cursor = 5;
                let board = if restart {
                    None
                } else {
                    Light::load(&self.saved)
                }
                .unwrap_or_else(|| Light::new(seed()));
                if restart {
                    self.saved = Value::Null;
                    self.persist()
                }
                Play::Light(board)
            }
            1 => Play::Pairs(Pairs::new(seed())),
            2 => Play::Quiz(Quiz::new(seed())),
            3 => Play::Run(Run::new(seed())),
            _ => match self.personal.get(index - BUILTINS) {
                Some(Personal::Chip(data)) => {
                    self.cursor = 5;
                    let Some(vm) = chip::Machine::new(data) else {
                        return;
                    };
                    Play::Chip(Box::new(vm))
                }
                #[cfg(not(any(target_family = "wasm", target_os = "tvos")))]
                Some(Personal::Nes(data, _)) => {
                    let previous =
                        if !restart && self.suspended.as_ref().is_some_and(|(i, _)| *i == index) {
                            self.suspended.take().map(|(_, c)| c)
                        } else {
                            None
                        };
                    let Some(mut game) = previous.or_else(|| nes::Console::new(data)) else {
                        self.play = Some(Play::External);
                        return;
                    };
                    game.resume(self.pad.status);
                    Play::Nes(game)
                }
                #[cfg(not(any(target_family = "wasm", target_os = "tvos")))]
                Some(_) => Play::External,
                None => return,
            },
        });
    }
    fn pause_action(&mut self, n: usize) {
        let Some(&label) = self.options().get(n) else {
            return;
        };
        self.pause = None;
        self.last = 0.;
        match label {
            "Restart" => {
                self.room = None;
                self.start(self.index, true)
            }
            #[cfg(not(any(target_family = "wasm", target_os = "tvos")))]
            "Open in emulator" => {
                self.leave();
                self.play = Some(Play::External);
            }
            #[cfg(not(any(target_family = "wasm", target_os = "tvos")))]
            "Resume" => {
                if let Some(Play::Nes(console)) = &mut self.play {
                    console.resume(self.pad.status)
                }
            }
            "Exit game" => self.leave(),
            "Close room" => self.room = None,
            "Invite phones" => {
                self.room = Some(room::Room::start(
                    if matches!(self.play, Some(Play::Chip(_))) {
                        room::Service::Keypad
                    } else {
                        room::Service::Answers
                    },
                ))
            }
            _ => {}
        }
    }
    #[cfg(all(test, feature = "render-tests"))]
    pub(super) fn turns(&self) -> Option<u32> {
        match self.play.as_ref()? {
            Play::Light(g) => Some(g.moves),
            _ => None,
        }
    }
    fn finished(&self) -> bool {
        match self.play.as_ref() {
            Some(Play::Light(g)) => g.lit() == u16::MAX,
            Some(Play::Pairs(g)) => g.seen == u16::MAX,
            Some(Play::Quiz(g)) => g.revealed && g.round == 8,
            Some(Play::Run(g)) => g.lost,
            Some(Play::Chip(g)) => g.stopped,
            #[cfg(not(any(target_family = "wasm", target_os = "tvos")))]
            Some(Play::Nes(g)) => g.stopped,
            _ => false,
        }
    }
    fn tick(&mut self, now: f64) {
        let delta = if self.last == 0. {
            0.
        } else {
            (now - self.last).max(0.)
        };
        self.last = now;
        if let Some(room) = self.room.as_mut() {
            room.poll();
            room.pause(self.pause.is_some())
        }
        if self.pause.is_some() {
            return;
        }
        if delta > 750. && self.simulating() {
            self.pause();
            if let Some(room) = &self.room {
                room.pause(true)
            }
            return;
        }
        let sharing = self.sharing();
        match self.play.as_mut() {
            #[cfg(not(any(target_family = "wasm", target_os = "tvos")))]
            Some(Play::Nes(game)) => {
                if let Some(frame) = game.tick(delta, self.pad.status) {
                    self.image = Some(frame)
                }
            }
            Some(Play::Display) => {
                if let Some(frame) = self.room.as_ref().and_then(room::Room::screen) {
                    self.image = frame.map(display);
                }
            }
            Some(Play::Run(run)) => {
                run.tick(if sharing { delta * 0.72 } else { delta });
                if run.lost && run.score > self.best {
                    self.best = run.score;
                    self.persist()
                }
            }
            Some(Play::Quiz(q)) => {
                if let Some(room) = &self.room {
                    room.present(q)
                }
            }
            Some(Play::Chip(m)) => {
                if let Some(room) = &self.room {
                    let keys = room.take_keys();
                    for k in 0..16 {
                        if keys & (1 << k) != 0 {
                            m.press(k)
                        }
                    }
                }
                m.tick(delta);
                // Publish the first frame reflecting this input, even when the
                // guest joined an already stationary game.
                let frame = m.frame();
                if let Some(room) = &self.room {
                    room.publish(frame)
                }
                if std::mem::take(&mut m.dirty) {
                    self.image = Some(display(frame));
                }
            }
            _ => {}
        }
    }
}
impl Bluefin {
    pub(super) fn launch_game(&mut self, index: usize, cx: &mut Context<Self>) {
        self.in_menu = false;
        self.searching = false;
        self.selected = index;
        let n = self.games.rows.len();
        if index < n {
            self.games.notice.clear();
            self.games.start(index, false);
        } else if index == n {
            self.games.shared = !self.games.shared;
        } else if CONNECT && index == n + 1 {
            self.games.play = Some(Play::Display);
            self.games.cursor = 5;
            self.games.room = Some(room::Room::start(room::Service::Display));
        } else if index == n + 1 + usize::from(CONNECT) {
            #[cfg(not(target_os = "tvos"))]
            self.add_games(cx);
        } else if index == self.games.last_row() {
            #[cfg(not(any(target_family = "wasm", target_os = "tvos")))]
            {
                self.games.notice.clear();
                self.games.play = Some(Play::Computer {
                    installed: import::moonlight::available(),
                });
            }
        } else if index + 1 == self.games.last_row() {
            #[cfg(not(any(target_family = "wasm", target_os = "tvos")))]
            self.remember_game_folder(cx);
        } else {
            #[cfg(not(any(target_family = "wasm", target_os = "tvos")))]
            self.add_game_folder(cx);
        }
        cx.notify();
    }
    pub(super) fn game_key(&mut self, key: &str, cx: &mut Context<Self>) {
        let direction = ACTIONS[..4].iter().position(|k| *k == key);
        let select = matches!(key, "enter" | "space");
        let back = matches!(key, "escape" | "back" | "tab");
        let g = &mut self.games;
        if !g.active() {
            let last = g.last_row();
            if back || key == "left" || (key == "up" && self.selected == 0) {
                self.in_menu = true
            } else if key == "up" {
                self.selected = self.selected.saturating_sub(1)
            } else if key == "down" {
                self.selected = (self.selected + 1).min(last)
            } else if select {
                self.launch_game(self.selected, cx);
                return;
            }
            self.scroll.scroll_to_item(self.selected + 1);
        } else if let Some(i) = g.pause {
            let n = g.options().len();
            if back {
                g.leave()
            } else if select {
                g.pause_action(i)
            } else if let Some(d) = direction {
                g.pause = Some((i + if d % 2 == 0 { n - 1 } else { 1 }) % n)
            }
        } else if back {
            #[cfg(not(any(target_family = "wasm", target_os = "tvos")))]
            if matches!(g.play, Some(Play::External | Play::Computer { .. })) {
                g.leave();
                cx.notify();
                return;
            }
            g.pause()
        } else if g.finished() {
            if select {
                g.room = None;
                g.start(g.index, true)
            }
        } else {
            match g.play.as_mut().unwrap() {
                Play::Light(board) => {
                    if select {
                        board.turn(g.cursor);
                        g.saved = if board.lit() == u16::MAX {
                            Value::Null
                        } else {
                            board.save()
                        };
                        g.persist()
                    } else if let Some(d) = direction {
                        g.cursor = boards::step(g.cursor, d).unwrap_or(g.cursor)
                    }
                }
                Play::Pairs(board) => {
                    if select {
                        board.flip(g.cursor)
                    } else if let Some(d) = direction {
                        g.cursor = boards::step(g.cursor, d).unwrap_or(g.cursor)
                    }
                }
                Play::Run(run) => {
                    if select {
                        g.last = 0.;
                        run.running = !run.running
                    } else if key == "left" || key == "a" {
                        run.lane = run.lane.saturating_sub(1)
                    } else if key == "right" || key == "d" {
                        run.lane = (run.lane + 1).min(4)
                    }
                }
                Play::Quiz(q) => {
                    if select {
                        if q.revealed {
                            q.next();
                            g.cursor = 0
                        } else if q.host.is_none() {
                            q.host = Some(g.cursor)
                        } else if let Some(room) = g.room.as_ref() {
                            room.reveal(q)
                        } else {
                            q.reveal([0; 4])
                        }
                    } else if let Some(d) = direction {
                        g.cursor = (g.cursor + if d % 2 == 0 { 3 } else { 1 }) % 4;
                        if q.host.is_some() {
                            q.host = Some(g.cursor)
                        }
                    }
                }
                Play::Display => {
                    if let Some(d) = direction {
                        g.cursor = boards::step(g.cursor, d).unwrap_or(g.cursor)
                    } else if let Some(room) = &g.room {
                        if select {
                            room.press(chip::KEYS[g.cursor])
                        } else if key.len() == 1
                            && let Some(k) = key.chars().next().and_then(|c| c.to_digit(16))
                        {
                            room.press(k as u8)
                        }
                    }
                }
                Play::Chip(vm) => {
                    if select {
                        vm.press(chip::KEYS[g.cursor])
                    } else if let Some(d) = direction {
                        g.cursor = boards::step(g.cursor, d).unwrap_or(g.cursor)
                    } else if key.len() == 1
                        && let Some(k) = key.chars().next().and_then(|c| c.to_digit(16))
                    {
                        vm.press(k as u8)
                    }
                }
                #[cfg(not(any(target_family = "wasm", target_os = "tvos")))]
                Play::Nes(game) => game.key(key, true),
                #[cfg(not(any(target_family = "wasm", target_os = "tvos")))]
                Play::Computer { installed } => {
                    if select {
                        if !*installed {
                            cx.open_url("https://moonlight-stream.org/");
                        } else if let Err(message) = import::moonlight::launch(&[]) {
                            g.notice = message.into();
                        }
                        g.leave();
                    }
                }
                #[cfg(not(any(target_family = "wasm", target_os = "tvos")))]
                Play::External => {
                    if select {
                        match &g.personal[g.index - BUILTINS] {
                            Personal::Steam(id) => cx.open_url(&format!("steam://rungameid/{id}")),
                            Personal::Nes(_, path) | Personal::Emulator(path) => {
                                cx.open_with_system(path)
                            }
                            Personal::Moonlight(profile) => {
                                if let Err(message) = profile.launch() {
                                    g.notice = message.into()
                                }
                            }
                            _ => {}
                        }
                        g.leave();
                    }
                }
            }
        }
        cx.notify();
    }
    pub(super) fn game_frame(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        #[cfg(not(any(target_family = "wasm", target_os = "tvos")))]
        self.restore_game_folder(cx);
        let now = motion::now();
        let mut status = self
            .games
            .pad
            .sample
            .take()
            .unwrap_or_else(|| self.games.pad.read());
        #[cfg(all(not(test), not(target_os = "tvos"), not(target_family = "wasm")))]
        if !w.is_window_active() {
            status |= 512
        }
        if status & 512 != 0 && self.games.pad.status & 512 == 0
            || self.games.pad.status & 128 != 0 && status & 128 == 0
        {
            if self.games.time_sensitive() {
                self.games.pause()
            }
        }
        if status & 512 != 0 {
            status &= 128 | 256 | 512
        }
        // The console samples all held buttons together, not just a single
        // rising edge. Reserve Y for its menu so B and Start reach the game.
        #[cfg(not(any(target_family = "wasm", target_os = "tvos")))]
        let old_status = self.games.pad.status;
        #[allow(unused_mut)]
        let mut key = self.games.pad.edge(status, now);
        #[cfg(not(any(target_family = "wasm", target_os = "tvos")))]
        if self.games.pause.is_none() && matches!(self.games.play, Some(Play::Nes(_))) {
            key = (status & 8192 != 0 && old_status & 8192 == 0).then_some("escape")
        }
        if let Some(key) = key
            && !self.in_menu
        {
            self.game_key(key, cx);
        }
        self.games.tick(now);
        self.games.sync_image(w);
        #[cfg(target_family = "wasm")]
        playing(self.games.active());
        if self.games.pad.scheduled || cfg!(test) {
            return;
        }
        self.games.pad.scheduled = true;
        let weak = cx.weak_entity();
        w.on_next_frame(move |w, cx| Self::poll_game(weak, w, cx));
    }

    // Sample controllers on the display clock without rebuilding all the
    // shelves or a stationary board for every poll.
    fn poll_game(weak: gpui::WeakEntity<Self>, w: &mut Window, cx: &mut App) {
        let again = weak
            .update(cx, |app, cx| {
                let g = &mut app.games;
                g.pad.scheduled = false;
                if app.shelf != Shelf::Games || app.player.is_some() || app.reader.is_some() {
                    return false;
                }
                let now = motion::now();
                let mut status = g.pad.read();
                #[cfg(all(not(test), not(target_os = "tvos"), not(target_family = "wasm")))]
                if !w.is_window_active() {
                    status |= 512
                }
                if status & 512 != 0 {
                    status &= 128 | 256 | 512
                }
                let pending = status != g.pad.status || status & 15 != 0 && now >= g.pad.repeat;
                let moving = g.pause.is_none() && g.simulating();
                if pending || moving || g.room.as_ref().is_some_and(room::Room::pending) {
                    g.pad.sample = Some(status);
                    cx.notify();
                    return false;
                }
                g.pad.scheduled = true;
                true
            })
            .unwrap_or(false);
        if again {
            w.on_next_frame(move |w, cx| Self::poll_game(weak, w, cx));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn idle_remote_display_and_start_screen_are_not_stalled_simulations() {
        let mut g = Games::default();
        g.play = Some(Play::Display);
        g.tick(1.);
        g.tick(10001.);
        assert_eq!(g.pause, None);
        g.start(3, false);
        g.tick(1.);
        g.tick(10001.);
        assert_eq!(g.pause, None);
        if let Some(Play::Run(r)) = &mut g.play {
            r.running = true
        }
        g.tick(12001.);
        assert_eq!(g.pause, Some(0));
    }
    #[test]
    fn display_preserves_pixel_order_and_bgra_colors() {
        let mut frame = [0; 256];
        frame[0] = 128;
        frame[255] = 1;
        let image = display(frame);
        let data = image.as_bytes(0).unwrap();
        assert_eq!(data.len(), 128 * 64 * 4);
        assert_eq!(&data[..4], &[206, 252, 138, 255]);
        assert_eq!(&data[8..12], &[30, 17, 7, 255]);
        assert_eq!(&data[512..520], &data[..8]);
        assert_eq!(&data[data.len() - 4..], &data[..4]);
    }
    #[test]
    fn controller_edges_repeat_directions_only() {
        let mut pad = Pad::default();
        assert_eq!(pad.edge(144, 0.), Some("enter"));
        assert_eq!(pad.edge(144, 990.), None);
        assert_eq!(pad.edge(132, 1000.), Some("left"));
        assert_eq!(pad.edge(132, 1150.), None);
        assert_eq!(pad.edge(132, 1350.), Some("left"));
        assert_eq!(pad.edge(0, 1500.), None);
    }
}
