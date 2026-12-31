mod handheld;
mod hucard;
mod sega;
use cartridge::Kind;
mod nes;

use super::*;

/// Every choice is executable in this build, including without network access.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum System {
    Nes,
    GameBoy,
    Color,
    Chip,
    SuperChip,
    Cart(Kind),
}

impl System {
    // Stable wire IDs. Never use shelf indices, titles or imported paths as launch commands.
    pub(super) const PHONE: [Self; 7] = [
        Self::Nes,
        Self::GameBoy,
        Self::Color,
        Self::Cart(Kind::MasterSystem),
        Self::Cart(Kind::GameGear),
        Self::Cart(Kind::Sg1000),
        Self::Cart(Kind::PcEngine),
    ];
    const ALL: [Self; 9] = [
        Self::Nes,
        Self::GameBoy,
        Self::Color,
        Self::Chip,
        Self::SuperChip,
        Self::Cart(Kind::MasterSystem),
        Self::Cart(Kind::GameGear),
        Self::Cart(Kind::Sg1000),
        Self::Cart(Kind::PcEngine),
    ];
    pub fn name(self) -> &'static str {
        match self {
            Self::Cart(k) => k.name(),
            Self::Nes => "NES",
            Self::GameBoy => "Game Boy",
            Self::Color => "Game Boy Color",
            Self::Chip => "CHIP-8",
            Self::SuperChip => "Super-CHIP",
        }
    }
    pub fn files(self) -> &'static str {
        match self {
            Self::Cart(k) => k.files(),
            Self::Nes => "Supported .nes cartridges",
            Self::GameBoy => "Original .gb cartridges",
            Self::Color => "Color and dual-mode .gbc cartridges",
            Self::Chip => "Classic .ch8 programs",
            Self::SuperChip => "Super-CHIP 1.1 programs (.sc8 or .sch8)",
        }
    }
    pub fn input(self, tv: bool, touch: bool) -> &'static str {
        match self {
            Self::Chip | Self::SuperChip if tv => "Remote or controller",
            _ if tv => "Phone or controller",
            _ if touch => "Touch or controller",
            _ => "Keyboard or controller",
        }
    }
    pub fn example(self) -> Option<(&'static str, &'static str)> {
        Some(match self {
            Self::Chip => return None,
            Self::Cart(Kind::PcEngine) => (hucard::NAME, hucard::TIP),
            Self::Cart(Kind::GameGear) => ("Star Quay Pocket", sega::TIP),
            Self::Cart(Kind::Sg1000) => ("Star Quay Classic", sega::TIP),
            Self::Cart(Kind::MasterSystem) => (sega::NAME, sega::TIP),
            Self::Nes => (nes::NAME, nes::TIP),
            Self::GameBoy => (handheld::NAME, handheld::TIP),
            Self::Color => ("Harbor Catch Color", handheld::TIP),
            Self::SuperChip => (
                "Gate Dash",
                "Press 5 to start. Press 5 when the square is in the frame. Catch five to win. Press 5 to replay.",
            ),
        })
    }
    fn profile(game: &Personal) -> Option<Self> {
        Some(match game {
            Personal::MemoryNes(_) => Self::Nes,
            Personal::MemoryCart(kind, _) => Self::Cart(*kind),
            #[cfg(not(any(target_family = "wasm", target_os = "tvos")))]
            Personal::Cart(kind, _) => Self::Cart(*kind),
            Personal::MemoryHandheld(bytes) => {
                if matches!(bytes.get(0x143), Some(0x80 | 0xc0)) {
                    Self::Color
                } else {
                    Self::GameBoy
                }
            }
            Personal::Chip(_) => Self::Chip,
            Personal::SuperChip(_) => Self::SuperChip,
            #[cfg(not(any(target_family = "wasm", target_os = "tvos")))]
            Personal::Nes(_) => Self::Nes,
            #[cfg(not(any(target_family = "wasm", target_os = "tvos")))]
            Personal::Handheld(p) => {
                if p.extension().is_some_and(|s| s.eq_ignore_ascii_case("gbc")) {
                    Self::Color
                } else {
                    Self::GameBoy
                }
            }
            _ => return None,
        })
    }
}

