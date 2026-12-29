//! A single, explicitly requested transfer from a phone. No paths, filenames,
//! compressed archives, URLs, firmware or emulator binaries in the protocol.
use super::{Games, Personal};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Format {
    Nes,
    Handheld,
    MasterSystem,
    GameGear,
    Sg1000,
    PcEngine,
}
impl Format {
    fn decode(tag: u8) -> Option<Self> {
        Some(match tag {
            0 => Self::Nes,
            1 => Self::Handheld,
            2 => Self::MasterSystem,
            3 => Self::GameGear,
            4 => Self::Sg1000,
            5 => Self::PcEngine,
            _ => return None,
        })
    }
    fn profile(self) -> (&'static str, usize, &'static str) {
        match self {
            Self::Nes => ("nes", 2097168, "NES"),
            Self::Handheld => ("handheld", 8388608, "Game Boy / Color"),
            Self::MasterSystem => ("sms", 4194304, "Master System"),
            Self::GameGear => ("gg", 4194304, "Game Gear"),
            Self::Sg1000 => ("sg", 4194304, "SG-1000"),
            Self::PcEngine => ("pce", 4194304, "PC Engine"),
        }
    }
}
#[derive(Default)]
pub(super) struct Inbox(Option<Transfer>);
struct Transfer {
    format: Format,
    expected: usize,
    bytes: Vec<u8>,
}
use bluefin_universal::connect::games::accepts_chunk as fits;
impl Inbox {
    pub(super) fn accept(&mut self, frame: &[u8]) -> bool {
        match frame {
            [0] => true,
            [9, tag, a, b, c, d] if self.0.is_none() => {
                let Some(format) = Format::decode(*tag) else {
                    return false;
                };
                let expected = u32::from_be_bytes([*a, *b, *c, *d]) as usize;
                if !(2..=format.profile().1).contains(&expected) {
                    return false;
                }
                let mut bytes = Vec::new();
                if bytes.try_reserve_exact(expected).is_err() {
                    return false;
                }
                self.0 = Some(Transfer {
                    format,
                    expected,
                    bytes,
                });
                true
            }
            [10, data @ ..] => {
                let Some(t) = self.0.as_mut() else {
                    return false;
                };
                if !fits(t.expected, t.bytes.len(), data.len()) {
                    return false;
                }
                t.bytes.extend_from_slice(data);
                true
            }
            _ => false,
        }
    }
    pub(super) fn ready(&self) -> bool {
        self.0.as_ref().is_some_and(|t| t.bytes.len() == t.expected)
    }
    pub(super) fn label(&self) -> String {
        let Some(t) = &self.0 else {
            return "Choose a cartridge on your phone".into();
        };
        let name = t.format.profile().2;
        if self.ready() {
            format!("{}  ·  {} bytes", name, t.expected)
        } else {
            format!(
                "Receiving {}  ·  {}%",
                name,
                t.bytes.len() * 100 / t.expected
            )
        }
    }
    pub(super) fn take(&mut self) -> Option<(String, Personal)> {
        if !self.ready() {
            return None;
        }
        let t = self.0.take()?;
        let (kind, _, system) = t.format.profile();
        let key = super::saves::identity(kind, &t.bytes);
        let cart = Games::parse_bytes(kind, t.bytes)?;
        Some((format!("{} · {}", system, &key[..8]), cart))
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_one_complete_bounded_cartridge_is_eligible() {
        let mut i = Inbox::default();
        for frame in [
            &[9, 0, 0, 255, 255, 255][..],
            &[10, 1],
            &[9, 9, 0, 0, 0, 2],
            &[9, 0, 0, 0, 0, 0],
        ] {
            assert!(!i.accept(frame));
        }
        assert!(i.accept(&[9, 0, 0, 0, 0, 4]));
        assert!(!i.accept(&[9, 0, 0, 0, 0, 2]));
        assert!(i.accept(&[10, 2]));
        assert!(!i.ready());
        assert!(!i.accept(&[10, 1, 2, 3, 4]));
        assert!(i.accept(&[10, 3, 4, 5]));
        assert!(i.ready());
        assert!(!i.accept(&[10, 0]));
        assert!(i.take().is_none()); // Invalid NES data cannot start a game.
        assert!(!i.ready());
        assert!(!fits(usize::MAX, 0, 1));
        assert!(!fits(4, usize::MAX, 1));
        assert!(!fits(8388608, 8388607, usize::MAX));
    }
}
