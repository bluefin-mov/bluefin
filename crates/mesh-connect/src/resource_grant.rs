//! Local authorization over a trusted owner snapshot.
//! Caller MUST obtain the record and resource owner from trusted durable state,
//! and bind subject account + endpoint to the existing pinned PQ session. Never
//! populate these inputs from peer claims or a ConnectInvite. Check and execute
//! under the same revocation snapshot/transaction; a decision is not a token.
//! Unknown state denies. Catalog visibility requires its own explicit grant.
//!
//! Upstream study (2026-11-27): iroh-blobs 0.103.1 EventMask fix (#270)
//! requires per-operation checks; hashes/tickets are not user authorization.
//! https://www.iroh.computer/blog/iroh-blobs-push-fix
//! Gossip 0.102 broadcast membership is likewise not a resource entitlement:
//! https://www.iroh.computer/blog/iroh-gossip-road-to-1-0
//! Uses existing 32-byte identity representation; no crypto or transport change.
//! This allocation-free core uses only core language types; the containing crate
//! remains hosted and no no_std target qualification is claimed.

/// Maximum lifetime of a Connect account session in the NAS protocol.
pub const SESSION_MS: i64 = 30 * 24 * 60 * 60 * 1000;

/// The receiver supplies the intersection of the session and any approving
/// parent's validity intervals from one live snapshot. Reject a clock that
/// precedes issuance, stale or overlong grants, and invalid database times.
pub const fn session_current(start_ms: i64, end_ms: i64, now_ms: i64) -> bool {
    start_ms > 0
        && start_ms <= now_ms
        && now_ms < end_ms
        && end_ms - start_ms <= SESSION_MS
}

/// Admission from the receiver's verified enrollment or handoff. The
/// service must match the authenticated device, issuer and account in the
/// same durable lookup. This witness grants no resource operations itself.
pub struct SessionScope(Option<u128>);

impl SessionScope {
    pub fn admit(
        generation: u64,
        expected: u64,
        start: i64,
        end: i64,
        now: i64,
        shared: bool,
        folder: Option<u128>,
    ) -> Option<Self> {
        (generation != 0
            && generation == expected
            && session_current(start, end, now)
            && shared == folder.is_some()
            && folder != Some(0))
            .then_some(Self(folder))
    }

    pub fn shared(&self) -> bool {
        self.0.is_some()
    }

    pub fn matches_viewer(&self, folder: Option<u128>) -> bool {
        self.0 == folder
    }
}

/// Read-only receiver policy. The adapter selects the pin using the
/// authenticated peer and exact session before calling this predicate.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct LibraryBinding {
    pub library: u128,
    pub viewer: u128,
    pub folder: u128,
}
impl LibraryBinding {
    pub fn accepts(self, observed: Self, requests: bool, storage: bool) -> bool {
        !requests && !storage
            && self.library != 0 && self.viewer != 0 && self.folder != 0
            && self.library != self.viewer
            && self.library == observed.library
            && self.viewer == observed.viewer
            && self.folder == observed.folder
    }
}

/// Account and authenticated endpoint are distinct, both must match exactly.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Subject {
    pub account: [u8; 32],
    pub endpoint: [u8; 32],
}
/// Stable wire identifiers. A service is derived from a closed operation set,
/// never selected by a peer or inferred from a transport or account role.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Service {
    Account = 1,
    Device = 2,
    Library = 3,
    Remote = 4,
    Network = 5,
    Storage = 6,
    PrivateFiles = 7,
}

mod sealed {
    pub trait Sealed {}
}
pub trait Operation: sealed::Sealed {
    const SCOPE: Scope;
}

macro_rules! operations {
    ($($name:ident = $tag:literal => $service:ident),+ $(,)?) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        #[repr(u8)]
        pub enum Scope { $($name = $tag),+ }
        impl Scope {
            pub const fn service(self) -> Service {
                match self { $(Self::$name => Service::$service),+ }
            }
            pub const fn decode(tag: u8) -> Option<Self> {
                match tag { $($tag => Some(Self::$name),)+ _ => None }
            }
        }
        $(
            pub enum $name {}
            impl sealed::Sealed for $name {}
            impl Operation for $name { const SCOPE: Scope = Scope::$name; }
        )+
    };
}

