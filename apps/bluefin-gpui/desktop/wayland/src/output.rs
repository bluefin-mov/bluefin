//! A separate screen-only capture and portal grant can coincide only when
//! exactly one output exists. Observe changes even while awaiting approval.
use std::{sync::mpsc, thread, time::Duration};
use wayland_client::{
    Connection, Dispatch, QueueHandle,
    protocol::{wl_output, wl_registry},
};

#[derive(Default)]
struct Output {
    id: Option<u32>,
    ready: bool,
    changed: bool,
}

impl Dispatch<wl_registry::WlRegistry, ()> for Output {
    fn event(
        state: &mut Self,
        registry: &wl_registry::WlRegistry,
        event: wl_registry::Event,
        _: &(),
        _: &Connection,
        queue: &QueueHandle<Self>,
    ) {
        match event {
            wl_registry::Event::Global {
                name,
                interface,
                version,
            } if interface == "wl_output" => {
                if version < 2 || state.id.is_some() {
                    state.changed = true;
                    return;
                }
                state.id = Some(name);
                registry.bind::<wl_output::WlOutput, _, _>(name, 2, queue, ());
            }
            wl_registry::Event::GlobalRemove { name } if Some(name) == state.id => {
                state.changed = true
            }
            _ => (),
        }
    }
}

impl Dispatch<wl_output::WlOutput, ()> for Output {
    fn event(
        state: &mut Self,
        _: &wl_output::WlOutput,
        event: wl_output::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        // Any scale, geometry or mode change after the initial batch retires
        // this grant. Approval is never carried over to a replacement output.
        if state.ready {
            state.changed = true;
        }
        if matches!(event, wl_output::Event::Done) {
            state.ready = true;
        }
    }
}

pub fn watch() -> Result<thread::JoinHandle<()>, ()> {
    let (tx, rx) = mpsc::channel();
    let worker = thread::spawn(move || {
        let Ok(connection) = Connection::connect_to_env() else {
            return;
        };
        let mut queue = connection.new_event_queue();
        let _registry = connection.display().get_registry(&queue.handle(), ());
        let mut state = Output::default();
        // Enumerate globals, then collect the bound output's initial events.
        if queue.roundtrip(&mut state).is_err()
            || queue.roundtrip(&mut state).is_err()
            || !state.ready
            || state.changed
            || tx.send(()).is_err()
        {
            return;
        }
        while !state.changed && queue.blocking_dispatch(&mut state).is_ok() {}
    });
    rx.recv_timeout(Duration::from_secs(3)).map_err(|_| ())?;
    Ok(worker)
}
