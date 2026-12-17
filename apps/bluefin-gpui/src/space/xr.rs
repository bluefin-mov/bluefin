//! WebXR objects are retrieved through feature detection so builds also
//! work on stable web-sys and browsers without immersive sessions.
use super::*;
use js_sys::{Array, Function, Object, Promise, Reflect};
use wasm_bindgen_futures::{JsFuture, spawn_local};

pub fn get(value: &JsValue, key: &str) -> Option<JsValue> {
    Reflect::get(value, &key.into())
        .ok()
        .filter(|v| !v.is_null() && !v.is_undefined())
}
pub fn call(value: &JsValue, key: &str, arg: &JsValue) -> Result<JsValue, JsValue> {
    get(value, key)
        .ok_or("WebXR")?
        .dyn_into::<Function>()?
        .call1(value, arg)
}
fn navigator() -> Option<JsValue> {
    get(&web_sys::window()?.navigator(), "xr")
}
async fn resolve(value: JsValue) -> Result<JsValue, JsValue> {
    JsFuture::from(Promise::resolve(&value)).await
}

pub struct Session {
    pub session: JsValue,
    pub reference: JsValue,
    pub layer: JsValue,
    pub ar: bool,
    flat: Option<render::Renderer>,
    select: Closure<dyn FnMut()>,
    ended: Closure<dyn FnMut()>,
}
impl Session {
    pub fn end(&self) {
        let _ = call(&self.session, "end", &JsValue::UNDEFINED);
    }
    pub fn request(&self, cb: &JsValue) {
        let _ = call(&self.session, "requestAnimationFrame", cb);
    }
}
impl Drop for Session {
    fn drop(&mut self) {
        if let Ok(target) = self.session.clone().dyn_into::<web_sys::EventTarget>() {
            let _ = target.remove_event_listener_with_callback(
                "select",
                self.select.as_ref().unchecked_ref(),
            );
            let _ = target
                .remove_event_listener_with_callback("end", self.ended.as_ref().unchecked_ref());
        }
    }
}

pub fn detect(s: &Rc<Scene>) {
    let Some(xr) = navigator() else { return };
    for (kind, key) in [("immersive-vr", "vr"), ("immersive-ar", "ar")] {
        let Ok(p) = call(&xr, "isSessionSupported", &kind.into()) else {
            continue;
        };
        let weak = Rc::downgrade(s);
        spawn_local(async move {
            if resolve(p).await.ok().and_then(|v| v.as_bool()) == Some(true)
                && let Some(s) = weak.upgrade()
                && let Some(b) = s.button(key)
            {
                let _ = b.remove_attribute("hidden");
            }
        });
    }
}

async fn attach(s: &Rc<Scene>, session: &JsValue, ar: bool) -> Result<Session, JsValue> {
    // XRWebGLLayer requires WebGL. Allocate its context only after the
    // user requests immersion. Keep the flat WebGPU surface for return.
    let active = s
        .renderer
        .borrow()
        .as_ref()
        .and_then(render::Renderer::context);
    let mut replacement = None;
    let context = if let Some(gl) = active {
        gl
    } else {
        let canvas = s
            .root
            .owner_document()
            .ok_or("document")?
            .create_element("canvas")?
            .dyn_into::<HtmlCanvasElement>()?;
        let scene = cabinets::resource("furnishings.bin").await.ok_or("room")?;
        let print = cabinets::resource("nocturne.webp").await.ok_or("art")?;
        let model = if s.screen {
            cabinets::model().await.ok_or("model")?
        } else {
            Vec::new()
        };
        let gl = render::Renderer::compatibility(&canvas, scene, model, &print, s.art.as_deref())?;
        let context = gl.context().ok_or("WebGL2")?;
        replacement = Some(gl);
        context
    };
    if let Ok(ready) = call(&context, "makeXRCompatible", &JsValue::UNDEFINED) {
        resolve(ready).await?;
    }
    let reference = resolve(call(session, "requestReferenceSpace", &"local".into())?).await?;
    let constructor = get(&js_sys::global(), "XRWebGLLayer")
        .ok_or("WebGL layer")?
        .dyn_into::<Function>()?;
    let args = Array::of2(session, &context);
    let layer = Reflect::construct(&constructor, &args)?;
    let state = Object::new();
    Reflect::set(&state, &"baseLayer".into(), &layer)?;
    call(session, "updateRenderState", &state)?;
    let weak = Rc::downgrade(s);
    let select = Closure::<dyn FnMut()>::new(move || {
        if let Some(s) = weak.upgrade() {
            host::presentation::toggle(&s.video);
        }
    });
    let weak = Rc::downgrade(s);
    let ended = Closure::<dyn FnMut()>::new(move || {
        let weak = weak.clone();
        spawn_local(async move {
            if let Some(s) = weak.upgrade() {
                if let Some(mut session) = s.xr.borrow_mut().take()
                    && let Some(flat) = session.flat.take()
                {
                    s.renderer.replace(Some(flat));
                    s.finish.set(None);
                }
                s.frame.set(None);
                s.wake();
            }
        });
    });
    let target = session.clone().dyn_into::<web_sys::EventTarget>()?;
    target.add_event_listener_with_callback("select", select.as_ref().unchecked_ref())?;
    target.add_event_listener_with_callback("end", ended.as_ref().unchecked_ref())?;
    let flat = replacement.and_then(|renderer| {
        s.finish.set(None);
        s.renderer.replace(Some(renderer))
    });
    Ok(Session {
        flat,
        session: session.clone(),
        reference,
        layer,
        ar,
        select,
        ended,
    })
}

pub fn launch(s: &Rc<Scene>, ar: bool) {
    if s.xr.borrow().is_some() || s.renderer.borrow().is_none() {
        return;
    }
    let kind = if ar { "immersive-ar" } else { "immersive-vr" };
    let Some(start) = navigator().and_then(|xr| call(&xr, "requestSession", &kind.into()).ok())
    else {
        s.status("Immersive mode is unavailable here.");
        return;
    };
    let weak = Rc::downgrade(s);
    spawn_local(async move {
        let result = resolve(start).await;
        let Some(s) = weak.upgrade() else {
            if let Ok(session) = result {
                let _ = call(&session, "end", &JsValue::UNDEFINED);
            }
            return;
        };
        if let Ok(session) = result {
            if let Ok(layer) = attach(&s, &session, ar).await
                && !s.closed.get()
            {
                s.cancel_frame();
                *s.xr.borrow_mut() = Some(layer);
                s.wake();
                return;
            }
            let _ = call(&session, "end", &JsValue::UNDEFINED);
        }
        s.status("Couldn’t enter immersive mode. You can still drag to look around.");
    });
}