operations! {
    AccountOwner = 1 => Account,
    AccountAdmin = 2 => Account,
    DeviceEnroll = 3 => Device,
    DeviceRevoke = 4 => Device,
    CatalogRead = 5 => Library,
    MediaRead = 6 => Library,
    MediaDownload = 7 => Library,
    MediaModify = 8 => Library,
    LibraryShare = 9 => Library,
    RemoteView = 10 => Remote,
    RemoteInput = 11 => Remote,
    RemoteClipboard = 12 => Remote,
    RemoteFileRead = 13 => Remote,
    RemoteFileTransfer = 14 => Remote,
    RemoteAdmin = 15 => Remote,
    NetworkConnect = 16 => Network,
    StorageCapacity = 17 => Storage,
    PrivateFileRead = 18 => PrivateFiles,
    RemoteAudio = 19 => Remote,
    AppPreview = 20 => Remote,
    AppControl = 21 => Remote,
}

// A new operation must choose its audience explicitly. Private files have
// no shareable classification yet, so only the exact owner may read them.
enum Audience {
    Owner,
    SameAccount,
    Pairwise,
}

impl Scope {
    fn audience(self) -> Audience {
        match self {
            Self::AccountOwner | Self::PrivateFileRead => Audience::Owner,
            Self::AccountAdmin
            | Self::DeviceEnroll
            | Self::DeviceRevoke
            | Self::RemoteView
            | Self::RemoteInput
            | Self::RemoteClipboard
            | Self::RemoteFileRead
            | Self::RemoteFileTransfer
            | Self::RemoteAdmin
            | Self::RemoteAudio
            | Self::AppPreview
            | Self::AppControl => Audience::SameAccount,
            Self::CatalogRead
            | Self::MediaRead
            | Self::MediaDownload
            | Self::MediaModify
            | Self::LibraryShare
            | Self::NetworkConnect
            | Self::StorageCapacity => Audience::Pairwise,
        }
    }
}

/// Non-serializable, single-operation evidence, scoped to a live owner read.
/// The owner must retain the revocation fence until the effect completes.
///
/// Each library operation needs its own permit, even for the same resource.
///
/// ```
/// use mesh_connect::resource_grant::{
///     CatalogRead, Grant, LibraryShare, Liveness, MediaDownload, MediaModify, MediaRead,
///     Operation, Permit, Scope, Subject,
/// };
///
/// fn check<O: Operation>(scope: Scope) {
///     let owner = Subject { account: [1; 32], endpoint: [2; 32] };
///     let peer = Subject { account: [3; 32], endpoint: [4; 32] };
///     let resource = [5; 32];
///     let grant = Grant {
///         id: [6; 32], issuer: owner, subject: peer, resource, scope,
///         generation: 1, not_before_ms: 10, expires_ms: 20,
///     };
///     let live = Liveness::Active { generation: 1 };
///     let permit: Permit<'_, O> = grant.permit(owner, peer, resource, 10, live).unwrap();
///     assert_eq!(permit.resource(), resource);
///     assert!(grant.permit::<O>(owner, peer, [7; 32], 10, live).is_none());
/// }
/// check::<CatalogRead>(Scope::CatalogRead);
/// check::<MediaRead>(Scope::MediaRead);
/// check::<MediaDownload>(Scope::MediaDownload);
/// check::<MediaModify>(Scope::MediaModify);
/// check::<LibraryShare>(Scope::LibraryShare);
/// ```
///
/// A resource ID cannot stand in for the permit that names it.
///
/// ```compile_fail,E0308
/// use mesh_connect::resource_grant::{MediaRead, Permit};
/// fn play(_: Permit<'_, MediaRead>) {}
/// fn replay(read: Permit<'_, MediaRead>) { play(read.resource()); }
/// ```
///
/// Browsing does not authorize playback, and playback does not authorize
/// downloading, modifying or sharing.
///
/// ```compile_fail,E0308
/// use mesh_connect::resource_grant::{CatalogRead, MediaRead, Permit};
/// fn play(_: Permit<'_, MediaRead>) {}
/// fn browse_only(catalog: Permit<'_, CatalogRead>) { play(catalog); }
/// ```
///
/// ```compile_fail,E0308
/// use mesh_connect::resource_grant::{MediaDownload, MediaRead, Permit};
/// fn download(_: Permit<'_, MediaDownload>) {}
/// fn play_only(read: Permit<'_, MediaRead>) { download(read); }
/// ```
///
/// ```compile_fail,E0308
/// use mesh_connect::resource_grant::{MediaModify, MediaRead, Permit};
/// fn modify(_: Permit<'_, MediaModify>) {}
/// fn play_only(read: Permit<'_, MediaRead>) { modify(read); }
/// ```
///
/// ```compile_fail,E0308
/// use mesh_connect::resource_grant::{LibraryShare, MediaRead, Permit};
/// fn share(_: Permit<'_, LibraryShare>) {}
/// fn play_only(read: Permit<'_, MediaRead>) { share(read); }
/// ```
///
/// ```compile_fail,E0308
/// use mesh_connect::resource_grant::{Permit, MediaRead, RemoteView};
/// fn display(_: Permit<'_, RemoteView>) {}
/// fn wrong_service(play: Permit<'_, MediaRead>) { display(play); }
/// ```
/// ```compile_fail,E0308
/// use mesh_connect::resource_grant::{Permit, RemoteView, RemoteInput};
/// fn input(_: Permit<'_, RemoteInput>) {}
/// fn view_only(view: Permit<'_, RemoteView>) { input(view); }
/// ```
#[must_use]
pub struct Permit<'a, O: Operation> {
    record: &'a Grant,
    operation: core::marker::PhantomData<O>,
}

