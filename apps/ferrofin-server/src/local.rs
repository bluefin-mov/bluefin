//! In-process desktop hosting. The app retains the listening socket across
//! API restarts, so no other process can acquire its origin between lifetimes.

use std::net::{Ipv4Addr, SocketAddr, TcpListener};
use std::sync::{Arc, OnceLock};

use anyhow::ensure;
use axum::Router;
use axum::extract::Request;
use axum::http::{StatusCode, header};
use axum::middleware::Next;
use axum::response::IntoResponse as _;
use ferrofin_core::FerrofinServerConfigurationManager;
use tokio::sync::Notify;
use uuid::Uuid;

use crate::{config::Config, listen};

/// A private, pre-bound HTTP listener and the embedding app's lifecycle signals.
pub struct LocalHost {
    listener: TcpListener,
    address: SocketAddr,
    pub(crate) ready: Notify,
    stop: Notify,
    setup_device: OnceLock<String>,
}

impl std::fmt::Debug for LocalHost {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LocalHost")
            .field("address", &self.address)
            .finish_non_exhaustive()
    }
}

impl LocalHost {
    /// Takes ownership of an already listening IPv4 loopback socket.
    ///
    /// # Errors
    /// Rejects other addresses and sockets that cannot be made nonblocking.
    pub fn new(listener: TcpListener) -> anyhow::Result<Self> {
        let address = listener.local_addr()?;
        ensure!(
            address.ip() == Ipv4Addr::LOCALHOST && address.port() != 0,
            "local server requires a bound 127.0.0.1 listener"
        );
        listener.set_nonblocking(true)?;
        Ok(Self {
            listener,
            address,
            ready: Notify::new(),
            stop: Notify::new(),
            setup_device: OnceLock::new(),
        })
    }

    /// The address owned by this process, including its OS-assigned port.
    #[must_use]
    pub fn address(&self) -> SocketAddr {
        self.address
    }

    /// Wait for the full API router to take over from the migration server.
    /// The embedding app also watches the server future for early exit.
    pub async fn ready(&self) {
        self.ready.notified().await;
    }

    /// Admit the launched UI's per-process device ID for first-run setup.
    /// This never bypasses normal account authentication.
    ///
    /// # Errors
    /// Rejects any attempt to change devices within one process.
    pub fn admit_ui(&self, device: Uuid) -> anyhow::Result<()> {
        ensure!(
            device.get_version_num() == 4,
            "expected a per-launch device ID"
        );
        self.setup_device
            .set(format!("DeviceId=\"{device}\""))
            .map_err(|_| anyhow::anyhow!("a local UI is already attached"))
    }

    /// Ask the server to drain via its ordinary graceful shutdown path.
    /// A request during an in-process restart survives until the next host.
    pub fn shutdown(&self) {
        self.stop.notify_one();
    }

    pub(crate) fn listener(&self, config: &Config) -> anyhow::Result<listen::Listener> {
        ensure!(
            config.bind_addr_explicit
                && config.port_from_flag_or_env
                && SocketAddr::new(config.bind_addr, config.port) == self.address
                && config.published_url == Some(format!("http://{}", self.address))
                && config.discovery_bind_addr.is_none()
                && config.base_url_from_env
                && config.base_url.is_empty(),
            "local server configuration does not match its reserved origin"
        );
        let listener = tokio::net::TcpListener::from_std(self.listener.try_clone()?)?;
        Ok(axum::serve::ListenerExt::tap_io(
            listener,
            crate::configure_accepted,
        ))
    }

    // Native clients omit Origin. Refuse browser requests from other sites
    // and DNS rebinding, including during setup and after an API restart.
    pub(crate) fn restrict_origin(
        self: &Arc<Self>,
        router: Router,
        configuration: Arc<FerrofinServerConfigurationManager>,
    ) -> Router {
        let host = Arc::clone(self);
        let authority = self.address.to_string();
        let origin = format!("http://{authority}");
        router.layer(axum::middleware::from_fn(
            move |request: Request, next: Next| {
                let headers = request.headers();
                // Until the first administrator sets a password and completes
                // setup, even a native loopback client must match the device ID
                // received directly from the child, never from an HTTP probe.
                let admitted = host.setup_device.get().is_some_and(|field| {
                    configuration.snapshot_shared().is_startup_wizard_completed
                        || headers
                            .get(header::AUTHORIZATION)
                            .and_then(|v| v.to_str().ok())
                            .and_then(|v| v.strip_prefix("MediaBrowser "))
                            .is_some_and(|v| v.split(',').any(|part| part.trim() == field))
                });
                let allowed = admitted
                    && headers.get(header::HOST).is_some_and(|v| v == &authority)
                    && headers.get_all(header::ORIGIN).iter().all(|v| v == &origin)
                    && headers
                        .get_all("sec-fetch-site")
                        .iter()
                        .all(|v| v == "none" || v == "same-origin");
                async move {
                    if allowed {
                        next.run(request).await
                    } else {
                        StatusCode::FORBIDDEN.into_response()
                    }
                }
            },
        ))
    }
}

pub(crate) async fn wait_for_shutdown(host: Option<&LocalHost>) {
    match host {
        Some(host) => host.stop.notified().await,
        None => std::future::pending().await,
    }
}
