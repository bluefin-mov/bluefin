//! Volatile, single-playback video cache. Route IDs are capability scoped and
//! never recycled. The file is unlinked before receiving any media bytes.
use super::*;
use std::{
    fs::File,
    ops::Range,
    os::unix::{fs::FileExt, io::AsRawFd},
};

const MAX_BYTES: u64 = 4 << 30;
const CHECK_SPACE: u64 = 16 << 20;
const RESERVE: u64 = 1 << 30;
const MAX_EXTENTS: usize = 16_384;

pub(super) struct Cache {
    writer: File,
    file: Arc<File>,
    end: u64,
    limit: u64,
    count: usize,
    routes: HashMap<usize, Entry>,
}

#[derive(PartialEq, Eq)]
struct Entity {
    total: u64,
    mime: String,
    validator: Option<String>,
}

struct Entry {
    entity: Entity,
    // Source offset -> (exclusive source end, offset in append-only file).
    spans: BTreeMap<u64, (u64, u64)>,
}

pub(super) struct Fill {
    id: usize,
    entity: Entity,
    range: Range<u64>,
}

impl Fill {
    pub(super) fn remaining(&self) -> u64 {
        self.range.end - self.range.start
    }

    pub(super) fn new(id: usize, response: &reqwest::Response, mesh: bool) -> Option<Self> {
        let h = response.headers();
        let header = |k: &str| h.get(k)?.to_str().ok();
        let permitted = if mesh {
            // Only the pinned account adapter can issue this local marker.
            header("x-bluefin-playback-buffer") == Some("session")
        } else {
            h.get_all("cache-control").iter().all(|value| {
                value.to_str().is_ok_and(|s| {
                    !s.split(',').any(|part| {
                        let name = part.split('=').next().unwrap_or_default().trim();
                        name.eq_ignore_ascii_case("no-store")
                            || name.eq_ignore_ascii_case("no-cache")
                    })
                })
            })
        };
        if h.contains_key("content-encoding") || !permitted {
            return None;
        }
        let len: u64 = header("content-length")?.parse().ok()?;
        let (start, total) = match response.status().as_u16() {
            200 if !h.contains_key("content-range") => (0, len),
            206 => {
                let (span, total) = header("content-range")?
                    .strip_prefix("bytes ")?
                    .split_once('/')?;
                let (start, last) = span.split_once('-')?;
                let start = start.parse::<u64>().ok()?;
                if start.checked_add(len)? != last.parse::<u64>().ok()?.checked_add(1)? {
                    return None;
                }
                (start, total.parse().ok()?)
            }
            _ => return None,
        };
        let end = start.checked_add(len)?;
        if len == 0 || end > total {
            return None;
        }
        Some(Self {
            id,
            range: start..end,
            entity: Entity {
                total,
                mime: header("content-type")
                    .unwrap_or("application/octet-stream")
                    .into(),
                validator: header("etag")
                    .or_else(|| header("last-modified"))
                    .map(str::to_owned),
            },
        })
    }
}

pub(super) async fn lookup(
    cache: &Arc<Mutex<Cache>>,
    id: usize,
    range: Option<&str>,
) -> Option<Hit> {
    if let Ok(reader) = cache.try_lock() {
        return reader.lookup(id, range);
    }
    let cache = Arc::clone(cache);
    let range = range.map(str::to_owned);
    tokio::task::spawn_blocking(move || cache.lock().ok()?.lookup(id, range.as_deref()))
        .await
        .ok()?
}

// One writer owns the Fill cursor. While the blocking pool commits one
// extent, the decoder can consume the next 256 KiB. A second full batch
// applies backpressure. No per-record task queue or cross-session file.
const BATCH: usize = 256 * 1024;
enum Cursor {
    Ready(Fill),
    Writing(tokio::task::JoinHandle<Option<(Fill, Vec<u8>)>>),
}
pub(super) struct Writer<'a> {
    cache: &'a Arc<Mutex<Cache>>,
    cursor: Option<Cursor>,
    pending: Vec<u8>,
}

impl<'a> Writer<'a> {
    pub(super) fn new(
        cache: &'a Arc<Mutex<Cache>>,
        id: usize,
        response: &reqwest::Response,
        paired: bool,
    ) -> Option<Self> {
        Some(Self {
            cache,
            cursor: Some(Cursor::Ready(Fill::new(id, response, paired)?)),
            pending: Vec::new(),
        })
    }

    pub(super) async fn enqueue(&mut self, mut data: &[u8]) -> Option<()> {
        while !data.is_empty() {
            let n = data.len().min(BATCH - self.pending.len());
            self.pending.extend_from_slice(&data[..n]);
            data = &data[n..];
            if self.pending.len() == BATCH {
                self.submit().await?;
            }
        }
        Some(())
    }

    async fn submit(&mut self) -> Option<()> {
        let (mut fill, spare) = match self.cursor.take()? {
            Cursor::Ready(fill) => (fill, Vec::new()),
            Cursor::Writing(task) => task.await.ok()??,
        };
        if self.pending.len() as u64 > fill.remaining() {
            return None;
        }
        let mut batch = std::mem::replace(&mut self.pending, spare);
        let cache = Arc::clone(self.cache);
        self.cursor = Some(Cursor::Writing(tokio::task::spawn_blocking(move || {
            cache.lock().ok()?.append(&mut fill, &batch)?;
            batch.clear();
            Some((fill, batch))
        })));
        Some(())
    }

