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
