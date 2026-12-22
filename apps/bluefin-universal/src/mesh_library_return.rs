//! A browser profile and an account session have different lifetimes. Seal
//! only a verified library session. Never export a peer key, an invitation,
//! a device roster, a sharing decision or a pending operation.
use super::*;
use sha2::{Digest, Sha256};
use zeroize::Zeroizing;

#[wasm_bindgen(module = "/mesh-platform.js")]
extern "C" {
    #[wasm_bindgen(js_name = libraryReturnRequested)]
    fn requested() -> bool;
    #[wasm_bindgen(catch, js_name = libraryReturnSeeds)]
    async fn seeds() -> std::result::Result<JsValue, JsValue>;
    #[wasm_bindgen(catch, js_name = sealLibraryReturn)]
    async fn seal(value: &str) -> std::result::Result<JsValue, JsValue>;
    #[wasm_bindgen(catch, js_name = openLibraryReturn)]
    async fn unseal(value: &str) -> std::result::Result<JsValue, JsValue>;
    #[wasm_bindgen(catch, js_name = libraryReturnReady)]
    fn restored() -> std::result::Result<(), JsValue>;
}
const SERVICE_NAME: &str = "bluefin/library-return/1";
thread_local! {
    static FINDING: Cell<bool> = const {Cell::new(false)};
    static STATE: Cell<&'static str> = const {Cell::new("")};
}
pub fn status() -> &'static str {
    STATE.with(Cell::get)
}

async fn identity() -> Result<(Zeroizing<[u8; 32]>, DeviceIdentity)> {
    let material = seeds().await.map_err(|_| failure())?;
    if !material.is_instance_of::<js_sys::Uint8Array>() {
        return Err(failure());
    }
    let bytes = js_sys::Uint8Array::from(material);
    if bytes.length() != 64 {
        return Err(failure());
    }
    let mut first = Zeroizing::new([0; 32]);
    let mut second = Zeroizing::new([0; 32]);
    bytes.subarray(0, 32).copy_to(first.as_mut());
    bytes.subarray(32, 64).copy_to(second.as_mut());
    bytes.fill(0, 0, 64);
    Ok((
        first,
        DeviceIdentity::from_seed(*second).map_err(|_| failure())?,
    ))
}

pub fn remember(handle: String) {
    wasm_bindgen_futures::spawn_local(async move {
        if !remembered_storage() {
            return;
        }
        let Ok((seed, reader)) = identity().await else {
            return;
        };
        STATE.with(|v| v.set("saving"));
        for attempt in 0..3 {
            if attempt != 0 {
                n0_future::time::sleep(Duration::from_secs(attempt * 3)).await;
            }
            let Ok(session) = connected(&handle) else {
                return;
            };
            if publish(&session, &seed, &reader).await.is_ok() {
                // Registration stores ciphertext only. Prove ownership of the
                // separate passkey identity on this authenticated connection.
                let _ = confirm_viewer(&handle).await;
                STATE.with(|v| v.set("saved"));
                return;
            }
        }
        STATE.with(|v| v.set("unsaved"));
    });
}
// Same passkey-derived signer as library recovery. Its seed and private
// key never go into the request. The NAS separately checks its local pin.
pub(super) async fn sign_playback(message: &[u8]) -> Result<Value> {
    let (_, reader) = identity().await?;
    let signature = reader.sign(message).map_err(|_| failure())?;
    Ok(json!({"key":reader.public_key(), "signature":signature}))
}

