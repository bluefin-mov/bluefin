# Connect qualification evidence for `d52464241`

**Publication remains blocked.** The three required Forge statements cover
`d52464241c125532d3ada06d68c2ae6055788cab`. They establish source results
for this revision. None of the 55 criteria open at the start of this review
has evidence for every part. The [security checklist](connect-security.md)
retains the full requirements. The IDs below follow the
[original work queue](connect-work.md) in checklist order, independent of
current line numbers.

## Signed source checks

Use the [protected verification procedure](../../gates/connect/README.md#mandatory-release-check)
with the exact revision and independent producer and workflow pins. In each
verified statement, match `revision` to the commit and tree, then inspect
the named step. The rows use Rust test names without module prefixes.
Read linked sources at the reviewed revision. For example, this command
locates the compiled receiver test in that tree.

```sh
git grep -nF actual_binary_receiver_isolates_public_http_and_retires_idle_browser d52464241 -- '*.rs'
```

Keep signed statements, pins, logs and device records private.
A later revision needs new statements.

| Workflow and step | Observed result | Limit |
| --- | --- | --- |
| [Linux Connect][linux] · `connect`, `peer-paths`, `types` | 237 library tests, two update-host tests and 69 peer-path tests passed. Three compile-fail examples rejected misuse of media payloads and typed permits. | The peer and unit suites skip some live and timing cases. |
| Linux · `scoped-library`, `migration`, `server-process` | 187 selected API tests, seven folder and enrollment migration tests, six migration integrity checks and [six compiled-server cases][process] passed. | Disposable accounts, databases and loopback connections. The first server administrator used a synthetic password. |
| Linux · `browser`, `packaged-browser`, `client-boundaries` | 26 page tests passed. Chromium and WebKit exercised [packaged membership][browser-test] with credential providers disabled. The Apple, Android and universal boundary scans passed. | The [native fixture][review] accepts the first installation as paired. It receives requests through a local pipe. The browsers used locally served assets. |
| Linux · [platforms][platforms] | 552 GPUI, 186 universal and 611 Android JVM tests passed. The workflow checked WASM, portable Apple Rust and Android ARM64 Rust. | The signed JVM output gives a suite total. Individual rotation cases are identified in [test source][rotation], without a physical Keystore result. |
| [Apple Connect][apple] · `credentials`, `mobile`, `recovery` | Secure Enclave wrapping of disposable records passed on Apple Silicon. iOS and tvOS sources type-checked. [Saved-request recovery][apple-retry] tested retries and cancellation. | No signed mobile install, biometric ceremony or account replacement was exercised by these steps. |
| Linux and Apple · [authorization][bench] | Each timed 100,000 in-memory decisions with 25,000 revoked. The x86-64 p99 was 47 ns and the ARM64 p99 was 42 ns. | This measures `Grant::permit` with already available inputs. It excludes lookup, signature verification, storage, transport and display. |
| [Linux game timing][latency] · `room` | `native::rooms::tests::game_room_loopback_latency` passed once. Five schedules each acknowledged 64 inputs. The five measurement stages describe the same 320 inputs. | Synthetic loopback excludes controller and display latency. |

The [inventory][exclusions] accounts for 45 ignored tests across the Linux
steps. It classifies 21 for separate replay, 23 as exclusions and one for
measurement. The [release verifier][release] found zero inventory blockers.
It accepted all three source statements and refused publication.
`require_qualification` checks both the release section and open boxes
anywhere in the checklist. Separate negative checks rejected a missing receipt, a
shared Linux and Apple producer and a changed workflow pin.

The separate qualification record reports successful configured-relay
trials, a 600-frame synthetic video run with 60 reverse controls and
concurrent server and game loopback runs. These supplement the three
required statements. The game trials address the earlier outstanding
loopback measurement in C256. Physical playback and display timing
remain open. The additional owner, settings and Sing runs reused a
launcher from `c7feb2d91` and cannot qualify a new binary.

## Proof scope

| Linux step | Checked properties | Boundaries |
| --- | --- | --- |
| [connect-proof][connect-proof] | Seven [Kani harnesses][kani] reached 26 cover conditions. The suite rejected 19 changes to [grant and session predicates][grant], five to [trust predicates][trust] and 15 to the three models. | The caller supplies the authenticated subject, owner, time and current record. `exact_trust` combines verification results. It does not verify the signature algorithms. |
| [remote-proof][remote-proof] | 11 Kani harnesses reached 42 cover conditions. Verus checked the production lifetime calculation. The suite rejected 19 mutations. | Session identity, serialized ownership, clock sampling and the connection to the actual display and socket remain caller obligations. |
| [screen-proof][screen-proof] | 22 Kani harnesses reached 116 cover conditions. The suite rejected 52 mutations across screen state, linked grants and the control protocol. | The proofs take transport identities, OS permissions and actual input dispatch as external inputs or effects. |

The 110 rejected mutations check specific assertions. Matching an archived
source file does not mean Kani analyzed every function in it.

- [Connect][model] explored 7,056 states. `Safe` and `Independent` cover
  two libraries, at most two withdrawals per library and delayed delivery.
  Approval is an abstract action.
- [Membership][members-model] explored 5,696 states. `Current` covers two
  replacement candidates, two of three trustees, one revocation and one
  recovery under a serialized head.
- [Receiver][receiver-model] explored 956 states. `Safe` covers a staged
  approval, two successive withdrawals, a competing image, restore and
  expiry at two ticks. Signatures and independent pin custody are assumed.

## Release acceptance

| ID | Evidence in this revision | Still required |
| --- | --- | --- |
| C108 | [Desktop consent][consent] · `platforms` passed `native_review_requires_provisioning_and_seals_a_reopenable_checkpoint`. The [UI][consent-ui] can accept or cancel a pending request. The handler seals a local delivery file. The desktop [exports `provision_browser_approver`][provision] without a product caller at this revision. | Provision the first trusted reviewer, verify the user locally, deliver and acknowledge signed history at each receiver, rotate independent checkpoints and require them on ordinary NAS and non-mesh sessions. |
| C112 | [Personal channel][personal] · `connect` passed `personal_screen_requires_both_members_an_exact_live_grant_and_host_choice`. Only the test in [watch.rs][watch] calls `personal_channel`. The [web profile][web-vault] still uses a passkey for personal Remote and portable recovery. | Connect the native policy publisher and clients, replace both provider dependencies with native verification and qualify host OS isolation. Keep guest input disabled. |
| C119 | [Android rotation][android] · `platforms` ran JVM tests. Apple `credentials` exercised [hardware wrapping][apple-keys]. [Ledger][ledger] and [authority][authority] cap history at 16,384 changes and membership at 1,024 entries. | Exercise hardware failure and replacement, desktop protection, installed Apple apps, both limits, compaction, policy rotation, active withdrawal and multiple libraries against retained backups. |
| C138 | [Browser request][browser-test] · `packaged-browser` verified lock and return, role, replay and revocation in both engines. `scoped-library` passed `mesh_signed_browser_reopens_only_its_approved_viewer` with a Rust client. | Complete trusted-device approval and receipt delivery on hardware, cut the browser network, verify automatic return to the selected library and withdraw access at each issuer. |
| C170 | [Listener selection][grant] · The `receiver_activation` harness and the `server-process` test `actual_binary_receiver_isolates_public_http_and_retires_idle_browser` cover an adopted [receiver][receiver]. Unadopted standalone and compatibility modes remain. | Require the same verified history and native browser approval on all paths, including legacy login. Verify biometric key custody and enforce guest input denial until OS isolation is available. |
| C174 | [Ledger restore][ledger] · `connect` passed `replace_every_device_from_a_pinned_backup_without_restoring_authority` and [three-person grant selection][three] in separate fixtures. | Run the complete iPhone, Duo, M4, Apple TV and headless NAS journey. Record individual approvals, prompt-free reconnect, concurrent playback, negative access checks, selective withdrawal and same-account hardware replacement. |
| C179 | [Release policy][manifest] · `connect` passed `independent_pin_exact_payload_and_both_signatures_are_required`. `privacy` scanned source and local-ref metadata. The three statements cover CI producers. | Provision protected release workers and independent deployed pins. Verify negotiated transport, privacy and artifact signatures on each path. Rehearse signed upgrade, migration and recovery on retained backups. |

## Service boundaries

| ID | Evidence in this revision | Still required |
| --- | --- | --- |
| C187 | [Server listeners][server] · `client-boundaries` checked three native clients. `scoped-library` passed `mesh_router_binds_the_effective_principal_and_device_to_the_admitted_origin`. | Map each platform, RPC, HTTP route, bridge, store, recovery, relay, discovery and update handler to its actual authorization check and rejection test, including restored state. |
| C189 | [Membership roles][membership] · `connect` passed `explicit_groups_routes_and_codes_do_not_create_pairing_or_resource_grants`. `peer-paths` passed `device_request_image_is_not_a_grant_and_mixed_codes_are_ambiguous`. | Exercise separate personal, restricted TV, guest, computer, private-file and connectivity-only flows. Verify that each exposes only its intended choices and rights. |
| C191 | [Viewer isolation][viewer] · `scoped-library` passed `mesh_device_access_reviewed_alias_reopens_as_a_private_viewer` and `mesh_device_access_exact_collection_survives_restart_and_cannot_expand`. [Connect][model] checks independent withdrawal. | Exercise independent guest histories and multiple selected libraries on each client. Withdraw one selection during concurrent playback and check all remaining streams and histories. |
| C193 | [Approval and redemption][access] recheck the parent in writer transactions. [Friend sponsorship][friend] and [live sessions][reviewed] limit the child to the same folder and one read-only level. `scoped-library` passed `mesh_device_access_friend_can_only_introduce_one_read_only_level`. | Check every delegating issuer through approval, redemption and use while the parent changes or expires. Show that restored and synchronized grants preserve identity, generation, scope, lifetime and depth. |
| C195 | [Screen lease][personal] · `connect` passed `remote_approval_requires_the_exact_host_channel_and_choice` and `remote_rights_do_not_inherit_other_actions`. `native::bounded_view_only` covers a view-only grant. | Verify separate decisions and refusals on each actual host adapter for display, input, clipboard, file operations and administration. Check what OS access an approved input session permits. |
| C197 | [Operation review][operation] · `connect` passed `browser_needs_a_fresh_admin_signature_for_the_exact_live_grant`. [Native enrollment][authority] restricts adding administrators to the root. | Require independent native confirmation on every browser Remote and administrator path. Review all bridges, storage and exports for root material, including recovery. |
| C199 | [Process suite][process] exercised restart and withdrawal. `scoped-library` passed `mesh_device_approval_concurrent_attempts_issue_exactly_one_session` and `media_stream_auth_denies_clock_rollback_and_overlong_sessions_at_both_boundaries`. | Combine concurrent approval and withdrawal over real connections with stale replicas, independent clock changes and restarts. Check both continued authorized service and rejection of stale work. |

## Shared kernel

| ID | Evidence in this revision | Still required |
| --- | --- | --- |
| C204 | [Ledger creation][ledger] reuses the installation and generates distinct member and root keys. `server-process` passed `actual_binary_device_approval_enrolls_and_recovers_without_passkey_profile` for an existing account. | Carry the same local identity through first administrator setup, profile transfer, recovery and personal Remote without a second identity store or any required external credential. |
| C210 | [Typed permits][grant] · `connect` passed `operation_tags_are_closed_and_every_cross_operation_combination_denies`. `types` rejected media as Remote view and view as input. `pinned_library` checks a restricted binding. | Trace every service owner, including storage, network and private files, to a typed decision at use. Test missing policy and owner-only defaults for sensitive resources. |
| C212 | [QUIC builder][quic] · `connect` passed `quic_rejects_classical_only_in_both_directions`. [Browser TLS][browser-tls] calls [`check_negotiated`][tls] on the inner channel, requiring X25519MLKEM768 and rejecting resumed handshakes. The separate relay trial used a disposable listener. | Record the negotiated hybrid group for each first-party direct and relayed path and independently verify the browser application channel, including reconnects. The packaged membership fixture does not dial that channel. |
| C214 | [Route policy][forward] · `peer-paths` passed `wrong_pin_wrong_service_and_unapproved_relay_never_release_application_channel`. `connect` passed `web_clients_offer_hybrid_first_without_weakening_connect`. | Qualify each deployed resolver and relay, including private infrastructure. Document external HTTPS, WebAuthn and Moonlight boundaries and observe retry behavior under failure. |
| C216 | [Identity][identity] and [release manifest][manifest] · `connect` passed `both_pinned_keys_are_required_for_one_message` and `independent_pin_exact_payload_and_both_signatures_are_required`. [Bonjour TXT][discovery] supplies hints checked against existing pins. | Bind both signatures to discovery and verify missing halves and substitutions for every proof, grant, withdrawal and manifest consumer. A matching discovery pin alone does not sign the advertisement. |
| C219 | [Vault][vault] uses OS entropy and HKDF-SHA-384. [Inner TLS][tls] requires AES-256-GCM. [Stable identity][identity] retains its v1 HKDF-SHA-256 derivation. `connect` passed `cancelled_response_and_retired_generation_cannot_reenter_the_pool`. | Inventory new versus preserved derivations, platform randomness, session ciphers and resumption keys. Confirm every reused connection still matches the authorized identity and current generation. |
| C222 | [Manual lookup][manual] · `connect` passed `disclosure_requires_durability_and_a_fresh_proof_inside_pinned_tls`. `scoped-library` passed `connect_offer_lookups_are_bounded_and_do_not_turn_a_miss_into_a_grant` and `mesh_device_approval_receipt_replay_requires_the_exact_request_and_current_account`. | Verify attempt limits and the complete device, intent, approval, expiry and single-use sequence for each code family. Distinguish a repeat lookup from redemption and retest recovery after interruption. |
| C224 | [Credential envelopes][vault] · `connect` passed `envelope_authenticates_every_byte_the_store_and_revision`. `platforms` passed `converts_existing_records_resumes_interruption_and_refuses_downgrade`. [Server key storage][server-keys] defaults to a sibling file. | Qualify separate wrapping-key custody, secret clearing, failure during durable replacement and retirement of previous keys across platform stores. Exercise actual hardware and unattended restart. |
| C227 | [Root recovery][authority] uses an age hybrid archive and a separate random credential. [Ledger restore][ledger] verifies signed history and signs the replacement change. `connect` passed `offline_replacement_keeps_the_account_and_retires_all_old_keys`. | Establish signature coverage of the backup itself and exercise both trusted-device and offline restore in the installed product. The native kit has no passphrase option. Verify Argon2id if one is offered. |
| C229 | [Encrypted redb ledger][ledger] exposes individual changes and verifies both heads of an extension. `connect` passed `fresh_identity_reopens_only_at_the_verified_head_with_original_installation`. `scoped-library` passed `mesh_signed_withdrawal_preserves_unrelated_grants_and_rejects_rollback`. | Deliver incremental changes through an authenticated service. Exercise conflicting branches and rollback when restoring an entire installation, retaining an independent current head. |

## Verification and integration

| ID | Evidence in this revision | Still required |
| --- | --- | --- |
| C234 | [Proof scope](#proof-scope) identifies the exact Kani predicates, Remote Verus result and three TLC models. The [Connect driver][connect-proof] copies the grant and trust sources into the Kani proof. | Map every invariant to production callers and proof obligations, evaluate hax/Lean coverage and run a Tamarin or ProVerif message model. Publish assumptions and bounds for the remaining properties. |
| C237 | [CI configuration][ci] includes cargo-deny and cargo-vet. `types` passed three compile-fail cases. `peer-paths` passed `malformed_unknown_and_expired_codes_fail_closed_without_echoing_secret`. | Supply parser fuzz and property-test results, executed dependency checks for the relevant manifests and evidence that CI and release jobs require them. The three statements do not report those dependency jobs. |
| C239 | [Packaged browser][browser-test] disabled credential providers. `scoped-library` passed `mesh_builtin_startup_preserves_configured_legacy_finish_replay_and_revocation`. The [process suite][process] used a pre-existing administrator for device approval. | Exercise fresh creation, enrollment, recovery and sensitive decisions together with all platform passkey providers absent. Keep legacy sign-in optional. |
| C241 | [Platform checks][platforms], [Apple source checks][mobile] and [browser review][review] cover separate adapters. `connect` passed `consent_uses_paired_identity_current_channel_and_one_native_decision`. | Exercise the installed clients, TV, browser, NAS, Media and Remote together. Confirm native review still controls sensitive actions when downloaded browser code changes. |
| C243 | [GPUI settings][settings] and [Apple connections][apple-ui] explain separate Remote approval for linked libraries. `platforms` passed `remote_is_independent_of_sources_and_returns_to_its_entry_point`. | Show the distinct device and person choices and all four resource categories on supported clients. Check that the review screens omit keys, addresses and routes. |
| C246 | [Discovery][discovery] · `connect` passed `stock_builds_do_not_register_devices_with_a_directory` and `account_listener_and_client_stay_direct_during_approved_relay_outage`. The [live relay trial][relay] covers configured relays only. | Exercise replaceable private discovery and relays with the public service absent, direct-only and no-inbound-port networks. Review listings, LAN reachability, telemetry, titles, logs, traffic and relay-visible metadata. |

## Compatibility and release

| ID | Evidence in this revision | Still required |
| --- | --- | --- |
| C253 | [Reviewed migration][migration] · `migration` passed `reviewed_roster_retains_scopes_and_recovery_without_broadening` and `changed_review_rolls_back_and_never_restores_a_revocation`. `server-process` passed `actual_binary_restore_retires_old_mesh_authority`. | Rehearse interrupted upgrades, rollback, backup restore and mixed versions. Compare valid accounts, explicit grants, pins, pending receipts, withdrawals and recovery IDs before and after each transition. |
| C256 | [Authorization][bench] met the in-memory p99 target on both architectures. [Server loopback][process] recorded one direct reconnect at 72,881 µs and one revocation through closure at 113,445 µs. [Game timing][latency] completed all schedules. | Measure cached decisions including lookup against the 1 ms target. Collect handshake, reconnect and sustained playback distributions on both architectures. Instrument external identity requests, cloud dependencies, fallback, per-frame asymmetric work and implicit grants to check each zero target. |
| C260 | [Channel pool][pool] · `connect` passed `foreground_requests_reuse_pq_channels_and_recover_without_replaying_mutations`. `scoped-library` passed `media_stream_auth_rechecks_every_record_on_a_file_backed_pool`. [Stream authorization][stream] executes a fresh SQL query per response record. | Profile lookups, serialization and cryptographic work under sustained streams and incremental sync. Demonstrate bounded cache invalidation and withdrawal during active reads before changing any live check. |
| C263 | [Source gate][release] verified all three statements. `packaged-browser` checked 633 Rust notices and declarations and 1,604 source files. [Screen proofs][screen-proof] checked covered archive inputs. | Match final signed binaries and packages to reviewed source, dependency and license inventories. Verify deployed algorithms, publisher pins and complete proof and performance evidence for the release build. |

## Invariants

Each entry below records where the property holds in the examined code or
model and the missing argument for the full invariant. A positive handshake
cannot establish confidentiality, and a predicate check cannot establish
that every receiver calls it.

| ID | Evidence in this revision | Still required |
| --- | --- | --- |
| C500 | [Grant predicate][grant] · `exact_service_and_lifetime` requires an exact live grant. `connect` passed `mutual_introduction_authenticates_directly_but_cannot_grant_a_library`. The [compiled receiver][process-receiver] accepted membership, then refused the account request without a matching SQL grant. | Establish independent authorization at every protected receiver after discovery, pairing, forwarding and reconnect. |
| C501 | [Typed grants][grant] · `types` rejects `MediaRead` in place of `RemoteView`. `connect` passed `library_network_never_dials_remote_or_accepts_it_as_a_transit_destination` and `app_video_has_no_desktop_authority_even_during_upgrade`. | Establish that no host or compatibility gateway derives a Remote grant from a media session, including during upgrades. |
| C502 | [Ownership check][grant] · `exact_service_and_lifetime` requires the owner as subject for ownership. `migration` passed `only_explicit_single_library_grants_survive_the_upgrade`. | Trace sharing through import, retained aliases, viewer recognition and recovery. Demonstrate that only an independent ownership ceremony can change the owner. |
| C503 | [Account validation][authority] · `connect` passed `approvals_are_explicit_nontransferable_and_serialized`. `exact_service_and_lifetime` excludes a matching endpoint for `DeviceEnroll`. | Establish distinct requesting and approving authority across every enrollment and renewal path, including first setup, retry and legacy login. Distinct keys alone do not identify distinct physical devices. |
| C504 | [Sponsorship][friend] · `scoped-library` passed `mesh_device_access_onward_grant_is_read_only_and_revoked_with_parent` and `media_stream_auth_rejects_delegation_by_a_guest_even_with_live_ancestors`. | Prove non-expansion across all issuers, concurrent parent changes, synchronized copies and restore. The [receiver model][receiver-model] assumes one independently authenticated branch. |
| C505 | [Receiver][receiver] · `scoped-library` passed `restored_old_mesh_session_and_http_bearer_cannot_authorize`. The [replacement test][ledger] also shows that an old ledger opens with its matching old checkpoint. | Establish current authority independently of restored state at every receiver and reject new connections with withdrawn credentials after rollback or partition. |
| C506 | [Session interval][grant] · `bounded_session` checks the half-open 30-day maximum against supplied time. `peer-paths` passed `peer_media_expiry_stops_an_authenticated_connection`. | Establish trusted time at startup and test expiry on all receivers during sleep, offline use, retry and resumption. Distinguish replay of a saved receipt from renewed authority. |
| C507 | [Forwarding][forward] · `connect` passed `blind_relays_chain_without_grants_and_stop_on_revocation`. `peer-paths` passed `actual_iroh_pinned_hybrid_tls_and_live_device_proof_roundtrip`. | Model protected payload secrecy across direct, nested and relayed channels with an untrusted relay. Account separately for routing data, timing and volume visible to it. |
| C508 | [Approval preview][preview] · `scoped-library` passed `mesh_device_request_preview_never_grants_and_issue_is_bound_to_the_request_deadline` and `mesh_device_approval_requires_an_authenticated_own_account_even_for_admin_or_api_keys`. | Trace each code type through discovery, collisions, retries and recovery to the separate ownership decision. Confirm no code can supply that decision. |
| C509 | [Viewer][viewer] · `scoped-library` passed `personal_routes_never_select_another_user_or_grant_library_management` and `mesh_autoapproval_is_server_policy_and_never_grants_administration`. | Establish denial of administration for a media-only client across privileged adapters, local controls, account changes and device role transitions. |
| C510 | [TLS policy][tls] · `connect` passed `connect_rejects_classical_only_client_hello` and `requires_one_hybrid_group_and_never_repairs_an_incompatible_build`. Ordinary HTTPS has a separate provider. | Check negotiated policy on installed transports and failed retries. Show every first-party transition refuses a weaker profile and cannot silently enter compatibility mode. |
| C511 | [Build boundary][modules] excludes account authority and the native vault from WASM. [Browser requests][membership] contain public keys and proofs. `connect` passed `device_public_view_contains_no_seed_or_account_authority`. | Establish root secrecy across native callers, browser bridges, storage and [portable exports][export], including changed same-origin code. The packaged enrollment fixture checks the public request and Browser role. It does not exercise the backup interface. |

## Device-bound accounts

| ID | Evidence in this revision | Still required |
| --- | --- | --- |
| C541 | [Session transcript][membership] · `connect` passed `real_session_requires_device_and_installation_and_cannot_cross_connections`. Ledger replacement retained the hybrid account ID. | Require both proofs and a fresh channel exporter on every connection and reconnect, including legacy clients. Verify that labels, hardware identifiers and OS identities never authenticate users. |
| C545 | [Ledger creation][ledger] accepts no user name or external account. `scoped-library` passed [`mesh_signup_and_later_login_do_not_require_an_account_name`][signup] with a generated name and software passkey. | Complete provider-free product setup. Exercise duplicate display names and show the permanent-loss warning when choosing recovery methods. |
| C548 | [Apple wrapping][apple-keys] · `credentials` exercised hardware with synthetic values. [Android key selection][android] checks the StrongBox level on supported versions. | Exercise Face ID, Touch ID, Keychain, Secure Enclave, BiometricPrompt, Keystore, StrongBox, Windows Hello, Windows and Linux TPM custody, Linux local authentication, TV storage and NAS restart on actual installations. Include denial and unavailable keys. |
| C552 | [Approval return][returns] · `connect` passed `pq_approval_return_persists_before_ack_and_recovers_dropped_ack_and_receiver_restart`. [Apple retry][apple-retry] fenced a replaced request. | Confirm the exact device on a trusted installation for TV, NAS and PWA. Interrupt and resume real QR, code, discovery and nearby flows without issuing new authority. |
| C555 | [Native review][native-review] · `scoped-library` passed `signed_native_review_of_http_changes_is_single_use_and_session_bound`. `connect` passed `foreground_requests_reuse_pq_channels_and_recover_without_replaying_mutations`. | Observe prompt-free browsing and playback, fresh proof on reconnect and appropriate local verification for sharing, computer control, administrator revocation and recovery export. Verify independent approval or recovery for ownership changes. |
| C560 | [Grant matrix][three] · `connect` passed `three_people_can_have_different_libraries_and_revoke_one_independently`. It checks two, one and three selections and rejects every other operation tag. | Run the three people’s separate movie, music and TV sessions against real receivers. Deny photos, private files, desktop and NAS or account administration. Verify personal, server, player and revoked device labels. |
| C564 | [Receiver][receiver] limits a policy to 24 hours and monitor silence to one second. `scoped-library` passed `mesh_signed_browser_admission_pins_session_scope_and_retires_on_change`. `server-process` observed idle closure on pin loss. | Establish signed withdrawal on new, idle and active sessions at each receiver. Bound offline use, deny sensitive work without fresh authority and verify local custody excludes the root and other members’ secrets. |
| C567 | [Recovery policy][authority] · `connect` passed `recovery_requires_distinct_named_administrators_on_the_same_head`. [Membership][members-model] checks two of three votes. A separate [restore fixture][ledger] retired both old members. Only tests call `Ledger::restore` in this tree. | Replace all hardware and verify access under the same identity using independent recovery material. Exercise distinct trustees, opt-in threshold approval and denial of TV, NAS and vendor reset authority. |
| C570 | [Account validation][authority] rejects administrator enrollment by a delegated administrator. [Membership][members-model] checks delayed proofs and [Receiver][receiver-model] checks non-expanding live updates. The signed Linux proof steps ran in CI. | See [bounded CI results](#bounded-account-proofs). Validate production callers and device custody separately. |

[linux]: ../../gates/connect/forge.json
[apple]: ../../gates/connect/apple.json
[latency]: ../../gates/connect/latency.json
[process]: ../../gates/connect/process.sh
[browser-test]: ../../gates/connect/browser-membership.mjs
[review]: ../../crates/mesh-connect/examples/review-browser.rs
[platforms]: ../../gates/connect/platforms.sh
[mobile]: ../../gates/connect/apple.sh
[rotation]: ../../apps/bluefin-android/app/src/test/java/org/bluefin/android/MeshVaultRotationTest.kt
[apple-retry]: ../../apps/bluefin-apple/tools/ConnectRecoveryChecks.swift
[bench]: ../../gates/connect/bench.rs
[exclusions]: connect-test-exclusions.md
[release]: ../../gates/connect/release.py
[connect-proof]: ../../gates/connect/verify.py
[kani]: ../../gates/connect/authority.in
[grant]: ../../crates/mesh-connect/src/resource_grant.rs
[trust]: ../../crates/mesh-connect/src/trust.rs
[remote-proof]: ../../gates/remote/verify.py
[screen-proof]: ../../gates/screen/verify.py
[model]: ../../gates/connect/Connect.tla
[members-model]: ../../gates/connect/Membership.tla
[receiver-model]: ../../gates/connect/Receiver.tla
[consent]: ../../apps/bluefin-universal/src/desktop_browser_consent.rs
[consent-ui]: ../../apps/bluefin-universal/src/desktop_device_links_view.rs
[provision]: ../../apps/bluefin-universal/src/desktop_device_links.rs
[personal]: ../../crates/mesh-connect/src/personal_screen.rs
[web-vault]: ../../apps/bluefin-gpui/site/vault.js
[android]: ../../apps/bluefin-android/app/src/main/java/org/bluefin/android/MeshVault.kt
[apple-keys]: ../../apps/bluefin-apple/Sources/BluefinCredentialProtection.swift
[ledger]: ../../crates/mesh-connect/src/account/authority/ledger.rs
[authority]: ../../crates/mesh-connect/src/account/authority.rs
[watch]: ../../crates/mesh-connect/src/watch.rs
[process-receiver]: ../../crates/ferrofin-api/tests/mesh_restore_process/receiver.rs
[receiver]: ../../crates/ferrofin-api/src/handlers/bluefin_mesh_membership.rs
[three]: ../../crates/mesh-connect/src/resource_grant_tests.rs
[manifest]: ../../crates/mesh-connect/src/native/manifest.rs
[server]: ../../apps/ferrofin-server/src/mesh_connect.rs
[membership]: ../../crates/mesh-connect/src/membership.rs
[viewer]: ../../crates/ferrofin-api/src/handlers/bluefin_mesh_viewer.rs
[access]: ../../crates/ferrofin-api/src/handlers/bluefin_mesh_device_access.rs
[friend]: ../../crates/ferrofin-db/migrations/0076_bluefin_friend_access.sql
[reviewed]: ../../crates/ferrofin-db/migrations/0077_bluefin_reviewed_shares.sql
[operation]: ../../crates/mesh-connect/src/account/authority/operation.rs
[quic]: ../../crates/mesh-connect/src/transport.rs
[browser-tls]: ../../crates/mesh-connect/src/browser.rs
[tls]: ../../crates/mesh-connect/src/native/tls.rs
[forward]: ../../crates/mesh-connect/src/library_forward.rs
[identity]: ../../crates/mesh-connect/src/native/identity.rs
[discovery]: ../../crates/mesh-connect/src/discovery.rs
[vault]: ../../crates/mesh-connect/src/account/vault.rs
[manual]: ../../crates/mesh-connect/src/device_link_manual.rs
[server-keys]: ../../crates/bluefin-iroh-server/src/identity.rs
[ci]: ../../.github/workflows/ci.yml
[settings]: ../../apps/bluefin-gpui/src/settings.rs
[apple-ui]: ../../apps/bluefin-apple/Sources/MeshConnectionsView.swift
[relay]: ../../gates/connect/relay-check.py
[migration]: ../../crates/ferrofin-db/src/bluefin_upgrade.rs
[pool]: ../../crates/mesh-connect/src/account/mesh_pool.rs
[stream]: ../../crates/ferrofin-api/src/handlers/bluefin_mesh_stream_authorization.rs
[preview]: ../../crates/ferrofin-api/src/handlers/bluefin_mesh_device_requests.rs
[modules]: ../../crates/mesh-connect/src/lib.rs
[export]: ../../apps/bluefin-gpui/site/recovery.js
[signup]: ../../crates/ferrofin-api/src/handlers/bluefin_mesh_accounts_tests.rs
[returns]: ../../crates/mesh-connect/src/approval_return_runtime.rs
[native-review]: ../../crates/mesh-connect/src/native/review.rs

## Bounded account proofs

Signed Linux CI at `f9f886e592` checked [Enrollment](../../gates/connect/Enrollment.tla)
across 84 distinct states. The model requires an explicit grant for administration,
binds the authenticated peer inside the relay hop and excludes the account root
from a player. [Membership](../../gates/connect/Membership.tla) and
[Receiver](../../gates/connect/Receiver.tla) covered 5,696 and 1,616 distinct states.
The supplemental [CI suite](../../tools/connect-invariants/verify.py) checked
[Suffix](../../tools/connect-invariants/Suffix.tla) across 2,910 distinct states
and [Admission](../../tools/connect-invariants/Admission.tla) across 83. The
checks include counterexamples with guards removed.

These results assume ideal signatures and encryption, an independent trusted pin
and the modeled local copies. Enrollment uses five roles, one request, two
exporters, one relay hop and loss of at most one offline component. Suffix
uses two writers and six heads. The checks do not establish secrecy for
arbitrary client code, compromised independent custody or unmodeled storage.
