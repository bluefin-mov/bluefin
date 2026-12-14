//! Durable local-owner account selection, scoped to one reciprocal pairing.
use super::*;
use bluefin_mesh_connect::library_link::{LibraryRoute, PeerLibraryRoutes, RegistrationNotice};
use bluefin_mesh_connect::native::library_link::LibraryLinkHost;
use uuid::Uuid;

pub(super) struct LibraryConsent {
    account: Uuid,
    route: LibraryRoute,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct SupersededApproval {
    notice: RegistrationNotice,
    approval_request: String,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct LibraryHandoff {
    operation: [u8; 16],
    account: Uuid,
    route: LibraryRoute,
    #[serde(default)]
    peer: Option<Peer>,
    #[serde(default)]
    notice: Option<RegistrationNotice>,
    #[serde(default)]
    approval_request: Option<String>,
    #[serde(default)]
    approved: bool,
    #[serde(default)]
    already_available: Option<String>,
    #[serde(default)]
    removed: bool,
    #[serde(default)]
    withdrawn: bool,
    #[serde(default)]
    superseded: Vec<SupersededApproval>,
}
impl LibraryHandoff {
    fn validate(&self) -> Result<(), ApiError> {
        if self.operation == [0; 16] || self.account.is_nil() {
            return Err(unavailable());
        }
        self.route.validate().map_err(network)?;
        if self.route.user_id != self.account.simple().to_string() {
            return Err(unavailable());
        }
        if let Some(peer) = self.peer {
            if peer.endpoint_id == [0; 32] || peer.certificate_sha256 == [0; 32] {
                return Err(unavailable());
            }
        }
        if let Some(key) = &self.already_available {
            if self.peer.is_none()
                || !bluefin_mesh_connect::library_link::valid_id(key)
                || self
                    .notice
                    .as_ref()
                    .is_some_and(|notice| &notice.recipient_fingerprint != key)
            {
                return Err(unavailable());
            }
        }
        if let Some(notice) = &self.notice {
            if self.peer != Some(notice.peer)
                || notice.route.route_id != self.route.route_id
                || !bluefin_mesh_connect::library_link::valid_id(&notice.registration_id)
                || !bluefin_mesh_connect::library_link::valid_id(&notice.request_id)
                || !bluefin_mesh_connect::library_link::valid_id(&notice.recipient_fingerprint)
                || !self
                    .approval_request
                    .as_ref()
                    .is_some_and(|id| bluefin_mesh_connect::library_link::valid_id(id))
            {
                return Err(unavailable());
            }
        } else if self.approval_request.is_some() || self.approved {
            return Err(unavailable());
        }
        if self.superseded.len() > MAX_PEERS {
            return Err(unavailable());
        }
        for previous in &self.superseded {
            if self.peer != Some(previous.notice.peer)
                || previous.notice.route.route_id != self.route.route_id
                || !bluefin_mesh_connect::library_link::valid_id(&previous.notice.registration_id)
                || !bluefin_mesh_connect::library_link::valid_id(&previous.notice.request_id)
                || !bluefin_mesh_connect::library_link::valid_id(
                    &previous.notice.recipient_fingerprint,
                )
                || !bluefin_mesh_connect::library_link::valid_id(&previous.approval_request)
            {
                return Err(unavailable());
            }
        }
        Ok(())
    }
}
pub(super) fn validate(handoffs: &[LibraryHandoff]) -> Result<(), ApiError> {
    if handoffs.len() > MAX_PEERS {
        return Err(unavailable());
    }
    let mut operations = std::collections::BTreeSet::new();
    for handoff in handoffs {
        handoff.validate()?;
        if !operations.insert(handoff.operation) {
            return Err(unavailable());
        }
    }
    Ok(())
}
pub(super) fn pending(owner: &Owner) -> bool {
    owner.library_handoffs.iter().any(|handoff| {
        (!handoff.approved && handoff.already_available.is_none() && !handoff.removed)
            || (handoff.removed && !handoff.withdrawn)
            || !handoff.superseded.is_empty()
    })
}
pub(super) fn status(owner: &Owner) -> &'static str {
    if owner
        .library_handoffs
        .iter()
        .any(|handoff| !handoff.approved && handoff.already_available.is_none() && !handoff.removed)
    {
        "adding_libraries"
    } else if owner
        .library_handoffs
        .iter()
        .any(|handoff| handoff.already_available.is_some() && !handoff.removed)
    {
        "library_ready"
    } else if owner
        .library_handoffs
        .iter()
        .any(|handoff| handoff.approved && !handoff.removed)
    {
        "approved"
    } else if owner
        .library_handoffs
        .iter()
        .any(|handoff| handoff.removed && handoff.peer.is_some())
    {
        "access_removed"
    } else {
        "none"
    }
}
fn operation(profile: &Profile) -> Option<[u8; 16]> {
    profile
        .issue
        .or_else(|| profile.pending.as_ref().map(|pending| pending.request_id))
}

impl Service {
    pub(super) async fn save_library_profile(
        &self,
        owner: &mut Owner,
        profile: Profile,
        consent: Option<&LibraryConsent>,
    ) -> Result<(), ApiError> {
        let Some(consent) = consent else {
            return self.save(owner, profile).await;
        };
        let operation = operation(&profile).ok_or_else(unavailable)?;
        let mut next = owner.library_handoffs.clone();
        if let Some(saved) = next.iter().find(|item| item.operation == operation) {
            if saved.removed
                || saved.account != consent.account
                || saved.route.route_id != consent.route.route_id
            {
                return Err(network(Error::Authentication));
            }
        } else {
            next.retain(|item| !item.removed || !item.withdrawn || !item.superseded.is_empty());
            next.push(LibraryHandoff {
                operation,
                account: consent.account,
                route: consent.route.clone(),
                peer: None,
                notice: None,
                approval_request: None,
                approved: false,
                already_available: None,
                removed: false,
                withdrawn: false,
                superseded: vec![],
            });
        }
        validate(&next)?;
        let previous = std::mem::replace(&mut owner.library_handoffs, next);
        if let Err(error) = self.save(owner, profile).await {
            owner.library_handoffs = previous;
            return Err(error);
        }
        Ok(())
    }

