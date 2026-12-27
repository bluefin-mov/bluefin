use super::{Bounds, key_name, select};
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
    target: Bounds,
    screen: Bounds,
    timestamp: u32,
    monitors: Vec<(u32, u32, bool, Bounds)>,
}
pub struct Desktop {
    connection: RustConnection,
    root: u32,
    geometry: Geometry,
    keys: [u8; 256],
}
impl Desktop {
    pub fn open(requested: Option<Bounds>) -> Result<Self, ()> {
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
        let geometry = geometry(&connection, root, requested)?;
        let keys = keys(&connection)?;
        let approved = if requested.is_some() {
            dialog(geometry.target, &geometry.target.prompt()).map_err(|_| ())?
        } else {
            confirm(geometry.target)?
        };
        if !approved {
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
        geometry(&self.connection, self.root, Some(self.geometry.target))
            .is_ok_and(|g| g == self.geometry)
    }
    pub fn pointer_on_monitor(&self) -> bool {
        let Ok(cookie) = self.connection.query_pointer(self.root) else {
            return false;
        };
        cookie.reply().is_ok_and(|p| {
            p.same_screen
                && self
                    .geometry
                    .target
                    .contains(p.root_x.into(), p.root_y.into())
        })
    }
    pub fn key(&mut self, usage: u8, down: bool) -> Result<(), ()> {
        if key_name(usage).is_none() {
            return Err(());
        }
        let keycode = self.keys[usage as usize];
        if keycode == 0 || down && keys(&self.connection)? != self.keys {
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
        let (x, y) = self.geometry.target.point(x, y);
        self.event(
            xproto::MOTION_NOTIFY_EVENT,
            0,
            x.try_into().map_err(|_| ())?,
            y.try_into().map_err(|_| ())?,
        )
    }
    pub fn wheel(&mut self, steps: i8) -> Result<(), ()> {
        if steps.unsigned_abs() > 8 {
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
fn geometry(c: &RustConnection, root: u32, requested: Option<Bounds>) -> Result<Geometry, ()> {
    let root_geo = c
        .get_geometry(root)
        .map_err(|_| ())?
        .reply()
        .map_err(|_| ())?;
    let screen = Bounds::new(0, 0, root_geo.width.into(), root_geo.height.into())?;
    if screen.width > i16::MAX.into() || screen.height > i16::MAX.into() {
        return Err(());
    }
    let active = randr::get_monitors(c, root, true)
        .map_err(|_| ())?
        .reply()
        .map_err(|_| ())?;
    let mut monitors = Vec::new();
    let mut bounds = Vec::new();
    for m in active.monitors {
        let [output] = m.outputs[..] else {
            return Err(());
        };
        let rect = Bounds::new(m.x.into(), m.y.into(), m.width.into(), m.height.into())?;
        if !screen.contains(rect.x, rect.y)
            || !screen.contains(rect.x + rect.width - 1, rect.y + rect.height - 1)
        {
            return Err(());
        }
        monitors.push((m.name, output, m.primary, rect));
        bounds.push(rect);
    }
    let target = select(requested, &bounds)?;
    if requested.is_none() && target != screen {
        return Err(());
    }
    Ok(Geometry {
        target,
        screen,
        timestamp: active.timestamp,
        monitors,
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
fn confirm(target: Bounds) -> Result<bool, ()> {
    let prompt = target.prompt();
    let text = prompt.as_str();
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
                            return Ok(
                                status.code() == Some(if program == "xmessage" { 42 } else { 0 })
                            );
                        }
                        Ok(None) if Instant::now() < until => {
                            std::thread::sleep(Duration::from_millis(20))
                        }
                        _ => {
                            let _ = child.kill();
                            let _ = child.wait();
                            return Ok(false);
                        }
                    }
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
            Err(_) => return Ok(false),
        }
    }
    dialog(target, text).map_err(|_| ())
}

// A minimal X11 fallback for installations without a desktop dialog utility.
// Use a separate connection so all dialog resources retire before the grant.
fn dialog(target: Bounds, text: &str) -> Result<bool, Box<dyn std::error::Error>> {
    use x11rb::{
        protocol::{Event, xproto::*},
        wrapper::ConnectionExt as _,
    };
    let (c, index) = x11rb::connect(None)?;
    let screen = &c.setup().roots[index];
    let win = c.generate_id()?;
    let cancel = c.generate_id()?;
    let allow = c.generate_id()?;
    let gc = c.generate_id()?;
    let font = c.generate_id()?;
    c.open_font(font, b"fixed")?.check()?;
    let aux = CreateWindowAux::new()
        .background_pixel(screen.white_pixel)
        .border_pixel(screen.black_pixel)
        .event_mask(
            EventMask::EXPOSURE
                | EventMask::BUTTON_PRESS
                | EventMask::BUTTON_RELEASE
                | EventMask::KEY_PRESS,
        );
    c.create_window(
        screen.root_depth,
        win,
        screen.root,
        (target.x + (target.width - 520).max(0) / 2).try_into()?,
        (target.y + (target.height - 168).max(0) / 2).try_into()?,
        520,
        168,
        1,
        WindowClass::INPUT_OUTPUT,
        0,
        &aux,
    )?
    .check()?;
    c.change_property8(
        PropMode::REPLACE,
        win,
        AtomEnum::WM_NAME,
        AtomEnum::STRING,
        b"Bluefin Remote",
    )?
    .check()?;
    c.create_gc(
        gc,
        win,
        &CreateGCAux::new()
            .foreground(screen.black_pixel)
            .background(screen.white_pixel)
            .font(font),
    )?
    .check()?;
    for (button, x) in [(cancel, 296), (allow, 406)] {
        c.create_window(
            screen.root_depth,
            button,
            win,
            x,
            118,
            94,
            32,
            1,
            WindowClass::INPUT_OUTPUT,
            0,
            &aux,
        )?
        .check()?;
        c.map_window(button)?.check()?;
    }
    c.map_window(win)?.check()?;
    let until = Instant::now() + Duration::from_secs(60);
    let mut armed = false;
    while Instant::now() < until {
        match c.poll_for_event()? {
            Some(Event::Expose(_)) => {
                for (i, line) in text.lines().enumerate() {
                    c.image_text8(win, gc, 18, 26 + 22 * i as i16, line.as_bytes())?
                        .check()?;
                }
                c.image_text8(cancel, gc, 29, 20, b"Cancel")?.check()?;
                c.image_text8(allow, gc, 32, 20, b"Allow")?.check()?;
            }
            Some(Event::ButtonPress(e)) => {
                armed = e.event == allow && e.detail == 1 && e.response_type == BUTTON_PRESS_EVENT;
            }
            Some(Event::ButtonRelease(e)) => {
                return Ok(armed
                    && e.event == allow
                    && e.detail == 1
                    && e.response_type == BUTTON_RELEASE_EVENT
                    && (0..94).contains(&e.event_x)
                    && (0..32).contains(&e.event_y));
            }
            Some(Event::KeyPress(_) | Event::ClientMessage(_)) => return Ok(false),
            Some(_) => (),
            None => std::thread::sleep(Duration::from_millis(20)),
        }
    }
    Ok(false)
}
