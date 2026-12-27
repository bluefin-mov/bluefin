//! One browser-owned, locally approved desktop session. No socket, credentials,
//! remote commands, file transfer or persisted pairing on the input path.
mod platform;
mod protocol;

use platform::Desktop;
use protocol::{Action, Held, decode};
use std::{
    io::{self, Read, Write},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::{Duration, Instant},
};

const EXTENSION: &str = "chrome-extension://jdchbbamjeagdfobblpbcnpfapoicmbg/";
const LEASE: Duration = Duration::from_secs(5);
const MAX_JSON: usize = 21; // [255,255,255,255,255]

/// Chromium serializes an array of 1..=5 bytes as compact decimal JSON.
/// Deliberately reject non-canonical forms and never allocate for a frame.
fn parse(json: &[u8]) -> Option<Action> {
    let [b'[', body @ .., b']'] = json else {
        return None;
    };
    let mut bytes = [0u8; 5];
    let mut len = 0;
    for part in body.split(|&b| b == b',') {
        if part.is_empty() || part.len() > 3 || part.len() > 1 && part[0] == b'0' {
            return None;
        }
        let mut value = 0u8;
        for &byte in part {
            if !byte.is_ascii_digit() {
                return None;
            }
            value = value.checked_mul(10)?.checked_add(byte - b'0')?;
        }
        *bytes.get_mut(len)? = value;
        len += 1;
    }
    decode(&bytes[..len])
}

fn read(input: &mut impl Read) -> Option<Action> {
    let mut size = [0; 4];
    input.read_exact(&mut size).ok()?;
    let mut buffer = [0; MAX_JSON];
    let frame = buffer.get_mut(..u32::from_ne_bytes(size) as usize)?;
    input.read_exact(frame).ok()?;
    parse(frame)
}

fn reply(message: &[u8; 3]) -> io::Result<()> {
    let mut out = io::stdout().lock();
    out.write_all(&3u32.to_ne_bytes())?;
    out.write_all(message)?;
    out.flush()
}

trait Input {
    fn dispatch(&mut self, action: &Action) -> Result<(), ()>;
}

impl Input for Desktop {
    fn dispatch(&mut self, action: &Action) -> Result<(), ()> {
        match *action {
            Action::Key(key, down) => self.key(key, down),
            Action::Button(button, down) => self.button(button, down),
            Action::Motion(x, y) => self.motion(x, y),
            Action::Wheel(steps) => self.wheel(steps),
            Action::Pulse | Action::Release => unreachable!(),
        }
    }
}

struct Session<D: Input> {
    desktop: D,
    held: Held,
}

impl<D: Input> Session<D> {
    fn apply(&mut self, action: Action) -> Result<(), ()> {
        match action {
            Action::Pulse => Ok(()),
            Action::Release => self.release(),
            _ => {
                // Install ownership before dispatching a press. Retain it if
                // the OS reports a partial failure while releasing an input.
                if !self.held.apply(&action) {
                    return Err(());
                }
                if self.desktop.dispatch(&action).is_err() {
                    match action {
                        Action::Key(k, false) => {
                            self.held.apply(&Action::Key(k, true));
                        }
                        Action::Button(b, false) => {
                            self.held.apply(&Action::Button(b, true));
                        }
                        _ => (),
                    }
                    return Err(());
                }
                Ok(())
            }
        }
    }

    fn release(&mut self) -> Result<(), ()> {
        let mut result = Ok(());
        for n in 0..=2 {
            if self.held.button(n) && self.apply(Action::Button(n, false)).is_err() {
                result = Err(());
            }
        }
        for n in 0..=u8::MAX {
            if self.held.key(n) && self.apply(Action::Key(n, false)).is_err() {
                result = Err(());
            }
        }
        result
    }
}
impl<D: Input> Drop for Session<D> {
    fn drop(&mut self) {
        let _ = self.release();
    }
}

