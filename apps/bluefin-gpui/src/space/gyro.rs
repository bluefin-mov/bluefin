//! Motion is an optional, local input to the existing room camera. No camera
//! permission, canvas capture, location, persistent calibration or second video.
use super::{Scene, flag, gyro_math::Motion, host, xr};
use std::{cell::RefCell, rc::Rc};
use wasm_bindgen::{JsCast, JsValue, closure::Closure};
use wasm_bindgen_futures::{JsFuture, spawn_local};
use web_sys::{Event, Window};

#[derive(Default)]
pub(super) enum Sensor {
    #[default]
    Off,
    Asking,
    Active(Listener),
}

pub(super) struct Listener {
    window: Window,
    handler: Closure<dyn FnMut(Event)>,
    pose: RefCell<Option<Motion>>,
}

impl Drop for Listener {
    fn drop(&mut self) {
        let _ = self.window.remove_event_listener_with_callback(
            "deviceorientation",
            self.handler.as_ref().unchecked_ref(),
        );
    }
}

fn orientation(window: &Window) -> Option<JsValue> {
    xr::get(window, "DeviceOrientationEvent")
}

pub(super) fn detect(s: &Scene) {
    if let Some(b) = s.button("gyro") {
        let supported = web_sys::window().is_some_and(|w| {
            orientation(&w).is_some()
                && (w
                    .match_media("(any-pointer: coarse)")
                    .ok()
                    .flatten()
                    .is_some_and(|q| q.matches())
                    || xr::get(&w.navigator(), "maxTouchPoints")
                        .and_then(|v| v.as_f64())
                        .unwrap_or(0.)
                        > 0.)
        });
        flag(&b, "hidden", !supported);
    }
}

fn display_angle(w: &Window) -> f64 {
    xr::get(w, "screen")
        .and_then(|screen| xr::get(&screen, "orientation"))
        .and_then(|orientation| xr::get(&orientation, "angle"))
        .or_else(|| xr::get(w, "orientation"))
        .and_then(|v| v.as_f64())
        .unwrap_or(0.)
}

pub(super) fn rebase(s: &Scene) {
    if let Sensor::Active(listener) = &*s.gyro.borrow() {
        if let Some(motion) = listener.pose.borrow_mut().as_mut() {
            *motion = Motion::default();
        }
    }
}

fn state(s: &Scene, next: Sensor) {
    if let Some(b) = s.button("gyro") {
        flag(&b, "disabled", matches!(next, Sensor::Asking));
        let active = matches!(next, Sensor::Active(_));
        let _ = b.set_attribute("aria-pressed", if active { "true" } else { "false" });
    }
    s.gyro.replace(next);
}

pub(super) fn stop(s: &Scene) {
    state(s, Sensor::Off);
    s.gravity.set(0.);
    s.trim.set(0.);
    if !s.closed.get() {
        s.mark_camera();
        s.wake();
    }
}

fn unavailable(s: &Scene) {
    stop(s);
    s.status("Motion unavailable. Allow motion access or drag to look around.");
}

pub(super) fn toggle(s: &Rc<Scene>) {
    if matches!(*s.gyro.borrow(), Sensor::Asking) {
        return;
    }
    s.return_to_playback();
    if matches!(*s.gyro.borrow(), Sensor::Active(_)) {
        stop(s);
        return;
    }
    let Some(window) = web_sys::window() else {
        return;
    };
    let Some(api) = orientation(&window) else {
        return unavailable(s);
    };
    s.status("");
    if let Some(request) = xr::get(&api, "requestPermission") {
        // WebKit requires this call synchronously in the button gesture.
        let Some(reply) = request
            .dyn_ref::<js_sys::Function>()
            .and_then(|f| f.call0(&api).ok())
        else {
            return unavailable(s);
        };
        state(s, Sensor::Asking);
        let weak = Rc::downgrade(s);
        spawn_local(async move {
            let result = JsFuture::from(js_sys::Promise::resolve(&reply)).await;
            let Some(s) = weak.upgrade() else { return };
            if s.closed.get() || !matches!(*s.gyro.borrow(), Sensor::Asking) {
                return;
            }
            if result.ok().and_then(|v| v.as_string()).as_deref() == Some("granted") {
                start(&s, window);
            } else {
                unavailable(&s);
            }
        });
    } else {
        start(s, window);
    }
}

fn start(s: &Rc<Scene>, window: Window) {
    let weak = Rc::downgrade(s);
    let handler = Closure::wrap(Box::new(move |event: Event| {
        if let Some(s) = weak.upgrade() {
            rotate(&s, &event);
        }
    }) as Box<dyn FnMut(Event)>);
    if window
        .add_event_listener_with_callback("deviceorientation", handler.as_ref().unchecked_ref())
        .is_err()
    {
        return unavailable(s);
    }
    let pose = RefCell::new(None);
    state(
        s,
        Sensor::Active(Listener {
            window,
            handler,
            pose,
        }),
    );
    let weak = Rc::downgrade(s);
    let listener = s.gyro.borrow();
    let Sensor::Active(input) = &*listener else {
        return;
    };
    let current = input.handler.as_ref().clone();
    spawn_local(async move {
        host::delay(5000).await;
        let Some(s) = weak.upgrade() else { return };
        // Some browsers expose the API even on devices with no sensors.
        let silent = matches!(&*s.gyro.borrow(), Sensor::Active(l)
            if l.handler.as_ref() == &current && l.pose.borrow().is_none());
        if silent && !s.closed.get() {
            unavailable(&s);
        }
    });
}

fn rotate(s: &Scene, event: &Event) {
    let sensor = s.gyro.borrow();
    let Sensor::Active(input) = &*sensor else {
        return;
    };
    if s.closed.get()
        || s.full_video()
        || s.xr.borrow().is_some()
        || s.video.has_attribute("data-native-player")
        || input.window.document().is_none_or(|d| d.hidden())
    {
        rebase(s);
        return;
    }
    let deg = |key| {
        xr::get(event, key)
            .and_then(|v| v.as_f64())
            .filter(|n| n.is_finite())
    };
    let (Some(beta), Some(gamma)) = (deg("beta"), deg("gamma")) else {
        return;
    };
    let angle = display_angle(&input.window);
    let roll = super::gyro_math::gravity_roll(beta, gamma, angle).unwrap_or(s.gravity.get());
    let changed = (s.gravity.replace(roll) - roll).abs() > 0.00001;
    let delta =
        input
            .pose
            .borrow_mut()
            .get_or_insert_default()
            .sample(deg("alpha"), beta, gamma, angle);
    // Gravity is absolute, even during a gesture. The fingers own pan
    // while touching the display. Consume those samples without a jump.
    if let Some((dy, dp)) = delta
        && s.drag.get().is_none()
        && s.pinch.get().is_none()
    {
        let [yaw, pitch] = s.look.get();
        s.look.set([
            (yaw + dy) % std::f32::consts::TAU,
            (pitch + dp).clamp(-1.39, 1.39),
        ]);
        s.mark_camera();
    } else if !changed {
        return;
    }
    s.wake();
}
