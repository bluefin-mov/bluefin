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
                    if bluefin.remote_home_tool(key) {
                        bluefin.changed(cx);
                        return true;
                    }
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
                    let editing = bluefin.searching;
                    let old = bluefin.shelf;
                    if code == 6
                        && matches!(
                            old,
                            Shelf::Search
                                | Shelf::YouTube
                                | Shelf::Podcasts
                                | Shelf::Books
                                | Shelf::Audiobooks
                        )
                        && !bluefin.in_menu
                        && bluefin.player.is_none()
                        && bluefin.detail.is_none()
                    {
                        bluefin.searching = true;
                    } else {
                        bluefin.key(&event, w, cx);
                    }
                    if !editing && bluefin.searching && !present_input(bluefin) {
                        if bluefin.shelf == Shelf::Settings {
                            bluefin.finish_field(false);
                        }
                        bluefin.searching = false;
                    }
                    cx.notify();
                    true
                })
                .unwrap_or(false)
        })
    })
}

pub(super) fn play(url: &str, movie: bool, title: &str) -> Result<(), String> {
    unsafe extern "C" {
        fn bluefin_tv_play_title(
            url: *const std::ffi::c_char,
            movie: bool,
            title: *const std::ffi::c_char,
        ) -> bool;
    }
    let url = std::ffi::CString::new(url).map_err(|_| "Invalid stream URL")?;
    let title = std::ffi::CString::new(title.replace('\0', "")).unwrap_or_default();
    // The main-thread host copies both strings during this synchronous call.
    if unsafe { bluefin_tv_play_title(url.as_ptr(), movie, title.as_ptr()) } {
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

pub(super) fn publisher(url: &str) -> bool {
    unsafe extern "C" {
        fn bluefin_tv_publisher(url: *const std::ffi::c_char) -> bool;
    }
    std::ffi::CString::new(url).is_ok_and(|s| unsafe { bluefin_tv_publisher(s.as_ptr()) })
}

pub(super) fn youtube(url: &str) -> bool {
    unsafe extern "C" {
        fn bluefin_tv_youtube(url: *const std::ffi::c_char) -> bool;
    }
    let Ok(url) = std::ffi::CString::new(url) else {
        return false;
    };
    unsafe { bluefin_tv_youtube(url.as_ptr()) }
}

// Rust retains its Metal window across native sheets. Do not retain media
// from a previous account or allow a late reply to revive an old selection.
#[unsafe(no_mangle)]
pub extern "C" fn bluefin_gpui_refresh(reset: bool) {
    APPLICATION.with_borrow(|app| {
        let Some(app) = app else { return };
        let Some(window) = WINDOW.with_borrow(|w| *w) else {
            return;
        };
        app.update(|cx| {
            let _ = window.update(cx, |ui, _, cx| {
                if reset {
                    ui.attached = Default::default();
                    ui.previews = Default::default();
                    ui.browse(Shelf::Home);
                    ui.in_menu = true;
                } else {
                    ui.attached.retry();
                }
                ui.changed(cx);
            });
        });
    });
}

fn present_input(ui: &Bluefin) -> bool {
    unsafe extern "C" {
        fn bluefin_tv_keyboard(value: *const std::ffi::c_char, secure: bool) -> bool;
    }
    let Ok(value) = std::ffi::CString::new(ui.query.as_str()) else {
        return false;
    };
    unsafe {
        bluefin_tv_keyboard(
            value.as_ptr(),
            ui.shelf == Shelf::Settings && ui.settings.secret(),
        )
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn bluefin_gpui_input(raw: *const std::ffi::c_char) {
    let text = (!raw.is_null()).then(|| unsafe { std::ffi::CStr::from_ptr(raw) }.to_string_lossy());
    APPLICATION.with_borrow(|app| {
        let Some(app) = app else { return };
        let Some(window) = WINDOW.with_borrow(|w| *w) else {
            return;
        };
        app.update(|cx| {
            let _ = window.update(cx, |ui, w, cx| {
                if !ui.searching {
                    return;
                }
                if let Some(value) = text.as_deref() {
                    let end = ui.query.encode_utf16().count();
                    gpui::EntityInputHandler::replace_text_in_range(ui, Some(0..end), value, w, cx);
                }
                if ui.shelf == Shelf::Settings {
                    ui.finish_field(text.is_some());
                } else {
                    ui.searching = false;
                    ui.marked = None;
                }
                ui.changed(cx);
            });
        });
    });
}
