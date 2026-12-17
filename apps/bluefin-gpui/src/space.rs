//! Opt-in room renderer. The normal player keeps its existing wgpu surface.
//! A separate, disposable WebGL2 context can hand the same geometry to
//! XRWebGLLayer. Playback stays on the original HTML media element.
use super::*;
use futures_channel::mpsc::{self, UnboundedSender};
use futures_util::StreamExt;
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};
use wasm_bindgen::{JsCast, JsValue, closure::Closure};
use web_sys::{HtmlCanvasElement, HtmlElement, HtmlVideoElement};
mod geometry;
mod party;
mod render;
mod voice;
mod xr;

enum Command {
    Restore,
    Close,
    Light(room::Light),
    Volume(f32),
    Next(isize),
    Lines,
    Curve,
}
type Frame = Closure<dyn FnMut(f64, JsValue)>;
type Listener = Closure<dyn FnMut(web_sys::Event)>;
type Drag = (i32, f32, f32, [f32; 2]);
struct Scene {
    root: HtmlElement,
    canvas: HtmlCanvasElement,
    video: HtmlVideoElement,
    screen: bool,
    media: String,
    party: RefCell<Option<Rc<party::Party>>>,
    record: bool,
    finish: Cell<Option<usize>>,
    reduced: bool,
    renderer: RefCell<Option<render::Renderer>>,
    xr: RefCell<Option<xr::Session>>,
    callback: RefCell<Option<Frame>>,
    frame: Cell<Option<i32>>,
    decoded: Cell<Option<u32>>,
    on_video: RefCell<Option<Closure<dyn FnMut()>>>,
    dirty: Cell<bool>,
    closed: Cell<bool>,
    lamp: Cell<[f32; 4]>,
    led: Cell<bool>,
    lines: Cell<bool>,
    curve: Cell<bool>,
    spin: Cell<f32>,
    target: Cell<f32>,
    kind: Cell<usize>,
    look: Cell<[f32; 2]>,
    eye: Cell<[f32; 3]>,
    zoom: Cell<f32>,
    drag: Cell<Option<Drag>>,
    activity: Cell<f64>,
    last: Cell<f64>,
    tx: UnboundedSender<Command>,
}

