//! One foreground viewer. JNI owns no address book, account or command channel.
//! An opaque generation lets UI cancellation race the blocking call without
//! transferring pointers or a JNIEnv between threads.
use bluefin_native_remote::{Call, Owner, Permissions, Services};
use jni::{
    objects::{JByteArray, JClass, JObject, JValue},
    sys::{jboolean, jint, jlong},
    JNIEnv,
};
use mesh_connect::{
    account::compat::runtime, device_link_journal::PeerRoute, native::DeviceIdentity,
};
use std::cell::RefCell;
use std::{
    panic::{catch_unwind, AssertUnwindSafe},
    sync::{Arc, Mutex},
};
use zeroize::Zeroizing;

#[derive(Default)]
struct Viewer {
    generation: jlong,
    current: Option<Arc<Call>>,
}

impl Viewer {
    fn open(&mut self) -> Option<jlong> {
        if self.current.is_some() {
            return None;
        }
        self.generation = self.generation.checked_add(1)?;
        self.current = Some(Arc::default());
        Some(self.generation)
    }

    fn get(&self, id: jlong) -> Option<Arc<Call>> {
        (self.generation == id)
            .then(|| self.current.clone())
            .flatten()
    }

    fn stop(&mut self, id: jlong) {
        if self.generation == id {
            if let Some(call) = self.current.take() {
                call.revoke();
            }
        }
    }
}

static VIEWER: Mutex<Viewer> = Mutex::new(Viewer {
    generation: 0,
    current: None,
});

#[no_mangle]
pub extern "system" fn Java_org_bluefin_android_NativeRemoteJni_open(
    _: JNIEnv,
    _: JClass,
) -> jlong {
    catch_unwind(|| VIEWER.lock().ok()?.open())
        .ok()
        .flatten()
        .unwrap_or(0)
}

#[no_mangle]
pub extern "system" fn Java_org_bluefin_android_NativeRemoteJni_stop(
    _: JNIEnv,
    _: JClass,
    id: jlong,
) {
    let _ = catch_unwind(|| {
        if let Ok(mut viewer) = VIEWER.lock() {
            viewer.stop(id);
        }
    });
}

// Input stays bound to the opaque generation. A full queue ends the call so
// an edge cannot be dropped while leaving a held key on the host.
#[no_mangle]
pub extern "system" fn Java_org_bluefin_android_NativeRemoteJni_input(
    env: JNIEnv,
    _: JClass,
    id: jlong,
    packet: JByteArray,
) -> jboolean {
    catch_unwind(AssertUnwindSafe(|| {
        let call = VIEWER.lock().ok()?.get(id)?;
        if !(1..=5).contains(&env.get_array_length(&packet).ok()?) {
            return None;
        }
        let packet = env.convert_byte_array(packet).ok()?;
        if call.input(&packet) {
            Some(())
        } else {
            call.revoke();
            None
        }
    }))
    .ok()
    .flatten()
    .is_some() as jboolean
}

#[no_mangle]
pub extern "system" fn Java_org_bluefin_android_NativeRemoteJni_permissions(
    _: JNIEnv,
    _: JClass,
    id: jlong,
) -> jint {
    VIEWER
        .lock()
        .ok()
        .and_then(|v| v.get(id))
        .map_or(0, |call| i32::from(call.permissions().bits()))
}

// Both inputs are single-use working copies. Erase the Java arrays before
// dialing. The caller also clears them on all early failures.
fn take_secret(env: &JNIEnv, bytes: &JByteArray) -> Option<Zeroizing<[u8; 32]>> {
    if env.get_array_length(bytes).ok()? != 32 {
        return None;
    }
    let raw = Zeroizing::new(env.convert_byte_array(bytes).ok()?);
    env.set_byte_array_region(bytes, 0, &[0; 32]).ok()?;
    let secret = Zeroizing::new(raw.as_slice().try_into().ok()?);
    (*secret != [0; 32]).then_some(secret)
}

fn route(bytes: &[u8], approved: &[u8]) -> Option<(PeerRoute, Vec<String>)> {
    let peer: PeerRoute = serde_json::from_slice(bytes).ok()?;
    let relays: Vec<String> = serde_json::from_slice(approved).ok()?;
    peer.validate().ok()?;
    if (peer.relay_urls.is_empty() && peer.direct_addresses.is_empty())
        || !peer.relay_urls.iter().all(|url| relays.contains(url))
    {
        return None;
    }
    Some((peer, relays))
}

