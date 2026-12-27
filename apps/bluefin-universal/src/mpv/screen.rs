//! Feed the live decoder in memory. No listening port, temporary file or
//! credentials in the media URL. ABI from libmpv's public stream_cb.h.
use super::*;
use std::sync::atomic::AtomicBool;

struct Reader {
    incoming: mpsc::Receiver<Vec<u8>>,
    packet: std::io::Cursor<Vec<u8>>,
}
pub(super) struct Source {
    reader: Mutex<Reader>,
    cancelled: AtomicBool,
}

#[repr(C)]
struct Info {
    cookie: Handle,
    read: unsafe extern "C" fn(Handle, *mut c_char, u64) -> i64,
    seek: Option<unsafe extern "C" fn(Handle, i64) -> i64>,
    size: Option<unsafe extern "C" fn(Handle) -> i64>,
    close: unsafe extern "C" fn(Handle),
    cancel: unsafe extern "C" fn(Handle),
}

impl Source {
    pub(super) fn new(incoming: mpsc::Receiver<Vec<u8>>) -> Box<Self> {
        Box::new(Self {
            reader: Mutex::new(Reader {
                incoming,
                packet: Default::default(),
            }),
            cancelled: AtomicBool::new(false),
        })
    }
    pub(super) fn register(&self, api: &Api, handle: Handle) -> Result<()> {
        type Register = unsafe extern "C" fn(
            Handle,
            *const c_char,
            Handle,
            unsafe extern "C" fn(Handle, *mut c_char, *mut Info) -> c_int,
        ) -> c_int;
        // SAFETY: the decoder thread owns this stable allocation until after
        // mpv_terminate_destroy has joined all streams and callbacks.
        unsafe {
            let add = api
                ._library
                .get::<Register>(b"mpv_stream_cb_add_ro\0")
                .map_err(|_| "libmpv stream input unavailable")?;
            if add(
                handle,
                c"bluefindesk".as_ptr(),
                std::ptr::from_ref(self).cast_mut().cast(),
                open,
            ) < 0
            {
                return Err("Could not prepare screen input".into());
            }
        }
        Ok(())
    }
}
unsafe extern "C" fn open(data: Handle, _: *mut c_char, info: *mut Info) -> c_int {
    // SAFETY: libmpv provides a writable info structure and the registered cookie.
    unsafe {
        info.write(Info {
            cookie: data,
            read,
            seek: None,
            size: None,
            close: cancel,
            cancel,
        })
    };
    0
}
unsafe extern "C" fn cancel(data: Handle) {
    // SAFETY: same lifetime as in register. Cancellation may race with read.
    unsafe { &*data.cast::<Source>() }
        .cancelled
        .store(true, Ordering::Release);
}
unsafe extern "C" fn read(data: Handle, dst: *mut c_char, len: u64) -> i64 {
    use std::io::Read;
    // SAFETY: the caller provides len writable bytes and the stable cookie.
    let source = unsafe { &*data.cast::<Source>() };
    let Ok(mut reader) = source.reader.lock() else {
        return -1;
    };
    if len == 0 {
        return 0;
    }
    let dst = unsafe { std::slice::from_raw_parts_mut(dst.cast(), len.min(1 << 20) as usize) };
    while !source.cancelled.load(Ordering::Acquire) {
        if let Ok(n @ 1..) = reader.packet.read(dst) {
            return n as i64;
        }
        match reader.incoming.recv_timeout(Duration::from_millis(20)) {
            Ok(next) => reader.packet = std::io::Cursor::new(next),
            Err(mpsc::RecvTimeoutError::Timeout) => continue,
            Err(_) => return 0,
        }
    }
    0
}
