use super::*;
use gpui::{Application, ApplicationHandle, Keystroke, WindowHandle};
use std::cell::RefCell;
use std::ffi::c_void;

thread_local! {
    static APPLICATION: RefCell<Option<ApplicationHandle>> = const { RefCell::new(None) };
    static WINDOW: RefCell<Option<WindowHandle<Bluefin>>> = const { RefCell::new(None) };
}

#[unsafe(no_mangle)]
pub extern "C" fn bluefin_gpui_show() -> *mut c_void {
    if APPLICATION.with_borrow(|app| app.is_none()) {
        let app = Application::with_platform(gpui_platform_ios::current_platform(false));
        let handle = app.run_embedded(|cx| {
            let opening = cx.open_window(Default::default(), |w, cx| {
                cx.new(|cx| {
                    let mut root = Bluefin::new(w, cx);
                    root.in_menu = true;
                    root
                })
            });
            cx.spawn(async move |_| {
                if let Ok(window) = opening.await {
                    WINDOW.with_borrow_mut(|saved| *saved = Some(window));
                }
            })
            .detach();
        });
        APPLICATION.with_borrow_mut(|app| *app = Some(handle));
    }
    gpui_platform_ios::ios::embedded_window()
}

#[unsafe(no_mangle)]
pub extern "C" fn bluefin_gpui_draw() {
    gpui_platform_ios::ios::draw_embedded();
}

#[unsafe(no_mangle)]
pub extern "C" fn bluefin_gpui_press(code: i32) -> bool {
    let key = match code {
        0 => "up",
        1 => "down",
        2 => "left",
        3 => "right",
        4 => "enter",
        5 => "escape",
        6 => "space",
        7 => "i",
        _ => return false,
    };
    APPLICATION.with_borrow(|app| {
        let Some(app) = app else { return false };
        let Some(window) = WINDOW.with_borrow(|window| *window) else {
            return false;
        };
        app.update(|cx| {
            window
                .update(cx, |bluefin, w, cx| {
                    if code == 5
                        && bluefin.in_menu
                        && !bluefin.searching
                        && bluefin.reader.is_none()
                        && bluefin.detail.is_none()
                        && bluefin.player.is_none()
                    {
                        return false;
                    }
                    let Ok(keystroke) = Keystroke::parse(key) else {
                        return false;
                    };
                    let event = KeyDownEvent {
                        keystroke,
                        is_held: false,
                        prefer_character_input: false,
                    };
                    bluefin.key(&event, w, cx);
                    cx.notify();
                    true
                })
                .unwrap_or(false)
        })
    })
}

pub(super) fn play(url: &str) -> Result<(), String> {
    unsafe extern "C" {
        fn bluefin_tv_play(url: *const std::ffi::c_char) -> bool;
    }
    let url = std::ffi::CString::new(url).map_err(|_| "Invalid stream URL")?;
    // The main-thread host copies the string during this synchronous call.
    if unsafe { bluefin_tv_play(url.as_ptr()) } {
        Ok(())
    } else {
        Err("This video could not be opened in the TV player.".into())
    }
}

use bluefin_universal::public_preferences::Preferences;

const MAX_PREFS: usize = 65_536;

pub(super) fn load_preferences() -> Result<Preferences, String> {
    unsafe extern "C" {
        fn bluefin_tv_preferences(buffer: *mut u8, limit: usize) -> isize;
    }
    let mut bytes = Vec::<u8>::with_capacity(MAX_PREFS);
    // The host writes a bounded byte slice synchronously. No data is read on error.
    let size = unsafe { bluefin_tv_preferences(bytes.as_mut_ptr(), MAX_PREFS) };
    if size == 0 {
        return Ok(Preferences::default());
    }
    if !(1..=MAX_PREFS as isize).contains(&size) {
        return Err("Public source settings are invalid".into());
    }
    // The positive byte count is the number of initialized bytes the host copied.
    unsafe { bytes.set_len(size as usize) };
    Preferences::from_bytes(&bytes)
}

pub(super) fn save_preferences(prefs: &Preferences) -> Result<(), String> {
    unsafe extern "C" {
        fn bluefin_tv_save_preferences(buffer: *const u8, size: usize) -> bool;
    }
    let bytes = serde_json::to_vec(prefs).map_err(|_| "Invalid public preferences")?;
    Preferences::from_bytes(&bytes)?;
    // The host copies these non-secret settings into its own defaults domain.
    if unsafe { bluefin_tv_save_preferences(bytes.as_ptr(), bytes.len()) } {
        Ok(())
    } else {
        Err("Public source settings could not be saved".into())
    }
}
