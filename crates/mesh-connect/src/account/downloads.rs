//! Encrypted library downloads for native hosts. Call on a worker outside Tokio.
//! Discovery never conveys authority. Each operation goes through the captured
//! account connection and the library rechecks the grant under its writer lock.
use super::{
    Result, SessionConnection,
    mesh_connection::{self, hex, runtime},
};
use crate::protocol::Envelope;
use ring::aead::{AES_256_GCM, Aad, LessSafeKey, Nonce, UnboundKey};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{io::Write, time::Duration};
use uuid::Uuid;
use zeroize::Zeroizing;

#[path = "download_capacity.rs"]
mod capacity;

const BLOCK: usize = 1 << 20;
const OVERHEAD: usize = 28;
const INDEX: usize = 8192;
const PROBE: Duration = Duration::from_millis(3500);
const TRANSFER: Duration = Duration::from_secs(30);

fn unavailable() -> String {
    "The linked download is unavailable. Check the connection and storage permission.".into()
}

// Keep this in step with automaticDestination in files.js. Both clients
// exercise the same capacity and three-person examples in the contract tests.
fn score(view: &Value, local: Option<u64>, bytes: u64) -> Option<u64> {
    let size = if bytes == 0 { BLOCK as u64 } else { bytes };
    let need = capacity_bytes(size)?;
    let free = view["available"].as_u64()?;
    let library = view["populated"] == true;
    let substantial = free >= 1 << 30;
    if view["writable"] != true
        || free > (1 << 53) - 1
        || free < need
        || local.map_or(!substantial, |here| {
            free <= here && !(library && substantial)
        })
    {
        return None;
    }
    Some(if library { 2 * free } else { free })
}

fn capacity_bytes(bytes: u64) -> Option<u64> {
    bytes
        .checked_add(bytes.div_ceil(BLOCK as u64).checked_mul(OVERHEAD as u64)?)?
        .checked_add(INDEX as u64)
}

impl SessionConnection {
    /// Opaque, device- and host-specific namespace for private download receipts.
    pub fn download_scope(&self) -> String {
        hex(&Sha256::new()
            .chain_update(b"bluefin/downloads/host/1")
            .chain_update(self.config.server.identity().as_bytes())
            .chain_update(self.config.identity.public_key())
            .finalize())
    }

    async fn storage(&self, command: Value, payload: &[u8]) -> Result<(Value, Vec<u8>)> {
        self.require_account()?;
        let cfg = &self.config;
        let current =
            || cfg.generation == mesh_connection::pool::generation() && cfg.owner_stamp().is_ok();
        if !current() {
            return Err(unavailable());
        }
        let mut lease = mesh_connection::channel(cfg, true)
            .await
            .map_err(|_| unavailable())?;
        let wire = lease.channel();
        let binding = wire.binding();
        let session = &cfg.session_id;
        let length = payload.len();
        let command = command.to_string();
        let message = format!(
            "bluefin/storage/1\n{}\n{session}\n{length}\n{command}",
            hex(&binding)
        );
        let signature = cfg
            .identity
            .sign(message.as_bytes())
            .map_err(|_| unavailable())?;
        let request = Envelope::new(json!({"type":"managed_storage","binding":binding,
            "session":session,"length":length,"key":cfg.identity.public_key(),"signature":signature,"command":command}));
        if !current() {
            return Err(unavailable());
        }
        wire.send(&request).await.map_err(|_| unavailable())?;
        if length != 0 {
            wire.send_storage_block(payload)
                .await
                .map_err(|_| unavailable())?;
        }
        let reply = wire.receive::<Value>().await.map_err(|_| unavailable())?;
        let n = reply["length"]
            .as_u64()
            .filter(|&n| n <= (BLOCK + OVERHEAD) as u64)
            .ok_or_else(unavailable)?;
        let block = if n == 0 {
            Vec::new()
        } else {
            wire.receive_storage_block(n as usize)
                .await
                .map_err(|_| unavailable())?
        };
        if !current() || reply["writable"] != true {
            return Err(unavailable());
        }
        lease.release();
        Ok((reply, block))
    }

    fn operation(&self, command: Value, bytes: &[u8]) -> Result<Vec<u8>> {
        runtime()?.block_on(async {
            tokio::time::timeout(TRANSFER, self.storage(command, bytes))
                .await
                .map_err(|_| unavailable())?
                .map(|(_, data)| data)
        })
    }

