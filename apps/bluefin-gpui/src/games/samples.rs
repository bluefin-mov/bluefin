mod handheld;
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
}

impl System {
    const ALL: [Self; 5] = [
        Self::Nes,
        Self::GameBoy,
        Self::Color,
        Self::Chip,
        Self::SuperChip,
    ];
    pub fn name(self) -> &'static str {
        match self {
            Self::Nes => "NES",
            Self::GameBoy => "Game Boy",
            Self::Color => "Game Boy Color",
            Self::Chip => "CHIP-8",
            Self::SuperChip => "Super-CHIP",
        }
    }
    pub fn files(self) -> &'static str {
        match self {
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
            _ if cfg!(target_os = "tvos") => "Controller required",
            _ if touch => "Touch or controller",
            _ => "Keyboard or controller",
        }
    }
    pub fn example(self) -> Option<(&'static str, &'static str)> {
        Some(match self {
            Self::Chip => return None,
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
        #[cfg(target_os = "tvos")]
        if system != System::SuperChip && self.pad.read() & 128 == 0 {
            self.notice="Connect a controller in Apple TV Settings, or choose CHIP-8 or Super-CHIP to play with the remote.".into();
            return;
        }
        let id = format!("game-example-{system:?}");
        if let Some(index) = self.rows.iter().position(|r| r.id == id) {
            self.start(index, false);
            return;
        }
        let game = match system {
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
    fn every_system_has_a_playable_first_row_and_no_store_handoff() {
        let mut g = Games::default();
        g.group = Group::Emulators;
        assert_eq!(g.shelf(), System::ALL.map(Row::Choose));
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
    fn profiles_separate_classic_and_super_and_both_handheld_modes() {
        let mut g = Games::default();
        for (ext, b) in [
            ("chip", vec![0x12, 0]),
            ("schip", vec![0x12, 0]),
            ("sc8", vec![0x12, 0]),
            ("sch8", vec![0x12, 0]),
            ("gb", handheld::cartridge(false)),
            ("gbc", handheld::cartridge(true)),
            ("nes", nes::cartridge()),
        ] {
            g.add(ext.into(), Games::parse_bytes(ext, b).unwrap());
        }
        assert_eq!(g.personal.len(), 5);
        for s in System::ALL {
            assert_eq!(g.games_for(s).count(), 1, "{s:?}");
        }
        assert!(Games::parse_bytes("schip", vec![0; chip::LIMIT + 1]).is_none());
    }
}
