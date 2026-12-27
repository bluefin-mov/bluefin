//! Wire input for one attended desktop. The transport cannot name an OS key,
//! an arbitrary command, a target window or a second display.
#![forbid(unsafe_code)]

#[derive(Debug, PartialEq, Eq)]
pub enum Action {
    Pulse,
    Release,
    Key(u8, bool),
    Button(u8, bool),
    Motion(u16, u16),
    Wheel(i8),
}

pub fn decode(bytes: &[u8]) -> Option<Action> {
    Some(match *bytes {
        [0] => Action::Pulse,
        [1] => Action::Release,
        [2, usage @ (4..=69 | 73..=82 | 224..=231), down @ 0..=1] => Action::Key(usage, down == 1),
        [3, button @ 0..=2, down @ 0..=1] => Action::Button(button, down == 1),
        [4, xh, xl, yh, yl] => {
            Action::Motion(u16::from_be_bytes([xh, xl]), u16::from_be_bytes([yh, yl]))
        }
        [5, wheel @ (1..=7 | 9..=15)] => Action::Wheel(wheel as i8 - 8),
        _ => return None,
    })
}

/// A release may only target an input this session pressed. A failed OS
/// operation must not lose a pending release.
#[derive(Default)]
pub struct Held {
    keys: [u64; 4],
    buttons: u8,
}

impl Held {
    pub fn key(&self, usage: u8) -> bool {
        self.keys[usize::from(usage / 64)] & (1u64 << (usage % 64)) != 0
    }

    pub fn button(&self, button: u8) -> bool {
        button <= 2 && self.buttons & (1u8 << button) != 0
    }

    pub fn apply(&mut self, action: &Action) -> bool {
        match *action {
            Action::Key(usage, down) => {
                if self.key(usage) == down {
                    return false;
                }
                self.keys[usize::from(usage / 64)] ^= 1u64 << (usage % 64);
            }
            Action::Button(button, down) => {
                if button > 2 || self.button(button) == down {
                    return false;
                }
                self.buttons ^= 1u8 << button;
            }
            Action::Release => *self = Self::default(),
            _ => (),
        }
        true
    }
}
