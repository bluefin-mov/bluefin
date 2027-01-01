# Bluefin Connect security and delivery checklist

See [Connect, Identity and release trust](post-quantum-trust.md) for the native
review setup, paired library migration and publisher checkpoint procedure.

**Release blocked at `d52464241`.** Forge verified the Linux, Apple and
game timing statements for the same source revision. All 55 open criteria
still have at least one unmet requirement, including all seven open
release decisions. The [evidence index](connect-evidence.md) identifies
the signed checks, code and remaining work for each decision.

The implementation record starts at `e951e08b4`. A checked item requires
evidence within the scope named. An open item blocks a claim of full
ecosystem coverage. Recheck on each release.

**Connectivity ≠ identity ≠ authorization ≠ ownership.** A route reaches a
service. Proof of possession identifies a peer. The resource owner authorizes
each operation. Only a separate account ceremony can establish ownership.
This applies to the owner's devices too. No public relay, LAN membership,
code, content hash, discovery record, session label or peer cache is an ACL.

The [55-item work queue](connect-work.md) maps every open criterion at
`fa79e035b` to its implementation, evidence and dependencies. Keep each
acceptance decision open until all of its parts have evidence.

## Implemented and exercised in this change

These checks refer to the named implementation. The end-to-end release
checklist below remains open wherever the evidence is narrower.

- [x] Separate device pairing from library sharing in the NAS control socket,
  desktop and browser journal paths. Require one explicit peer, remove automatic
  sharing controls and reject attempts to enable blanket grants. Update the
  Apple and Android handoffs, with Android host-JVM tests.
- [x] Restrict NAS handoffs at the receiver. Migration 0072 classifies every
  consumed DeviceAccess registration as a share. Give guests distinct viewer
  state, deny administrative, download and unlisted routes, cap child lifetime
  and recheck the live parent on use. Keep account sign-in separate.
- [x] Bind NAS handoffs to a single ordinary movie, TV or music collection in
  migration 0073. Pin the selection before the local journal or native review
  commits. Recheck the sponsor and viewer at admission and during streaming.
  Keep storage membership and viewer recognition separate from ownership.
- [x] Require a fresh native host decision for the HTTP trust changes listed
  in [the operator guide](post-quantum-trust.md). Bind that decision to the
  authenticated requester, session and action. Verify signed update inventories
  and staged transfers separately from OS installation.
- [x] Add 21 sealed operation types in seven services. Check exact account,
  installation, resource, operation, generation and lifetime in the common
  Rust predicate. Compile-fail tests reject substitution. Exercise three
  people with two, one and three libraries and withdraw one grant in isolation.
- [x] Check direct peer media and storage at their local owners. The direct peer
  media v2 reader verifies the hybrid-signed grant and channel on its first
  read. The sender checks withdrawal and expiry on subsequent reads.
- [x] Require explicit channel-bound host approval in linked-screen v5 for
  preview, app controls, desktop media and input. Clipboard, file and admin
  operations have no grant on this protocol. Desktop control can still use
  anything accessible through the displayed OS session.
- [x] Restrict the shared Iroh builder to X25519MLKEM768. Test successful QUIC
  and rejected classical-only peers in both directions. Preserve the pinned
  inner application TLS channel. Check the WASM build and API adapter.
- [x] Extend the native account module with an independent owner, device,
  installation and session. Check both ML-DSA-65 and Ed25519 signatures.
  A native-only root approves the first administrator. Delegated administrators
  can enroll a player without conferring administration or media access.
- [x] Use an age hybrid recovery archive and a separate high-entropy offline
  credential. Check root identity continuity, replacement of all members,
  opt-in named administrator recovery including two of three, and rejection
  of repeated, incomplete or unrelated approvals. No recovery by default
  through TV, browser, NAS or a remote operator.
- [x] Persist signed changes with redb transactions and encrypted records in
  the native account API. Reopen against a separately trusted head, import
  approved membership on a second installation and apply incremental signed
  revocation. Reject replay and competing branches in the serialized owner.
- [x] Encrypt desktop installation, account, peer and library records and Unix
  server keys with the shared AES-256-GCM vault. Test legacy import, mismatch,
  interrupted migration and tampering. No secret-bearing account API is
  exported to WASM.
- [x] Run Kani against the exact Rust grant predicate and TLC on the bounded
  enrollment, sharing, withdrawal and delayed delivery model. Require both
  in the server proof suite. Add native tests, WASM compilation and the
  in-memory authorization performance check to the CI lint dependency.
- [x] Exercise loopback media and control, measure the in-memory decision
  separately, and keep asymmetric work off the frame path.

## Consolidation and release acceptance

