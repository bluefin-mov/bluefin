use super::{Bounds, absolute, select};
use std::mem::{size_of, zeroed};
use windows_sys::Win32::{
    Foundation::{POINT, RECT},
    Graphics::Gdi::{EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITORINFOEXW},
    UI::{HiDpi::*, Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
};

#[derive(PartialEq, Eq)]
struct Geometry {
    target: Bounds,
    virtual_screen: Bounds,
    monitors: Vec<(usize, [u16; 32], u32, Bounds)>,
}
pub struct Desktop {
    geometry: Geometry,
}
impl Desktop {
    pub fn open(requested: Option<Bounds>) -> Result<Self, ()> {
        // The picker supplies physical pixels, including on mixed-DPI desktops.
        if unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) } == 0
        {
            return Err(());
        }
        let geometry = geometry(requested)?;
        let text: Vec<u16> = geometry.target.prompt().encode_utf16().chain([0]).collect();
        let title: Vec<u16> = "Bluefin Remote\0".encode_utf16().collect();
        // All pointers reference live NUL-terminated strings. No elevation or
        // input-desktop switch is requested. SendInput respects UIPI.
        let answer = unsafe {
            MessageBoxW(
                std::ptr::null_mut(),
                text.as_ptr(),
                title.as_ptr(),
                MB_YESNO | MB_DEFBUTTON2 | MB_ICONWARNING | MB_SYSTEMMODAL,
            )
        };
        if answer != IDYES || geometry != self::geometry(requested)? {
            return Err(());
        }
        Ok(Self { geometry })
    }
    pub fn valid(&self) -> bool {
        geometry(Some(self.geometry.target)).is_ok_and(|g| g == self.geometry)
    }
    pub fn pointer_on_monitor(&self) -> bool {
        let mut p = POINT::default();
        unsafe { GetPhysicalCursorPos(&mut p) != 0 && self.geometry.target.contains(p.x, p.y) }
    }
    pub fn key(&mut self, usage: u8, down: bool) -> Result<(), ()> {
        let scan = scan(usage).ok_or(())?;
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
        let (px, py) = self.geometry.target.point(x, y);
        let screen = self.geometry.virtual_screen;
        mouse(
            absolute(px, screen.x, screen.width)?,
            absolute(py, screen.y, screen.height)?,
            0,
            MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE | MOUSEEVENTF_VIRTUALDESK,
        )
    }
    pub fn wheel(&mut self, steps: i8) -> Result<(), ()> {
        if steps.unsigned_abs() > 8 {
            return Err(());
        }
        if steps == 0 {
            return Ok(());
        }
        mouse(0, 0, (-i32::from(steps) * 120) as u32, MOUSEEVENTF_WHEEL)
    }
}
fn geometry(requested: Option<Bounds>) -> Result<Geometry, ()> {
    // EnumDisplayMonitors invokes this callback synchronously. Pass only the
    // caller's live Vec pointer and keep OS handles as opaque identity values.
    unsafe extern "system" fn collect(monitor: HMONITOR, _: HDC, _: *mut RECT, data: isize) -> i32 {
        let handles = unsafe { &mut *(data as *mut Vec<HMONITOR>) };
        handles.push(monitor);
        1
    }
    let mut handles = Vec::<HMONITOR>::new();
    let data = (&raw mut handles) as isize;
    if unsafe { EnumDisplayMonitors(std::ptr::null_mut(), std::ptr::null(), Some(collect), data) }
        == 0
        || handles.len() as i32 != unsafe { GetSystemMetrics(SM_CMONITORS) }
    {
        return Err(());
    }
    let screen = unsafe {
        Bounds::new(
            GetSystemMetrics(SM_XVIRTUALSCREEN),
            GetSystemMetrics(SM_YVIRTUALSCREEN),
            GetSystemMetrics(SM_CXVIRTUALSCREEN),
            GetSystemMetrics(SM_CYVIRTUALSCREEN),
        )?
    };
    if screen.width > 65536 || screen.height > 65536 {
        return Err(());
    }
    let mut monitors = Vec::new();
    let mut bounds = Vec::new();
    for handle in handles {
        let mut info = MONITORINFOEXW::default();
        info.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
        if unsafe { GetMonitorInfoW(handle, &mut info.monitorInfo) } == 0 {
            return Err(());
        }
        let r = info.monitorInfo.rcMonitor;
        let rect = Bounds::new(
            r.left,
            r.top,
            r.right.checked_sub(r.left).ok_or(())?,
            r.bottom.checked_sub(r.top).ok_or(())?,
        )?;
        if !screen.contains(r.left, r.top) || !screen.contains(r.right - 1, r.bottom - 1) {
            return Err(());
        }
        bounds.push(rect);
        monitors.push((
            handle as usize,
            info.szDevice,
            info.monitorInfo.dwFlags,
            rect,
        ));
    }
    let target = select(requested, &bounds)?;
    if requested.is_none() && target != screen {
        return Err(());
    }
    Ok(Geometry {
        target,
        virtual_screen: screen,
        monitors,
    })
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
