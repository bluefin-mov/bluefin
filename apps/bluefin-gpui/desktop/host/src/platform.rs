//! Attended input for exactly one full monitor. No screen capture or account API.
#[cfg(target_os = "linux")]
#[path = "platform/linux.rs"]
mod backend;
#[cfg(target_os = "windows")]
#[path = "platform/windows.rs"]
mod backend;
#[cfg(target_os = "macos")]
#[path = "platform/macos.rs"]
mod backend;
#[cfg(not(any(target_os = "linux", target_os = "windows", target_os = "macos")))]
#[path = "platform/unsupported.rs"]
mod backend;
pub use backend::Desktop;

// USB HID keyboard usages with a physical PC key. No consumer/system keys.
#[cfg(any(target_os = "linux", test))]
fn key_name(usage: u8) -> Option<&'static [u8; 4]> {
    Some(match usage {
        4 => b"AC01",
        5 => b"AB05",
        6 => b"AB03",
        7 => b"AC03",
        8 => b"AD03",
        9 => b"AC04",
        10 => b"AC05",
        11 => b"AC06",
        12 => b"AD08",
        13 => b"AC07",
        14 => b"AC08",
        15 => b"AC09",
        16 => b"AB07",
        17 => b"AB06",
        18 => b"AD09",
        19 => b"AD10",
        20 => b"AD01",
        21 => b"AD04",
        22 => b"AC02",
        23 => b"AD05",
        24 => b"AD07",
        25 => b"AB04",
        26 => b"AD02",
        27 => b"AB02",
        28 => b"AD06",
        29 => b"AB01",
        30 => b"AE01",
        31 => b"AE02",
        32 => b"AE03",
        33 => b"AE04",
        34 => b"AE05",
        35 => b"AE06",
        36 => b"AE07",
        37 => b"AE08",
        38 => b"AE09",
        39 => b"AE10",
        40 => b"RTRN",
        41 => b"ESC\0",
        42 => b"BKSP",
        43 => b"TAB\0",
        44 => b"SPCE",
        45 => b"AE11",
        46 => b"AE12",
        47 => b"AD11",
        48 => b"AD12",
        49 => b"BKSL",
        50 => b"BKSL",
        51 => b"AC10",
        52 => b"AC11",
        53 => b"TLDE",
        54 => b"AB08",
        55 => b"AB09",
        56 => b"AB10",
        57 => b"CAPS",
        58 => b"FK01",
        59 => b"FK02",
        60 => b"FK03",
        61 => b"FK04",
        62 => b"FK05",
        63 => b"FK06",
        64 => b"FK07",
        65 => b"FK08",
        66 => b"FK09",
        67 => b"FK10",
        68 => b"FK11",
        69 => b"FK12",
        73 => b"INS\0",
        74 => b"HOME",
        75 => b"PGUP",
        76 => b"DELE",
        77 => b"END\0",
        78 => b"PGDN",
        79 => b"RGHT",
        80 => b"LEFT",
        81 => b"DOWN",
        82 => b"UP\0\0",
        224 => b"LCTL",
        225 => b"LFSH",
        226 => b"LALT",
        227 => b"LWIN",
        228 => b"RCTL",
        229 => b"RTSH",
        230 => b"RALT",
        231 => b"RWIN",
        _ => return None,
    })
}
/// Global desktop coordinates. Right and bottom edges are exclusive.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Bounds {
    x: i32,
    y: i32,
    width: i32,
    height: i32,
}