impl Scene {
    fn button(&self, key: &str) -> Option<web_sys::Element> {
        self.root
            .query_selector(&format!("[data-key={key}]"))
            .ok()
            .flatten()
    }
    fn status(&self, msg: &str) {
        if let Ok(Some(p)) = self.root.query_selector("p") {
            p.set_text_content(Some(msg));
        }
    }
    fn sync(&self) {
        if self.screen {
            for key in ["lines", "curve"] {
                if let Some(b) = self.button(key) {
                    if matches!(self.kind.get(), 0 | 5) {
                        let _ = b.remove_attribute("hidden");
                    } else {
                        let _ = b.set_attribute("hidden", "");
                    }
                }
            }
        }
        for (key, text) in [
            ("play", if self.video.paused() { "Play" } else { "Pause" }),
            (
                "spin",
                if self.target.get().abs() > 1. {
                    "Front"
                } else {
                    "Rear"
                },
            ),
        ] {
            if let Some(b) = self.button(key) {
                b.set_text_content(Some(text));
            }
        }
        if let Some(b) = self.button("play") {
            let follower = self.party.borrow().as_ref().is_some_and(|p| p.follower());
            if follower {
                b.set_text_content(Some("Synced"));
                let _ = b.set_attribute("disabled", "");
            } else {
                let _ = b.remove_attribute("disabled");
            }
        }
        for (key, on) in [
            ("lines", self.lines.get()),
            ("curve", self.curve.get()),
            ("led", self.led.get()),
            ("power", self.lamp.get()[3] > 0.),
        ] {
            if let Some(b) = self.button(key) {
                let _ = b.set_attribute("aria-pressed", if on { "true" } else { "false" });
            }
        }
    }
    fn shared(&self, k: &str) {
        use room::Light::*;
        let send = |cmd| {
            let _ = self.tx.unbounded_send(cmd);
        };
        match k {
            "reverse" | "next" => {
                let step = if k == "next" { 1 } else { -1 };
                self.kind
                    .set((self.kind.get() as isize + step).rem_euclid(6) as usize);
                send(Command::Next(step));
            }
            "power" => send(Command::Light(Power)),
            "color" => send(Command::Light(Color)),
            "bright" => send(Command::Light(Brighter)),
            "dim" => send(Command::Light(Dim)),
            "auto" => send(Command::Light(Auto)),
            "led" => send(Command::Light(Led)),
            _ => (),
        }
    }
    fn cancel_frame(&self) {
        if let Some(id) = self.frame.take()
            && let Some(w) = web_sys::window()
        {
            let _ = w.cancel_animation_frame(id);
        }
    }
    fn wake(&self) {
        self.dirty.set(true);
        self.schedule();
    }
    fn schedule(&self) {
        if self.frame.get().is_some() || self.closed.get() {
            return;
        }
        let cb = self.callback.borrow();
        let Some(cb) = cb.as_ref() else {
            return;
        };
        if let Some(xr) = self.xr.borrow().as_ref() {
            self.frame.set(Some(-1));
            xr.request(cb.as_ref());
        } else if let Some(w) = web_sys::window() {
            self.frame
                .set(w.request_animation_frame(cb.as_ref().unchecked_ref()).ok());
        }
    }
    // One pending callback per decoder. Camera and XR input remain
    // display-paced even when a low-frame-rate movie is playing.
    fn wait_video(&self) -> bool {
        if self.decoded.get().is_some() {
            return true;
        }
        let callback = self.on_video.borrow();
        let Some(cb) = callback.as_ref() else {
            return false;
        };
        let id = xr::call(&self.video, "requestVideoFrameCallback", cb.as_ref())
            .ok()
            .and_then(|v| v.as_f64());
        self.decoded.set(id.map(|v| v as u32));
        id.is_some()
    }
    fn finish(self: &Rc<Self>) {
        let id = geometry::era(self.screen, self.kind.get());
        if self.finish.replace(Some(id)) == Some(id) {
            return;
        }
        let weak = Rc::downgrade(self);
        wasm_bindgen_futures::spawn_local(async move {
            let image =
                cabinets::resource(["den.webp", "parlor.webp", "loft.webp", "cinema.webp"][id])
                    .await;
            if let (Some(s), Some(bytes)) = (weak.upgrade(), image)
                && s.finish.get() == Some(id)
                && let Some(renderer) = s.renderer.borrow_mut().as_mut()
            {
                renderer.finish(id, &bytes);
                s.wake();
            }
        });
    }
    fn redraw(self: &Rc<Self>, at: f64, frame: JsValue) {
        self.frame.set(None);
        if self.closed.get() {
            return;
        }
        let elapsed = (at - self.last.replace(at)).clamp(0., 90.) as f32;
        let delta = self.target.get() - self.spin.get();
        if delta.abs() > 0.0001 {
            self.spin.set(if self.reduced || delta.abs() < 0.003 {
                self.target.get()
            } else {
                self.spin.get() + delta * (1. - (-elapsed / 90.).exp())
            });
            self.dirty.set(true);
        }
        let idle = motion::now() - self.activity.get() > 3250. && self.drag.get().is_none();
        if idle
            && !self.root.has_attribute("data-party")
            && !self.root.has_attribute("data-idle")
            && !self.video.paused()
        {
            let _ = self.root.set_attribute("data-idle", "");
        }
        let xr = self.xr.borrow();
        let mut moving = xr.is_some();
        if !moving && !self.video.paused() {
            moving = if self.screen {
                !self.wait_video()
            } else {
                !self.reduced
            };
        }
        if let Some(renderer) = self.renderer.borrow_mut().as_mut() {
            self.finish();
            let changed = self.dirty.replace(false);
            if xr.is_some() || changed || (moving && renderer.needs_frame(self)) || renderer.moving
            {
                renderer.update(self);
                if let Some(session) = xr.as_ref() {
                    renderer.stereo(&frame, session);
                } else {
                    renderer.flat(self);
                }
            }
        }
        if moving || delta.abs() > 0.0001 || (!self.video.paused() && !idle) {
            self.schedule();
        }
    }
    fn walk(&self, forward: f32, right: f32) {
        let [x, y, z] = self.eye.get();
        let (a, b) = self.look.get()[0].sin_cos();
        self.eye.set([
            (x + forward * a + right * b).clamp(-2.4, 2.4),
            y,
            (z - forward * b + right * a).clamp(-0.81, 1.36),
        ]);
    }
    fn reset(&self) {
        self.look.set([0., 0.]);
        self.eye.set([0., 1.278, 0.13]);
        self.zoom.set(1.);
        self.target.set(0.);
    }
    fn event(self: &Rc<Self>, event: &web_sys::Event) {
        let kind = event.type_();
        if self.closed.get() {
            return;
        }
        if kind == "pagehide" || kind == "emptied" {
            party::leave(self);
            if kind == "emptied" {
                let _ = self.tx.unbounded_send(Command::Close);
            }
            return;
        }
        let key = event
            .target()
            .and_then(|v| v.dyn_into::<web_sys::Element>().ok())
            .and_then(|e| e.closest("[data-key]").ok().flatten())
            .and_then(|e| e.get_attribute("data-key"));
        let send = |cmd| {
            let _ = self.tx.unbounded_send(cmd);
        };
        if kind == "pointermove"
            && self.drag.get().is_none()
            && motion::now() - self.activity.get() < 220.
        {
            return;
        }
        if !matches!(kind.as_str(), "resize" | "seeked" | "timeupdate") {
            self.activity.set(motion::now());
            let _ = self.root.remove_attribute("data-idle");
        }
        if event
            .target()
            .is_some_and(|t| t.is_instance_of::<web_sys::HtmlInputElement>())
        {
            event.stop_propagation();
            return;
        }
        if let Some(e) = event.dyn_ref::<web_sys::PointerEvent>()
            && key.is_none()
        {
            let id = e.pointer_id();
            let (x, y) = (e.client_x() as f32, e.client_y() as f32);
            if kind == "pointerdown" {
                let _ = self.canvas.set_pointer_capture(id);
                self.drag.set(Some((id, x, y, self.look.get())));
            } else if let Some((contact, ax, ay, [yaw, pitch])) = self.drag.get()
                && id == contact
            {
                let factor = 2.15 / self.canvas.client_width().max(1) as f32;
                if kind == "pointermove" {
                    self.look.set([
                        yaw - (x - ax) * factor,
                        (pitch + (y - ay) * factor).clamp(-1.39, 1.39),
                    ]);
                }
                if kind == "pointerup" || kind == "pointercancel" {
                    self.drag.set(None);
                }
            }
        }
        if let Some(wheel) = event.dyn_ref::<web_sys::WheelEvent>() {
            wheel.prevent_default();
            self.walk((-wheel.delta_y() * 0.0012).clamp(-0.4, 0.4) as f32, 0.);
        }
        if let Some(e) = event.dyn_ref::<web_sys::KeyboardEvent>() {
            e.stop_propagation();
            match e.key().as_str() {
                "w" | "ArrowUp" => self.walk(0.1, 0.),
                "s" | "ArrowDown" => self.walk(-0.1, 0.),
                "a" | "ArrowLeft" => self.walk(0., -0.1),
                "d" | "ArrowRight" => self.walk(0., 0.1),
                "Escape" => send(Command::Close),
                " " if !self.party.borrow().as_ref().is_some_and(|p| p.follower()) => {
                    host::presentation::toggle(&self.video)
                }
                _ => return,
            }
            e.prevent_default();
        }
        if kind == "click"
            && let Some(k) = key.as_deref()
        {
            if party::action(self, k) {
                self.wake();
                return;
            }
            match k {
                "close" => send(Command::Close),
                "native" => {
                    host::presentation::open(&self.video);
                    send(Command::Close);
                }
                "play" if !self.party.borrow().as_ref().is_some_and(|p| p.follower()) => {
                    host::presentation::toggle(&self.video)
                }
                "home" => self.reset(),
                "spin" => self.target.set(if self.target.get().abs() > 1. {
                    0.
                } else {
                    std::f32::consts::PI
                }),
                "near" => self.walk(0.19, 0.),
                "far" => self.walk(-0.19, 0.),
                "vr" | "ar" => xr::launch(self, k == "ar"),
                "lines" => {
                    self.lines.set(!self.lines.get());
                    send(Command::Lines);
                }
                "curve" => {
                    self.curve.set(!self.curve.get());
                    send(Command::Curve);
                }
                "louder" => send(Command::Volume(0.1)),
                "quieter" => send(Command::Volume(-0.1)),
                _ => self.shared(k),
            }
        }
        if kind != "pointermove" {
            self.sync();
        }
        self.wake();
    }
}