impl<O: Operation> Permit<'_, O> {
    pub fn resource(&self) -> [u8; 32] {
        self.record.resource
    }
}

impl Grant {
    pub fn permit<O: Operation>(
        &self,
        owner: Subject,
        peer: Subject,
        resource: [u8; 32],
        now_ms: u64,
        live: Liveness,
    ) -> Option<Permit<'_, O>> {
        authorize(Some(self), owner, peer, resource, O::SCOPE, now_ms, live).then_some(Permit {
            record: self,
            operation: core::marker::PhantomData,
        })
    }
}

/// Trusted durable owner record, never a bearer capsule. Pairwise only.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Grant {
    pub id: [u8; 32],
    pub issuer: Subject,
    pub subject: Subject,
    pub resource: [u8; 32],
    pub scope: Scope,
    pub generation: u64,
    pub not_before_ms: u64,
    pub expires_ms: u64,
}
/// Fresh durable lookup result. Missing/unavailable/revoked all deny.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Liveness {
    Unknown,
    Revoked,
    Active { generation: u64 },
}

/// Evaluate one operation against one current record. There is no inheritance,
/// wildcard, group traversal, re-share, account login or implicit catalog access.
/// `owner` is the independent resource ownership lookup, never grant.issuer.
/// Time must come from the trusted owner; rollback handling belongs to that owner.
pub fn authorize(
    grant: Option<&Grant>,
    owner: Subject,
    peer: Subject,
    resource: [u8; 32],
    scope: Scope,
    now_ms: u64,
    live: Liveness,
) -> bool {
    let Some(g) = grant else {
        return false;
    };
    let valid_subject = |s: Subject| s.account != [0; 32] && s.endpoint != [0; 32];
    let audience = scope.audience();
    valid_subject(owner)
        && valid_subject(peer)
        && g.id != [0; 32]
        && resource != [0; 32]
        // Linking a library is never a route to another person's devices.
        && (matches!(audience, Audience::Pairwise) || peer.account == owner.account)
        && (!matches!(audience, Audience::Owner) || peer == owner)
        && (scope != Scope::DeviceEnroll || peer.endpoint != owner.endpoint)
        && g.issuer == owner
        && g.subject == peer
        && g.resource == resource
        && g.scope == scope
        && g.generation != 0
        && live
            == (Liveness::Active {
                generation: g.generation,
            })
        && g.not_before_ms <= now_ms
        && now_ms < g.expires_ms
}

#[cfg(test)]
#[path = "resource_grant_tests.rs"]
mod tests;

/// Pre-listener selection. Choosing Signed still requires successful account
/// replay. Nothing may turn a missing or invalid policy into an issuer.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ReceiverMode {
    Standalone,
    Compatibility,
    Signed,
}

impl ReceiverMode {
    pub fn select(mesh: bool, compatibility: bool, provisioned: bool, adopted: bool) -> Option<Self> {
        if mesh && !compatibility {
            Some(Self::Signed)
        } else if !provisioned && !adopted {
            match (mesh, compatibility) {
                (true, true) => Some(Self::Compatibility),
                (false, false) => Some(Self::Standalone),
                _ => None,
            }
        } else {
            None
        }
    }
}

/// Live policy delivery cannot restore an earlier head or extend access.
/// The caller separately checks every signature and the exact old prefix.
pub fn narrows_lease(old: (i64, i64), next: (i64, i64), prior: u64, sequence: u64) -> bool {
    prior > 0 && sequence >= prior && old.0 > 0 && next.0 >= old.0
        && next.0 < next.1 && next.1 <= old.1
}