async fn publish(session: &Connected, seed: &[u8; 32], reader: &DeviceIdentity) -> Result<()> {
    ensure_current(session).await?;
    validate_descriptor(&session.descriptor)?;
    let record = Saved {
        version: 1,
        seed: session.saved.seed,
        state: Phase::Connected {
            descriptor: session.descriptor.clone(),
            logout_id: None,
        },
        approval_return: None,
    };
    let clear = Zeroizing::new(serde_json::to_string(&record).map_err(|_| failure())?);
    let sealed = seal(&clear)
        .await
        .map_err(|_| failure())?
        .as_string()
        .ok_or_else(failure)?;
    if !(64..=16384).contains(&sealed.len()) {
        return Err(failure());
    }
    let mut channel = acquire_connection(session).await.map_err(|_| failure())?;
    let result = async {
        ensure_current(session).await?;
        let verifier: [u8;32]=Sha256::digest(reader.public_key()).into();
        let offer=Envelope::new(json!({"type":"remember_library","binding":channel.binding(),
            "session_id":session.descriptor.id,"listener":seed,"verifier":verifier,"sealed":sealed}));
        channel.send(&offer).await.map_err(|_|failure())?;
        if !matches!(channel.receive::<bool>().await, Ok(true)) {return Err(failure())}
        Ok(())
    }.await;
    channel.close().await;
    result
}

/// The closure belongs to one signed-in library. All routing and proof
/// material stays in Rust. A stale page handle cannot select another session.
pub fn storage_scope(handle:&str)->String{
    connected(handle).map(|s|library_links::hex(&Sha256::new().chain_update(b"bluefin/save-target/1").chain_update(s.descriptor.server.identity()).chain_update(&s.descriptor.user_id).finalize())).unwrap_or_default()
}
// Keep session handles in Rust. Each callback checks its own saved grant
// again at the start of every operation, including each encrypted block.
pub fn storage_discovery() -> JsValue {
    let callback = Closure::<dyn Fn() -> js_sys::Promise>::new(|| {
        wasm_bindgen_futures::future_to_promise(async {
            let sources = library_links::storage_sources().await.map_err(|_| JsValue::NULL)?;
            let result = js_sys::Array::new();
            for (handle, label) in sources {
                let scope = storage_scope(&handle);
                if !scope.is_empty() {
                    let source = js_sys::Array::of3(
                        &JsValue::from_str(&scope),
                        &JsValue::from_str(&label),
                        &storage_handler(handle),
                    );
                    result.push(&source);
                }
            }
            Ok(result.into())
        })
    });
    callback.into_js_value()
}

pub fn storage_handler(handle: String) -> JsValue {
    let callback=Closure::<dyn Fn(String,js_sys::Uint8Array)->js_sys::Promise>::new(
        move |command:String,bytes:js_sys::Uint8Array| {
            let handle=handle.clone();
            wasm_bindgen_futures::future_to_promise(async move{
                let call=storage_exchange(&handle,command,bytes);
                n0_future::time::timeout(Duration::from_secs(135),call).await
                    .map_err(|_|JsValue::NULL)?.map_err(|_|JsValue::NULL)
            })
        });
    callback.into_js_value()
}
pub(super) async fn confirm_viewer(handle: &str) -> Result<bool> {
    if !remembered_storage() || identity().await.is_err() {
        return Ok(false);
    }
    let reply = storage_exchange(handle, r#"{"op":"account"}"#.to_string(),
        js_sys::Uint8Array::new_with_length(0)).await?;
    let value: Value = serde_json::from_str(&reply.as_string().ok_or_else(failure)?)
        .map_err(|_| failure())?;
    if value["confirmed"] != true {
        return Err("The library could not verify this profile.".into());
    }
    Ok(true)
}

