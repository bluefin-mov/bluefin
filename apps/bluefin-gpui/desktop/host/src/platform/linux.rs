use super::{key_name, pixel};
use std::{
    process::{Command, Stdio},
    time::{Duration, Instant},
};
use x11rb::{
    connection::Connection,
    protocol::{
        randr, xkb,
        xproto::{self, ConnectionExt as _},
        xtest,
    },
    rust_connection::RustConnection,
};

#[derive(Clone, PartialEq, Eq)]
struct Geometry {
    width: u16,
    height: u16,
    monitor: u32,
    outputs: Vec<u32>,
}
pub struct Desktop {
    connection: RustConnection,
    root: u32,
    geometry: Geometry,
    keys: [u8; 256],
}
impl Desktop {
    pub fn open() -> Result<Self, ()> {
        if std::env::var_os("WAYLAND_DISPLAY").is_some()
            || std::env::var("XDG_SESSION_TYPE").is_ok_and(|s| s == "wayland")
        {
            return Err(());
        }
        // The adapter does not run with root or a changed effective user.
        let status = std::fs::read_to_string("/proc/self/status").map_err(|_| ())?;
        let ids = status
            .lines()
            .find(|s| s.starts_with("Uid:"))
            .ok_or(())?
            .split_whitespace()
            .skip(1)
            .map(str::parse::<u32>)
            .collect::<Result<Vec<_>, _>>()
            .map_err(|_| ())?;
        if ids.len() != 4 || ids[0] == 0 || ids.iter().any(|id| *id != ids[0]) {
            return Err(());
        }
        let display = std::env::var("DISPLAY").map_err(|_| ())?;
        let local = display
            .strip_prefix(':')
            .or_else(|| display.strip_prefix("unix:"));
        if !local.is_some_and(|name| {
            !name.is_empty() && name.bytes().all(|b| b.is_ascii_digit() || b == b'.')
        }) {
            return Err(());
        }
        let (connection, screen) = x11rb::connect(None).map_err(|_| ())?;
        if connection.setup().roots.len() != 1 {
            return Err(());
        }
        let root = connection.setup().roots.get(screen).ok_or(())?.root;
        xtest::get_version(&connection, 2, 2)
            .map_err(|_| ())?
            .reply()
            .map_err(|_| ())?;
        let randr = randr::query_version(&connection, 1, 5)
            .map_err(|_| ())?
            .reply()
            .map_err(|_| ())?;
        if (randr.major_version, randr.minor_version) < (1, 5) {
            return Err(());
        }
        if !xkb::use_extension(&connection, 1, 0)
            .map_err(|_| ())?
            .reply()
            .map_err(|_| ())?
            .supported
        {
            return Err(());
        }
        let geometry = geometry(&connection, root)?;
        let keys = keys(&connection)?;
        if !confirm() {
            return Err(());
        }
        let desktop = Self {
            connection,
            root,
            geometry,
            keys,
        };
        if !desktop.valid() {
            return Err(());
        }
        Ok(desktop)
    }
    pub fn valid(&self) -> bool {
        geometry(&self.connection, self.root).is_ok_and(|g| g == self.geometry)
    }
    pub fn key(&mut self, usage: u8, down: bool) -> Result<(), ()> {
        if key_name(usage).is_none() {
            return Err(());
        }
        let keycode = self.keys[usage as usize];
        if keycode == 0 || down && (!self.valid() || keys(&self.connection)? != self.keys) {
            return Err(());
        }
        self.event(
            if down {
                xproto::KEY_PRESS_EVENT
            } else {
                xproto::KEY_RELEASE_EVENT
            },
            keycode,
            0,
            0,
        )
    }
    pub fn button(&mut self, button: u8, down: bool) -> Result<(), ()> {
        let detail = match button {
            0 => 1,
            1 => 2,
            2 => 3,
            _ => return Err(()),
        };
        if down && !self.valid() {
            return Err(());
        }
        self.event(
            if down {
                xproto::BUTTON_PRESS_EVENT
            } else {
                xproto::BUTTON_RELEASE_EVENT
            },
            detail,
            0,
            0,
        )
    }
    pub fn motion(&mut self, x: u16, y: u16) -> Result<(), ()> {
        if !self.valid() {
            return Err(());
        }
        self.event(
            xproto::MOTION_NOTIFY_EVENT,
            0,
            pixel(x, self.geometry.width)?,
            pixel(y, self.geometry.height)?,
        )
    }
    pub fn wheel(&mut self, steps: i8) -> Result<(), ()> {
        if !self.valid() || steps.unsigned_abs() > 8 {
            return Err(());
        }
        let button = if steps > 0 { 5 } else { 4 };
        for _ in 0..steps.unsigned_abs() {
            self.event(xproto::BUTTON_PRESS_EVENT, button, 0, 0)?;
            self.event(xproto::BUTTON_RELEASE_EVENT, button, 0, 0)?;
        }
        Ok(())
    }
    fn event(&self, kind: u8, detail: u8, x: i16, y: i16) -> Result<(), ()> {
        xtest::fake_input(&self.connection, kind, detail, 0, self.root, x, y, 0)
            .map_err(|_| ())?
            .check()
            .map_err(|_| ())?;
        self.connection.flush().map_err(|_| ())
    }
}
fn geometry(c: &RustConnection, root: u32) -> Result<Geometry, ()> {
    let root_geo = c
        .get_geometry(root)
        .map_err(|_| ())?
        .reply()
        .map_err(|_| ())?;
    let monitors = randr::get_monitors(c, root, true)
        .map_err(|_| ())?
        .reply()
        .map_err(|_| ())?
        .monitors;
    if monitors.len() != 1 {
        return Err(());
    }
    let m = &monitors[0];
    if m.outputs.len() != 1
        || m.x != 0
        || m.y != 0
        || m.width != root_geo.width
        || m.height != root_geo.height
    {
        return Err(());
    }
    pixel(0, m.width)?;
    pixel(0, m.height)?;
    Ok(Geometry {
        width: m.width,
        height: m.height,
        monitor: m.name,
        outputs: m.outputs.clone(),
    })
}
fn keys(c: &RustConnection) -> Result<[u8; 256], ()> {
    let names = xkb::get_names(c, 0x100, xkb::NameDetail::KEY_NAMES)
        .map_err(|_| ())?
        .reply()
        .map_err(|_| ())?;
    let mut map = [0; 256];
    for (i, name) in names.value_list.key_names.ok_or(())?.iter().enumerate() {
        let code = usize::from(names.first_key) + i;
        if code > 255 {
            return Err(());
        }
        for usage in 0..=255u8 {
            if key_name(usage) == Some(&name.name) {
                map[usage as usize] = code as u8;
            }
        }
    }
    Ok(map)
}
fn confirm() -> bool {
    let text = "Allow Bluefin Remote to control this entire monitor for this session? Only allow this while you are present. Close the session to stop control.";
    for (program, args) in [
        (
            "zenity",
            vec![
                "--question",
                "--default-cancel",
                "--title=Bluefin Remote",
                "--ok-label=Allow",
                "--cancel-label=Cancel",
                "--text",
                text,
            ],
        ),
        (
            "xmessage",
            vec![
                "-center",
                "-title",
                "Bluefin Remote",
                "-buttons",
                "Cancel:1,Allow:42",
                "-default",
                "Cancel",
                text,
            ],
        ),
    ] {
        let child = Command::new(program)
            .args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn();
        match child {
            Ok(mut child) => {
                let until = Instant::now() + Duration::from_secs(60);
                loop {
                    match child.try_wait() {
                        Ok(Some(status)) => {
                            return status.code()
                                == Some(if program == "xmessage" { 42 } else { 0 });
                        }
                        Ok(None) if Instant::now() < until => {
                            std::thread::sleep(Duration::from_millis(20))
                        }
                        _ => {
                            let _ = child.kill();
                            let _ = child.wait();
                            return false;
                        }
                    }
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
            Err(_) => return false,
        }
    }
    false
}