const ROOT_EVENTS: &[&str] = &[
    "click",
    "pointerdown",
    "pointermove",
    "pointerup",
    "pointercancel",
    "wheel",
    "keydown",
];
const MEDIA_EVENTS: &[&str] = &["playing", "pause", "seeked", "resize", "ended", "emptied"];
pub(super) struct Gallery {
    scene: Rc<Scene>,
    listener: Listener,
}
impl Gallery {
    pub fn open(&self, lamp: [f32; 4], led: bool) -> bool {
        let s = &self.scene;
        if !s.video.is_connected() || s.closed.get() {
            return false;
        }
        if s.party.borrow().as_ref().is_some_and(|p| p.follower()) {
            return true;
        }
        let changed = s.lamp.replace(lamp) != lamp;
        if s.led.replace(led) != led || changed {
            s.sync();
            s.wake();
        }
        true
    }
    fn new(
        ui: &Bluefin,
        media: HtmlVideoElement,
        screen: bool,
        record: bool,
        tx: UnboundedSender<Command>,
        cx: &Context<Bluefin>,
    ) -> Option<Self> {
        let window = web_sys::window()?;
        let d = window.document()?;
        let root = d
            .create_element("div")
            .ok()?
            .dyn_into::<HtmlElement>()
            .ok()?;
        root.set_id("bf-room");
        root.set_tab_index(-1);
        root.set_inner_html(include_str!("../assets/room.html"));
        if screen {
            root.set_attribute("data-tv", "").ok()?;
        } else if let Ok(Some(label)) = root.query_selector(".style") {
            label.set_text_content(Some("Radio"));
        }
        let canvas = root
            .query_selector("canvas")
            .ok()??
            .dyn_into::<HtmlCanvasElement>()
            .ok()?;
        let scene = Rc::new(Scene {
            root,
            canvas,
            video: media.clone(),
            screen,
            media: format!(
                "{}|{}|{}",
                screen,
                ui.playing.as_ref()?.title.trim().to_lowercase(),
                if media.duration().is_finite() {
                    media.duration().round() as i64
                } else {
                    0
                }
            ),
            party: Default::default(),
            record,
            finish: Cell::new(None),
            reduced: motion::reduced(cx),
            renderer: Default::default(),
            xr: Default::default(),
            callback: Default::default(),
            frame: Cell::new(None),
            decoded: Default::default(),
            on_video: Default::default(),
            dirty: Cell::new(true),
            closed: Cell::new(false),
            lamp: Cell::new(ui.room.lamp()),
            led: Cell::new(ui.room.leds),
            curve: Cell::new(ui.room.curved),
            lines: Cell::new(ui.room.lines),
            spin: Cell::new(0.),
            target: Cell::new(0.),
            kind: Cell::new(if screen {
                ui.room.skin_index()
            } else {
                ui.room.radio_style
            }),
            look: Cell::new([0.; 2]),
            eye: Cell::new([0.; 3]),
            zoom: Cell::new(1.),
            drag: Cell::new(None),
            activity: Cell::new(motion::now()),
            last: Cell::new(0.),
            tx,
        });
        let weak = Rc::downgrade(&scene);
        let listener = Closure::<dyn FnMut(web_sys::Event)>::new(move |e| {
            if let Some(s) = weak.upgrade() {
                s.event(&e);
            }
        });
        let cb = listener.as_ref().unchecked_ref();
        for name in ROOT_EVENTS {
            scene.root.add_event_listener_with_callback(name, cb).ok()?;
        }
        for name in MEDIA_EVENTS {
            scene
                .video
                .add_event_listener_with_callback(name, cb)
                .ok()?;
        }
        window.add_event_listener_with_callback("resize", cb).ok()?;
        window
            .add_event_listener_with_callback("pagehide", cb)
            .ok()?;
        let weak = Rc::downgrade(&scene);
        scene
            .callback
            .replace(Some(Closure::<dyn FnMut(f64, JsValue)>::new(
                move |time, frame| {
                    if let Some(s) = weak.upgrade() {
                        s.redraw(time, frame);
                    }
                },
            )));
        let weak = Rc::downgrade(&scene);
        scene
            .on_video
            .replace(Some(Closure::<dyn FnMut()>::new(move || {
                if let Some(s) = weak.upgrade() {
                    s.decoded.set(None);
                    s.wake()
                }
            })));
        d.body()?.append_child(&scene.root).ok()?;
        scene.reset();
        scene.sync();
        let _ = scene.root.focus();
        host::television::hide(&scene.video);
        let art = if record { ui.music.record_art() } else { None };
        let weak = Rc::downgrade(&scene);
        wasm_bindgen_futures::spawn_local(async move {
            let result = async {
                let kit = cabinets::resource("furnishings.bin").await.ok_or("kit")?;
                let print = cabinets::resource("nocturne.webp")
                    .await
                    .ok_or("painting")?;
                let model = if screen {
                    cabinets::model().await.ok_or("model")?
                } else {
                    Vec::new()
                };
                let s = weak.upgrade().ok_or("closed")?;
                render::Renderer::new(&s.canvas, kit, model, &print, art.as_deref())
            }
            .await;
            let Some(s) = weak.upgrade() else { return };
            if let Ok(renderer) = result {
                s.renderer.replace(Some(renderer));
                s.status("");
                s.wake();
                xr::detect(&s);
            } else {
                s.status("The 3D room couldn’t load. Return to the player and try again.");
            }
        });
        Some(Self { scene, listener })
    }
}
impl Drop for Gallery {
    fn drop(&mut self) {
        let s = &self.scene;
        s.closed.set(true);
        party::leave(s);
        if let Some(session) = s.xr.borrow_mut().take() {
            session.end();
        }
        s.cancel_frame();
        if let Some(id) = s.decoded.take() {
            let _ = xr::call(&s.video, "cancelVideoFrameCallback", &id.into());
        }
        let cb = self.listener.as_ref().unchecked_ref();
        for name in ROOT_EVENTS {
            let _ = s.root.remove_event_listener_with_callback(name, cb);
        }
        for name in MEDIA_EVENTS {
            let _ = s.video.remove_event_listener_with_callback(name, cb);
        }
        if let Some(w) = web_sys::window() {
            let _ = w.remove_event_listener_with_callback("resize", cb);
            let _ = w.remove_event_listener_with_callback("pagehide", cb);
        }
        s.root.remove();
    }
}

