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
#[cfg(any(target_os = "linux", test))]
fn pixel(value: u16, extent: u16) -> Result<i16, ()> {
    if extent == 0 || extent > i16::MAX as u16 {
        return Err(());
    }
    Ok((u64::from(value) * u64::from(extent - 1) / 65535) as i16)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn normalized_motion_stays_on_the_selected_monitor() {
        assert_eq!(pixel(0, 1920), Ok(0));
        assert_eq!(pixel(65535, 1920), Ok(1919));
        assert_eq!(pixel(32768, 1080), Ok(539));
        assert!(pixel(0, 0).is_err());
        assert!(pixel(0, 32768).is_err());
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