    fn key(&self, item: &str, id: &str) -> Result<LessSafeKey> {
        let secret = self.config.identity.export_seed();
        let kdf = hkdf::Hkdf::<Sha256>::new(Some(b"bluefin/downloads/native/1"), secret.as_ref());
        let mut key = Zeroizing::new([0u8; 32]);
        let context = json!([self.download_scope(), item, id]).to_string();
        kdf.expand(context.as_bytes(), key.as_mut())
            .map_err(|_| unavailable())?;
        Ok(LessSafeKey::new(
            UnboundKey::new(&AES_256_GCM, key.as_ref()).map_err(|_| unavailable())?,
        ))
    }
}

fn seal(key: &LessSafeKey, part: u64, data: &[u8]) -> Result<Vec<u8>> {
    let mut iv = [0u8; 12];
    getrandom::fill(&mut iv).map_err(|_| unavailable())?;
    let mut block = Vec::with_capacity(data.len() + OVERHEAD);
    block.extend_from_slice(&iv);
    block.extend_from_slice(data);
    let tag = key
        .seal_in_place_separate_tag(
            Nonce::assume_unique_for_key(iv),
            Aad::from(part.to_be_bytes()),
            &mut block[12..],
        )
        .map_err(|_| unavailable())?;
    block.extend_from_slice(tag.as_ref());
    Ok(block)
}

fn open<'a>(key: &LessSafeKey, part: u64, block: &'a mut [u8]) -> Result<&'a [u8]> {
    if block.len() <= OVERHEAD {
        return Err(unavailable());
    }
    let (iv, data) = block.split_at_mut(12);
    let nonce = Nonce::try_assume_unique_for_key(iv).map_err(|_| unavailable())?;
    key.open_in_place(nonce, Aad::from(part.to_be_bytes()), data)
        .map(|v| &*v)
        .map_err(|_| unavailable())
}

/// Non-secret locator. A handle alone never grants access or decrypts data.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Receipt {
    host: String,
    id: String,
    bytes: u64,
}
impl Receipt {
    pub fn bytes(&self) -> u64 {
        self.bytes
    }
    fn checked<'a>(
        &self,
        hosts: &'a [SessionConnection],
        item: &str,
    ) -> Result<(&'a SessionConnection, LessSafeKey)> {
        let host = hosts
            .iter()
            .find(|c| c.download_scope() == self.host)
            .ok_or_else(unavailable)?;
        Uuid::parse_str(&self.id).map_err(|_| unavailable())?;
        let key = host.key(item, &self.id)?;
        let mut index = host.operation(json!({"op":"index","id":self.id}), &[])?;
        if self.bytes == 0 || open(&key, u64::MAX, &mut index)? != self.bytes.to_be_bytes() {
            return Err(unavailable());
        }
        Ok((host, key))
    }
    /// A local receipt by itself does not imply a copy still exists or that
    /// its owner still permits reads. Authenticate its index before claiming it.
    pub fn verify(&self, hosts: &[SessionConnection], item: &str) -> Result<()> {
        self.checked(hosts, item).map(|_| ())
    }

    /// The caller commits a temporary file only after all blocks authenticate.
    pub fn restore(
        &self,
        hosts: &[SessionConnection],
        item: &str,
        mut put: impl FnMut(&[u8]) -> Result<()>,
    ) -> Result<()> {
        let (host, key) = self.checked(hosts, item)?;
        let mut remaining = self.bytes;
        for part in 0..self.bytes.div_ceil(BLOCK as u64) {
            let mut block = host.operation(json!({"op":"read","id":self.id,"part":part}), &[])?;
            let data = open(&key, part, &mut block)?;
            if data.len() as u64 != remaining.min(BLOCK as u64) {
                return Err(unavailable());
            }
            put(data)?;
            remaining -= data.len() as u64;
        }
        Ok(())
    }
    pub fn remove(&self, hosts: &[SessionConnection], item: &str) -> Result<()> {
        let (host, _) = self.checked(hosts, item)?;
        host.operation(json!({"op":"delete","id":self.id}), &[])
            .map(|_| ())
    }
}