fn main() {
    if std::env::args_os().nth(1).as_deref() != Some(std::ffi::OsStr::new(EXTENSION)) {
        return;
    }
    // The extension limits a browser profile to one port. Keep a second
    // profile using this installation from starting a concurrent grant.
    let Ok(installation) = std::env::current_exe().and_then(std::fs::File::open) else {
        return;
    };
    if installation.try_lock().is_err() {
        return;
    }
    let Ok(desktop) = Desktop::open() else {
        return;
    };
    let mut session = Session {
        desktop,
        held: Held::default(),
    };
    let (tx, rx) = mpsc::sync_channel(32);
    let mut checked = Instant::now();
    if reply(b"[6]").is_err() {
        return;
    }
    // Blocking reads cannot delay cleanup on a silent or partial frame.
    let retired = Arc::new(AtomicBool::new(false));
    let closed = Arc::clone(&retired);
    std::thread::spawn(move || {
        let mut input = io::stdin().lock();
        while let Some(message) = read(&mut input) {
            if tx.try_send((Instant::now(), message)).is_err() {
                break;
            }
        }
        // EOF, malformed input, overload and the explicit stop frame
        // retire the session ahead of any still-buffered input.
        closed.store(true, Ordering::Release);
    });
    let mut last = Instant::now();
    while let Ok((sent, action)) = rx.recv_timeout(LEASE) {
        if last.elapsed() >= LEASE || sent.elapsed() > Duration::from_millis(500) {
            break;
        }
        if checked.elapsed() >= Duration::from_millis(250) {
            if !session.desktop.valid() {
                break;
            }
            checked = Instant::now();
        }
        if retired.load(Ordering::Acquire) {
            break;
        }
        if session.apply(action).is_err() || reply(b"[0]").is_err() {
            break;
        }
        last = Instant::now();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn canonical_frames_only() {
        for frame in [
            "null",
            "[]",
            "[ ]",
            "[255,3]",
            "[2,04,1]",
            "[2,260,1]",
            "[3,0,-1]",
            "[2,4,2]",
            "[4,1,2,3,4,5]",
            "[4,0,0,0]",
            "[5,0]",
            "[6]",
            "[7]",
            "[1,]",
        ] {
            assert!(parse(frame.as_bytes()).is_none(), "{frame}");
        }
        assert_eq!(parse(b"[2,4,1]"), Some(Action::Key(4, true)));
        assert_eq!(parse(b"[4,0,0,255,255]"), Some(Action::Motion(0, 65535)));
        assert_eq!(parse(b"[5,1]"), Some(Action::Wheel(-7)));
        assert_eq!(parse(b"[5,15]"), Some(Action::Wheel(7)));
        for size in [0, 2, 4, u32::MAX] {
            let data = [&size.to_ne_bytes()[..], b"[0]"].concat();
            assert!(read(&mut &data[..]).is_none());
        }
    }
    #[derive(Default)]
    struct Mock {
        events: Vec<(u8, bool)>,
        fail: bool,
    }
    impl Input for &mut Mock {
        fn dispatch(&mut self, action: &Action) -> Result<(), ()> {
            if std::mem::take(&mut self.fail) {
                return Err(());
            }
            match *action {
                Action::Key(k, d) => self.events.push((k, d)),
                Action::Button(b, d) => self.events.push((b, d)),
                _ => panic!(),
            }
            Ok(())
        }
    }
    #[test]
    fn releases_only_owned_inputs_on_blur_and_drop() {
        let mut host = Mock::default();
        {
            let mut s = Session {
                desktop: &mut host,
                held: Held::default(),
            };
            s.apply(Action::Key(224, true)).unwrap();
            s.apply(Action::Button(2, true)).unwrap();
            assert!(s.apply(Action::Key(224, true)).is_err());
            assert!(s.apply(Action::Button(1, false)).is_err());
            s.apply(Action::Release).unwrap();
            s.apply(Action::Release).unwrap();
            s.apply(Action::Key(4, true)).unwrap();
            s.desktop.fail = true;
            assert!(s.apply(Action::Key(4, false)).is_err());
        }
        assert_eq!(
            host.events,
            [
                (224, true),
                (2, true),
                (2, false),
                (224, false),
                (4, true),
                (4, false)
            ]
        );
    }
}