    async fn withdraw_superseded(
        &self,
        owner: &mut Owner,
        state: &AppState,
    ) -> Result<(), ApiError> {
        let accounts = state.mesh_accounts().ok_or_else(unavailable)?;
        for index in 0..owner.library_handoffs.len() {
            while let Some(previous) = owner.library_handoffs[index].superseded.first().cloned() {
                let account = owner.library_handoffs[index].account;
                accounts
                    .withdraw_local_library_handoff(
                        state,
                        account,
                        &previous.notice,
                        &previous.approval_request,
                    )
                    .await?;
                let mut next = owner.library_handoffs.clone();
                next[index].superseded.remove(0);
                self.save_library_handoffs(owner, next).await?;
            }
        }
        Ok(())
    }

    pub(crate) async fn issue_local_library(
        self: Arc<Self>,
        state: AppState,
        account: Uuid,
        lifetime_seconds: u64,
    ) -> Result<Snapshot, ApiError> {
        operate_with_library(self, state, account, Command::Issue { lifetime_seconds }).await
    }
    pub(crate) async fn claim_local_library(
        self: Arc<Self>,
        state: AppState,
        account: Uuid,
        code: String,
    ) -> Result<Snapshot, ApiError> {
        operate_with_library(self, state, account, Command::Claim { code }).await
    }
    async fn save_library_handoffs(
        &self,
        owner: &mut Owner,
        handoffs: Vec<LibraryHandoff>,
    ) -> Result<(), ApiError> {
        validate(&handoffs)?;
        let previous = std::mem::replace(&mut owner.library_handoffs, handoffs);
        let profile = owner.profile.clone();
        if let Err(error) = self.save(owner, profile).await {
            owner.library_handoffs = previous;
            return Err(error);
        }
        Ok(())
    }
    pub(super) async fn bind_library_peer(
        &self,
        owner: &mut Owner,
        peer: Peer,
    ) -> Result<(), ApiError> {
        let Some(operation) = operation(&owner.profile) else {
            return Ok(());
        };
        let mut next = owner.library_handoffs.clone();
        let Some(handoff) = next.iter_mut().find(|item| item.operation == operation) else {
            return Ok(());
        };
        if handoff.peer.is_some_and(|saved| saved != peer) {
            return Err(network(Error::Authentication));
        }
        if handoff.peer.is_none() {
            handoff.peer = Some(peer);
            self.save_library_handoffs(owner, next).await?;
        }
        Ok(())
    }
    pub(super) fn library_waiting(&self, owner: &Owner, peer: Peer) -> bool {
        owner.library_handoffs.iter().any(|handoff| {
            handoff.peer == Some(peer)
                && !handoff.approved
                && handoff.already_available.is_none()
                && !handoff.removed
        })
    }
    pub(super) async fn cancel_library_operation(
        &self,
        owner: &mut Owner,
        operation: [u8; 16],
    ) -> Result<(), ApiError> {
        let mut next = owner.library_handoffs.clone();
        for handoff in &mut next {
            if handoff.operation == operation {
                handoff.removed = true;
            }
        }
        self.save_library_handoffs(owner, next).await
    }
    pub(super) async fn forget_library_peer(
        &self,
        owner: &mut Owner,
        endpoint: [u8; 32],
    ) -> Result<(), ApiError> {
        let mut next = owner.library_handoffs.clone();
        for handoff in &mut next {
            if handoff
                .peer
                .is_some_and(|peer| peer.endpoint_id == endpoint)
            {
                handoff.removed = true;
            }
        }
        self.save_library_handoffs(owner, next).await
    }
    pub(super) async fn maintain_libraries(
        &self,
        owner: &mut Owner,
        state: &AppState,
        selected: Option<Uuid>,
    ) -> Result<(), ApiError> {
        let Some(accounts) = state.mesh_accounts() else {
            return Ok(());
        };
        let mut next = owner.library_handoffs.clone();
        let mut changed = false;
        let mut offers = Vec::<PeerLibraryRoutes>::new();
        for handoff in &mut next {
            if handoff.removed {
                continue;
            }
            if selected != Some(handoff.account) {
                handoff.removed = true;
                changed = true;
                continue;
            }
            match accounts.local_library_route(state, handoff.account).await {
                Ok(route) if route.route_id == handoff.route.route_id => (),
                Ok(_) | Err(ApiError::Unauthorized(_) | ApiError::Forbidden(_)) => {
                    handoff.removed = true;
                    changed = true;
                    continue;
                }
                Err(error) => return Err(error),
            }
            if let Some(peer) = handoff.peer {
                if let Some(offer) = offers.iter_mut().find(|offer| offer.peer == peer) {
                    if !offer
                        .routes
                        .iter()
                        .any(|route| route.route_id == handoff.route.route_id)
                    {
                        offer.routes.push(handoff.route.clone());
                    }
                } else {
                    offers.push(PeerLibraryRoutes {
                        peer,
                        routes: vec![handoff.route.clone()],
                    });
                }
            }
        }
        if changed {
            self.save_library_handoffs(owner, next).await?;
        }
        self.withdraw_superseded(owner, state).await?;
        // Persisted removal is terminal locally; retry the original account's
        // withdrawal independently until the server also commits its tombstone.
        for index in 0..owner.library_handoffs.len() {
            let saved = owner.library_handoffs[index].clone();
            if !saved.removed || saved.withdrawn {
                continue;
            }
            if let (Some(notice), Some(request)) = (&saved.notice, &saved.approval_request) {
                accounts
                    .withdraw_local_library_handoff(state, saved.account, notice, request)
                    .await?;
            }
            let mut next = owner.library_handoffs.clone();
            next[index].withdrawn = true;
            self.save_library_handoffs(owner, next).await?;
        }
        let peers = offers.iter().map(|offer| offer.peer).collect();
        if let Some(host) = &owner.library_host {
            host.configure_scoped(peers, offers).map_err(network)?;
        } else if !offers.is_empty() {
            owner.library_host = Some(
                LibraryLinkHost::start_scoped(
                    &self.identity,
                    self.bind,
                    self.relays.clone(),
                    peers,
                    offers,
                )
                .await
                .map_err(network)?,
            );
        }
        let available = match &owner.library_host {
            Some(host) => host.available().map_err(network)?,
            None => vec![],
        };
        for notice in available {
            let mut next = owner.library_handoffs.clone();
            let Some(handoff) = next.iter_mut().find(|item| {
                !item.removed
                    && item.peer == Some(notice.peer)
                    && item.route.route_id == notice.route.route_id
            }) else {
                continue;
            };
            if handoff
                .notice
                .as_ref()
                .is_some_and(|saved| saved.recipient_fingerprint != notice.recipient_fingerprint)
                || handoff
                    .already_available
                    .as_ref()
                    .is_some_and(|saved| saved != &notice.recipient_fingerprint)
            {
                continue;
            }
            handoff.already_available = Some(notice.recipient_fingerprint.clone());
            self.save_library_handoffs(owner, next).await?;
            owner
                .library_host
                .as_ref()
                .ok_or_else(unavailable)?
                .acknowledge_available(&[notice])
                .map_err(network)?;
        }
        let notices = match &owner.library_host {
            Some(host) => host.notices().map_err(network)?,
            None => vec![],
        };
        for notice in notices {
            let mut next = owner.library_handoffs.clone();
            let Some(handoff) = next.iter_mut().find(|item| {
                !item.removed
                    && !item.approved
                    && item.already_available.is_none()
                    && item.peer == Some(notice.peer)
                    && item.route.route_id == notice.route.route_id
            }) else {
                continue;
            };
            if let Some(previous) = &handoff.notice {
                if previous.recipient_fingerprint != notice.recipient_fingerprint {
                    continue;
                }
                if previous.registration_id == notice.registration_id {
                    if previous.request_id != notice.request_id {
                        continue;
                    }
                } else {
                    // An approval may have committed before the journal's
                    // approved flag. Never discard its cancellation identity.
                    handoff.superseded.push(SupersededApproval {
                        notice: previous.clone(),
                        approval_request: handoff
                            .approval_request
                            .take()
                            .ok_or_else(unavailable)?,
                    });
                }
            }
            handoff.notice = Some(notice.clone());
            if handoff.approval_request.is_none() {
                handoff.approval_request = Some(format!(
                    "{}{}",
                    Uuid::new_v4().simple(),
                    Uuid::new_v4().simple()
                ));
            }
            self.save_library_handoffs(owner, next).await?;
            owner
                .library_host
                .as_ref()
                .ok_or_else(unavailable)?
                .acknowledge(&[notice.registration_id])
                .map_err(network)?;
        }
        // Retire unknown old outcomes before granting a renewed request.
        self.withdraw_superseded(owner, state).await?;
        // Approval can resume from the journal even if its peer listener has
        // gone away. It is the original selected account, never a current login.
        for index in 0..owner.library_handoffs.len() {
            let saved = owner.library_handoffs[index].clone();
            if saved.approved
                || saved.already_available.is_some()
                || saved.removed
                || selected != Some(saved.account)
            {
                continue;
            }
            let (Some(notice), Some(request)) = (&saved.notice, &saved.approval_request) else {
                continue;
            };
            match accounts
                .approve_local_library_handoff(state, saved.account, notice, request)
                .await
            {
                Ok(()) => {
                    let mut next = owner.library_handoffs.clone();
                    next[index].approved = true;
                    self.save_library_handoffs(owner, next).await?;
                }
                Err(ApiError::Unauthorized(_) | ApiError::Forbidden(_)) => {
                    let mut next = owner.library_handoffs.clone();
                    next[index].removed = true;
                    self.save_library_handoffs(owner, next).await?;
                }
                // Expired unapproved registrations can be replaced by the
                // receiver's next signed notice under the same intent.
                Err(ApiError::Conflict(_)) => (),
                Err(error) => return Err(error),
            }
        }
        Ok(())
    }
}

/// Local OS owner operations already carry an explicit configured media account.
/// The peer-only administrator HTTP operation remains neutral.
pub(super) async fn operate_with_library(
    service: Arc<Service>,
    state: AppState,
    account: Uuid,
    command: Command,
) -> Result<Snapshot, ApiError> {
    let route = state
        .mesh_accounts()
        .ok_or_else(unavailable)?
        .local_library_route(&state, account)
        .await?;
    let mut owner = service
        .owner
        .clone()
        .try_lock_owned()
        .map_err(|_| unavailable())?;
    tokio::spawn(async move {
        if let Some(operation) = operation(&owner.profile) {
            if !owner.library_handoffs.iter().any(|handoff| {
                handoff.operation == operation
                    && handoff.account == account
                    && handoff.route.route_id == route.route_id
                    && !handoff.removed
            }) {
                return Err(ApiError::Conflict(
                    "Finish the current device connection before sharing another library.".into(),
                ));
            }
        }
        service
            .execute_scoped(&mut owner, command, Some(LibraryConsent { account, route }))
            .await?;
        service.publish(&owner)
    })
    .await
    .map_err(|_| unavailable())?
}
