//! Durable local-owner account selection, scoped to one reciprocal pairing.
use super::*;
use bluefin_mesh_connect::library_link::{LibraryRoute, PeerLibraryRoutes, RegistrationNotice};
use bluefin_mesh_connect::native::library_link::LibraryLinkHost;
use uuid::Uuid;

pub(super) struct LibraryConsent {
    folder_id: Uuid,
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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    folder_id: Option<Uuid>,
    operation: [u8; 16],
    account: Uuid,
    route: LibraryRoute,
    #[serde(default)]
    peer: Option<Peer>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    introduced_by: Option<Peer>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    automatic: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    resources: Option<bool>,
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
    fn linked(
        account: Uuid,
        route: LibraryRoute,
        peer: Peer,
        introduced_by: Option<Peer>,
        automatic: bool,
    ) -> Self {
        Self {
            folder_id: None,
            operation: new_request(),
            account,
            route,
            peer: Some(peer),
            introduced_by,
            automatic,
            resources: None,
            notice: None,
            approval_request: None,
            approved: false,
            already_available: None,
            removed: false,
            withdrawn: false,
            superseded: vec![],
        }
    }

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
pub(super) fn verified(owner: &Owner) -> usize {
    owner
        .library_handoffs
        .iter()
        .filter(|h| !h.removed && !h.withdrawn && h.already_available.is_some())
        .count()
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
                || saved.folder_id != Some(consent.folder_id)
                || saved.account != consent.account
                || saved.route.route_id != consent.route.route_id
            {
                return Err(network(Error::Authentication));
            }
        } else {
            next.retain(|item| !item.removed || !item.withdrawn || !item.superseded.is_empty());
            next.push(LibraryHandoff {
                folder_id: Some(consent.folder_id),
                operation,
                account: consent.account,
                route: consent.route.clone(),
                peer: None,
                introduced_by: None,
                automatic: false,
                resources: None,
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

    // Reproduce legacy saved consent for migration and restart tests.
    #[cfg(test)]
    pub(crate) async fn issue_local_library(
        self: Arc<Self>,
        state: AppState,
        account: Uuid,
        lifetime_seconds: u64,
    ) -> Result<Snapshot, ApiError> {
        operate_with_library(self, state, account, Command::Issue { lifetime_seconds }).await
    }
    #[cfg(test)]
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
                || handoff.introduced_by.is_some_and(|peer| peer.endpoint_id == endpoint)
            {
                handoff.removed = true;
            }
        }
        self.save_library_handoffs(owner, next).await
    }
    // The local control socket or the installation-pinned passkey may change this. The account remains
    // the upper bound on every operation. A link never confers filesystem access.
    pub(crate) async fn storage_devices(&self,account:Uuid)->Result<serde_json::Value,ApiError>{
        let owner=self.owner.lock().await;
        let mut devices=Vec::new();
        for h in &owner.library_handoffs {
            if h.account!=account || h.withdrawn || h.removed {continue;}
            let Some(p)=h.peer else{continue};
            if !owner.profile.peers.contains(&h.introduced_by.unwrap_or(p)){continue;}
            let direct=h.introduced_by.is_none();
            devices.push(serde_json::json!({
                "device":p.endpoint_id.iter().map(|b|format!("{b:02x}")).collect::<String>(),
                "direct":direct, "active":h.approved && h.notice.is_some(),
                "registration":h.operation.iter().map(|b|format!("{b:02x}")).collect::<String>(),
                "enrollment":h.notice.as_ref().map(|n| n.registration_id.clone()),
                "custom":h.resources.is_some(),
                "enabled":direct && h.resources.unwrap_or(owner.direct_resources)
            }));
        }
        Ok(serde_json::json!({"devices":devices,"default":owner.direct_resources,
            "automatic":owner.automatic_library==Some(account)}))
    }
    /// Apply one change to the exact grants the owner approved. A re-pair
    /// changes the operation ID and must never inherit a previous enrollment.
    pub(crate) async fn set_owned_resources(
        &self, state: &AppState, account: Uuid, enabled: bool, registrations: &[(String, String)],
    ) -> Result<(), ApiError> {
        if registrations.is_empty() { return Err(unavailable()); }
        if enabled { self.shareable_route(state, account).await?; }
        let mut owner = self.owner.lock().await;
        let mut next = owner.library_handoffs.clone();
        for (id, operation) in registrations {
            let grant = next.iter_mut().find(|h| {
                h.account == account && h.approved && !h.removed && !h.withdrawn
                    && h.introduced_by.is_none()
                    && h.operation.iter().map(|b|format!("{b:02x}")).collect::<String>() == *operation
                    && h.peer.is_some_and(|p| owner.profile.peers.contains(&p)
                        && p.endpoint_id.iter().map(|b|format!("{b:02x}")).collect::<String>() == *id)
            }).ok_or_else(unavailable)?;
            grant.resources = Some(enabled);
        }
        self.save_library_handoffs(&mut owner, next).await
    }
    pub(crate) async fn set_direct_resources(
        &self, state: &AppState, selected: Option<Uuid>, enabled: bool, endpoint: Option<[u8; 32]>,
    ) -> Result<Snapshot, ApiError> {
        let account = selected.ok_or_else(unavailable)?;
        if enabled { self.shareable_route(state, account).await?; }
        let mut owner = self.owner.lock().await;
        let mut next = owner.library_handoffs.clone();
        let old = owner.direct_resources;
        if let Some(id) = endpoint {
            let grant = next.iter_mut().find(|h| !h.removed && !h.withdrawn
                && h.account == account && h.introduced_by.is_none()
                && h.peer.is_some_and(|p| p.endpoint_id == id && owner.profile.peers.contains(&p)))
                .ok_or_else(unavailable)?;
            grant.resources = Some(enabled);
        } else {
            if enabled { return Err(unavailable()); }
            owner.direct_resources = enabled;
            if !enabled {
                for grant in &mut next { grant.resources = None; }
            }
        }
        if let Err(e) = self.save_library_handoffs(&mut owner, next).await {
            owner.direct_resources = old;
            return Err(e);
        }
        self.publish(&owner)
    }
    // Never accept an account or route supplied by a connecting device.
    // The same-UID control socket owns this choice, scoped to the selected
    // non-administrator account.
    pub(super) async fn library_choices(
        &self,
        state: &AppState,
        account: Option<Uuid>,
    ) -> Result<serde_json::Value, ApiError> {
        let account = account.ok_or_else(unavailable)?;
        self.shareable_route(state, account).await?;
        state
            .mesh_accounts()
            .ok_or_else(unavailable)?
            .local_folder_choices(account)
            .await
    }

    pub(super) async fn set_library_sharing(
        &self,
        state: &AppState,
        selected: Option<Uuid>,
        enabled: bool,
        endpoint: Option<[u8; 32]>,
        folder: Option<Uuid>,
    ) -> Result<Snapshot, ApiError> {
        let mut owner = self.owner.lock().await;
        let mut next = owner.library_handoffs.clone();
        let old = owner.automatic_library;
        if enabled {
            let account = selected.ok_or_else(unavailable)?;
            let route = self.shareable_route(state, account).await?;
            if let Some(id) = endpoint {
                let peer = owner
                    .profile
                    .peers
                    .iter()
                    .copied()
                    .find(|p| p.endpoint_id == id)
                    .ok_or_else(unavailable)?;
                let folder = state
                    .mesh_accounts()
                    .ok_or_else(unavailable)?
                    .local_folder_selection(account, folder)
                    .await?;
                if let Some(prior) = next
                    .iter()
                    .find(|h| !h.removed && h.account == account && h.peer == Some(peer))
                {
                    if prior.folder_id != Some(folder) {
                        return Err(ApiError::Conflict(
                            "Withdraw the previous library before changing it.".into(),
                        ));
                    }
                } else {
                    let mut grant = LibraryHandoff::linked(account, route, peer, None, false);
                    grant.folder_id = Some(folder);
                    next.push(grant);
                }
            } else {
                return Err(ApiError::Forbidden("Choose one linked device to share this library.".into()));
            }
        } else {
            owner.automatic_library = None;
            for h in &mut next {
                if h.automatic && !h.approved && h.already_available.is_none() {
                    h.removed = true;
                }
            }
        }
        if let Err(error) = self.save_library_handoffs(&mut owner, next).await {
            owner.automatic_library = old;
            return Err(error);
        }
        self.publish(&owner)
    }

    async fn shareable_route(
        &self,
        state: &AppState,
        account: Uuid,
    ) -> Result<LibraryRoute, ApiError> {
        let user = state
            .users
            .get_user_by_id(account)
            .await?
            .ok_or_else(unavailable)?;
        let policy = state
            .users
            .get_user_dto(&user, None)
            .await?
            .policy
            .ok_or_else(unavailable)?;
        if policy.is_administrator || policy.is_disabled || !policy.enable_remote_access {
            return Err(ApiError::Forbidden(
                "Select a media account without administrator access.".into(),
            ));
        }
        state
            .mesh_accounts()
            .ok_or_else(unavailable)?
            .local_library_route(state, account)
            .await
    }

    // Exchange authenticated contact rosters even when a sleeping paired
    // device hasn't contacted us first. No registration or grant is sent here.
    async fn contact_devices(&self, owner: &mut Owner) -> Result<(), ApiError> {
        let Some(host) = &owner.library_host else {
            return Ok(());
        };
        let direct = &owner.profile.peers;
        // An introduced device joins the shared library's contact roster
        // only after redeeming its own approval. Never add it to profile.peers:
        // only the owner's direct links can introduce another recipient for
        // auto-approval, and all outgoing offers stay individually scoped.
        let mut members = direct.clone();
        for grant in &owner.library_handoffs {
            let (Some(via), Some(peer), Some(notice)) =
                (grant.introduced_by, grant.peer, grant.notice.as_ref())
            else {
                continue;
            };
            if !grant.automatic
                || !grant.approved
                || grant.removed
                || grant.withdrawn
                || Some(grant.account) != owner.automatic_library
                || !direct.contains(&via)
                || members.iter().any(|p| p.endpoint_id == peer.endpoint_id)
            {
                continue;
            }
            let active: i64 = sqlx::query_scalar(
                "SELECT EXISTS (SELECT 1 FROM BluefinDeviceAccess a
                 JOIN BluefinMeshSessions s ON a.SessionId=s.Id AND a.UserId=s.UserId
                 AND a.DevicePublicKey=s.DevicePublicKey
                 WHERE hex(a.Id)=upper(?) AND a.State='consumed' AND s.Revoked=0 AND s.Expires>?)",
            )
            .bind(&notice.registration_id)
            .bind(now_ms()? as i64)
            .fetch_one(self.db.pool())
            .await
            .map_err(storage)?;
            if active == 1 {
                members.push(peer);
            }
        }
        host.confirmed_devices(&members).map_err(network)?;
        while owner.library_calls.try_join_next().is_some() {}
        if direct.is_empty()
            || Instant::now() < owner.next_contact
            || !owner.library_calls.is_empty()
        {
            return Ok(());
        }
        owner.next_contact = Instant::now() + Duration::from_secs(12);
        for _ in 0..direct.len().min(4) {
            let peer = direct[owner.contact_offset % direct.len()];
            owner.contact_offset = owner.contact_offset.wrapping_add(1);
            let mut route = owner
                .profile
                .peer_routes
                .iter()
                .find(|r| r.peer == peer)
                .cloned()
                .unwrap_or(PeerRoute {
                    peer,
                    relay_urls: vec![],
                    direct_addresses: vec![],
                });
            route.relay_urls.clone_from(&self.relays);
            let Ok(address) = route.address(bluefin_mesh_connect::library_link::SERVICE) else {
                continue;
            };
            let identity = self.identity.clone();
            let policy = self.policy.clone();
            let neighborhood = host.neighborhood();
            owner.library_calls.spawn(async move {
                let Ok(enrollment) = DeviceIdentity::generate() else {
                    return;
                };
                let _ = tokio::time::timeout(
                    Duration::from_secs(10),
                    bluefin_mesh_connect::native::library_link::exchange_in_network(
                        &identity,
                        &enrollment,
                        policy,
                        peer,
                        address,
                        vec![],
                        vec![],
                        Some(neighborhood),
                    ),
                )
                .await;
            });
        }
        Ok(())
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
        if owner.profile.mesh_paused {
            owner.library_calls.abort_all();
            owner.library_host = None;
        }
        // Proximity, a peer introduction and an old global setting cannot
        // create a permission. Retire legacy implicit shares at the owner.
        for h in &mut next {
            if (h.automatic || (h.folder_id.is_none() && !h.approved)) && !h.removed {
                h.removed = true;
                changed = true;
            }
        }
        let withdrawn: Vec<_> = next.iter()
            .filter(|h| h.introduced_by.is_none() && (h.removed || h.withdrawn))
            .filter_map(|h| Some((h.account, h.peer?))).collect();
        let mut offers = Vec::<PeerLibraryRoutes>::new();
        for handoff in &mut next {
            if handoff.removed {
                continue;
            }
            if selected != Some(handoff.account)
                || handoff.introduced_by.is_some_and(|via| {
                    !owner.profile.peers.contains(&via) || withdrawn.contains(&(handoff.account, via))
                        || owner.library_host.as_ref().is_some_and(|host| {
                            handoff.peer.is_some_and(|peer| host.introduction_withdrawn(via, peer))
                        })
                })
            {
                handoff.removed = true;
                changed = true;
                continue;
            }
            let eligible = self.shareable_route(state, handoff.account).await;
            match eligible {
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
        if owner.profile.mesh_paused {
            return Ok(());
        }
        let mut peers = owner.profile.peers.clone();
        for offer in &offers {
            if !peers.contains(&offer.peer) {
                peers.push(offer.peer);
            }
        }
        if let Some(host) = &owner.library_host {
            host.configure_scoped(peers, offers).map_err(network)?;
        } else if !peers.is_empty() {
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
        self.contact_devices(owner).await?;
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
                .approve_local_library_handoff(
                    state,
                    saved.account,
                    notice,
                    request,
                    saved.folder_id,
                )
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
#[cfg(test)]
pub(super) async fn operate_with_library(
    service: Arc<Service>,
    state: AppState,
    account: Uuid,
    command: Command,
) -> Result<Snapshot, ApiError> {
    let folder_id = state
        .mesh_accounts()
        .ok_or_else(unavailable)?
        .local_folder_selection(account, None)
        .await?;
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
            .execute_scoped(
                &mut owner,
                command,
                Some(LibraryConsent {
                    account,
                    route,
                    folder_id,
                }),
            )
            .await?;
        service.publish(&owner)
    })
    .await
    .map_err(|_| unavailable())?
}
