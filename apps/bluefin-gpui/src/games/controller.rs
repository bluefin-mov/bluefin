//! A second Connect seat with game buttons only. Its only picture is a
//! static key legend, even when a different device supplies the TV picture.
use super::{CONNECT, Games, Play, room::Room};

impl Games {
    pub(super) fn can_control(&self) -> bool {
        CONNECT
            && (matches!(self.play, Some(Play::Arcade(_) | Play::Run(_)))
                || (matches!(self.play, Some(Play::Display)) && self.image.is_some()))
    }

    pub(super) fn invitation_room(&self) -> Option<&Room> {
        if let Some(controller) = &self.controller {
            return (!controller.connected()).then_some(controller);
        }
        if matches!(self.play, Some(Play::Display)) && self.image.is_some() {
            return None;
        }
        self.room.as_ref()
    }

    pub(super) fn poll_rooms(&mut self) {
        let paused = self.pause.is_some();
        let poll = |room: &mut Room| {
            room.pause(paused);
            room.poll()
        };
        let source_left = self.room.as_mut().is_some_and(poll);
        let controller_left = self.controller.as_mut().is_some_and(poll);
        if source_left {
            self.image = None;
        }
        // A new display source, even one that connected before this tick,
        // never inherits an invitation or input from the previous session.
        if source_left || controller_left {
            if let Some(source) = &self.room {
                source.revoke_controller();
            }
            self.controller = None;
            if paused {
                self.pause = Some(0);
            }
        }
    }

    pub(super) fn controller_input(&mut self) {
        let Some(controller) = &self.controller else {
            return;
        };
        let mask = controller.take_keys();
        if mask == 0 || self.pause.is_some() || self.finished() {
            return;
        }
        if let Some(Play::Display) = &self.play {
            if let Some(source) = &self.room {
                source.forward_keys(mask);
            }
            return;
        }

        for key in arcade_keys(mask) {
            self.arcade_input(key);
        }
    }

    // Deliberately never dispatch to Bluefin::game_key, which also navigates
    // menus, starts titles, edits saves and launches external applications.
    pub(super) fn arcade_input(&mut self, key: &str) {
        match self.play.as_mut() {
            Some(Play::Arcade(game)) => game.key(key),
            Some(Play::Run(run)) => {
                if matches!(key, "enter" | "space") {
                    self.last = 0.;
                }
                run.key(key);
            }
            _ => {}
        }
    }
}

// Both execution sites use the same five keypad positions. Resolve opposing
// directions to neutral and apply movement before a simultaneous jump.
pub(super) fn arcade_keys(mask: u16) -> impl Iterator<Item = &'static str> {
    let axis =
        |a: u8, b: u8, negative, positive| match (mask & (1u16 << a) != 0, mask & (1u16 << b) != 0)
        {
            (true, false) => Some(negative),
            (false, true) => Some(positive),
            _ => None,
        };
    [
        axis(4, 6, "left", "right"),
        axis(2, 8, "up", "down"),
        (mask & (1 << 5) != 0).then_some("enter"),
    ]
    .into_iter()
    .flatten()
}

// Render a fixed diagram using the existing 64 × 32 keypad preview. This
// keeps current guests compatible without exposing titles or game pixels.
pub(super) fn legend(hex: bool) -> [u8; 256] {
    let mut rows = [0u64; 32];
    if hex {
        // TV pictogram with a play arrow. All sixteen buttons pass through.
        rows[5] = 0x0000_ffff_ffff_0000;
        rows[23] = rows[5];
        rows[6..23].fill(0x0000_8000_0001_0000);
        for d in 0..6 {
            let triangle = (0xffu64 << d) & 0xff;
            rows[14 - d] |= triangle << 27;
            rows[14 + d] |= triangle << 27;
        }
        rows[26] = 0x0000_007f_fe00_0000;
    } else {
        for (x, y, digit, icon) in [
            (26, 2, 2, [4, 14, 21, 4, 4]),
            (6, 13, 4, [4, 8, 31, 8, 4]),
            (26, 13, 5, [16, 28, 31, 28, 16]),
            (46, 13, 6, [4, 2, 31, 2, 4]),
            (26, 24, 8, [4, 4, 21, 14, 4]),
        ] {
            for (dy, arrow) in icon.into_iter().enumerate() {
                let glyph = super::chip::FONT[digit * 5 + dy] as u64;
                rows[y + dy] |= (glyph << (56 - x)) | ((arrow as u64) << (52 - x));
            }
        }
    }
    let mut pixels = [0; 256];
    for (row, bits) in pixels.chunks_exact_mut(8).zip(rows) {
        row.copy_from_slice(&bits.to_be_bytes());
    }
    pixels
}
