//! View-only native screen stream. A separate, mutually echoed introduction
//! makes the codec unambiguous even when an older web peer is reachable.
use super::{ProtectedScreen, ScreenRole, VIDEO_LIMIT, timeout};
use std::{
    sync::{Arc, atomic::Ordering},
    time::Duration,
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    sync::Notify,
};

const HELLO: [u8; 2] = [3, 1]; // native H.264, revision 1
pub const DISPLAY: [u8; 2] = [1, 0]; // existing hybrid-signed view-only grant
pub const RENDERED: [u8; 2] = [5, 11];
pub const MAX_IN_FLIGHT: u8 = 4;

/// Admission for one new raw picture. Both pending hardware frames and
/// packets awaiting receipts consume the same bounded transport window.
pub fn has_frame_credit(pending: usize, sent: usize, window: usize) -> bool {
    let limit = window.min(usize::from(MAX_IN_FLIGHT));
    pending < limit && sent < limit - pending
}

pub struct NativeView(ProtectedScreen);

impl ProtectedScreen {
    /// This consumes the linked personal session. A web or discovery exchange
    /// cannot be silently upgraded. No video or local input permission yet.
    pub async fn negotiate_native_view(mut self) -> Option<NativeView> {
        if self.2.load(Ordering::Acquire) {
            return None;
        }
        let io = self.0.stream.io();
        let step = async {
            let mut reply = [0; 2];
            if self.1 == ScreenRole::View {
                io.write_all(&HELLO).await.ok()?;
                io.flush().await.ok()?;
            }
            io.read_exact(&mut reply).await.ok()?;
            if reply != HELLO {
                return None;
            }
            if self.1 == ScreenRole::Share {
                io.write_all(&HELLO).await.ok()?;
                io.flush().await.ok()?;
            }
            Some(())
        };
        timeout(Duration::from_secs(4), step).await.ok()??;
        (!self.2.load(Ordering::Acquire)).then_some(NativeView(self))
    }
}

impl NativeView {
    /// Snapshot the actual selected path for telemetry only.
    pub fn relayed(&self) -> Option<bool> {
        self.0.0.playback_path().map(|p| p.0)
    }

    pub async fn run(
        self,
        send: impl FnMut() -> Option<Vec<u8>>,
        mut receive: impl FnMut(&[u8], &dyn Fn() -> Option<bool>) -> bool,
        wake: Arc<Notify>,
    ) {
        let mut state = Grant::default();
        // Lazy so consumers that do not need telemetry pay no per-frame cost.
        // Only expose the path kind during the callback, never an address.
        let outer = self.0.0.outer.clone();
        let relayed = || {
            let paths = outer.paths();
            paths.iter().find(|p| p.is_selected()).map(|p| p.is_relay())
        };
        self.0
            .run_frames(
                send,
                |bytes| receive(bytes, &relayed),
                wake,
                move |role, frame| state.accept(role, frame),
            )
            .await;
    }
}

/// AVCC uses four-byte lengths and one access unit per frame. The first
/// keyframe carries SPS and PPS in-band. The decoder also checks dimensions
/// reported by the platform parser before creating a decompression session.
#[derive(Debug)]
pub struct Sample<'a> {
    pub pts_us: i64,
    pub parameters: Option<(&'a [u8], &'a [u8])>,
    pub data: &'a [u8],
}

fn take_nal<'a>(src: &mut &'a [u8]) -> Option<&'a [u8]> {
    let (len, body) = src.split_first_chunk::<4>()?;
    let (unit, rest) = body.split_at_checked(u32::from_be_bytes(*len) as usize)?;
    if unit.len() < 2 || unit[0] & 0x80 != 0 {
        return None;
    }
    *src = rest;
    Some(unit)
}

impl<'a> Sample<'a> {
    pub fn parse(bytes: &'a [u8]) -> Option<Self> {
        if bytes.len() > VIDEO_LIMIT {
            return None;
        }
        let (header, mut src) = bytes.split_first_chunk::<10>()?;
        if header[0] != 11 || header[1] > 1 {
            return None;
        }
        let pts_us = i64::from_be_bytes(header[2..].try_into().ok()?);
        if pts_us < 0 {
            return None;
        }
        let parameters = if header[1] == 1 {
            let sps = take_nal(&mut src)?;
            let pps = take_nal(&mut src)?;
            if sps[0] & 31 != 7 || pps[0] & 31 != 8 || sps.len() > 65535 || pps.len() > 65535 {
                return None;
            }
            Some((sps, pps))
        } else {
            None
        };
        let data = src;
        let mut picture = false;
        let mut units = 0;
        while !src.is_empty() {
            units += 1;
            if units > 256 {
                return None;
            }
            match take_nal(&mut src)?[0] & 31 {
                1 if parameters.is_none() => picture = true,
                5 if parameters.is_some() => picture = true,
                6 | 9 | 12 => (),
                _ => return None,
            }
        }
        picture.then_some(Self {
            pts_us,
            parameters,
            data,
        })
    }
}