impl Bluefin {
    pub(super) fn enter_room(&mut self, cx: &mut Context<Self>) {
        if self.room.gallery.is_some() {
            return;
        }
        let media = match self.player.as_ref() {
            Some(instance::Player::Public(p)) => p.0.clone(),
            _ => {
                let Some(v) = self.video_element() else {
                    return;
                };
                v
            }
        };
        let screen = self.playing.as_ref().is_some_and(Tile::screen_media);
        let record = self.music.expanded();
        let (tx, mut rx) = mpsc::unbounded();
        let Some(gallery) = Gallery::new(self, media, screen, record, tx, cx) else {
            return;
        };
        let weak = Rc::downgrade(&gallery.scene);
        self.room.gallery = Some(gallery);
        cx.spawn(async move |owner, cx| {
            while let Some(action) = rx.next().await {
                let Some(scene) = weak.upgrade() else { break };
                if owner
                    .update(cx, |ui, cx| {
                        if !ui
                            .room
                            .gallery
                            .as_ref()
                            .is_some_and(|g| Rc::ptr_eq(&g.scene, &scene))
                        {
                            return;
                        }
                        match action {
                            Command::Close => ui.room.gallery = None,
                            Command::Restore => scene.kind.set(if screen {
                                ui.room.skin_index()
                            } else {
                                ui.room.radio_style
                            }),
                            Command::Light(key) => ui.room.adjust(key),
                            Command::Volume(delta) => ui.room_volume(delta),
                            Command::Curve => ui.room.curved = scene.curve.get(),
                            Command::Lines => ui.room.lines = scene.lines.get(),
                            Command::Next(step) => {
                                if screen {
                                    ui.room.change(step);
                                } else {
                                    ui.set_room_radio(scene.kind.get());
                                }
                            }
                        }
                        cx.notify();
                    })
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();
        cx.notify();
    }
}