[Evidence for C108–C179](connect-evidence.md#release-acceptance)

- [x] Share the exact account enrollment and channel transcripts across
  Rust native and WASM. Keep roots, change signing and recovery native.
  Save a distinct browser member seed in the encrypted device journal before
  returning the public request. Require a paired installation match and the
  browser role in native review. Test restart, signed replay, conflicting
  checkpoints and device revocation over loopback.
- [x] Add a provisioned, read-only NAS mesh receiver that intersects independent
  account checkpoints with exact session, viewer and folder grants. Enforce
  the installation and device proofs on the channel, then recheck the local
  snapshot on admission and response reads. See [receiver conditions](#provisioned-nas-receiver).
- [x] Retire Apple's general-purpose GPUI WebKit host, including its script
  bridge. Present the native library tabs. Hand confirmed external services
  to the OS. Keep the client-boundary scanner unchanged and run it in Forge.
- [x] Reconcile all [45 Rust exclusions](connect-test-exclusions.md)
  and the proof suites against signed step logs. Twenty-one cases passed
  separate runs and 23 have documented exclusions. The gaming benchmark
  requires a third signed statement for each candidate. Check the test
  name, one completion and all 320 acknowledgements over five schedules.
- [x] Test the packaged Chromium and WebKit clients against a native ledger.
  Require independent browser stores, key continuity after locking,
  unrelated installation denial, replay refusal, revocation and no external
  requests during this operation. The test uses a simulated pairing decision.
- [x] Exercise a fresh viewer grant with the normal NAS router, an independent
  pin, a recovered browser journal and a new proof on each connection.
  The positive test uses a Rust client and a synthetic collection.
- [x] Rehearse replacement with a disposable encrypted account, a fresh
  installation and offline recovery. Preserve account identity, retire
  both old members and reject the old backup at the new checkpoint. A
  reference rolled back together with its backup cannot detect that rollback.
- [x] Combine pending network hints before the interface scan. Keep the
  two-second recovery limit for 64 notifications and require another fresh
  dial on a subsequent independent notification.
- [x] Exercise a provisioned desktop approver and a paired browser journal
  on the pinned consent channel. Require a decision for the pending
  transcript. Seal the signed change and independent checkpoint before
  confirmation. Recover interruptions immediately before and after commit.
  This test drives the native handler with disposable keys.
  On a provisioned desktop, open Settings, choose the linked device and
  select **Review browser**. Approval applies to the displayed request.
  Closing the review before approval cancels it. Browser membership alone
  gives no library, Remote or administrator permissions.
- [x] Exercise native personal screen admission using independent member
  and installation proofs under one head, a watched per-computer policy
  and the existing signed host choices. Test view-only denial of input and
  audio, and withdrawal even if the same policy immediately returns.
- [ ] Connect native consent UI and authenticated history exchange to the
  browser request and receipt. Enforce the same history on ordinary NAS
  sessions and all non-mesh entry points. Provision and rotate independent
  checkpoints before requiring them on existing installations.
- [ ] Remove the remaining personal Remote and portable recovery dependence
  on provider proofs while retaining independent native verification.
  Continue to deny guest desktop input. Qualify each client and host at the
  OS boundary before permitting any shared desktop control.
- [x] Implement Android StrongBox rotation under the journal lock. Check
  the logical revision and contents, file and directory sync ordering,
  version binding, interruption and failed writes with three JVM tests.
  The [Android hardware checks](connect-android-hardware.md) cover physical
  rotation and device replacement separately from web and Apple packages.
- [ ] Qualify Windows and Linux device protection and installed Apple products.
  Exercise ledger limits, compaction, policy rotation, active revocation,
  multi-library clients and physical replacement against retained backups.


- [x] Bind direct NAS sessions to the exact consumed login or approved
  signup, issuing authority and generation. Migration 0075 preserves matching
  records. It cannot promote an orphan, a viewer or an internal token. Check
  current enrollment for delegated parents, passkey returns, storage,
  viewer creation, response reads and the internal token writer. The router
  must match the admitted account or viewer and device even on a cached hit.
- [x] Offer **Remember this browser** without a provider. Derive separate
  nonextractable journal, grant, local media and preference keys from a
  browser-local key using HKDF-SHA-384. Preserve the encrypted device
  journal across lock. Recheck the saved library even with an outstanding
  invitation. Its owner still checks the session and returns the current
  user. Require a separate library grant. Block direct account
  invitations, onward library grants and publishing a Remote directory from
  this restricted profile. Keep temporary and personal profiles separate.
- [ ] Qualify end-to-end approval on a physical trusted device, automatic
  library return after an actual disconnection, and browser revocation at
  every issuer. The browser can request signed membership. Physical review and
  automatic use on all services are open. Browser storage can be cleared and
  same-origin scripts can use the key. Site data loss requires linking again.

- [x] Enforce the same NAS admission and streaming checks through migration
  0074 and the Connect lifetime predicate. Require the exact authenticated
  peer, live issuer and generation, the original viewer folder and a direct,
  unrevoked sponsor for delegated access. Reject future and overlong sessions.
  Retire the session on grant deletion, including before first viewer use.
- [x] Offer an explicit, memory-only Connect session without WebAuthn. Exercise
  the packaged Chromium player with an existing locked profile and no provider.
  Verify a fresh pairing code, no restoration or Remote authority, and the
  original profile after locking. Protect persistent profiles separately.
- [x] Use Secure Enclave wrapping when available for Apple Connect Keychain
  records. Exercise synthetic legacy reads, two fresh writes, slot binding,
  limits and tamper rejection on an M4. Type-check the app sources for iOS and tvOS.
  Require a dedicated StrongBox alias when the device advertises support.
  Check the reported security level on Android 12 and later.
- [x] Run five loopback process tests against the server built from this
  source. Verify a separate native approval for invitations requested over
  HTTP and over a live PQ channel. Test device enrollment with no passkey
  profile, native authentication, restore, peer restart, independent library
  identity and denial of administrator sharing. These tests use disposable
  local accounts. The initial server administrator uses a synthetic password.
- [x] Require separate signed Linux and Apple Forge evidence for the same
  revision in the release workflows, web signing and Apple package preparation.
  Check producer, workflow, logs and revision. Reject missing or partial records.
  The release command verifies all three statements before refusing
  publication if this section or the test inventory still has open blockers.
  A successful source status cannot substitute for device qualification.
- [ ] Require one verified account history at every service entry point,
  including legacy NAS logins. Require native approval for every browser
  enrollment. Keep guest desktop input disabled until a separate OS session
  can be enforced. Qualify biometrics and physical key custody.
- [ ] Run the actual replacement and recovery journey. Create an identity on
  iPhone, approve Duo, M4, Apple TV and headless NAS individually, reconnect
  without repeated prompts, grant three independent people selected libraries,
  deny private data, Remote and administration, revoke one grant, confirm
  unaffected playback, then restore the same identity on replacement hardware.
- [ ] Verify deployed transport, privacy and release signatures on each path.
  Provision protected workers and independent pins. Rehearse a signed rollout,
  migration and recovery against backups before any production upgrade.

## P0 · Map and enforce the boundaries

[Evidence for C187–C199](connect-evidence.md#service-boundaries)

- [x] Locate the existing interfaces and distinguish first-party receivers from
  external services. See the inventory below.
- [ ] Complete per-entry-point review across every platform, RPC, HTTP, browser
  bridge, persisted identity, recovery, relay, discovery and update path.
- [ ] Separate personal enrollment, restricted TV enrollment, guest library
  handoff, computer share, private-file grant and connectivity-only setup.
- [ ] Keep guest identity, history and grants independent. Restrict movie and
  music sharing to selected libraries. Revoking one leaves the rest intact.
- [ ] Require explicit authority to delegate. Check the parent at approval,
  redemption and use. Bound scope, identity, generation, lifetime and depth.
- [ ] Enforce independent host approval for screen, keyboard/mouse, clipboard,
  file access/transfer and administration. Refuse unimplemented operations.
- [ ] Require trusted native approval for browser Remote grants and administrator
  enrollment. Browser code, storage and exports must never receive a root seed.
- [ ] Exercise positive and negative paths over real connections, including
  restart, concurrent approval and withdrawal, stale replicas and clock changes.

## P1 · One kernel in mesh-connect

[Evidence for C204–C229](connect-evidence.md#shared-kernel)

- [ ] Extend the existing local account, installation, pinned device and
  recovery lifecycle. No second identity system, remote policy database,
  password, phone, email, platform account or third-party key custodian.
- [x] Use sealed Rust operations for owner, administrator, enrollment,
  revocation, browse, play, download, modify, Remote, files and network.
  Bind issuer, principal and endpoint, service, resource, time and live state.
- [ ] Use typed checks at every resource owner. Unknown policy must deny.
  Keep sensitive files owner-only by default and require explicit future types.
- [ ] Require hybrid X25519 + ML-KEM-768 on first-party Iroh/noq paths,
  direct and relayed. Check independent browser application protection.
- [ ] Qualify every relay and discovery deployment. Label external HTTPS,
  WebAuthn and Moonlight compatibility separately. No silent retry downgrade.
- [ ] Bind Ed25519 and ML-DSA-65 to account and device proofs, enrollment,
  library and computer grants, device/resource revocations, discovery and
  authenticated release manifests. Reject missing halves and substitutions.
- [ ] Use OS randomness, HKDF-SHA-384 for new derivations, AES-256-GCM or
  ChaCha20-Poly1305 sessions and identity-bound, authorization-aware reuse.
  Preserve established identity derivations until an explicit migration.
- [ ] Bind short codes to a verified device and intent with bounded attempts,
  single consumption, durable replay handling, expiry and explicit approval.
- [ ] Implement a versioned authenticated AES-256-GCM credential vault,
  independent of media. Protect wrapping keys separately, support optional
  platform hardware, clear secret buffers and use atomic durable replacement.
- [ ] Restore from trusted devices and offline hybrid-wrapped backups with
  ML-DSA or SLH-DSA signatures. Use Argon2id if offering passphrase recovery.
- [ ] Encrypt, sign and incrementally synchronize transactional account
  records. Reject stale or conflicting updates and revocation rollback.

## P2 · Verification, independence and product integration

[Evidence for C234–C246](connect-evidence.md#verification-and-integration)

- [ ] Check all invariants below with production-code proofs and bounded models.
  Run Kani and Verus, evaluate hax/Lean coverage, model messages with Tamarin
  or ProVerif and concurrent state with TLC. Record bounds and assumptions.
- [ ] Add parser fuzzing, property tests, compile failures, dependency
  integrity (cargo-deny and cargo-vet), mandatory CI and release checks.
- [ ] Retain optional legacy sign-in. Exercise fresh creation, enrollment,
  recovery and sensitive approvals with all platform passkey providers absent.
- [ ] Integrate Apple, Android, TV, desktop, WASM, NAS, Media and Remote.
  Preserve the native trust anchor even when downloaded browser code changes.
- [ ] Present **My device** and **Another person** separately. Under **Share
  access**, show movie and music libraries, computers and private files.
  Explain separate Remote approval without exposing keys, addresses or routes.
- [ ] Check replaceable self-hosted discovery and relays, direct-only and
  no-inbound-port use, operation without the public domain, no mandatory cloud,
  no public peer listing, unnecessary telemetry, leaked titles or LAN access.
  Review metadata in logs, discovery, traffic patterns and relay observations.

## P3 · Compatibility and release

[Evidence for C253–C263](connect-evidence.md#compatibility-and-release)

- [ ] Migrate valid accounts and preserve explicit grants, pins, pending
  receipts, revocations and recovery IDs. Test interruption, rollback, backup
  restore and mixed versions. Never infer owner or broader rights during import.
- [ ] Benchmark on x86-64 and ARM64. Require cached decisions below 1 ms,
  zero external identity round trips, cloud accounts, classical fallbacks,
  asymmetric operations per video frame and implicit cross-service grants.
  These are targets. Measure handshake, reconnect and steady-state playback.
- [ ] Keep persistent QUIC streams, bounded revocation-aware caches, local
  storage and incremental sync. Avoid redundant crypto, serialization and
  per-packet DB queries. Recheck stream withdrawal before removing any check.
- [ ] Qualify source, binaries, dependencies, licenses and deployed negotiated
  algorithms. Require complete matching proof and performance receipts.

## Provisioned NAS receiver

The configured mesh listener requires signed membership by default.
Provision the private `membership` directory beside the configured seed
or specify the absolute directory below. Missing files prevent startup.
On a previously unprovisioned installation, `compatibility_only: true`
in the mesh JSON explicitly selects the existing migration service. It
cannot coexist with provisioning or follow adoption. Signed activation
leaves a durable marker in both the seed and data directories. A surviving
marker prevents reverting to the compatibility service by dropping the
mesh configuration. Do not remove these markers.

An unadopted standalone server can still use the existing HTTP service.
The new listener denies clients that lack the first-record proof. Keep
production unchanged until the client and entitlement migration is tested.

1. A trusted native administrator verifies the person and paired installation,
   approves the browser request and commits the change. The desktop reviewer
   requires prior installation via `provision_browser_approver` with an
   independently verified checkpoint and a local administrator member.
   Select the paired installation on both sides. The encrypted decision
   journal can finish a previously confirmed transition after interruption.
   A sealed delivery file is a pending local change. It cannot activate
   access at the NAS. Retain the resulting checkpoint independently. The remembered WASM client requests membership
   for an exact server identity and account ID using the existing NAS
   installation and an independent member key. Never derive trust from
   either browser-supplied ID. Export only the public `Ledger::history` over
   an authorized channel. The browser never receives the administrator key.
2. The operator provisions an absolute private `BLUEFIN_CONNECT_RECEIVER_DIR`
   outside database backup and restore. Its `members.json` is the serialized
   `Policy` in [the NAS adapter](../../crates/ferrofin-api/src/handlers/bluefin_mesh_membership.rs).
   Bind the server identity, authority ID, generation, at most 24 hours of
   validity and one history per pinned account. List every approved device,
   session ID, library user, viewer and folder. Protect this metadata.
   Provision `current.sha256` as the 32 raw bytes of the independently
   approved policy digest. Require private regular files, mode 0600 on Unix,
   in a directory with no untrusted writers. Never compute trust from a
   candidate backup, a browser request or the mesh peer.
3. At startup the receiver replays every change and compares the exact head
   and sequence. The first incoming record must be a channel-bound
   `SessionProof`. For a listed browser installation the receiver first
   supplies the current head and binding inside pinned TLS. The Rust client
   checks the expected account and exporter before signing and waits for
   confirmation. A new channel needs a new proof, including on reconnect.
   A matching membership alone grants nothing. Unapproved installations
   cannot request a directory of accounts or a membership challenge.
   The browser skips the optional LAN signaling path in this mode.
4. Use the exclusive mesh listener. A separate compatibility Iroh listener,
   desktop host or relay admission callout conflicts with this mode. The
   server does not start standalone peer service, local control or LAN
   discovery responders here. After startup, HTTP and HTTPS expose only
   liveness and readiness probes. The protected router stays on the mesh.
   Membership does not admit storage, passkey restoration, account enrollment,
   Remote or a session without its matching local library grant.
5. Stage the new private `members.json` first, then atomically replace
   the independent digest. The monitor polls every 200 ms and requires
   confirmation within one second. It replays changed signed histories
   through the exact old and new heads. The receiver can reuse a verified
   account only at the identical checkpoint with the same SHA-256 digest
   of the entire serialized public history, including signatures. It checks
   every binding again. The update can remove bindings or accounts.
   It cannot add a binding, change its viewer or folder, extend the lease
   or introduce a competing branch. Removed sessions lose their authority
   even when idle or blocked. Unchanged bindings can continue. An invalid
   replacement, a missing pin or a stale monitor retires the receiver.
6. On first activation, the receiver records the verified policy digest in
   `.bluefin-membership-head` beside the installation seed. It durably
   updates that file before serving a narrower policy. Keep installation
   custody separate from policy and database backups. Restoring a formerly
   valid policy and matching digest must fail against the surviving head.
   Missing custody after adoption, a partial write or conflicting heads
   require trusted reconciliation. Stop the listener and verify current
   account heads and exact grants independently before provisioning a
   replacement digest in both stores. Follow the same procedure for a
   broader grant or renewal. Never derive a replacement from the restored
   files alone. Never delete adoption markers to reactivate a server.

This assumes trusted startup configuration, private directories, a current
clock at activation and an independent pin. Restoring the external custody
state along with the database is outside this guarantee. Installed native
approval, independent pin distribution, TV, personal Remote, storage and
ordinary account migration require separate qualification.

## Replacing all installations

On a verified native installation, provide `Ledger::restore` a fresh vault
key and installation, a new ledger path, a trusted checkpoint, public
signed history, the offline archive and the separate recovery credential.
The native host must validate the reference head independently, serialize
replacement with other changes and protect the replacement wrapping key.
The method checks the history, issues a new root-approved administrator
and writes a fresh encrypted ledger. It never overwrites the old ledger.
Reopen the new vault, independently advance the reference head and retire
old receiver policies before declaring recovery complete. Enrollment alone
does not restore library, storage or Remote permission. Retain valid grants
for explicit reauthorization and preserve backups through verification.
The disconnected old copy still works with a stale pin. Recovery beyond
the supported history and membership limits needs a separate migration.

## Migration and operational limits

**Upgrade both ends together.** Direct peer media uses version 2 and linked
screens use version 5. Earlier peers cannot use those channels. Re-pairing
does not authorize media. Reissue any previous automatic share explicitly.
The server retires automatic handoffs and global resource defaults. Valid
explicit shares remain subject to live parent checks and expiry. A NAS grant
now records one collection. See [the folder selection procedure](standalone-device-links.md#first-sign-in-for-a-headless-library).
For active schema 71 shares use the
[reviewed roster procedure](standalone-device-links.md#keep-a-known-household-connected-during-the-schema-71-upgrade).
Review the entire roster before cutover. Preserve only the exact eligible
set, isolate owner aliases and keep existing parent and expiry checks.
A missing required review stops migration. A broader past policy does
not authorize future folders. The local
journal supports one active selection per sponsor and peer. Multi-library
selection on all client surfaces remains open.

For new handoffs, [migration 0076](../../crates/ferrofin-db/migrations/0076_bluefin_friend_access.sql)
allows an explicitly approved Friend to introduce a read-only viewer of
the same collection. The viewer cannot delegate again. Withdrawing the
Friend grant ends the child’s access. [Migration 0077](../../crates/ferrofin-db/migrations/0077_bluefin_reviewed_shares.sql)
preserves the reviewed roster as fixed scopes and excludes those grants
from Friend sponsorship. The signed receiver still requires its own
read-only binding. See [the delegation evidence](connect-evidence.md#service-boundaries).

Back up the identity records and wrapping keys before the upgrade. Keep the
copies separate, private and recoverable. Test restore before discarding any
old backup. An old executable cannot read the new encrypted records. Restoring
an older snapshot could discard later withdrawals. Reconcile revocations
against an independently trusted checkpoint before enabling restored access.

- The desktop migrator uses a pending key identifier and then commits
  `vault.id`. On Windows the wrapping key uses DPAPI in the user's local app
  data. Other desktops use `Bluefin/ConnectKeys` under the XDG data directory
  or the user's local share directory. Vega uses `/data/bluefin-connect-keys`.
- Unix servers seal the configured seed in place on first successful open.
  Set `BLUEFIN_CONNECT_KEY_DIR` to a separate, persistent, service-owned
  0700 directory before migration for isolation from the identity volume.
  The default stores a 0600 `.bf-key` sibling. A copy of both can decrypt
  the identity. Back up any `.bf-pending` file during interrupted migration
  and allow the same installation to finish before changing key location.
- The native account API keeps only this device's member key and signed
  history in its ledger. It requires an existing installation key, a private
  parent directory, an independent wrapping key and a trusted checkpoint.
  The user must preserve the archive and credential separately. **Losing
  every valid recovery method may permanently lock you out.** Protect the
  public account pin and current signed history as well. Offline recovery
  cannot establish which replicated head is current on its own.
- The ledger is a native integration API. Existing platform logins and NAS
  sessions do not yet universally require it. Local biometric/PIN confirmation,
  approved recovery export, trusted checkpoint persistence and delivery of
  changes to all devices remain integration work. Browser sessions can pair
  without a passkey and remember approved links in a separate local profile.
  Personal browser Remote and portable profile recovery still use provider
  proofs. The native personal channel requires signed membership and a
  trusted live policy publisher. Product clients must explicitly select it.
  There is no protocol fallback. Restricted browsers cannot request it.
  A browser click cannot provide independent native verification.
  Partitioned endpoints cannot promise instant revocation.
- The Apple installation migrates on read after a round trip. Other Connect
  Keychain items upgrade on write. Hardware-sealed values need the same
  device to open. Keep a separate recovery mechanism before migrating.
  Devices without an enclave retain local Keychain protection. Existing
  Android journals on StrongBox-capable devices rotate on authenticated
  read. The v2 envelope uses independent authenticated context. The previous
  alias is deleted only after the replacement has been reopened, authenticated
  and synchronized. Older builds cannot open v2. Rehearse migration and
  independent account recovery before deploying. An unavailable hardware
  key must stop access without replacing it or creating a software fallback.
- Current bounds are 1,024 distinct membership entries, 16,384 changes per
  ledger and up to eight named recovery administrators. Secure history
  compaction and policy rotation at those bounds need qualification.

## First-party cryptographic coverage and release gates

| Surface | Enforced or exercised here | Evidence still required |
| --- | --- | --- |
| Direct Iroh | Shared builder requires X25519MLKEM768, pinned inner channel and authenticated peer | Capture negotiation on every installed platform and after network changes |
| Relayed Iroh | Strict application handshake on configured public relays with disposable endpoints, same-channel network change and late registration | Deployed relay and private relay interoperability, metadata and downgrade review |
| Account | Signed native history, separate NAS enrollment evidence | Require the same signed history for all protected native, browser and compatibility operations |
| Device enrollment | Peer-bound approvals, receipts, fresh native decisions on covered NAS mutations | All client entry points, restricted TV roles, ownership changes and lost-device handling |
| Discovery | Discovery and routes confer no access | Verify hybrid authenticity, no private enumeration, logs, library titles or telemetry |
| Browser | Local AES-256-GCM custody, Connect library grant and peer channels | Qualify application-layer PQ on all paths and independently trusted code delivery |
| HTTPS | Conventional website and compatibility origins remain separate | Enforce and measure hybrid negotiation on all first-party endpoints |
| Libraries | Exact viewer, scope, current generation and live parent for delegated NAS access | Three independent people, multiple libraries on each client, concurrent playback and withdrawal |
| Remote | Personal proof, exact device pins, signed host grants and separate input gate | Verify every host and adapter, host revocation and restricted guest OS environments |
| Recovery | Native signed replacement history and bounded trustee model | Hardware replacement, conflicting replicas, rollback and independent checkpoints |
| Updates | Hybrid manifests and separate signed producer evidence | Verify final binaries, publisher pins, installation, rollback and external storefront boundaries |
| Credential storage | Encrypted records, optional Apple hardware wrapping, Android versioned StrongBox rotation | Physical biometrics, installed key rotation, TPM and unattended server restart |

Outside the provisioned profile the NAS enrollment view trusts the server database and its clock. It
checks the account, installation, grant and issuing authority against local
records. It cannot establish that a whole database snapshot is the latest
history. A missing binding denies access. Require a fresh approved enrollment
instead of editing an old record. Compatibility HTTP retains its own
authentication and must never accept internal Connect tokens. Native approval
covers the listed sensitive mutations. Moving every protected legacy path
onto the native ledger remains a release blocker.

The compiled-server qualification records single loopback samples in
microseconds for the approved enrollment RPC, process restart through the
first identity read, direct reconnect, a request on the open channel, and
revocation through rejection on that same channel. These are diagnostic
samples. Before rollout, collect distributions for first and repeated direct
and relayed connections, end-to-end approval including user interaction,
vault and ledger loading, actual NAS browsing, playback startup and throughput,
Remote input to display, active withdrawal, CPU, memory, battery and network
use. Test private infrastructure with public discovery and relay services
disabled. Keep endpoint details, account IDs and traces out of public reports.

## Verification record

The [revision record](connect-evidence.md#signed-source-checks) distinguishes
the six compiled-server tests, both browser engines, platform checks and
timing evidence from the earlier samples below. The verifier checks the
ignored-test inventory separately from every open checklist entry.

- `cargo test --locked -p mesh-connect --features native-account,mesh-protocols,update-host --lib --test update_host -- --test-threads=1`
  reproduces the Linux `connect` test selection.
  Use the same locked crate with `browser,mesh-protocols` and the
  `wasm32-unknown-unknown` target to check browser compilation.
- [Forge CI](../../gates/connect/README.md) verifies the source revision,
  migration, scoped NAS behavior, typed authority and native release tests.
  Keep the signed local evidence private. A GitHub status can point to its
  statement digest.
- `gates/connect/verify.py` checks the Rust grant, trust, NAS lifetime and
  receiver predicates. The original four harnesses have six, five, three
  and three Kani reachability conditions. The read-only library predicate
  adds three for 20 total. The receiver proof assumes an authenticated peer
  and a trusted database lookup. SQL, middleware and process tests exercise
  those assumptions separately. At `3713a1ba2`, the signed Linux logs contain
  23 rejected variants for Connect, 19 for Remote and 34 for Screen. Their
  sum is 76. Playback was a separate run. Four additional read-only receiver
  variants brought the breakdown to 27, 19 and 34 (80 total) at
  `fa79e035b`. Two additional Kani harnesses cover listener selection and
  non-expanding lease updates. Their six reachability checks bring the
  total to 26. A third bounded model explores 956 distinct states for
  approval, staged publication, restore, expiry and two successive
  withdrawals. It assumes trusted signatures, monotonic time and an
  independent pin. It rejects seven mutations. At `d52464241` the signed
  steps rejected 39 Connect, 19 Remote and 52 Screen variants (110 total).
  The [verifier](../../gates/connect/release.py) checks the count for each
  source in each suite. These checks do not model
  the file system, OS, scheduling fairness or full protocol implementation.
  These counts measure specific counterexamples. The recovery model
  explored 5,696 distinct states with two replacement candidates, two of
  three trustees, a serialized head and delayed proofs. The first TLA+ model
  explored 7,056 distinct states across two independently revocable libraries. It checks
  that delayed delivery cannot restore withdrawn access and withdrawing one
  library preserves other live streams. It abstracts cryptography and local consent. It does
  not model the operating system, an actual distributed ledger or the full UI.
  The existing screen, playback and Remote verification suites ran separately.
- In an earlier development run on x86-64, the optimized `gates/connect/bench.rs` run
  measured 27 ns median and 28 ns p99 over 100,000 in-memory decisions including
  25,000 revoked cases. This excludes lookup, network, signature and storage.
  A separate local protected video fixture delivered 600 synthetic 720p frames
  and 60 reverse inputs in about 10 seconds (59.97 frames/s). These measurements
  cannot predict physical devices, real capture or relayed networks.
- The earlier Linux baseline ran 210 Connect unit tests, 169 selected NAS/API tests,
  513 GPUI tests, 180 universal desktop tests, four endpoint tests and six
  migration checks successfully. The Android test runner passed 57 tests for
  handoff, music and link coordination. The Android ARM64 Rust/JNI adapter
  and both WASM builds compiled. Ignored or filtered tests are excluded.
- During consolidation, 175 selected API tests, seven migration checks, 513
  GPUI tests, 180 desktop tests and 584 Android JVM tests passed. The Android
  ARM64 JNI and WASM checks passed. The M4 exercised only synthetic credentials.
  No physical Android, iPhone, TV or NAS installation is certified by these runs.
- The approval return fixture races two HTTP requests against the single
  production delivery permit, then retries after durable acknowledgement.
  Independent fixtures share the single permit in turn. A dedicated Forge
  step repeats relay recovery with three threads and the original two-second
  deadline. This is local concurrency evidence only.
- The Apple game-file adapter now accepts a UIKit view. The unchanged
  client-boundary scanner now passes the native Apple host. Device testing
  of playback, native navigation, external handoff and TV remains open.

## Receiver and custody inventory

| Boundary | Existing implementation and acceptance check |
| --- | --- |
| Accounts | `account.rs`, `account/mesh_native*.rs`, `bluefin_mesh_accounts.rs`, `bluefin_mesh_device_enrollment.rs` and `bluefin_mesh_revocation.rs` handle exact intent, one-use receipt, retry, session and retirement. Check the authenticated key and live account independently. |
| Identity | `native/identity.rs` creates ML-DSA keys and derives stable Iroh keys. `native/installation.rs` owns endpoint lifetime. `bluefin-iroh-server/src/identity.rs` leases a separate private endpoint file. Preserve pins. |
| Pairing | `device_link.rs`, `device_link_journal.rs`, `approval_request.rs`, approval return and recovery own nonce, confirmation and restart. A route or QR cannot mint an owner. |
| Library | `account/device_access.rs`, `account/library_link.rs`, `bluefin_mesh_device_access.rs`, `bluefin_mesh_viewer.rs`, `mesh_transport.rs`, stream authorization and managed storage handle different decisions. Check every operation at the NAS, including existing sessions. |
| Transport | `native/tls.rs` is shared with `browser.rs`. Keep pinned inner validation separate from outer QUIC and ordinary HTTPS. Check direct HTTP adapters, probes, relay admission, LAN, RTC and directory policy too. |
| Remote | `watch.rs` receives linked-screen traffic. `web_device_links/remote.rs` manages host lifetime. `remote/permissions.rs` limits outgoing desktop gestures. External Moonlight/Sunshine host policy is outside this repository. |
| Compatibility | `bluefin_passkeys.rs`, `desktop_passkey.rs`, mobile platform stores and browser profiles have different guarantees. Ordinary built-in key setup is documented in [the account guide](../../crates/mesh-connect/NATIVE_ACCOUNT.md). |

## Invariants and threat model

[Evidence for C500–C511](connect-evidence.md#invariants)

- [ ] Connectivity alone confers no resource authorization.
- [ ] Media never authorizes Remote.
- [ ] Sharing never transfers ownership.
- [ ] A device cannot approve its own enrollment.
- [ ] Delegation cannot increase authority.
- [ ] Revoked credentials cannot start a new authorized session.
- [ ] Expired credentials cannot be reused.
- [ ] A relay cannot read protected application data.
- [ ] A pairing code cannot independently establish ownership.
- [ ] A compromised media client cannot obtain administration.
- [ ] A cryptographic downgrade cannot silently succeed.
- [ ] A browser session cannot retrieve root private keys.

Assume trusted owner state, clock, native code and local consent, protected
key custody, correct primitives, OS entropy, compiler and hardware. Treat
peers, relays, browser code and replicated hints as untrusted. A symbolic
model assumes specific primitives secure against the modeled adversary.
It cannot establish post-quantum hardness, implementation safety, traffic
anonymity or delivery of a revocation to a partitioned owner.

## Integration order and upstream qualification

1. Retain Iroh 1.7, noq, rustls and private iroh-relay support.
2. Compare existing RustCrypto and AWS-LC with libcrux, mlkem-native and
   mldsa-native for assurance, portability, license and measured performance.
3. Extend the existing identity and signed records while preserving pins.
4. Evaluate embedded Cedar with differential checks against typed decisions.
   Study Biscuit attenuation without importing a classical-only token format.
   Compare OpenFGA, SpiceDB and Polar semantics without a network dependency.
5. Qualify age hybrid support, secrecy, zeroize, getrandom, optional keyring,
   Argon2id, redb/OMDB and AES-GCM-SIV for backup, custody and persistence.
6. Exercise enrollment, restore, notifications and migration. Evaluate
   iroh-gossip, iroh-docs, iroh-blobs, bao-tree and pkarr as data carriers only.
7. Prove bounded transitions, implementation predicates and protocol properties.
8. Check Media and Remote owners independently.
9. Verify native and WASM bindings on their supported platforms.
10. Gate releases on measurements and fresh evidence. Keep the foundation
    reusable without requiring an Omnidia installation.

## Device-bound account acceptance checklist

[Evidence for C541–C570](connect-evidence.md#device-bound-accounts)

- [ ] Give the person a persistent hybrid account ID independent of devices.
  Generate independent device and installation keys. Authenticate each session
  with fresh exporter-bound proof. Never use a serial, MAC address, device
  label, OS login, fingerprint or display name as authentication.
- [ ] Create or connect an identity with no username, email, password or
  external account. Permit duplicate display names. Explain that loss of
  every trusted recovery method can mean permanent loss of access.
- [ ] Gate key use with local authentication where available. Qualify Apple
  Face ID, Touch ID, Keychain and Secure Enclave, [Android local
  authentication](connect-android-hardware.md), Windows Hello and TPM, Linux local auth and TPM,
  private TV storage and NAS vaults. Use protected wrapping keys when needed.
- [ ] Use QR, short codes, discovery and nearby routes only to initiate pairing.
  Confirm the exact device on a trusted device. Resume saved approvals after
  closure or disconnection. TV, NAS and PWA need trusted-device approval.
- [ ] Keep browsing and playback prompt-free inside authorized sessions.
  Reauthenticate devices on reconnect. Require fresh owner verification to
  share, elevated approval for computer control and administrator revocation,
  strong local verification for recovery export and independent administrator
  approval or recovery for ownership changes.
- [ ] Test independent grants to three people for movie, music and TV libraries
  with different selections. Exclude private photos, files, desktop, NAS and
  account administration from the library workflow. Provide a device list
  with explicit personal, server, player and revoked status.
- [ ] Enforce signed withdrawal on new and open sessions at each receiver.
  Bound offline authorization. Fail closed on sensitive operations without
  fresh authority. Keep account root and other devices' secrets off clients.
- [ ] Recover after replacing every device, using an offline high-entropy
  credential or an independently trusted administrator. Support opt-in
  threshold approval such as two of three. No TV, NAS or vendor reset power.
- [x] Prove that enrollment grants no implicit administration, a relay cannot
  impersonate a peer, players cannot recover the root, and concurrent changes
  and synchronization cannot expand authorization. Run proof checks in CI.
  This sign-off covers the bounded models described in the
  [CI evidence](connect-evidence.md#bounded-account-proofs). Device custody,
  production integration and recovery require their own evidence.
