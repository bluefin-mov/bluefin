//! Motion is a presentation preference. Navigation, timing and input never depend on it.
use gpui::App;

pub fn reduced(cx: &App) -> bool {
    #[cfg(target_os = "tvos")]
    {
        let _ = cx;
        #[link(name = "UIKit", kind = "framework")]
        unsafe extern "C" {
            fn UIAccessibilityIsReduceMotionEnabled() -> bool;
        }
        // The tvOS render loop always runs on the UIKit main thread.
        unsafe { UIAccessibilityIsReduceMotionEnabled() }
    }
    #[cfg(not(target_os = "tvos"))]
    {
        cx.reduce_motion()
    }
}

pub fn now() -> f64 {
    #[cfg(target_family = "wasm")]
    {
        // Use the browser's monotonic, sub-millisecond clock even when a
        // display offers more than one frame per 10 ms.
        thread_local! {
            static CLOCK: Option<web_sys::Performance> = web_sys::window().and_then(|w| w.performance());
        }
        CLOCK.with(|clock| clock.as_ref().map_or_else(js_sys::Date::now, |c| c.now()))
    }
    #[cfg(not(target_family = "wasm"))]
    {
        use std::{sync::OnceLock, time::Instant};
        static START: OnceLock<Instant> = OnceLock::new();
        START.get_or_init(Instant::now).elapsed().as_secs_f64() * 1000.
    }
}

// Normalized critically damped spring, sampled from elapsed time.
pub fn settle(t: f32) -> f32 {
    let x = t.clamp(0., 1.) * 7.;
    (1. - (1. + x) * (-x).exp()) / (1. - 8. * (-7f32).exp())
}
pub fn ease(t: f32) -> f32 {
    1. - (1. - t.clamp(0., 1.)).powi(3)
}

#[cfg(target_family = "wasm")]
pub fn observe(cx: &mut App) {
    use wasm_bindgen::{JsCast, closure::Closure};
    let Some(query) = web_sys::window().and_then(|w| {
        w.match_media("(prefers-reduced-motion: reduce)")
            .ok()
            .flatten()
    }) else {
        return;
    };
    cx.set_reduce_motion(query.matches());
    let settings = query.clone();
    let app = cx.to_async();
    let listener = Closure::<dyn Fn()>::new(move || {
        app.update(|cx| cx.set_reduce_motion(settings.matches()));
    });
    // One listener for the lifetime of this single-window WebAssembly app.
    if query
        .add_event_listener_with_callback("change", listener.as_ref().unchecked_ref())
        .is_ok()
    {
        listener.forget();
    }
}

#[cfg(not(any(target_family = "wasm", target_os = "tvos")))]
pub fn observe(cx: &mut App) {
    #[cfg(target_os = "macos")]
    let reduced = std::process::Command::new("/usr/bin/defaults")
        .args(["read", "com.apple.universalaccess", "reduceMotion"])
        .output()
        .is_ok_and(|v| v.stdout.starts_with(b"1"));
    #[cfg(target_os = "linux")]
    let reduced = std::env::var("GTK_ENABLE_ANIMATIONS").as_deref() == Ok("0")
        || std::process::Command::new("/usr/bin/gsettings")
            .args(["get", "org.gnome.desktop.interface", "enable-animations"])
            .output()
            .is_ok_and(|v| v.status.success() && v.stdout.starts_with(b"false"));
    #[cfg(target_os = "windows")]
    let reduced = {
        #[link(name = "user32")]
        unsafe extern "system" {
            fn SystemParametersInfoW(action: u32, param: u32, value: *mut i32, flags: u32) -> i32;
        }
        let mut animations = 1;
        // SPI_GETCLIENTAREAANIMATION writes a BOOL to the caller's buffer.
        unsafe { SystemParametersInfoW(0x1042, 0, &mut animations, 0) != 0 && animations == 0 }
    };
    #[cfg(not(any(target_os = "macos", target_os = "linux", target_os = "windows")))]
    let reduced = false;
    cx.set_reduce_motion(reduced || std::env::var("BLUEFIN_REDUCE_MOTION").as_deref() == Ok("1"));
}

type Destination = (crate::Shelf, &'static str, bool, bool, usize);

#[derive(Default)]
pub(super) struct Transition {
    last: Option<Destination>,
    start: Option<f64>,
}

impl Transition {
    // One short composited dissolve. Nothing moves under the user's pointer,
    // and artwork/network completions never restart an entrance.
    pub(super) fn alpha(
        &mut self,
        destination: Destination,
        w: &mut gpui::Window,
        cx: &App,
    ) -> u32 {
        if let Some(last) = self.last.replace(destination)
            && last != destination
        {
            self.start = Some(now());
        }
        if let Some(start) = self.start {
            let progress = (now() - start) as f32 / 135.;
            if !reduced(cx) && progress < 1. {
                w.request_animation_frame();
                return (42. * (1. - ease(progress))) as u32;
            }
            self.start = None;
        }
        0
    }
}