#[derive(Default, Debug, PartialEq, Eq, Clone, Copy)]
struct Grant {
    approved: bool,
    last: Option<i64>,
    outstanding: u8,
}

#[derive(Clone, Copy)]
enum Event {
    Heartbeat,
    Display,
    Rendered,
    Picture(i64, bool),
}

impl Grant {
    fn admit(&mut self, role: ScreenRole, event: Event) -> bool {
        use ScreenRole::{Share, View};
        match (role, event) {
            (_, Event::Heartbeat) => true,
            (Share, Event::Display) if !self.approved => {
                self.approved = true;
                true
            }
            (View, Event::Rendered) if self.outstanding > 0 => {
                self.outstanding -= 1;
                true
            }
            (Share, Event::Picture(pts, key))
                if self.approved
                    && self.outstanding < MAX_IN_FLIGHT
                    && pts >= 0
                    && self.last.map_or(key, |last| pts > last) =>
            {
                self.last = Some(pts);
                self.outstanding += 1;
                true
            }
            _ => false,
        }
    }
}

impl Grant {
    fn accept(&mut self, role: ScreenRole, bytes: &[u8]) -> bool {
        let event = match bytes {
            [0] => Event::Heartbeat,
            [1, 0] => Event::Display,
            [5, 11] => Event::Rendered,
            [11, ..] => {
                let Some(s) = Sample::parse(bytes) else {
                    return false;
                };
                Event::Picture(s.pts_us, s.parameters.is_some())
            }
            _ => return false,
        };
        self.admit(role, event)
    }
}

#[cfg(test)]
mod tests {
    use super::{ScreenRole::*, *};
    fn packet(key: bool, pts: i64) -> Vec<u8> {
        let mut bytes = vec![11, u8::from(key)];
        bytes.extend(pts.to_be_bytes());
        if key {
            bytes.extend([0, 0, 0, 2, 0x67, 1, 0, 0, 0, 2, 0x68, 2]);
        }
        bytes.extend([0, 0, 0, 2, if key { 0x65 } else { 0x41 }, 3]);
        bytes
    }
    #[test]
    fn permission_is_only_for_pictures_and_bounded_receipts() {
        let mut g = Grant::default();
        assert!(!g.accept(View, &DISPLAY));
        assert!(!g.accept(Share, &packet(true, 1)));
        assert!(!g.accept(Share, &[1, 1]));
        assert!(g.accept(Share, &DISPLAY));
        assert!(!g.accept(Share, &DISPLAY));
        assert!(!g.accept(View, &RENDERED));
        assert!(!g.accept(Share, &packet(false, 2)));
        assert!(g.accept(Share, &packet(true, 3)));
        assert!(!g.accept(Share, &packet(false, 3)));
        assert!(!g.accept(View, &[4, 0]));
        assert!(!g.accept(View, &[6, 1]));
        for i in 4..7 {
            assert!(g.accept(Share, &packet(false, i)))
        }
        assert!(!g.accept(Share, &packet(false, 7)));
        assert!(!g.accept(Share, &RENDERED));
        assert!(g.accept(View, &RENDERED));
        assert!(g.accept(Share, &packet(false, 7)));
    }
    #[test]
    fn packet_checks_lengths_parameters_and_frame_type() {
        let valid = packet(true, 12);
        for i in 0..valid.len() {
            assert!(Sample::parse(&valid[..i]).is_none())
        }
        for i in [0, 1, 2, 10, 14, 16, 20, 22, 26] {
            let mut bytes = valid.clone();
            bytes[i] = 255;
            assert!(Sample::parse(&bytes).is_none());
        }
        let mut mismatch = packet(false, 2);
        mismatch[14] = 0x65;
        assert!(Sample::parse(&mismatch).is_none());
    }
}