async fn storage_exchange(handle:&str,command:String,bytes:js_sys::Uint8Array)->Result<JsValue>{
    if command.len()>1024 || bytes.length()>1_048_604 {return Err(failure())}
    let session=connected(handle)?;
    ensure_current(&session).await?;
    let mut channel=acquire_connection(&session).await.map_err(|_|failure())?;
    let length=bytes.length();
    let session_id=&session.descriptor.id;
    let binding=channel.binding();
    let (key,signature)=if let Ok((_,reader))=identity().await{
        let message=format!("bluefin/storage/1\n{}\n{session_id}\n{length}\n{command}",library_links::hex(&binding));
        (reader.public_key(),reader.sign(message.as_bytes()).map_err(|_|failure())?)
    }else{(Vec::new(),Vec::new())};
    ensure_transport(&session).map_err(|_|failure())?;
    let request=Envelope::new(json!({"type":"managed_storage","session":session_id,
        "binding":binding,"command":command,"length":length,"key":key,"signature":signature}));
    channel.send(&request).await.map_err(|_|failure())?;
    if length>0{channel.send_storage_block(&bytes.to_vec()).await.map_err(|_|failure())?;}
    let reply=channel.receive::<Value>().await.map_err(|_|failure())?;
    let size=reply["length"].as_u64().filter(|s|*s<=1_048_604).ok_or_else(failure)? as usize;
    let response=if size>0{
        let payload=channel.receive_storage_block(size).await.map_err(|_|failure())?;
        JsValue::from(js_sys::Uint8Array::from(payload.as_slice()))
    }else{JsValue::from_str(&reply.to_string())};
    ensure_transport(&session).map_err(|_|failure())?;
    reuse_connection(&session,channel);
    Ok(response)
}

/// A returning passkey can find a library even if device links came first.
/// Never replace another account, a pending enrollment or an explicit logout.
pub fn find() {
    if !requested() || FINDING.with(|v| v.replace(true)) {
        return;
    }
    STATE.with(|v| v.set("finding"));
    wasm_bindgen_futures::spawn_local(async {
        let result = fetch_saved().await;
        FINDING.with(|v| v.set(false));
        if status() == "finding" {
            STATE.with(|v| {
                v.set(if result.is_ok() {
                    "found"
                } else {
                    "unreachable"
                })
            });
        }
    });
}
async fn fetch_saved() -> Result<()> {
    let generation = PAIRING_GENERATION.with(Cell::get);
    select_connection_storage(true).await?;
    let mut vault = Vault::load().await?;
    if vault.saved.is_some() {
        // Local restoration is already handling this account. A lookup
        // skipped here must not report that the library was unreachable.
        return Ok(());
    }
    if vault.revision != 0 {
        return Err(failure());
    }
    let (seed, reader) = identity().await?;
    let host = DeviceIdentity::from_seed(*seed).map_err(|_| failure())?;
    let address = ServerAddress {
        endpoint_id: host.listener_endpoint_id().map_err(|_| failure())?,
        server_certificate_sha256: host.certificate_sha256(),
        service: SERVICE_NAME.into(),
        direct_addresses: vec![],
        relay_urls: relay_urls().await?,
    };
    let endpoint = PqcEndpoint::client_with_policy(&reader, policy().await?)
        .await
        .map_err(|_| failure())?;
    let result = async {
        let mut channel = endpoint
            .connect_server(&address)
            .await
            .map_err(|_| failure())?;
        let proof = channel.binding();
        let sealed = async {
            channel.send(&proof).await?;
            channel.receive::<String>().await
        }
        .await;
        channel.close().await;
        sealed.map_err(|_| failure())
    }
    .await;
    endpoint.close().await;
    let clear = Zeroizing::new(
        unseal(&result?)
            .await
            .map_err(|_| failure())?
            .as_string()
            .ok_or_else(failure)?,
    );
    let record: Saved = serde_json::from_str(&clear).map_err(|_| failure())?;
    let Phase::Connected {
        descriptor,
        logout_id: None,
    } = &record.state
    else {
        return Err(failure());
    };
    if record.approval_return.is_some() || record.version != 1 || !requested() {
        return Err(failure());
    }
    validate_descriptor(descriptor)?;
    DeviceIdentity::from_seed(record.seed).map_err(|_| failure())?;
    policy()
        .await?
        .permits(&descriptor.server)
        .map_err(|_| failure())?;
    if library_links::sources().await?["libraries"]
        .as_array()
        .is_none_or(|v| !v.is_empty())
    {
        return Err(failure());
    }
    ensure_ceremony(generation)?;
    if !remembered_storage() || !requested() {
        return Err(failure());
    }
    // The original vault revision protects a competing login in this tab or another.
    vault.saved = Some(record);
    vault.save().await?;
    restored().map_err(|_| failure())
}
