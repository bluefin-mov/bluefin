use std::mem::{size_of, zeroed};
use windows_sys::Win32::UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*};
pub struct Desktop {
    geometry: (i32, i32, i32, i32),
}
impl Desktop {
    pub fn open() -> Result<Self, ()> {
        let geometry = geometry()?;
        let text:Vec<u16>="Allow Bluefin Remote to control this entire monitor for this session? Only allow while you are present. Close the session to stop control.\0".encode_utf16().collect();
        let title: Vec<u16> = "Bluefin Remote\0".encode_utf16().collect();
        // All pointers reference live NUL-terminated literals. No elevation or
        // input-desktop switch is requested. SendInput respects UIPI.
        let answer = unsafe {
            MessageBoxW(
                std::ptr::null_mut(),
                text.as_ptr(),
                title.as_ptr(),
                MB_YESNO | MB_DEFBUTTON2 | MB_ICONWARNING | MB_SYSTEMMODAL,
            )
        };
        if answer != IDYES || geometry != self::geometry()? {
            return Err(());
        }
        Ok(Self { geometry })
    }
    pub fn valid(&self) -> bool {
        geometry().is_ok_and(|g| g == self.geometry)
    }
    pub fn key(&mut self, usage: u8, down: bool) -> Result<(), ()> {
        let scan = scan(usage).ok_or(())?;
        if down && !self.valid() {
            return Err(());
        }
        let mut input: INPUT = unsafe { zeroed() };
        input.r#type = INPUT_KEYBOARD;
        input.Anonymous.ki = KEYBDINPUT {
            wVk: 0,
            wScan: scan & 255,
            dwFlags: KEYEVENTF_SCANCODE
                | if scan & 256 != 0 {
                    KEYEVENTF_EXTENDEDKEY
                } else {
                    0
                }
                | if down { 0 } else { KEYEVENTF_KEYUP },
            time: 0,
            dwExtraInfo: 0,
        };
        submit(input)
    }
    pub fn button(&mut self, button: u8, down: bool) -> Result<(), ()> {
        if down && !self.valid() {
            return Err(());
        }
        let flags = match (button, down) {
            (0, true) => MOUSEEVENTF_LEFTDOWN,
            (0, false) => MOUSEEVENTF_LEFTUP,
            (1, true) => MOUSEEVENTF_MIDDLEDOWN,
            (1, false) => MOUSEEVENTF_MIDDLEUP,
            (2, true) => MOUSEEVENTF_RIGHTDOWN,
            (2, false) => MOUSEEVENTF_RIGHTUP,
            _ => return Err(()),
        };
        mouse(0, 0, 0, flags)
    }
    pub fn motion(&mut self, x: u16, y: u16) -> Result<(), ()> {
        if !self.valid() {
            return Err(());
        }
        mouse(
            i32::from(x),
            i32::from(y),
            0,
            MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE | MOUSEEVENTF_VIRTUALDESK,
        )
    }
    pub fn wheel(&mut self, steps: i8) -> Result<(), ()> {
        if !self.valid() || steps.unsigned_abs() > 8 {
            return Err(());
        }
        if steps == 0 {
            return Ok(());
        }
        mouse(0, 0, (-i32::from(steps) * 120) as u32, MOUSEEVENTF_WHEEL)
    }
}
fn geometry() -> Result<(i32, i32, i32, i32), ()> {
    // Read-only system metrics. Multiple displays are unsupported.
    unsafe {
        if GetSystemMetrics(SM_CMONITORS) != 1 {
            return Err(());
        }
        let g = (
            GetSystemMetrics(SM_XVIRTUALSCREEN),
            GetSystemMetrics(SM_YVIRTUALSCREEN),
            GetSystemMetrics(SM_CXVIRTUALSCREEN),
            GetSystemMetrics(SM_CYVIRTUALSCREEN),
        );
        if g.2 <= 0 || g.3 <= 0 {
            return Err(());
        }
        Ok(g)
    }
}
fn submit(input: INPUT) -> Result<(), ()> {
    // Correct union variant and INPUT size are established by the constructors.
    if unsafe { SendInput(1, &input, size_of::<INPUT>() as i32) } == 1 {
        Ok(())
    } else {
        Err(())
    }
}
fn mouse(dx: i32, dy: i32, data: u32, flags: u32) -> Result<(), ()> {
    let mut input: INPUT = unsafe { zeroed() };
    input.r#type = INPUT_MOUSE;
    input.Anonymous.mi = MOUSEINPUT {
        dx,
        dy,
        mouseData: data,
        dwFlags: flags,
        time: 0,
        dwExtraInfo: 0,
    };
    submit(input)
}
fn scan(usage: u8) -> Option<u16> {
    // USB physical keys mapped to Windows Set 1 scan codes. Bit 8 is E0.
    const ALPHA: [u16; 26] = [
        30, 48, 46, 32, 18, 33, 34, 35, 23, 36, 37, 38, 50, 49, 24, 25, 16, 19, 31, 20, 22, 47, 17,
        45, 21, 44,
    ];
    Some(match usage {
        4..=29 => ALPHA[(usage - 4) as usize],
        30..=38 => u16::from(usage - 28),
        39 => 11,
        40 => 28,
        41 => 1,
        42 => 14,
        43 => 15,
        44 => 57,
        45 => 12,
        46 => 13,
        47 => 26,
        48 => 27,
        49 | 50 => 43,
        51 => 39,
        52 => 40,
        53 => 41,
        54 => 51,
        55 => 52,
        56 => 53,
        57 => 58,
        58..=67 => u16::from(usage + 1),
        68 => 87,
        69 => 88,
        73 => 256 | 82,
        74 => 256 | 71,
        75 => 256 | 73,
        76 => 256 | 83,
        77 => 256 | 79,
        78 => 256 | 81,
        79 => 256 | 77,
        80 => 256 | 75,
        81 => 256 | 80,
        82 => 256 | 72,
        224 => 29,
        225 => 42,
        226 => 56,
        227 => 256 | 91,
        228 => 256 | 29,
        229 => 54,
        230 => 256 | 56,
        231 => 256 | 92,
        _ => return None,
    })
}
