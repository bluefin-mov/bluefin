//! Shared GPUI games shelf. Active play owns input until the host exits.
use super::*;
mod arcade;
mod boards;
mod bookmarks;
mod collection;
mod controller;
mod delivery;
mod extras;
mod guide;
#[cfg(not(target_os = "tvos"))]
mod homebrew;
mod maker;
#[cfg(not(target_family = "wasm"))]
mod network;
mod party;
mod resources;
mod samples;
mod saves;
mod shelf;
mod source_sync;
mod table;
mod transfer;
#[cfg(target_os = "tvos")]
mod tv_console;
use samples::System;
use shelf::{Group, Row};
mod cartridge;
mod chip;
#[cfg(not(any(target_family = "wasm", target_os = "tvos")))]
mod emulator;
mod import;
#[cfg(not(any(target_family = "wasm", target_os = "tvos")))]
mod library;
mod nes;
mod room;
mod view;
use bluefin_universal::connect::games::Ports;
use boards::{Light, Pairs, Quiz, Run, seed};
use import::Personal;
use serde_json::{Value, json};

const BEACON: usize = 10;
const EXTRAS: usize = BEACON + 1;
const MAKER: usize = EXTRAS + extras::TITLES.len();
const CLASSICS: usize = MAKER + 1;
const PARTIES: usize = CLASSICS + collection::CATALOG.len();
const BUILTINS: usize = PARTIES + if CONNECT { 2 } else { 0 };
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
const CATALOG: [(&str, &str, &str); EXTRAS] = [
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
    (
        "prism",
        "Prism Break",
        "Bounce the ball through glass bricks. Catch powerups and clear every layer.",
    ),
    (
        "current",
        "Current Runner",
        "Collect pearls and steer clear of your growing trail.",
    ),
    (
        "stars",
        "Star Catch",
        "Catch falling stars and dodge the rocks.",
    ),
    (
        "chess",
        "Chess",
        "Play a friend. Choose a piece to see its legal moves.",
    ),
    (
        "checkers",
        "Checkers",
        "Chain jumps and crown your pieces. Captures are required.",
    ),
    (
        "siege",
        "Signal Siege",
        "Pass the screen in secret. Outrank your rival and capture their beacon.",
    ),
    (
        "beacon-sprint",
        "Beacon Sprint",
        "Run, wall kick and catch updrafts through 12 rooftop courses.",
    ),
];
const PARTY: [(&str, &str, &str); 2] = [
    (
        "captions",
        "Caption Current",
        "Write your funniest answer, then vote without knowing who wrote it.",
    ),
    (
        "majority",
        "Common Ground",
        "Guess what your friends will choose. The majority scores.",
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
    Extra(Box<extras::Extra>),
    Maker(Box<maker::Maker>),
    Arcade(Box<arcade::Arcade>),
    Table(Box<table::Table>),
    Party(Box<party::Party>),
    Setup(shelf::Route),
    Lobby,
    Receive,
    Display,
    Light(Light),
    Pairs(Pairs),
    Quiz(Quiz),
    Run(Run),
    Chip(Box<chip::Machine>),
    #[cfg(not(any(target_family = "wasm", target_os = "tvos")))]
    External,
    Nes(Box<nes::Console>),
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
    menu_scroll: gpui::ScrollHandle,
    guiding: bool,
    access: resources::Gate,
    bookmarks: bookmarks::Bookmarks,
    sources: source_sync::Sources,
    #[cfg(not(target_family = "wasm"))]
    network: network::Source,
    draft: String,
    levels: Vec<String>,
    group: Group,
    system: Option<System>,
    offset: usize,
    pad: Pad,
    last: f64,
    room: Option<room::Room>,
    controller: Option<room::Room>,
    timeline: chip::Timeline,
    pub(super) theater: bool,
    image: Option<Arc<RenderImage>>,
    preview: Option<Arc<RenderImage>>,
    preview_upload: Option<Arc<RenderImage>>,
    uploaded: Option<Arc<RenderImage>>,
    invitation: Option<Arc<RenderImage>>,
    suspended: Option<(usize, Box<nes::Console>)>,
    saved: Value,
    best: u32,
    beacon_stage: usize,
    notice: String,
}
impl Default for Games {
    fn default() -> Self {
        let saved = if cfg!(test) {
            Value::Null
        } else {
            host::game_save().unwrap_or_default()
        };
        let beacon_stage = serde_json::from_value(saved[2].clone()).unwrap_or_default();
        let best = serde_json::from_value(saved[1].clone()).unwrap_or_default();
        let draft = saved[3]
            .as_str()
            .and_then(|d| maker::Maker::draft(d.as_bytes()))
            .map(|m| m.encode())
            .unwrap_or_default();
        let levels: Vec<String> = saved[4]
            .as_array()
            .into_iter()
            .flatten()
            .take(24)
            .filter_map(|v| maker::Maker::parse(v.as_str()?.as_bytes()).map(|m| m.encode()))
            .collect();
        let bookmarks = bookmarks::Bookmarks::load(&saved[5]);
        let saved = Light::load(&saved[0]).map_or(Value::Null, |board| board.save());
        let mut games = Self {
            rows: CATALOG
                .iter()
                .map(|(id, title, hint)| tile(id, title, hint))
                .chain(
                    extras::TITLES
                        .iter()
                        .enumerate()
                        .map(|(i, (name, hint, _))| tile(&format!("puzzle-{i}"), name, hint)),
                )
                .chain([tile(
                    "maker",
                    "Game Maker",
                    "Build a maze, hide gems and challenge a friend to escape.",
                )])
                .chain(
                    collection::CATALOG
                        .iter()
                        .chain(PARTY.iter().take(BUILTINS - PARTIES))
                        .map(|(id, title, hint)| tile(id, title, hint)),
                )
                .collect(),
            access: resources::Gate::default(),
            bookmarks,
            sources: Default::default(),
            #[cfg(not(target_family = "wasm"))]
            network: Default::default(),
            personal: Vec::new(),
            #[cfg(not(any(target_family = "wasm", target_os = "tvos")))]
            library: Default::default(),
            play: None,
            index: 0,
            cursor: 0,
            pause: None,
            menu_scroll: Default::default(),
            guiding: false,
            draft,
            levels,
            group: Group::All,
            system: None,
            offset: 0,
            pad: Default::default(),
            last: 0.,
            room: None,
            controller: None,
            timeline: Default::default(),
            theater: false,
            image: None,
            preview: None,
            preview_upload: None,
            uploaded: None,
            invitation: None,
            suspended: None,
            saved,
            best,
            beacon_stage,
            notice: String::new(),
        };
        for (i, data) in games.levels.clone().into_iter().enumerate() {
            let m = maker::Maker::parse(data.as_bytes()).unwrap();
            games.add_level(i, m.title(), data);
        }
        games
    }
}
#[cfg(target_family = "wasm")]
use crate::host::android_tv;
#[cfg(not(target_family = "wasm"))]
fn android_tv() -> bool {
    false
}

impl Games {
    fn personal_status(&self, index: usize) -> String {
        match &self.personal[index - BUILTINS] {
            #[cfg(target_family = "wasm")]
            Personal::WebSteam(id) => return format!("Steam required  ·  App {id}"),
            Personal::Level(_) => "Your maze  ·  Play or edit",
            Personal::MemoryNes(_) | Personal::MemoryHandheld(_) | Personal::MemoryCart(..)
                if cfg!(target_os = "tvos") || android_tv() =>
            {
                "Phone or controller"
            }
            Personal::MemoryCart(kind, _) => return format!("{}  ·  Play here", kind.name()),
            #[cfg(not(any(target_family = "wasm", target_os = "tvos")))]
            Personal::Cart(kind, _) => return format!("{}  ·  Local play", kind.name()),
            Personal::MemoryNes(_) => "NES  ·  Play here",
            Personal::MemoryHandheld(_) => "Game Boy or Game Boy Color  ·  Play here",
            #[cfg(not(any(target_family = "wasm", target_os = "tvos")))]
            Personal::Handheld(_) => "Game Boy or Game Boy Color  ·  Local play",
            Personal::Chip(_) | Personal::SuperChip(_) => "Play here  ·  No controller required",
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
                    "Resume here  ·  Local play"
                } else {
                    "Play here  ·  Local play"
                }
            }
        }
        .into()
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
        if self.suspended.is_none() {
            self.preview = None;
        }
        retire(w, &mut self.uploaded, self.image.as_ref());
        retire(w, &mut self.preview_upload, self.preview.as_ref());
        let qr = self.invitation_room().and_then(|room| room.qr.clone());
        retire(w, &mut self.invitation, qr.as_ref());
    }
    // Idle menus and remote screens legitimately receive no frames for
    // several seconds. Only a local simulation can fall behind its clock.
    fn simulating(&self) -> bool {
        match &self.play {
            Some(Play::Extra(game)) => game.running(),
            Some(Play::Arcade(game)) => game.running(),
            Some(Play::Chip(vm)) => !vm.stopped,
            Some(Play::Run(run)) => run.running && !run.lost,
            Some(Play::Nes(game)) => !game.stopped,
            _ => false,
        }
    }
    fn time_sensitive(&self) -> bool {
        match self.play.as_ref() {
            Some(Play::Chip(_) | Play::Run(_) | Play::Display | Play::Arcade(_)) => true,
            Some(Play::Nes(_)) => true,
            _ => false,
        }
    }
    fn pause(&mut self) {
        self.timeline.clear();
        self.pause = Some(0);
        self.menu_scroll.scroll_to_item(0);
        for room in self.room.iter().chain(&self.controller) {
            room.pause(true);
        }
        if let Some(Play::Chip(vm)) = &mut self.play {
            vm.release_keys();
        }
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
        if !cfg!(test)
            && !host::save_game(json!([
                self.saved,
                self.best,
                self.beacon_stage,
                self.draft,
                self.levels,
                self.bookmarks.save()
            ]))
        {
            self.notice = "Progress available in this session only".into()
        }
    }
    pub(super) fn enter_library(&mut self) {
        self.sources.recheck();
        self.access.activate();
    }
    pub(super) fn release_controller(&mut self) {
        self.access.revoke();
        #[cfg(target_family = "wasm")]
        import::cancel_game_imports();
        #[cfg(not(target_family = "wasm"))]
        self.network.cancel();
        #[cfg(any(target_os = "linux", target_os = "windows", target_os = "macos"))]
        {
            self.pad.device = None;
            self.pad.sample = None;
        }
    }
    pub(super) fn leave(&mut self) {
        self.access.activate();
        if let Some(Play::Nes(mut game)) = self.play.take() {
            game.suspend();
            if game.save_failed() {
                self.notice = "Battery save failed. Your previous save is unchanged.".into();
            }
            if !game.stopped && !game.is_portable() {
                self.preview = self.image.take();
                self.suspended = Some((self.index, game));
            }
        }
        self.play = None;
        self.timeline.clear();
        self.image = None;
        self.room = None;
        self.controller = None;
        self.pause = None;
        self.guiding = false;
        self.last = 0.;
        #[cfg(target_family = "wasm")]
        playing(false);
    }
    fn sharing(&self) -> bool {
        self.pad.status & 256 != 0
    }
    fn receive_cartridge(&mut self) {
        let Some((
            transfer::Received {
                title,
                cart: game,
                source,
            },
            service,
        )) = self.room.as_ref().and_then(room::Room::accept_cartridge)
        else {
            self.leave();
            self.notice = "Unsupported cartridge. Check its format and try again.".into();
            return;
        };
        let index = self
            .personal
            .iter()
            .position(|p| import::same(p, &game))
            .unwrap_or(self.personal.len());
        if let transfer::Source::Phone(battery) = source {
            let Personal::MemoryHandheld(bytes) = game else {
                self.leave();
                return;
            };
            let Some(mut console) = nes::Console::portable(bytes.clone(), battery) else {
                self.leave();
                self.notice = "The phone save is incompatible with this cartridge.".into();
                return;
            };
            self.add(title, Personal::MemoryHandheld(bytes));
            if index >= self.personal.len() {
                self.leave();
                return;
            }
            self.index = BUILTINS + index;
            console.resume(self.pad.status);
            self.play = Some(Play::Nes(console));
            self.image = None;
            self.last = 0.;
            return;
        }
        self.add(title, game);
        if index < self.personal.len() && matches!(source, transfer::Source::Adaptive(_)) {
            if service == room::Service::Display {
                self.play = Some(Play::Display);
                self.cursor = 5;
            } else {
                self.start(BUILTINS + index, false);
            }
            return;
        }
        if index < self.personal.len() {
            self.start(BUILTINS + index, false);
        }
        if !matches!(self.play, Some(Play::Nes(_))) {
            self.leave();
            self.notice =
                "Couldn’t load the cartridge. Check the format and library limits.".into();
        }
    }
    fn can_invite(&self) -> bool {
        matches!(self.play, Some(Play::Nes(_)))
            || CONNECT
                && (matches!(self.play, Some(Play::Quiz(_) | Play::Chip(_)))
                    || matches!(&self.play, Some(Play::Table(t)) if t.remote_board().is_some() && !t.finished()))
    }
    fn options(&self) -> Vec<&'static str> {
        let mut items = vec!["Resume"];
        let portable = matches!(&self.play,Some(Play::Nes(g)) if g.is_portable());
        if !portable && !matches!(self.play, Some(Play::Display | Play::Lobby | Play::Receive)) {
            items.push("Restart")
        }
        if self.can_control() {
            if let Some(controller) = &self.controller {
                items.push(if controller.shares_picture() {
                    "Disconnect keypad"
                } else {
                    "Close controller"
                });
            } else {
                items.push("Invite controller");
                if matches!(self.play, Some(Play::Display)) {
                    items.push("Invite a keypad");
                }
            }
        }
        if self.index == CLASSICS && matches!(self.play, Some(Play::Chip(_))) {
            items.push("Reset cave puzzle");
        }
        if let Some(Play::Nes(console)) = &self.play {
            items.push(if console.scanlines {
                "Turn off scanlines"
            } else {
                "Turn on scanlines"
            });
        }
        if let Some(Play::Nes(console)) = &self.play {
            items.push("Switch flat / theater");
            if self.room.is_none() {
                items.push(if console.rewind_enabled() {
                    "Disable rewind"
                } else {
                    "Enable rewind"
                });
                if console.supports_run_ahead() {
                    items.push(if console.run_ahead() {
                        "Disable run-ahead"
                    } else {
                        "Enable run-ahead"
                    });
                }
                if console.can_rewind() {
                    items.push("Rewind up to 5 seconds");
                }
            }
        }
        if !portable && self.can_invite() {
            if let Some(Play::Nes(console)) = &self.play
                && self.room.is_none()
            {
                items.push("Use phone as Player 1");
                if console.supports_second_pad() {
                    items.extend(["Use phone as Player 2", "Use two phones"]);
                }
            } else {
                items.push(if self.room.is_some() {
                    "Close room"
                } else if matches!(self.play, Some(Play::Table(_))) {
                    "Invite opponent"
                } else {
                    "Invite phones"
                })
            }
        }
        #[cfg(not(any(target_family = "wasm", target_os = "tvos")))]
        if !portable
            && matches!(self.play, Some(Play::Nes(_)))
            && matches!(
                self.personal.get(self.index.saturating_sub(BUILTINS)),
                Some(Personal::Nes(_) | Personal::Handheld(_) | Personal::Cart(..))
            )
        {
            items.push("Open in emulator")
        }
        if let Some(Play::Maker(m)) = &self.play {
            items.push(if m.editing() {
                "Play test"
            } else {
                "Edit maze"
            });
            if m.solvable() {
                items.push("Save in My games");
                #[cfg(not(target_os = "tvos"))]
                items.push("Export level");
            }
        }
        items.push("How to play");
        items.push("Exit game");
        items
    }
    fn start(&mut self, index: usize, restart: bool) {
        self.controller = None;
        // A confirmed cartridge or sample keeps the room that just
        // switched from transfer or selection to game input.
        if restart || !matches!(self.play, Some(Play::Receive | Play::Lobby)) {
            self.room = None;
        }
        self.access.activate();
        #[cfg(target_family = "wasm")]
        import::cancel_game_imports();
        #[cfg(not(target_family = "wasm"))]
        self.network.cancel();
        self.pause = None;
        self.image = None;
        self.timeline.clear();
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
            4..=6 => Play::Arcade(Box::new(arcade::Arcade::new(index - 4, seed().into()))),
            BEACON => Play::Arcade(Box::new(arcade::Arcade::courier(self.beacon_stage))),
            7..=9 => {
                self.cursor = if index == 9 { 0 } else { 52 };
                Play::Table(Box::new(table::Table::new(index - 7, seed().into())))
            }
            i if i < MAKER => Play::Extra(Box::new(extras::Extra::new(i - EXTRAS))),
            MAKER => Play::Maker(Box::new(
                maker::Maker::draft(self.draft.as_bytes()).unwrap_or_else(maker::Maker::new),
            )),
            i if i < PARTIES => Play::Chip(collection::start(i - CLASSICS)),
            i if i < BUILTINS => {
                let game = party::Party::new(i - PARTIES, seed().into());
                if !cfg!(test) {
                    self.room = Some(room::Room::start(game.service()));
                }
                Play::Party(Box::new(game))
            }
            _ => {
                match self.personal.get(index - BUILTINS) {
                    #[cfg(target_family = "wasm")]
                    Some(Personal::WebSteam(id)) => Play::Setup(shelf::Route::LocalSteam(*id)),
                    Some(Personal::Level(data)) => {
                        let Some(mut m) = maker::Maker::parse(data.as_bytes()) else {
                            return;
                        };
                        m.play();
                        Play::Maker(Box::new(m))
                    }
                    Some(Personal::SuperChip(data)) => {
                        self.cursor = 5;
                        let Some(vm) = chip::Machine::new_super(data) else {
                            return;
                        };
                        Play::Chip(Box::new(vm))
                    }
                    Some(Personal::Chip(data)) => {
                        self.cursor = 5;
                        let Some(vm) = chip::Machine::new(data) else {
                            return;
                        };
                        Play::Chip(Box::new(vm))
                    }
                    Some(personal) if personal.console() => {
                        if restart && let Some(Play::Nes(game)) = &mut self.play {
                            game.checkpoint();
                        }
                        let cached = (!restart
                            && self.suspended.as_ref().is_some_and(|(i, _)| *i == index))
                        .then(|| self.suspended.take().unwrap().1);
                        let Some(mut game) = cached.or_else(|| personal.load_console()) else {
                            #[cfg(not(any(target_family = "wasm", target_os = "tvos")))]
                            {
                                if matches!(
                                    personal,
                                    Personal::MemoryNes(_)
                                        | Personal::MemoryHandheld(_)
                                        | Personal::MemoryCart(..)
                                ) {
                                    self.notice = "Couldn’t load this cartridge.".into();
                                } else {
                                    self.play = Some(Play::External);
                                }
                            }
                            #[cfg(any(target_family = "wasm", target_os = "tvos"))]
                            {
                                self.notice =
                                "Couldn’t load this cartridge. Check the system and cartridge format."
                                    .into();
                            }
                            return;
                        };
                        // Drain the previous console before attaching the replacement.
                        drop(self.play.take());
                        game.resume(self.pad.status);
                        // Offer a scoped phone invitation when the TV has no physical pad.
                        if self.room.is_none()
                            && (cfg!(target_os = "tvos") || android_tv())
                            && self.pad.read() & 128 == 0
                            && !cfg!(test)
                        {
                            self.room =
                                Some(room::Room::start(room::Service::Controller(Ports::One)));
                        }
                        Play::Nes(game)
                    }
                    Some(
                        Personal::MemoryNes(_)
                        | Personal::MemoryHandheld(_)
                        | Personal::MemoryCart(..),
                    ) => unreachable!(),
                    #[cfg(not(any(target_family = "wasm", target_os = "tvos")))]
                    Some(_) => Play::External,
                    None => return,
                }
            }
        });
    }
    fn pause_action(&mut self, n: usize) {
        let Some(&label) = self.options().get(n) else {
            return;
        };
        self.pause = None;
        self.guiding = false;
        self.last = 0.;
        match label {
            "How to play" => {
                self.pause = Some(n);
                self.guiding = true;
            }
            "Edit maze" | "Play test" => {
                if let Some(Play::Maker(m)) = &mut self.play {
                    m.key("maker-toggle")
                }
            }
            "Save in My games" => self.save_level(),
            "Restart" => {
                self.room = None;
                self.start(self.index, true)
            }
            #[cfg(not(any(target_family = "wasm", target_os = "tvos")))]
            "Open in emulator" => {
                self.leave();
                self.play = Some(Play::External);
            }
            "Resume" => {
                if let Some(Play::Nes(console)) = &mut self.play {
                    console.resume(self.pad.status)
                }
            }
            "Exit game" => self.leave(),
            "Reset cave puzzle" => {
                if let Some(Play::Chip(vm)) = &mut self.play {
                    vm.press(4)
                }
            }
            "Invite controller" => {
                let room = room::Room::start(room::Service::Buttons);
                room.publish(controller::legend(matches!(self.play, Some(Play::Display))));
                self.controller = Some(room);
            }
            "Close controller" | "Disconnect keypad" => {
                if let Some(source) = &self.room {
                    source.revoke_controller();
                }
                self.controller = None;
            }
            "Turn on scanlines" | "Turn off scanlines" => {
                if let Some(Play::Nes(console)) = &mut self.play {
                    console.scanlines = !console.scanlines;
                }
            }
            "Switch flat / theater" => self.theater = !self.theater,
            "Enable run-ahead" | "Disable run-ahead" => {
                if let Some(Play::Nes(console)) = &mut self.play
                    && self.room.is_none()
                {
                    console.set_run_ahead(label == "Enable run-ahead");
                }
            }
            "Disable rewind" | "Enable rewind" | "Rewind up to 5 seconds" => {
                if let Some(Play::Nes(console)) = &mut self.play
                    && self.room.is_none()
                {
                    if label.starts_with("Rewind") {
                        if !console.rewind() {
                            self.notice = "That rewind point could not be restored.".into();
                        }
                    } else {
                        console.set_rewind(label == "Enable rewind");
                        if label == "Enable rewind" && !console.can_rewind() {
                            console.set_rewind(false);
                            self.notice = "Rewind is unavailable for this cartridge.".into();
                        }
                    }
                }
            }
            "Close room" => {
                self.timeline.clear();
                self.room = None;
                if let Some(Play::Table(t)) = &mut self.play {
                    t.set_remote(false)
                }
            }
            "Use phone as Player 1" | "Use phone as Player 2" | "Use two phones" => {
                if let Some(Play::Nes(console)) = &mut self.play {
                    console.set_rewind(false);
                    console.set_run_ahead(false);
                }
                let ports = match label {
                    "Use phone as Player 2" => Ports::Two,
                    "Use two phones" => Ports::Both,
                    _ => Ports::One,
                };
                self.room = Some(room::Room::start(room::Service::Controller(ports)));
            }
            "Invite a keypad" => {
                self.controller = Some(room::Room::start(room::Service::SharedKeypad));
                if let Some(worker) = &self.room {
                    worker.republish();
                }
            }
            "Invite opponent" => {
                if let Some(Play::Table(t)) = &mut self.play {
                    t.set_remote(true);
                    self.room = Some(room::Room::start(room::Service::Board))
                }
            }
            "Invite phones" => {
                let room = if let Some(Play::Chip(vm)) = &self.play {
                    let room = room::Room::start(room::Service::Keypad);
                    room.publish(vm.frame());
                    room
                } else {
                    room::Room::start(room::Service::Answers)
                };
                self.room = Some(room);
            }
            _ => {}
        }
        if self.pause.is_none()
            && label != "Resume"
            && label != "Restart"
            && let Some(Play::Nes(game)) = &mut self.play
        {
            game.resume(self.pad.status)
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
        self.poll_rooms();
        if let Some(Play::Nes(console)) = &mut self.play
            && console.is_portable()
            && let Some(room) = &self.room
        {
            if room.ended() {
                self.leave();
                self.notice =
                    "Phone disconnected. Your last confirmed phone save is available there.".into();
                return;
            }
            let status = room.portable_checkpoint(console.take_portable_save());
            if self.pause.is_some() {
                self.notice = if console.save_failed() {
                    "No compatible battery save available."
                } else {
                    status
                }
                .into();
            }
        }
        if self.pause.is_some() {
            return;
        }
        if delta > 750. && self.simulating() {
            self.pause();
            return;
        }
        if matches!(self.play, Some(Play::Lobby)) {
            if let Some(system) = self.room.as_ref().and_then(room::Room::claim_game) {
                self.play_example(system);
                if !matches!(self.play, Some(Play::Nes(_))) {
                    self.leave();
                    self.notice = "Couldn’t open that game. Try it from Emulators.".into();
                }
            }
            return;
        }
        // A phone can start an idle game after minutes without a redraw.
        let delta = if self.controller.is_some() && !self.simulating() {
            0.
        } else {
            delta
        };
        self.controller_input();
        let sharing = self.sharing();
        match self.play.as_mut() {
            Some(Play::Nes(game)) => {
                let Some((phones, assigned)) =
                    self.room.as_ref().map_or(Some(([0, 0], 0)), |room| {
                        room.pads(now, game.frame_due(delta), game.layout())
                    })
                else {
                    return;
                };
                game.second_pad(phones[1]);
                let local = if assigned & 1 != 0 {
                    0
                } else {
                    self.pad.status
                };
                if let Some(frame) = game.tick(delta, local | phones[0]) {
                    self.image = Some(frame)
                }
            }
            Some(Play::Display) => {
                if let Some(frame) = self.room.as_ref().and_then(|room| room.screen(now)) {
                    if let Some(pixels) = frame
                        && let Some(keypad) = &self.controller
                        && keypad.shares_picture()
                    {
                        keypad.publish(pixels);
                    }
                    self.image = frame.map(display);
                }
            }
            Some(Play::Extra(game)) => game.tick(delta),
            Some(Play::Arcade(game)) => {
                game.tick(delta, self.pad.status);
                if let Some(next) = game.next_beacon_stage()
                    && next != self.beacon_stage
                {
                    self.beacon_stage = next;
                    self.persist();
                }
            }
            Some(Play::Table(game)) => {
                if let Some(room) = &self.room {
                    room.board(game, &mut self.cursor, self.index == 7)
                }
            }
            Some(Play::Party(game)) => game.tick(self.room.as_ref()),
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
                let preview = if let Some(room) = &self.room {
                    let (at, keys) = room.timed_keys();
                    let id = self.timeline.advance(m, delta, at, keys);
                    // Keep frame IDs current without repacking stationary pixels.
                    let pixels = m.dirty.then(|| m.frame());
                    room.publish_at(pixels, Some(id));
                    pixels
                } else {
                    m.tick(delta);
                    None
                };
                if std::mem::take(&mut m.dirty) {
                    self.image = Some(if m.is_super() {
                        let (width, height) = m.dimensions();
                        let mut out =
                            image::RgbaImage::new((width * 2) as u32, (height * 2) as u32);
                        for y in 0..height {
                            for x in 0..width {
                                let pixel = if m.pixel(x, y) {
                                    [206, 252, 138, 255]
                                } else {
                                    [30, 17, 7, 255]
                                };
                                for dy in 0..2 {
                                    for dx in 0..2 {
                                        out.put_pixel(
                                            (x * 2 + dx) as u32,
                                            (y * 2 + dy) as u32,
                                            image::Rgba(pixel),
                                        );
                                    }
                                }
                            }
                        }
                        Arc::new(RenderImage::new([image::Frame::new(out)]))
                    } else {
                        display(preview.unwrap_or_else(|| m.frame()))
                    });
                }
            }
            _ => {}
        }
    }
}
impl Bluefin {
    pub(super) fn open_game_library(&mut self, cx: &mut Context<Self>) {
        self.browse(Shelf::Games);
        self.game_group(Group::Library, cx);
        self.changed(cx);
    }
    pub(super) fn launch_game(&mut self, index: usize, cx: &mut Context<Self>) {
        self.in_menu = false;
        self.searching = false;
        self.selected = index;
        let Some(row) = self.games.shelf().get(index).copied() else {
            return;
        };
        self.games.notice.clear();
        match row {
            Row::Game(i) => self.games.start(i, false),
            Row::Choose(system) => {
                self.game_group(Group::Emulators, cx);
                self.games.system = Some(system);
            }
            Row::Example(system) => self.games.play_example(system),
            Row::Systems => self.all_systems(cx),
            Row::SystemPage(offset) => {
                self.games.offset = offset;
                self.selected = 0;
                self.scroll.set_offset(Default::default());
            }
            Row::Source => self.add_game_source(cx),
            #[cfg(not(target_os = "tvos"))]
            Row::Discover => self.game_group(Group::Homebrew, cx),
            #[cfg(not(target_os = "tvos"))]
            Row::Library => self.game_group(Group::Library, cx),
            Row::RememberLink => {
                if self.games.bookmarks.remember() {
                    self.games.notice =
                        "Source saved. Choose Refresh to check for new games.".into();
                    self.games.persist();
                } else {
                    self.games.notice = "You can remember up to 16 different game sources.".into();
                }
            }
            Row::Reload(i) => {
                #[cfg(target_family = "wasm")]
                self.reload_game_source(i, cx);
                #[cfg(not(target_family = "wasm"))]
                {
                    let address = self.games.bookmarks.links.get(i).cloned();
                    self.review_game_source(address.as_deref());
                }
            }
            Row::SyncLink(i) => self.sync_choice(i, cx),
            Row::Harbor => self.harbor_lights(cx),
            Row::ForgetLink(i) => {
                if let Some(link) = self.games.bookmarks.links.get(i).cloned() {
                    self.stop_sync(&link);
                    self.games.sources.forget(&link);
                }
                if self.games.bookmarks.forget(i) {
                    self.games.bookmarks.candidate = None;
                    self.games.notice =
                        "Source forgotten. Games already imported stay in this session.".into();
                    self.games.persist();
                    self.selected = index
                        .saturating_sub(1)
                        .min(self.games.shelf().len().saturating_sub(1));
                }
            }
            #[cfg(not(target_family = "wasm"))]
            Row::CancelSource => {
                self.games.network.cancel();
                self.selected = 0;
            }
            Row::Remote => {
                self.browse(Shelf::Remote);
                self.changed(cx);
                return;
            }
            Row::Receive => {
                self.games.play = Some(Play::Receive);
                self.games.image = None;
                self.games.room = Some(room::Room::start(room::Service::Receive));
            }
            Row::PhonePlay => {
                self.games.play = Some(Play::Lobby);
                self.games.image = None;
                self.games.room = Some(room::Room::start(room::Service::Picker));
            }
            Row::Phone => {
                self.games.play = Some(Play::Display);
                self.games.cursor = 5;
                self.games.room = Some(room::Room::start(room::Service::Display));
            }
            Row::Route(route) => {
                self.games.cursor = 0;
                self.games.play = Some(Play::Setup(route))
            }
            Row::Page(start) => self.show_import(start),
            #[cfg(not(target_os = "tvos"))]
            Row::Files => self.add_games(false, cx),
            #[cfg(not(target_os = "tvos"))]
            Row::Folder => self.add_games(true, cx),
            #[cfg(not(any(target_family = "wasm", target_os = "tvos")))]
            Row::Remember => self.remember_game_folder(cx),
        }
        cx.notify();
    }
    pub(super) fn game_key(&mut self, key: &str, cx: &mut Context<Self>) {
        let key = if matches!(key, "enter" | "space") && self.games.pause.is_none() {
            match &self.games.play {
                Some(Play::Maker(m)) => m.selected_action().unwrap_or(key),
                _ => key,
            }
        } else {
            key
        };
        #[cfg(not(any(target_family = "wasm", target_os = "tvos")))]
        if matches!(self.games.play, Some(Play::External)) {
            if matches!(key, "choose-emulator" | "e") {
                self.choose_game_emulator(cx);
                return;
            }
            if matches!(key, "default-emulator" | "d") {
                self.reset_game_emulator(cx);
                return;
            }
        }
        if matches!(key, "maker-save" | "maker-export")
            && self.games.pause.is_none()
            && matches!(self.games.play, Some(Play::Maker(_)))
        {
            let action = if key == "maker-save" {
                "Save in My games"
            } else {
                "Export level"
            };
            if let Some(i) = self.games.options().iter().position(|item| *item == action) {
                self.game_option(i, cx);
            } else {
                self.games.notice = "Finish a playable maze first.".into();
            }
            cx.notify();
            return;
        }
        let direction = ACTIONS[..4].iter().position(|k| *k == key);
        let select = matches!(key, "enter" | "space");
        let back = matches!(key, "escape" | "back" | "tab");
        let g = &mut self.games;
        if !g.active() {
            let last = g.shelf().len().saturating_sub(1);
            if key == "right" {
                let group = g.group.next();
                self.game_group(group, cx);
                return;
            }
            if back || key == "left" || (key == "up" && self.selected == 0) {
                #[cfg(not(target_os = "tvos"))]
                if g.group == Group::Homebrew {
                    self.game_group(Group::Library, cx);
                    return;
                }
                if g.group == Group::Emulators && g.system.is_some() {
                    self.all_systems(cx);
                    return;
                }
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
        } else if g.guiding {
            if back || select {
                g.guiding = false;
                g.pause_action(0);
            }
        } else if key == "how-to" {
            g.pause();
            g.guiding = true;
        } else if let Some(i) = g.pause {
            let n = g.options().len();
            if back {
                g.leave()
            } else if select {
                self.game_option(i, cx)
            } else if let Some(d) = direction {
                let index = (i + if d % 2 == 0 { n - 1 } else { 1 }) % n;
                g.pause = Some(index);
                g.menu_scroll
                    .scroll_to_item(index + 1 + usize::from(!g.notice.is_empty()));
            }
        } else if let Some(Play::Setup(route)) = g.play {
            if back {
                g.leave()
            } else if select {
                route.open(g, cx);
                #[cfg(not(target_os = "tvos"))]
                if matches!(route, shelf::Route::Homebrew(_)) {
                    // Keep the next file gesture within one key press on return.
                    self.selected = 0;
                    self.scroll.set_offset(Default::default());
                }
            }
        } else if back && matches!(g.play, Some(Play::Receive | Play::Lobby)) {
            g.leave()
        } else if back {
            #[cfg(not(any(target_family = "wasm", target_os = "tvos")))]
            if matches!(g.play, Some(Play::External)) {
                g.leave();
                cx.notify();
                return;
            }
            g.pause()
        } else if g.finished() {
            if select {
                if matches!(&g.play,Some(Play::Nes(c)) if c.is_portable()) {
                    g.pause();
                    return;
                }
                g.room = None;
                g.start(g.index, true)
            }
        } else {
            match g.play.as_mut().unwrap() {
                Play::Setup(_) => unreachable!(),
                Play::Extra(game) => game.key(key),
                Play::Maker(m) => {
                    m.key(key);
                    if g.index == MAKER && m.editing() {
                        let data = m.encode();
                        if g.draft != data {
                            g.draft = data;
                            g.persist()
                        }
                    }
                }
                Play::Arcade(_) | Play::Run(_) => g.arcade_input(key),
                Play::Table(game) => {
                    if g.room.is_none()
                        || game.finished()
                        || !game.remote_board().is_some_and(|(_, guest)| guest)
                    {
                        game.key(key, &mut g.cursor)
                    }
                }
                Play::Party(game) => game.key(key, &mut g.cursor, g.room.as_ref()),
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
                        // Match the 2×2 layout instead of rotating through a flat list.
                        g.cursor ^= if d < 2 { 2 } else { 1 };
                        if q.host.is_some() {
                            q.host = Some(g.cursor)
                        }
                    }
                }
                Play::Receive if select && g.room.as_ref().is_some_and(room::Room::received) => {
                    g.receive_cartridge();
                }
                Play::Receive | Play::Lobby => {}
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
                Play::Chip(vm) if (CLASSICS..PARTIES).contains(&g.index) => {
                    collection::key(g.index - CLASSICS, vm, key, &mut g.cursor)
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
                Play::Nes(game) => {
                    if !g.room.as_ref().is_some_and(room::Room::phone_one) {
                        game.key(key, true)
                    }
                }
                #[cfg(not(any(target_family = "wasm", target_os = "tvos")))]
                Play::External => {
                    if select {
                        match &g.personal[g.index - BUILTINS] {
                            Personal::Steam(id) => cx.open_url(&format!("steam://rungameid/{id}")),
                            Personal::Nes(path)
                            | Personal::Handheld(path)
                            | Personal::Cart(_, path)
                            | Personal::Emulator(path) => {
                                if let Err(message) = emulator::launch(path, cx) {
                                    g.notice = message.into();
                                    cx.notify();
                                    return;
                                }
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
            if self.games.time_sensitive() && self.games.pause.is_none() {
                self.games.pause()
            }
        }
        if status & 512 != 0 {
            status &= 128 | 256 | 512
        }
        // The console samples all held buttons together, not just a single
        // rising edge. Reserve Y for its menu so B and Start reach the game.
        #[cfg(target_os = "tvos")]
        if self.games.pause.is_none() && matches!(self.games.play, Some(Play::Nes(_))) {
            status = tv_console::buttons();
        }
        if status & 512 == 0 && !self.searching {
            self.sync_sources(now, cx);
        }
        let old_status = self.games.pad.status;
        #[allow(unused_mut)]
        let mut key = self.games.pad.edge(status, now);
        if self.games.pause.is_none() && matches!(self.games.play, Some(Play::Nes(_))) {
            key = (status & 8192 != 0 && old_status & 8192 == 0).then_some("escape")
        }
        // A pad can send direction and jump in the same sample. Keep both,
        // but never turn a held Up into automatic repeated jumps.
        if self.games.pause.is_none()
            && !self.in_menu
            && let Some(Play::Arcade(game)) = &mut self.games.play
            && game.is_courier()
        {
            let pressed = status & !old_status;
            if pressed & 32 == 0 {
                for (bit, action) in [(4, "left"), (8, "right"), (2, "down"), (17, "enter")] {
                    if pressed & bit != 0 {
                        game.key(action);
                    }
                }
                key = None;
            }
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
                let sync = status & 512 == 0 && !app.searching && g.source_due(now).is_some();
                if pending
                    || moving
                    || sync
                    || g.room
                        .iter()
                        .chain(&g.controller)
                        .any(|room| room.pending(now))
                {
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
