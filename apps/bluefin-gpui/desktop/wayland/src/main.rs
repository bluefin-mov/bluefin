//! Attended control for a single Wayland output. Only Bluefin's main process
//! can associate an active screen-only capture with the approved input pipe.
#![forbid(unsafe_code)]

#[path = "../../host/src/main.rs"]
#[allow(dead_code)]
mod host;
mod output;

use ashpd::desktop::{
    PersistMode, Session,
    remote_desktop::{Axis, DeviceType, KeyState, RemoteDesktop, SelectDevicesOptions},
    screencast::{Screencast, SelectSourcesOptions, SourceType},
};
use futures_util::StreamExt;
use host::{Input, protocol::Action};
use std::{env, ffi::OsString, fs, sync::Arc, time::Duration};
use tokio::{runtime::Runtime, task::JoinHandle, time::timeout};

const CALL_LIMIT: Duration = Duration::from_millis(250);

fn monitor(mut args: impl Iterator<Item = OsString>) -> Option<(i32, i32)> {
    if args.next()?.to_str()? != "bluefin-desktop/1" {
        return None;
    }
    let raw = args.next()?;
    let (width, height) = raw.to_str()?.strip_prefix("0,0,")?.split_once(',')?;
    let extent = |field: &str| {
        let size = field.parse::<i32>().ok()?;
        ((1..=32767).contains(&size) && field == size.to_string()).then_some(size)
    };
    args.next()
        .is_none()
        .then_some((extent(width)?, extent(height)?))
}

fn local_user() -> bool {
    let Ok(status) = fs::read_to_string("/proc/self/status") else {
        return false;
    };
    let Some(ids) = status.lines().find_map(|s| s.strip_prefix("Uid:")) else {
        return false;
    };
    let ids: Vec<_> = ids.split_whitespace().collect();
    ids.len() == 4
        && ids[0] != "0"
        && ids.iter().all(|id| *id == ids[0])
        && env::var("XDG_SESSION_TYPE").as_deref() == Ok("wayland")
        && env::var_os("WAYLAND_SOCKET").is_none()
        && env::var("DBUS_SESSION_BUS_ADDRESS")
            .is_ok_and(|s| s.starts_with("unix:") && !s.contains(';'))
}

struct Grant {
    remote: RemoteDesktop,
    session: Arc<Session<RemoteDesktop>>,
    closed: JoinHandle<()>,
    node: u32,
    size: (i32, i32),
}

impl Grant {
    async fn request(size: (i32, i32)) -> Result<Self, ashpd::Error> {
        let remote = RemoteDesktop::new().await?;
        let cast = Screencast::new().await?;
        let session = Arc::new(remote.create_session(Default::default()).await?);
        // Subscribe before Start, including the time the OS prompt is visible.
        let watch = session.clone();
        let (tx, rx) = tokio::sync::oneshot::channel();
        let closed = tokio::spawn(async move {
            if let Ok(mut stream) = watch.receive_closed().await {
                let _ = tx.send(());
                stream.next().await;
            }
        });
        rx.await.map_err(|_| ashpd::Error::NoResponse)?;
        let devices = DeviceType::Keyboard | DeviceType::Pointer;
        remote
            .select_devices(
                &session,
                SelectDevicesOptions::default()
                    .set_devices(devices)
                    .set_persist_mode(PersistMode::DoNot),
            )
            .await?
            .response()?;
        // RemoteDesktop owns persistence for combined sessions. ScreenCast
        // forbids even a persist_mode option on a RemoteDesktop session.
        cast.select_sources(
            &session,
            SelectSourcesOptions::default()
                .set_sources(Some(SourceType::Monitor.into()))
                .set_multiple(false),
        )
        .await?
        .response()?;
        let approval = remote
            .start(&session, None, Default::default())
            .await?
            .response()?;
        let [stream] = approval.streams() else {
            let _ = timeout(CALL_LIMIT, session.close()).await;
            return Err(ashpd::Error::NoResponse);
        };
        let node = stream.pipe_wire_node_id();
        if approval.devices() != devices
            || approval.is_clipboard_enabled()
            || approval.restore_token().is_some()
            || stream.source_type() != Some(SourceType::Monitor)
            || stream.position() != Some((0, 0))
            || stream.size() != Some(size)
            || matches!(node, 0 | u32::MAX)
        {
            let _ = timeout(CALL_LIMIT, session.close()).await;
            return Err(ashpd::Error::NoResponse);
        }
        Ok(Self {
            remote,
            session,
            closed,
            node,
            size,
        })
    }

    async fn notify(&self, action: &Action) -> Result<(), ()> {
        let state = |down| {
            if down {
                KeyState::Pressed
            } else {
                KeyState::Released
            }
        };
        let s = &self.session;
        match *action {
            Action::Key(usage, down) => {
                self.remote
                    .notify_keyboard_keycode(
                        s,
                        key(usage).ok_or(())?,
                        state(down),
                        Default::default(),
                    )
                    .await
            }
            Action::Button(button, down) => {
                let code = *[0x110, 0x112, 0x111].get(usize::from(button)).ok_or(())?;
                self.remote
                    .notify_pointer_button(s, code, state(down), Default::default())
                    .await
            }
            Action::Motion(x, y) => {
                self.remote
                    .notify_pointer_motion_absolute(
                        s,
                        self.node,
                        pixel(x, self.size.0),
                        pixel(y, self.size.1),
                        Default::default(),
                    )
                    .await
            }
            Action::Wheel(steps @ (-7..=-1 | 1..=7)) => {
                self.remote
                    .notify_pointer_axis_discrete(
                        s,
                        Axis::Vertical,
                        steps.into(),
                        Default::default(),
                    )
                    .await
            }
            _ => return Err(()),
        }
        .map_err(|_| ())
    }
}