fn render(
    env: &mut JNIEnv,
    video: &JObject,
    pts: i64,
    sps: &[u8],
    pps: &[u8],
    picture: &[u8],
) -> bool {
    // Local references must be bounded for an entire, possibly hours-long native call.
    env.with_local_frame(8, |env| -> jni::errors::Result<bool> {
        let sps = env.byte_array_from_slice(sps)?;
        let pps = env.byte_array_from_slice(pps)?;
        let picture = env.byte_array_from_slice(picture)?;
        env.call_method(
            video,
            "render",
            "(J[B[B[B)Z",
            &[
                JValue::Long(pts),
                JValue::Object(&sps),
                JValue::Object(&pps),
                JValue::Object(&picture),
            ],
        )?
        .z()
    })
    .unwrap_or(false)
}

#[no_mangle]
pub extern "system" fn Java_org_bluefin_android_NativeRemoteJni_viewServices(
    mut env: JNIEnv,
    _: JClass,
    id: jlong,
    seed: JByteArray,
    key: JByteArray,
    saved: jboolean,
    peer: JByteArray,
    approved: JByteArray,
    video: JObject,
    requested: jint,
) -> jboolean {
    catch_unwind(AssertUnwindSafe(|| {
        let call = VIEWER.lock().ok()?.get(id)?;
        if video.is_null()
            || !(1..=8192).contains(&env.get_array_length(&peer).ok()?)
            || !(2..=4096).contains(&env.get_array_length(&approved).ok()?)
        {
            return None;
        }
        let (peer, relays) = route(
            &env.convert_byte_array(peer).ok()?,
            &env.convert_byte_array(approved).ok()?,
        )?;
        let device = DeviceIdentity::from_seed(*take_secret(&env, &seed)?).ok()?;
        let root = take_secret(&env, &key)?;
        // Pair scope is explicit and cannot fall back to ordinary sharing.
        // Both modes begin with the same fresh personal passkey assertion.
        let proof = match saved {
            0 => root,
            1 => Owner::new(device.clone(), root)
                .ok()?
                .saved_share_key(peer.peer, false)
                .ok()?,
            _ => return None,
        };
        let owner = Owner::new(device, proof).ok()?;
        let rights = Permissions::new(u8::try_from(requested).ok()?)?;
        let env = RefCell::new(&mut env);
        let sound = Services::new(rights, |pts, pcm: &[u8]| {
            env.borrow_mut()
                .with_local_frame(4, |env| -> jni::errors::Result<bool> {
                    let bytes = env.byte_array_from_slice(pcm)?;
                    env.call_method(
                        &video,
                        "renderAudio",
                        "(J[B)Z",
                        &[JValue::Long(pts), JValue::Object(&bytes)],
                    )?
                    .z()
                })
                .unwrap_or(false)
        });
        // block_on polls this future on the calling Java worker. Only Call::view
        // can reach render, after peer proofs and the host/viewer capability intersection.
        runtime()
            .ok()?
            .block_on(Box::pin(call.view_with(
                &owner,
                peer,
                relays,
                |_| {},
                |sample, _| {
                    let (sps, pps) = sample.parameters.unwrap_or_default();
                    render(
                        &mut env.borrow_mut(),
                        &video,
                        sample.pts_us,
                        sps,
                        pps,
                        sample.data,
                    )
                },
                sound,
            )))
            .ok()
    }))
    .ok()
    .flatten()
    .is_some() as jboolean
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn cancellation_before_dial_and_stale_cleanup_are_safe() {
        let mut viewer = Viewer::default();
        let first = viewer.open().unwrap();
        let worker = viewer.get(first).unwrap();
        assert!(viewer.open().is_none());
        viewer.stop(first);
        assert!(worker.ended());
        let second = viewer.open().unwrap();
        viewer.stop(first);
        assert!(viewer.get(first).is_none());
        assert!(!viewer.get(second).unwrap().ended());
    }

    #[test]
    fn only_a_pinned_routable_peer_and_approved_relays_are_admitted() {
        let mut peer = json!({"peer":{"endpoint_id": vec![1u8;32], "certificate_sha256": vec![2u8;32]},
            "relay_urls": [], "direct_addresses": []});
        let valid =
            |value: &serde_json::Value| route(value.to_string().as_bytes(), b"[]").is_some();
        assert!(!valid(&peer));
        peer["direct_addresses"] = json!(["192.0.2.1:4400"]);
        assert!(valid(&peer));
        peer["relay_urls"] = json!(["https://relay.example.org/"]);
        assert!(!valid(&peer));
        peer["relay_urls"] = json!([]);
        peer["account"] = json!({});
        assert!(!valid(&peer));
    }
}

#[no_mangle]
pub extern "system" fn Java_org_bluefin_android_NativeRemoteJni_viewScoped(
    env: JNIEnv,
    class: JClass,
    id: jlong,
    seed: JByteArray,
    key: JByteArray,
    saved: jboolean,
    peer: JByteArray,
    approved: JByteArray,
    video: JObject,
) -> jboolean {
    Java_org_bluefin_android_NativeRemoteJni_viewServices(
        env, class, id, seed, key, saved, peer, approved, video, 0,
    )
}