/// The destination is fixed before Start. Dropping an unfinished upload tries
/// the original grant first and leaves any unconfirmed delete for reconciliation.
pub struct Upload {
    host: SessionConnection,
    key: LessSafeKey,
    id: String,
    expected: u64,
    part: u32,
    pending: Vec<u8>,
    committed: bool,
    capacity: Option<capacity::Capacity>,
}

pub fn automatic(
    hosts: &[SessionConnection],
    item: &str,
    local: Option<u64>,
    bytes: u64,
) -> Option<Upload> {
    if hosts.is_empty() || bytes == 0 {
        return None;
    }
    for host in hosts {
        capacity::reconcile(host).ok()?;
    }
    let mut candidates = runtime().ok()?.block_on(async {
        let deadline = tokio::time::Instant::now() + PROBE;
        let mut probes = tokio::task::JoinSet::new();
        for (index, host) in hosts.iter().cloned().enumerate() {
            probes.spawn(async move {
                let view =
                    tokio::time::timeout_at(deadline, host.storage(json!({"op":"capacity"}), &[]))
                        .await
                        .ok()?
                        .ok()?
                        .0;
                Some((
                    std::cmp::Reverse(score(&view, local, bytes)?),
                    index,
                    view["available"].as_u64()?,
                ))
            });
        }
        let mut candidates = Vec::new();
        while let Some(result) = probes.join_next().await {
            if let Ok(Some(candidate)) = result {
                candidates.push(candidate);
            }
        }
        candidates
    });
    candidates.sort_unstable();
    let need = capacity_bytes(bytes)?;
    let mut random = [0u8; 16];
    getrandom::fill(&mut random).ok()?;
    let id = Uuid::from_bytes(random).to_string();
    // A probe cannot see concurrent local reservations. Try lower-ranked
    // offers only until we acquire one reservation, before any remote write.
    let (host, capacity) = candidates.into_iter().find_map(|(_, index, available)| {
        let host = &hosts[index];
        let capacity =
            capacity::Capacity::reserve(host.download_scope(), id.clone(), need, available)?;
        Some((host.clone(), capacity))
    })?;
    let key = host.key(item, &id).ok()?;
    let upload = Upload {
        host,
        key,
        id,
        expected: bytes,
        part: 0,
        pending: Vec::with_capacity(BLOCK),
        committed: false,
        capacity: Some(capacity),
    };
    upload
        .host
        .operation(json!({"op":"start","id":upload.id}), &[])
        .ok()?;
    Some(upload)
}
impl Upload {
    fn append(&mut self) -> Result<()> {
        let payload = seal(&self.key, u64::from(self.part), &self.pending)?;
        self.host.operation(
            json!({"op":"append","id":self.id,"part":self.part}),
            &payload,
        )?;
        self.part = self.part.checked_add(1).ok_or_else(unavailable)?;
        self.pending.clear();
        Ok(())
    }
    pub fn finish(mut self, persist: impl FnOnce(&Receipt) -> Result<()>) -> Result<()> {
        if u64::from(self.part) * BLOCK as u64 + self.pending.len() as u64 != self.expected {
            return Err(unavailable());
        }
        if !self.pending.is_empty() {
            self.append()?;
        }
        let index = seal(&self.key, u64::MAX, &self.expected.to_be_bytes())?;
        let bytes = self.expected + u64::from(self.part) * OVERHEAD as u64;
        self.host
            .operation(json!({"op":"finish","id":self.id,"bytes":bytes}), &index)?;
        persist(&Receipt {
            host: self.host.download_scope(),
            id: self.id.clone(),
            bytes: self.expected,
        })?;
        self.committed = true;
        Ok(())
    }
}
impl Write for Upload {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        let count = bytes.len().min(BLOCK - self.pending.len());
        if u64::from(self.part) * BLOCK as u64 + (count + self.pending.len()) as u64 > self.expected
        {
            return Err(std::io::Error::other("Download exceeds its declared size"));
        }
        self.pending.extend_from_slice(&bytes[..count]);
        if self.pending.len() == BLOCK {
            self.append().map_err(std::io::Error::other)?;
        }
        Ok(count)
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}
impl Drop for Upload {
    fn drop(&mut self) {
        if !self.committed {
            if self
                .host
                .operation(json!({"op":"delete","id":self.id}), &[])
                .is_err()
            {
                if let Some(capacity) = self.capacity.take() {
                    capacity.retain();
                }
            }
        }
    }
}

#[cfg(test)]
#[path = "download_tests.rs"]
mod tests;