fn pixel(value: u16, extent: i32) -> f64 {
    f64::from(value) * f64::from(extent - 1) / f64::from(u16::MAX)
}

// Bluefin physical key positions to Linux input-event-codes.h. The web
// keyboard maps IntlBackslash to slot 50. No caller-provided evdev codes.
fn key(usage: u8) -> Option<i32> {
    Some(match usage {
        4..=29 => [
            30, 48, 46, 32, 18, 33, 34, 35, 23, 36, 37, 38, 50, 49, 24, 25, 16, 19, 31, 20, 22, 47,
            17, 45, 21, 44,
        ][usize::from(usage - 4)],
        30..=39 => i32::from(usage) - 28,
        40..=57 => [
            28, 1, 14, 15, 57, 12, 13, 26, 27, 43, 86, 39, 40, 41, 51, 52, 53, 58,
        ][usize::from(usage - 40)],
        58..=67 => i32::from(usage) + 1,
        68 => 87,
        69 => 88,
        73..=82 => [110, 102, 104, 111, 107, 109, 106, 105, 108, 103][usize::from(usage - 73)],
        224..=231 => [29, 42, 56, 125, 97, 54, 100, 126][usize::from(usage - 224)],
        _ => return None,
    })
}

struct Desktop<'a> {
    runtime: &'a Runtime,
    grant: Grant,
    output: std::thread::JoinHandle<()>,
    failed: bool,
}

impl Input for Desktop<'_> {
    fn valid(&self) -> bool {
        !self.failed && !self.grant.closed.is_finished() && !self.output.is_finished()
    }

    fn dispatch(&mut self, action: &Action) -> Result<(), ()> {
        // Session cleanup may release held inputs after a topology change.
        // A stalled portal retires the pipe and bounds total cleanup time.
        if self.failed || self.grant.closed.is_finished() {
            return Err(());
        }
        let result = self
            .runtime
            .block_on(async { timeout(CALL_LIMIT, self.grant.notify(action)).await });
        self.failed = result.is_err();
        result.map_err(|_| ())?
    }
}

impl Drop for Desktop<'_> {
    fn drop(&mut self) {
        self.runtime.block_on(async {
            let _ = timeout(CALL_LIMIT, self.grant.session.close()).await;
        });
    }
}

fn main() {
    let Some(size) = monitor(env::args_os().skip(1)) else {
        return;
    };
    let Ok(installation) = env::current_exe().and_then(fs::File::open) else {
        return;
    };
    if !local_user() || installation.try_lock().is_err() {
        return;
    }
    let Ok(output) = output::watch() else { return };
    let Ok(runtime) = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(1)
        .enable_all()
        .build()
    else {
        return;
    };
    let Ok(Ok(grant)) =
        runtime.block_on(async { timeout(Duration::from_secs(60), Grant::request(size)).await })
    else {
        return;
    };
    // zbus also schedules cleanup when its proxies are dropped.
    let _entered = runtime.enter();
    let desktop = Desktop {
        runtime: &runtime,
        grant,
        output,
        failed: false,
    };
    if desktop.valid() {
        host::run(desktop);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn private_launch_requires_one_origin_anchored_screen() {
        let parse = |args: &[&str]| monitor(args.iter().map(Into::into));
        let app = "bluefin-desktop/1";
        let screen = "0,0,1920,1080";
        assert_eq!(parse(&[app, screen]), Some((1920, 1080)));
        assert_eq!(parse(&["bluefin-desktop/2", screen]), None);
        assert_eq!(parse(&[app, screen, screen]), None);
        for bad in [
            "",
            "0,0,1",
            "0,0,0,600",
            "-1,0,800,600",
            "0,1,800,600",
            "0,0,800,-1",
            "0,0,800,+1",
            "0,0,800,0600",
            "0,0,800,32768",
            "0,0,800,600,",
        ] {
            assert_eq!(parse(&[app, bad]), None, "{bad}");
        }
    }

    #[test]
    fn keyboard_is_exactly_the_wire_allowlist_without_aliases() {
        let mut pressed = std::collections::HashSet::new();
        for usage in 0..=255 {
            let valid = host::protocol::decode(&[2, usage, 1]).is_some();
            assert_eq!(key(usage).is_some(), valid);
            if let Some(code) = key(usage) {
                assert!(pressed.insert(code));
                assert!((1..=126).contains(&code) && code != 116);
            }
        }
        assert_eq!(key(4), Some(30));
        assert_eq!(key(40), Some(28));
        assert_eq!(key(224), Some(29));
    }

    #[test]
    fn absolute_motion_never_exits_the_stream() {
        for extent in [1, 800, 1080, 32767] {
            assert_eq!(pixel(0, extent), 0.);
            assert_eq!(pixel(u16::MAX, extent), f64::from(extent - 1));
            for n in 0..u16::MAX {
                assert!(pixel(n, extent) <= pixel(n + 1, extent));
            }
        }
    }
}