impl Games {
    pub(super) fn games_for(&self, system: System) -> impl Iterator<Item = usize> + '_ {
        self.personal
            .iter()
            .enumerate()
            .filter_map(move |(i, game)| {
                (System::profile(game) == Some(system)
                    && !self.rows[BUILTINS + i].id.starts_with("game-example-"))
                .then_some(BUILTINS + i)
            })
    }
    pub(super) fn system_rows(&self, rows: &mut Vec<Row>) {
        let Some(system) = self.system else {
            rows.extend(System::ALL.map(Row::Choose));
            rows.push(Row::PhonePlay);
            rows.push(Row::Receive);
            return;
        };
        if system.example().is_some() {
            rows.push(Row::Example(system));
        } else {
            rows.push(Row::Game(CLASSICS));
        }
        #[cfg(not(target_os = "tvos"))]
        rows.push(Row::Files);
        rows.push(Row::Source);
        if system == System::Chip && CONNECT {
            rows.push(Row::Phone);
        }
        rows.push(Row::Systems);
        use shelf::PAGE;
        let mut games = self.games_for(system).skip(self.offset).peekable();
        if self.offset >= PAGE {
            rows.push(Row::SystemPage(self.offset - PAGE));
        }
        rows.extend(games.by_ref().take(PAGE).map(Row::Game));
        if games.peek().is_some() {
            rows.push(Row::SystemPage(self.offset + PAGE));
        }
        if system == System::Chip && self.offset == 0 {
            rows.extend((CLASSICS + 1..PARTIES).map(Row::Game));
        }
    }
    pub(super) fn current_example(&self) -> Option<(&'static str, &'static str)> {
        if !self.rows.get(self.index)?.id.starts_with("game-example-") {
            return None;
        }
        System::profile(self.personal.get(self.index.checked_sub(BUILTINS)?)?)?.example()
    }
    pub(super) fn play_example(&mut self, system: System) {
        let Some((name, tip)) = system.example() else {
            return;
        };
        let id = format!("game-example-{system:?}");
        if let Some(index) = self.rows.iter().position(|r| r.id == id) {
            self.start(index, false);
            return;
        }
        let game = match system {
            System::Cart(kind) => Personal::MemoryCart(
                kind,
                match kind {
                    Kind::PcEngine => hucard::cartridge(),
                    _ => sega::cartridge(kind == Kind::GameGear, kind == Kind::Sg1000),
                },
            ),
            System::Nes => Personal::MemoryNes(nes::cartridge()),
            System::GameBoy | System::Color => {
                Personal::MemoryHandheld(handheld::cartridge(system == System::Color))
            }
            System::SuperChip => Personal::SuperChip(chip::SUPER_GAME.to_vec()),
            System::Chip => return,
        };
        let before = self.personal.len();
        let duplicate = self
            .personal
            .iter()
            .position(|old| import::same(old, &game));
        self.add(name.into(), game);
        if let Some(i) = duplicate {
            self.start(BUILTINS + i, false);
        } else if self.personal.len() > before {
            let index = BUILTINS + before;
            self.rows[index].id = id;
            self.rows[index].description = tip.into();
            self.start(index, false);
        } else {
            self.notice = "Your session is full. Reopen Bluefin to play a sample.".into();
        }
    }
}
impl Bluefin {
    pub(super) fn all_systems(&mut self, cx: &mut Context<Self>) {
        let previous = self.games.system;
        self.game_group(Group::Emulators, cx);
        self.selected = System::ALL
            .iter()
            .position(|s| Some(*s) == previous)
            .unwrap_or_default();
        self.scroll.scroll_to_item(self.selected + 1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_tv_with_a_coarse_pointer_never_advertises_touch_controls() {
        for system in System::ALL {
            let label = match system {
                System::Chip | System::SuperChip => "Remote or controller",
                _ => "Phone or controller",
            };
            assert_eq!(system.input(true, true), label);
            assert_eq!(system.input(true, false), label);
            assert_eq!(system.input(false, true), "Touch or controller");
            assert_eq!(system.input(false, false), "Keyboard or controller");
        }
    }

    #[test]
    fn every_system_has_a_playable_first_row_and_no_store_handoff() {
        let mut g = Games::default();
        g.group = Group::Emulators;
        assert_eq!(g.shelf()[..9], System::ALL.map(Row::Choose));
        assert_eq!(g.shelf()[9], Row::PhonePlay);
        for system in System::ALL {
            g.system = Some(system);
            let rows = g.shelf();
            assert!(!rows.iter().any(|r| matches!(r, Row::Route(_))));
            assert!(rows.contains(&Row::Source) && rows.contains(&Row::Systems));
            match rows[0] {
                Row::Game(id) => g.start(id, false),
                Row::Example(s) => {
                    assert_eq!(s, system);
                    g.play_example(s);
                }
                _ => panic!("missing game for {system:?}"),
            }
            assert!(g.active(), "{system:?}");
            assert!(matches!(g.play, Some(Play::Chip(_) | Play::Nes(_))));
            assert!(g.instructions().len() > 35);
            g.leave();
            if system.example().is_some() {
                let n = g.personal.len();
                g.play_example(system);
                assert_eq!(g.personal.len(), n);
                g.leave();
            }
        }
    }
    #[test]
    fn profiles_deduplicate_aliases_but_keep_systems_separate() {
        let mut g = Games::default();
        for (ext, b) in [
            ("chip", vec![0x12, 0]),
            ("schip", vec![0x12, 0]),
            ("sc8", vec![0x12, 0]),
            ("sch8", vec![0x12, 0]),
            ("gb", handheld::cartridge(false)),
            ("gbc", handheld::cartridge(true)),
            ("nes", nes::cartridge()),
            ("sms", sega::cartridge(false, false)),
            ("gg", sega::cartridge(true, false)),
            ("gamegear", sega::cartridge(true, false)),
            ("sg", sega::cartridge(false, true)),
            ("sg1000", sega::cartridge(false, true)),
            ("pce", hucard::cartridge()),
        ] {
            g.add(ext.into(), Games::parse_bytes(ext, b).unwrap());
        }
        assert_eq!(g.personal.len(), System::ALL.len());
        for s in System::ALL {
            assert_eq!(g.games_for(s).count(), 1, "{s:?}");
        }
        assert!(Games::parse_bytes("schip", vec![0; chip::LIMIT + 1]).is_none());
    }

    #[test]
    fn imported_cartridges_render_accept_input_and_produce_timed_audio() {
        for (kind, rom, dimensions) in [
            (
                Kind::MasterSystem,
                sega::cartridge(false, false),
                (256, 192),
            ),
            (Kind::GameGear, sega::cartridge(true, false), (160, 144)),
            (Kind::Sg1000, sega::cartridge(false, true), (256, 192)),
            (Kind::PcEngine, hucard::cartridge(), (256, 224)),
        ] {
            for len in [0, 512, rom.len() - 1, cartridge::LIMIT + 1] {
                assert!(!kind.accepts(len));
            }
            let mut player = cartridge::Player::new(kind, rom).unwrap();
            let mut audio = 0;
            // The Sega boot program clears VRAM before drawing the first catcher.
            for _ in 0..24 {
                player.frame(0).unwrap();
                audio += player.sound.0.len();
            }
            assert_eq!(
                (player.video.width, player.video.height),
                dimensions,
                "{kind:?}"
            );
            assert!((15.0..18.0).contains(&player.video.step_ms));
            assert!((17_000..21_000).contains(&audio), "{kind:?} {audio}");
            let before = player.video.pixels.clone();
            for _ in 0..8 {
                player
                    .frame(if kind == Kind::PcEngine { 16 } else { 4 })
                    .unwrap();
            }
            let pixels = player.video.pixels.chunks_exact(4);
            if kind == Kind::PcEngine {
                assert!(
                    pixels
                        .into_iter()
                        .any(|c| c[0] > 180 && c[1] < 100 && c[2] < 100),
                    "miss flashes red"
                );
            } else {
                let cyan = if kind == Kind::Sg1000 {
                    [66, 235, 245]
                } else {
                    [0, 255, 255]
                };
                let x = |bytes: &[u8]| {
                    bytes.chunks_exact(4).position(|c| c[..3] == cyan).unwrap()
                        % dimensions.0 as usize
                };
                assert!(
                    x(&player.video.pixels) < x(&before),
                    "{kind:?} left moves the catcher"
                );
            }
        }
    }
}
