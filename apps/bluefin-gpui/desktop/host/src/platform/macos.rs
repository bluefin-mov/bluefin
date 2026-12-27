use super::{Bounds, select};
use std::{
    ffi::{c_int, c_void},
    process::{Command, Stdio},
};
#[repr(C)]
#[derive(Clone, Copy)]
struct Point {
    x: f64,
    y: f64,
}
#[repr(C)]
#[derive(Clone, Copy)]
struct Size {
    width: f64,
    height: f64,
}
#[repr(C)]
#[derive(Clone, Copy)]
struct Rect {
    origin: Point,
    size: Size,
}
#[link(name = "ApplicationServices", kind = "framework")]
unsafe extern "C" {
    fn CGPreflightPostEventAccess() -> bool;
    fn CGGetActiveDisplayList(max: u32, list: *mut u32, count: *mut u32) -> c_int;
    fn CGDisplayIsInMirrorSet(display: u32) -> u32;
    fn CGDisplayBounds(display: u32) -> Rect;
    fn CGEventCreateKeyboardEvent(source: *const c_void, key: u16, down: bool) -> *mut c_void;
    fn CGEventCreateMouseEvent(
        source: *const c_void,
        kind: u32,
        point: Point,
        button: u32,
    ) -> *mut c_void;
    fn CGEventCreateScrollWheelEvent(
        source: *const c_void,
        units: u32,
        wheels: u32,
        ...
    ) -> *mut c_void;
    fn CGEventCreate(source: *const c_void) -> *mut c_void;
    fn CGEventGetLocation(event: *const c_void) -> Point;
    fn CGEventPost(tap: u32, event: *const c_void);
    fn CFRelease(value: *const c_void);
}
#[derive(PartialEq, Eq)]
struct Geometry {
    target: Bounds,
    displays: Vec<(u32, Bounds)>,
}
pub struct Desktop {
    geometry: Geometry,
    buttons: [bool; 3],
}
impl Desktop {
    pub fn open(requested: Option<Bounds>) -> Result<Self, ()> {
        // Never change or request a grant to post events.
        if !unsafe { CGPreflightPostEventAccess() } {
            return Err(());
        }
        let geometry = geometry(requested)?;
        // Pass display text as data, separate from the AppleScript.
        let status = Command::new("/usr/bin/osascript")
            .args(["-e", "on run argv",
                   "-e", r#"display dialog (item 1 of argv) with title "Bluefin Remote" buttons {"Cancel", "Allow"} default button "Cancel" cancel button "Cancel" giving up after 60"#,
                   "-e", r#"if button returned of result is not "Allow" then error number -128"#,
                   "-e", "end run"])
            .arg(geometry.target.prompt())
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status().map_err(|_| ())?;
        let desktop = Self {
            geometry,
            buttons: [false; 3],
        };
        if !status.success() || !desktop.valid() {
            return Err(());
        }
        Ok(desktop)
    }
    pub fn valid(&self) -> bool {
        (unsafe { CGPreflightPostEventAccess() })
            && geometry(Some(self.geometry.target)).is_ok_and(|g| g == self.geometry)
    }
    pub fn pointer_on_monitor(&self) -> bool {
        position().is_ok_and(|p| {
            p.x.is_finite()
                && p.y.is_finite()
                && self
                    .geometry
                    .target
                    .contains(p.x.floor() as i32, p.y.floor() as i32)
        })
    }
    pub fn key(&mut self, usage: u8, down: bool) -> Result<(), ()> {
        let code = keycode(usage).ok_or(())?;
        post(unsafe { CGEventCreateKeyboardEvent(std::ptr::null(), code, down) })
    }
    pub fn button(&mut self, button: u8, down: bool) -> Result<(), ()> {
        let (cg_button, kind) = match (button, down) {
            (0, true) => (0, 1),
            (0, false) => (0, 2),
            (1, true) => (2, 25),
            (1, false) => (2, 26),
            (2, true) => (1, 3),
            (2, false) => (1, 4),
            _ => return Err(()),
        };
        post(unsafe { CGEventCreateMouseEvent(std::ptr::null(), kind, position()?, cg_button) })?;
        self.buttons[button as usize] = down;
        Ok(())
    }
    pub fn motion(&mut self, x: u16, y: u16) -> Result<(), ()> {
        let (x, y) = self.geometry.target.point(x, y);
        let point = Point {
            x: f64::from(x),
            y: f64::from(y),
        };
        let (kind, button) = if self.buttons[0] {
            (6, 0)
        } else if self.buttons[2] {
            (7, 1)
        } else if self.buttons[1] {
            (27, 2)
        } else {
            (5, 0)
        };
        post(unsafe { CGEventCreateMouseEvent(std::ptr::null(), kind, point, button) })
    }
    pub fn wheel(&mut self, steps: i8) -> Result<(), ()> {
        if steps.unsigned_abs() > 8 {
            return Err(());
        }
        if steps == 0 {
            return Ok(());
        }
        post(unsafe { CGEventCreateScrollWheelEvent(std::ptr::null(), 1, 1, -i32::from(steps)) })
    }
}
fn geometry(requested: Option<Bounds>) -> Result<Geometry, ()> {
    fn integer(n: f64) -> Result<i32, ()> {
        let i = n as i32;
        (n == f64::from(i)).then_some(i).ok_or(())
    }
    // Leave one sentinel slot so a truncated result cannot be accepted.
    let mut ids = [0u32; 33];
    let mut count = 0;
    if unsafe { CGGetActiveDisplayList(ids.len() as u32, ids.as_mut_ptr(), &mut count) } != 0
        || count as usize >= ids.len()
    {
        return Err(());
    }
    let mut displays = Vec::new();
    let mut bounds = Vec::new();
    for &id in &ids[..count as usize] {
        if id == 0 || unsafe { CGDisplayIsInMirrorSet(id) } != 0 {
            return Err(());
        }
        let r = unsafe { CGDisplayBounds(id) };
        let rect = Bounds::new(
            integer(r.origin.x)?,
            integer(r.origin.y)?,
            integer(r.size.width)?,
            integer(r.size.height)?,
        )?;
        bounds.push(rect);
        displays.push((id, rect));
    }
    Ok(Geometry {
        target: select(requested, &bounds)?,
        displays,
    })
}
fn position() -> Result<Point, ()> {
    let e = unsafe { CGEventCreate(std::ptr::null()) };
    if e.is_null() {
        return Err(());
    }
    let p = unsafe { CGEventGetLocation(e) };
    unsafe { CFRelease(e) };
    Ok(p)
}
fn post(e: *mut c_void) -> Result<(), ()> {
    if e.is_null() || !unsafe { CGPreflightPostEventAccess() } {
        if !e.is_null() {
            unsafe { CFRelease(e) }
        };
        return Err(());
    }
    unsafe {
        CGEventPost(0, e);
        CFRelease(e)
    };
    Ok(())
}
fn keycode(u: u8) -> Option<u16> {
    const LETTERS: [u16; 26] = [
        0, 11, 8, 2, 14, 3, 5, 4, 34, 38, 40, 37, 46, 45, 31, 35, 12, 15, 1, 17, 32, 9, 13, 7, 16,
        6,
    ];
    const DIGITS: [u16; 10] = [18, 19, 20, 21, 23, 22, 26, 28, 25, 29];
    const FUNCTION: [u16; 12] = [122, 120, 99, 118, 96, 97, 98, 100, 101, 109, 103, 111];
    Some(match u {
        4..=29 => LETTERS[(u - 4) as usize],
        30..=39 => DIGITS[(u - 30) as usize],
        40 => 36,
        41 => 53,
        42 => 51,
        43 => 48,
        44 => 49,
        45 => 27,
        46 => 24,
        47 => 33,
        48 => 30,
        49 | 50 => 42,
        51 => 41,
        52 => 39,
        53 => 50,
        54 => 43,
        55 => 47,
        56 => 44,
        57 => 57,
        58..=69 => FUNCTION[(u - 58) as usize],
        73 => 114,
        74 => 115,
        75 => 116,
        76 => 117,
        77 => 119,
        78 => 121,
        79 => 124,
        80 => 123,
        81 => 125,
        82 => 126,
        224 => 59,
        225 => 56,
        226 => 58,
        227 => 55,
        228 => 62,
        229 => 60,
        230 => 61,
        231 => 54,
        _ => return None,
    })
}