    pub(super) async fn finish(mut self) {
        if !self.pending.is_empty() && self.submit().await.is_none() {
            return;
        }
        if let Some(Cursor::Writing(task)) = self.cursor {
            let _ = task.await;
        }
    }
}

impl Cache {
    pub(super) fn open(root: Option<&str>) -> Option<Arc<Mutex<Self>>> {
        let tmp = std::env::temp_dir().canonicalize().ok();
        let dir = crate::offline::Dir::root(root.or_else(|| tmp.as_ref()?.to_str())?).ok()?;
        let mut random = [0u8; 16];
        getrandom::fill(&mut random).ok()?;
        let name = format!("video-{}", Uuid::from_bytes(random));
        let writer = dir.open(&name, true).ok()?;
        let reader = dir.open(&name, false);
        dir.remove(&name).ok()?;
        let reader = reader.ok()?;
        // Keep independent read/write descriptors so a replay never moves a writer's cursor.
        Some(Arc::new(Mutex::new(Self {
            file: Arc::new(reader),
            writer,
            end: 0,
            limit: 0,
            count: 0,
            routes: HashMap::new(),
        })))
    }

    pub(super) fn append(&mut self, fill: &mut Fill, bytes: &[u8]) -> Option<()> {
        let len = bytes.len() as u64;
        let start = fill.range.start;
        let end = start.checked_add(len)?;
        if end > fill.range.end || self.count >= MAX_EXTENTS || self.end + len > MAX_BYTES {
            return None;
        }
        fill.range.start = end;
        if self.end + len > self.limit {
            let mut s = std::mem::MaybeUninit::<libc::statvfs>::uninit();
            // SAFETY: the file stays open through fstatvfs and the result is read only on success.
            let free = unsafe {
                if libc::fstatvfs(self.file.as_raw_fd(), s.as_mut_ptr()) != 0 {
                    return None;
                }
                let s = s.assume_init();
                (s.f_bavail as u64).saturating_mul(s.f_frsize as u64)
            };
            if free < RESERVE + len {
                return None;
            }
            self.limit = self.end + CHECK_SPACE.min(free - RESERVE);
        }
        let entry = self.routes.entry(fill.id).or_insert_with(|| Entry {
            entity: Entity {
                total: fill.entity.total,
                mime: fill.entity.mime.clone(),
                validator: fill.entity.validator.clone(),
            },
            spans: BTreeMap::new(),
        });
        if entry.entity != fill.entity {
            entry.spans.clear();
            return None;
        }
        let previous = entry.spans.range_mut(..=start).next_back();
        if previous
            .as_ref()
            .is_some_and(|(_, (through, _))| *through >= end)
        {
            return Some(());
        }
        self.writer.write_all_at(bytes, self.end).ok()?;
        if let Some((&first, (through, disk))) = previous {
            if *through == start && *disk + (start - first) == self.end {
                *through = end;
                self.end += len;
                return Some(());
            }
        }
        entry.spans.insert(start, (end, self.end));
        self.count += 1;
        self.end += len;
        Some(())
    }

    pub(super) fn lookup(&self, id: usize, range: Option<&str>) -> Option<Hit> {
        let entry = self.routes.get(&id)?;
        let total = entry.entity.total;
        let (start, end) = if let Some(range) = range {
            let (a, b) = range.strip_prefix("bytes=")?.split_once('-')?;
            if a.is_empty() {
                (total.saturating_sub(b.parse().ok()?), total)
            } else {
                (
                    a.parse().ok()?,
                    if b.is_empty() {
                        total
                    } else {
                        total.min(b.parse::<u64>().ok()?.checked_add(1)?)
                    },
                )
            }
        } else {
            (0, total)
        };
        if start >= end {
            return None;
        }
        let mut spans = Vec::new();
        let mut pos = start;
        while pos < end {
            let (&first, &(through, disk)) = entry.spans.range(..=pos).next_back()?;
            if through <= pos {
                return None;
            } // Never send a truncated response across a hole.
            let next = through.min(end);
            spans.push((disk + (pos - first), next - pos));
            pos = next;
        }
        let status = if range.is_some() {
            format!(
                "206 Partial Content\r\nContent-Range: bytes {start}-{}/{total}",
                end - 1
            )
        } else {
            "200 OK".into()
        };
        let headers = format!(
            "HTTP/1.1 {status}\r\nConnection: close\r\nCache-Control: no-store\r\nAccept-Ranges: bytes\r\nContent-Type: {}\r\nContent-Length: {}\r\n\r\n",
            entry.entity.mime,
            end - start
        );
        Some(Hit {
            file: self.file.clone(),
            spans,
            headers,
        })
    }
}

pub(super) struct Hit {
    file: Arc<File>,
    spans: Vec<(u64, u64)>,
    headers: String,
}

impl Hit {
    pub(super) async fn send(self, socket: &mut TcpStream) -> Result<()> {
        write(socket, self.headers.as_bytes()).await?;
        for (mut offset, mut left) in self.spans {
            while left > 0 {
                let file = self.file.clone();
                let size = left.min(256 * 1024);
                let data = tokio::task::spawn_blocking(move || {
                    let mut data = vec![0; size as usize];
                    file.read_exact_at(&mut data, offset).map(|_| data)
                })
                .await
                .map_err(|_| err("Read interrupted"))?
                .map_err(|_| err("Cache read failed"))?;
                write(socket, &data).await?;
                offset += size;
                left -= size;
            }
        }
        Ok(())
    }
}
