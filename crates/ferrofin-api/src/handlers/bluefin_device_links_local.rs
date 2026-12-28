//! Local device-link controls are available to the installation's OS owner.
use super::{Command, Service, operate, unavailable};
use crate::AppState;
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::{self, ErrorKind},
    os::unix::fs::{FileTypeExt, MetadataExt, PermissionsExt},
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{UnixListener, UnixStream},
    sync::watch,
};
use uuid::Uuid;

const MAX_COMMAND_BYTES: u64 = bluefin_mesh_connect::protocol::DEVICE_CONTROL_MAX_BYTES as u64;
const IO_TIMEOUT: Duration = Duration::from_secs(5);

/// Private Unix-socket listener whose peer-credential checks limit device-link
/// and mesh controls to the installation's operating-system owner.
pub struct LocalControl {
    listener: UnixListener,
    path: PathBuf,
    owner: u32,
    media_account: Option<Uuid>,
}

#[derive(Serialize)]
#[serde(untagged)]
enum Reply {
    View(super::Snapshot),
    LocalProfiles(serde_json::Value),
    Error { error: String },
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Request {
    Device(Command),
    Library(LibraryCommand),
}

#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "camelCase", deny_unknown_fields)]
enum LibraryCommand {
    AccountLinks,
    PendingApprovals,
    ApproveRequest {
        id: Uuid,
    },
    DenyRequest {
        id: Uuid,
    },
    LinkAccount {
        account: String,
    },
    ListLibraries,
    ShareLibrary {
        #[serde(rename = "folderId")]
        folder_id: Option<Uuid>,
        endpoint: [u8; 32],
    },
    GrantLibrary {
        #[serde(rename = "folderId")]
        folder_id: Option<Uuid>,
        endpoint: [u8; 32],
    },
    AutoShareLibrary {
        enabled: bool,
    },
    DirectResources {
        enabled: bool,
        endpoint: Option<[u8; 32]>,
    },
}

impl LocalControl {
    /// The caller must hold this installation's existing exclusive identity lease.
    pub fn bind(path: &Path, media_account: Option<Uuid>) -> io::Result<Self> {
        let parent = path
            .parent()
            .ok_or_else(|| invalid("Device control requires a directory."))?;
        let directory = fs::symlink_metadata(parent)?;
        if !path.is_absolute() || !directory.is_dir() || directory.mode() & 0o077 != 0 {
            return Err(invalid("Device control requires a private directory."));
        }
        match fs::symlink_metadata(path) {
            Ok(current) if current.file_type().is_socket() && current.uid() == directory.uid() => {
                match std::os::unix::net::UnixStream::connect(path) {
                    Err(error) if error.kind() == ErrorKind::ConnectionRefused => {
                        fs::remove_file(path)?;
                    }
                    _ => return Err(invalid("The Bluefin control socket is already owned.")),
                }
            }
            Ok(_) => return Err(invalid("The Bluefin control path is occupied.")),
            Err(error) if error.kind() == ErrorKind::NotFound => (),
            Err(error) => return Err(error),
        }
        let listener = UnixListener::bind(path)?;
        let control = Self {
            listener,
            path: path.to_path_buf(),
            owner: directory.uid(),
            media_account,
        };
        fs::set_permissions(path, fs::Permissions::from_mode(0o600))?;
        if fs::symlink_metadata(path)?.uid() != control.owner {
            return Err(invalid("The Bluefin control socket owner does not match."));
        }
        Ok(control)
    }

    /// Serve commands from this installation's OS user until Bluefin shuts down.
    pub async fn run(
        self,
        service: Arc<Service>,
        state: AppState,
        mut finish: watch::Receiver<bool>,
    ) {
        while !*finish.borrow() {
            let connection = tokio::select! {
                incoming = self.listener.accept() => incoming,
                _ = finish.changed() => break,
            };
            let Ok((stream, _)) = connection else { break };
            let _ = tokio::select! {
                outcome = self.handle(&service, &state, stream) => outcome,
                _ = finish.changed() => break,
            };
        }
    }

    async fn handle(
        &self,
        service: &Arc<Service>,
        state: &AppState,
        mut stream: UnixStream,
    ) -> io::Result<()> {
        if stream.peer_cred()?.uid() != self.owner {
            return Err(invalid(
                "Only the local Bluefin owner may control device links.",
            ));
        }
        let mut bytes = Vec::new();
        tokio::time::timeout(
            IO_TIMEOUT,
            (&mut stream)
                .take(MAX_COMMAND_BYTES + 1)
                .read_to_end(&mut bytes),
        )
        .await??;
        if bytes.len() as u64 > MAX_COMMAND_BYTES {
            return Err(invalid("The device control command is too long."));
        }
        let request: Request = serde_json::from_slice(&bytes)?;
        let result = match request {
            Request::Library(LibraryCommand::PendingApprovals) => {
                service.pending_reviews().await.map(Reply::LocalProfiles)
            }
            Request::Library(LibraryCommand::ApproveRequest { id }) => service
                .decide_review(id, true)
                .await
                .map(Reply::LocalProfiles),
            Request::Library(LibraryCommand::DenyRequest { id }) => service
                .decide_review(id, false)
                .await
                .map(Reply::LocalProfiles),
            Request::Library(
                command @ (LibraryCommand::AccountLinks | LibraryCommand::LinkAccount { .. }),
            ) => {
                let confirm = match &command {
                    LibraryCommand::LinkAccount { account } => Some(account.as_str()),
                    _ => None,
                };
                match (self.media_account, state.mesh_accounts()) {
                    (Some(library), Some(mesh)) => mesh
                        .local_profiles(library, confirm)
                        .await
                        .map(Reply::LocalProfiles),
                    _ => Err(unavailable()),
                }
            }
            // Selecting a local account never changes the meaning of pairing.
            Request::Device(command) => {
                operate(Arc::clone(service), command).await.map(Reply::View)
            }
            Request::Library(LibraryCommand::DirectResources { enabled, endpoint }) => service
                .set_direct_resources(state, self.media_account, enabled, endpoint)
                .await
                .map(Reply::View),
            Request::Library(LibraryCommand::ListLibraries) => service
                .library_choices(state, self.media_account)
                .await
                .map(Reply::LocalProfiles),
            Request::Library(LibraryCommand::AutoShareLibrary { enabled }) => service
                .set_library_sharing(state, self.media_account, enabled, None, None)
                .await
                .map(Reply::View),
            Request::Library(
                LibraryCommand::GrantLibrary {
                    endpoint,
                    folder_id,
                }
                | LibraryCommand::ShareLibrary {
                    endpoint,
                    folder_id,
                },
            ) => service
                .set_library_sharing(state, self.media_account, true, Some(endpoint), folder_id)
                .await
                .map(Reply::View),
        };
        let response = match result {
            Ok(reply) => reply,
            Err(error) => Reply::Error {
                error: error.to_string(),
            },
        };
        let response = serde_json::to_vec(&response)?;
        tokio::time::timeout(IO_TIMEOUT, stream.write_all(&response)).await??;
        Ok(())
    }
}

impl Drop for LocalControl {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
    }
}

fn invalid(message: &'static str) -> io::Error {
    io::Error::new(ErrorKind::PermissionDenied, message)
}

#[cfg(test)]
#[path = "bluefin_device_links_local_tests.rs"]
mod tests;