impl Bounds {
    pub fn new(x: i32, y: i32, width: i32, height: i32) -> Result<Self, ()> {
        if width <= 0
            || height <= 0
            || x.checked_add(width).is_none()
            || y.checked_add(height).is_none()
        {
            return Err(());
        }
        Ok(Self {
            x,
            y,
            width,
            height,
        })
    }
    pub fn parse(raw: &str) -> Result<Self, ()> {
        let mut parts = raw.split(',');
        let mut number = || {
            let field = parts.next().ok_or(())?;
            let value = field.parse::<i32>().map_err(|_| ())?;
            (value.to_string() == field).then_some(value).ok_or(())
        };
        let bounds = Self::new(number()?, number()?, number()?, number()?)?;
        parts.next().is_none().then_some(bounds).ok_or(())
    }
    fn contains(self, x: i32, y: i32) -> bool {
        (self.x..self.x + self.width).contains(&x) && (self.y..self.y + self.height).contains(&y)
    }
    fn overlaps(self, other: Self) -> bool {
        self.x < other.x + other.width
            && other.x < self.x + self.width
            && self.y < other.y + other.height
            && other.y < self.y + self.height
    }
    fn point(self, x: u16, y: u16) -> (i32, i32) {
        fn pixel(value: u16, extent: i32) -> i32 {
            (i64::from(value) * i64::from(extent - 1) / 65535) as i32
        }
        (
            self.x + pixel(x, self.width),
            self.y + pixel(y, self.height),
        )
    }
    fn prompt(self) -> String {
        format!(
            "Allow Bluefin Remote to control your computer for this session?\nSharing display {} x {} at ({}, {}).\nKeyboard and mouse can affect apps on other displays.\nOnly allow while present. End sharing to stop control.",
            self.width, self.height, self.x, self.y
        )
    }
}

/// With no picker (the extension), require one monitor at the origin.
/// Reject ambiguous layouts, including cloned and partially overlapping displays.
fn select(requested: Option<Bounds>, monitors: &[Bounds]) -> Result<Bounds, ()> {
    let target = match (requested, monitors) {
        (Some(bounds), _) => bounds,
        (None, [one]) if one.x == 0 && one.y == 0 => *one,
        _ => return Err(()),
    };
    if !monitors.contains(&target)
        || monitors
            .iter()
            .enumerate()
            .any(|(i, a)| monitors[..i].iter().any(|b| a.overlaps(*b)))
    {
        return Err(());
    }
    Ok(target)
}

#[cfg(any(target_os = "windows", test))]
fn absolute(pixel: i32, origin: i32, extent: i32) -> Result<i32, ()> {
    let offset = i64::from(pixel) - i64::from(origin);
    if !(1..=65536).contains(&extent) || !(0..i64::from(extent)).contains(&offset) {
        return Err(());
    }
    // SendInput maps a 16-bit absolute coordinate to floor(n * extent / 65536).
    // Choose a value inside this pixel, even at a shared monitor edge.
    Ok(((offset * 65536 + i64::from(extent) - 1) / i64::from(extent)) as i32)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn normalized_motion_stays_on_the_selected_monitor() {
        let left = Bounds::new(-1920, -400, 1920, 1080).unwrap();
        assert_eq!(left.point(0, 0), (-1920, -400));
        assert_eq!(left.point(65535, 65535), (-1, 679));
        assert_eq!(left.point(32768, 32768), (-961, 139));
        assert!(!left.contains(0, 0));
        assert!(!left.contains(-1, 680));
        for extent in [1, 1920, 3840, 5120, 65535, 65536] {
            for x in 0..extent {
                let n = absolute(x - 1920, -1920, extent).unwrap();
                assert!((0..=65535).contains(&n));
                assert_eq!(i64::from(n) * i64::from(extent) / 65536, i64::from(x));
            }
        }
        assert!(absolute(-1, 0, 1024).is_err());
        assert!(absolute(0, 0, 65537).is_err());
    }

    #[test]
    fn selection_is_exact_and_extension_stays_single_monitor() {
        let main = Bounds::new(0, 0, 1920, 1080).unwrap();
        let side = Bounds::new(1920, 0, 1920, 1080).unwrap();
        let partial = Bounds::new(1919, 0, 1920, 1080).unwrap();
        assert_eq!(select(None, &[main]), Ok(main));
        assert_eq!(select(Some(side), &[main, side]), Ok(side));
        assert!(select(None, &[main, side]).is_err());
        assert!(select(None, &[side]).is_err());
        assert!(select(Some(side), &[main]).is_err());
        assert!(select(Some(main), &[main, main]).is_err());
        assert!(select(Some(main), &[main, partial]).is_err());
        assert!(select(Some(partial), &[main, side]).is_err());
        assert!(select(Some(main), &[]).is_err());
    }
    #[test]
    fn keyboard_scope_has_no_consumer_or_system_usages() {
        for usage in 0..=255 {
            assert_eq!(
                key_name(usage).is_some(),
                (4..=69).contains(&usage)
                    || (73..=82).contains(&usage)
                    || (224..=231).contains(&usage)
            );
        }
    }
}
