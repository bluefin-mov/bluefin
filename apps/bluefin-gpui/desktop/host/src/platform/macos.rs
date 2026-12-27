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
pub struct Desktop {
    display: u32,
    width: f64,
    height: f64,
    buttons: [bool; 3],
}
impl Desktop {
    pub fn open() -> Result<Self, ()> {
        // macOS must already grant Post Event access through System Settings.
        // This adapter never changes that grant or requests an elevated helper.
        if !unsafe { CGPreflightPostEventAccess() } {
            return Err(());
        }
        let (display, width, height) = geometry()?;
        let status=Command::new("/usr/bin/osascript").args(["-e", "display dialog \"Allow Bluefin Remote to control this entire monitor for this session? Only allow while you are present. Close the session to stop control.\" with title \"Bluefin Remote\" buttons {\"Cancel\", \"Allow\"} default button \"Cancel\" cancel button \"Cancel\" giving up after 60", "-e", "if button returned of result is not \"Allow\" then error number -128"]).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status().map_err(|_|())?;
        if !status.success() || geometry()? != (display, width, height) {
            return Err(());
        }
        Ok(Self {
            display,
            width,
            height,
            buttons: [false; 3],
        })
    }
    pub fn valid(&self) -> bool {
        (unsafe { CGPreflightPostEventAccess() })
            && geometry().is_ok_and(|g| g == (self.display, self.width, self.height))
    }
    pub fn key(&mut self, usage: u8, down: bool) -> Result<(), ()> {
        let code = keycode(usage).ok_or(())?;
        if down && !self.valid() {
            return Err(());
        }
        post(unsafe { CGEventCreateKeyboardEvent(std::ptr::null(), code, down) })
    }
    pub fn button(&mut self, button: u8, down: bool) -> Result<(), ()> {
        if down && !self.valid() {
            return Err(());
        }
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
        if !self.valid() {
            return Err(());
        }
        let point = Point {
            x: f64::from(x) * (self.width - 1.0) / 65535.0,
            y: f64::from(y) * (self.height - 1.0) / 65535.0,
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
        if !self.valid() || steps.unsigned_abs() > 8 {
            return Err(());
        }
        if steps == 0 {
            return Ok(());
        }
        post(unsafe { CGEventCreateScrollWheelEvent(std::ptr::null(), 1, 1, -i32::from(steps)) })
    }
}
fn geometry() -> Result<(u32, f64, f64), ()> {
    let mut displays = [0u32; 2];
    let mut count = 0;
    // Fixed-size writable array and count pointer, followed by bounds validation.
    if unsafe { CGGetActiveDisplayList(2, displays.as_mut_ptr(), &mut count) } != 0 || count != 1 {
        return Err(());
    }
    let rect = unsafe { CGDisplayBounds(displays[0]) };
    if rect.origin.x != 0.0
        || rect.origin.y != 0.0
        || !rect.size.width.is_finite()
        || !rect.size.height.is_finite()
        || rect.size.width < 1.0
        || rect.size.height < 1.0
    {
        return Err(());
    }
    Ok((displays[0], rect.size.width, rect.size.height))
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
