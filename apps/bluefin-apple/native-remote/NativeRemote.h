#ifndef BLUEFIN_NATIVE_REMOTE_H
#define BLUEFIN_NATIVE_REMOTE_H
#include <stdint.h>
#include <stdbool.h>
#include <stddef.h>
typedef struct BFCall BFCall;
typedef struct BFEncoder BFEncoder;
/* Callbacks run serially on a scoped worker thread and borrow data only
   for that invocation. Retain the call and
   callback context through the blocking run. Stop may be called concurrently.
   Free once, after network and capture queues are both done. */
BFCall *bf_native_call(void);
uint32_t bf_native_retry_ms(uint8_t,bool,bool,bool,bool);
bool bf_native_saved_key(const uint8_t *,const uint8_t *,const uint8_t *,size_t,bool,uint8_t *);
void bf_native_stop(const BFCall *);
void bf_native_free(BFCall *);
typedef void (*BFRoute)(void *,const uint8_t *,size_t);
typedef void (*BFReady)(void *,int32_t,uint64_t);
typedef bool (*BFRender)(void *,int64_t,const uint8_t *,size_t,const uint8_t *,size_t,const uint8_t *,size_t);
/* Two 32-byte secrets followed by the selected peer route and independently
   approved relays as length-delimited JSON. Zero fps selects the viewer role. */
/* Flags 1 input, 2 system sound. Only the intersection may be signed by
   the host. The host receives validated input, the viewer receives PCM. */
typedef bool (*BFService)(void *,int64_t,const uint8_t *,size_t);
uint8_t bf_native_permissions(const BFCall *);
bool bf_native_audio(const BFCall *,int64_t,const uint8_t *,size_t);
bool bf_native_input(const BFCall *,const uint8_t *,size_t);
bool bf_native_run_services(const BFCall *,const uint8_t *,const uint8_t *,
                   const uint8_t *,size_t,const uint8_t *,size_t,uint32_t,
                   void *,BFRoute,BFReady,BFRender,uint8_t,BFService);
/* A single-use interactive approval is installed on the same call.
   Browser mode takes a pinned public key instead of a symmetric proof root. */
bool bf_native_browser_request(const BFCall *,uint8_t output[230]);
/* Native UI only. Confirm the exact request once after foreground review
   and local authentication, before opening the external approval page. */
bool bf_native_browser_confirm(const BFCall *,const uint8_t reviewed[230]);
bool bf_native_browser_answer(const BFCall *,const uint8_t answer[160]);
bool bf_native_run_authorized(const BFCall *,const uint8_t *,const uint8_t *,
                   const uint8_t *,size_t,const uint8_t *,size_t,uint32_t,
                   void *,BFRoute,BFReady,BFRender,uint8_t,BFService,bool);
/* Only the protected native Rust account adapter constructs this opaque,
   single-use approval after verified foreground consent. No web/JSON import,
   pairing seed or library login can construct one. Its exact peer, role and
   requested rights are checked before dialing/listening. */
#if BLUEFIN_NATIVE_PERSONAL_REMOTE
typedef struct BFPersonalApproval BFPersonalApproval;
bool bf_native_run_personal(const BFCall *,const BFPersonalApproval *,
                   const uint8_t *,size_t,const uint8_t *,size_t,uint32_t,
                   void *,BFRoute,BFReady,BFRender,uint8_t,BFService);
void bf_native_personal_free(BFPersonalApproval *);
/* Native custody only. Never route these functions through a web/JSON bridge.
   Persist the wrapping key, pending enrollment and independently confirmed
   account checkpoint in device-only native protection before enrollment.
   Public enrollment is bounded UTF-8 JSON {root,changes}; it carries no key
   or authoritative checkpoint. Installation/member/wrapping inputs are 32 bytes.
   Path is canonical absolute UTF-8 to membership.redb in a private directory.
   Reopen never generates, recovers or replaces an identity. */
typedef struct BFPersonalCustody BFPersonalCustody;
typedef struct BFPersonalPolicy BFPersonalPolicy;
typedef struct BFPersonalReview BFPersonalReview;
typedef struct { uint8_t account[32]; uint8_t head[32]; uint64_t sequence; } BFPersonalCheckpoint;
typedef struct { uint8_t endpoint_id[32]; uint8_t certificate_sha256[32]; } BFPersonalPeer;
/* First owner only: require fresh native user verification and explicit NEW
   Personal account consent. Reuse the existing Connect installation seed.
   Never invoke automatically when open/join fails or a checkpoint is missing.
   No screen, library or other resource permission is created.
   Protect must durably save details.current and independently protect the
   encrypted root archive and its recovery credential BEFORE returning true.
   Keep archive and credential in separate protected custody; never write the
   credential into the pending file, membership directory, logs or web state.
   All callbacks are synchronous/serial, borrow arguments only for the call,
   and must not unwind or reenter the same handle. Use a retained native worker.
   pending_path is canonical absolute UTF-8 pending-bootstrap.sealed in a
   private directory, shared with the future membership.redb. create refuses
   existing membership/pending files. Failed/uncertain protection preserves the
   encrypted pending member; load requires the independently saved exact target
   and recovery credential. It never substitutes a fresh account/member. */
typedef struct BFPersonalBootstrap BFPersonalBootstrap;
typedef struct { BFPersonalCheckpoint current; uint8_t member[32]; uint8_t installation[32]; } BFPersonalBootstrapDetails;
typedef bool (*BFPersonalBootstrapProtect)(void *,const BFPersonalBootstrapDetails *,const uint8_t *,size_t,const uint8_t *,size_t);
typedef bool (*BFPersonalBootstrapStage)(void *,const BFPersonalCheckpoint *,const uint8_t *,size_t);
typedef bool (*BFPersonalBootstrapPublish)(void *,const BFPersonalCheckpoint *);
typedef bool (*BFPersonalBootstrapDiscard)(void *,const BFPersonalBootstrapDetails *);
BFPersonalBootstrap *bf_native_personal_bootstrap_create(const uint8_t *installation,const uint8_t *wrapping,
    const uint8_t *pending_path,size_t path_len,void *,BFPersonalBootstrapProtect);
BFPersonalBootstrap *bf_native_personal_bootstrap_load(const uint8_t *installation,const uint8_t *wrapping,
    const uint8_t *pending_path,size_t path_len,const BFPersonalCheckpoint *independent_target,
    const uint8_t *independent_archive,size_t archive_len,
    const uint8_t *independent_credential,size_t credential_len);
/* Cancellation before Stage only. The callback must CAS/clear only this exact
   un-staged setup and refuse any staged/published account. No membership file
   may exist. Works after cancelled Protect even when create returned NULL. */
bool bf_native_personal_bootstrap_cancel_pending(const uint8_t *installation,const uint8_t *wrapping,
    const uint8_t *pending_path,size_t path_len,void *,BFPersonalBootstrapDiscard);
bool bf_native_personal_bootstrap_details(const BFPersonalBootstrap *,BFPersonalBootstrapDetails *);
/* Stage CAS: absent protected account -> exact pending(target,public {root,changes}).
   Accept only that same pending value on retry. Publish atomically commits the
   independently staged target. Stage runs before Ledger creation; Publish runs
   after durable creation/verification. Retain exact protected state on failure.
   Retry/load reconciles only the identical first Administrator and checkpoint.
   After success reopen normal custody at output; free after borrowed calls end. */
bool bf_native_personal_bootstrap_commit(const BFPersonalBootstrap *,const uint8_t *wrapping,
    const uint8_t *membership_path,size_t path_len,void *,BFPersonalBootstrapStage,
    BFPersonalBootstrapPublish,BFPersonalCheckpoint *output);
/* Commit true means durable publication succeeded even if pending cleanup
   failed. Query separately; false means preserve the pending file for later
   native maintenance. A substituted file is never removed by cleanup. */
bool bf_native_personal_bootstrap_cleanup_complete(const BFPersonalBootstrap *);
void bf_native_personal_bootstrap_free(BFPersonalBootstrap *);
/* Explicit offline replacement after native user verification. Use fresh,
   distinct installation and wrapping keys in a private directory. The prior
   pin comes from independent current custody, never from the kit or history.
   Stage must durably CAS prior -> pending(target, sealed local bytes) before
   writing membership.redb. Supply NULL,0 on first attempt. On interruption
   retry with that exact protected pending blob, keys, prior, history and kit.
   Only accept identical retries. Never forward pending bytes. Publish must
   commit only that staged target and the verified public history supplied to
   the callback. All pointers are borrowed for this call. False leaves output
   untouched and may require reconciliation. No resource rights are restored. */
typedef bool (*BFPersonalRestoreStage)(void *,const BFPersonalCheckpoint *,const BFPersonalCheckpoint *,const uint8_t *,size_t);
typedef bool (*BFPersonalRestorePublish)(void *,const BFPersonalCheckpoint *,const uint8_t *,size_t);
bool bf_native_personal_restore_offline(const uint8_t *installation,const uint8_t *wrapping,
    const uint8_t *membership_path,size_t path_len,const BFPersonalCheckpoint *prior,
    const uint8_t *history,size_t history_len,const uint8_t *archive,size_t archive_len,
    const uint8_t *credential,size_t credential_len,const uint8_t *pending,size_t pending_len,
    void *,BFPersonalRestoreStage,BFPersonalRestorePublish,BFPersonalCheckpoint *output);
typedef struct { BFPersonalCheckpoint checkpoint; BFPersonalPeer peer; uint8_t role; uint8_t rights; uint8_t reserved[6]; } BFPersonalDetails;
bool bf_native_personal_enroll(const uint8_t *installation,const uint8_t *member,
    const uint8_t *wrapping,const uint8_t *path,size_t path_len,
    const BFPersonalCheckpoint *trusted,const uint8_t *public_enrollment,size_t public_len);
BFPersonalCustody *bf_native_personal_open(const uint8_t *installation,
    const uint8_t *wrapping,const uint8_t *path,size_t path_len,const BFPersonalCheckpoint *trusted);
/* Close on logout, member/account-head changes or loss of native custody.
   Closing revokes all policies belonging to this custody instance. */
void bf_native_personal_close(BFPersonalCustody *);
/* Share policy: call only after fresh native user verification and explicit
   screen/viewer/rights/lifetime/OS consent. Only the local owner's screen is
   grantable. Viewer must be active Personal/Admin in this pinned account.
   Rights: bit 1 control, bit 2 sound. Lifetime 1..14,400,000 milliseconds. */
BFPersonalPolicy *bf_native_personal_share_policy(const BFPersonalCustody *,
    const BFPersonalPeer *viewer,uint8_t rights,uint64_t lifetime_ms);
/* Only this Rust verifier imports a signed public receipt. Host pin comes
   from the protected native pairing journal, never from the receipt itself. */
BFPersonalPolicy *bf_native_personal_view_policy(const BFPersonalCustody *,
    const BFPersonalPeer *expected_host,const uint8_t *receipt,size_t receipt_len);
/* Null output + capacity 0 returns size; short output returns 0. Receipt is
   public, hybrid signed, <=32768 bytes, and carries no private credentials. */
/* Verified role/peer/rights metadata for native presentation; no grant is created. */
bool bf_native_personal_policy_details(const BFPersonalPolicy *,BFPersonalDetails *output);
size_t bf_native_personal_policy_copy(const BFPersonalPolicy *,uint8_t *output,size_t capacity);
void bf_native_personal_policy_revoke(const BFPersonalPolicy *);
void bf_native_personal_policy_free(BFPersonalPolicy *);
/* Role 0 view / 1 share. Selected pin must still be in the current native
   pairing journal. Policy must come from the same live custody instance. */
BFPersonalReview *bf_native_personal_prepare(const BFPersonalCustody *,const BFPersonalPolicy *,
    const BFPersonalPeer *selected_peer,uint8_t role,uint8_t rights);
bool bf_native_personal_review_details(const BFPersonalReview *,BFPersonalDetails *output);
/* Native UI verifies the person and confirms these exact immutable details.
   Confirmation is one-use. Free the review once after confirm or cancellation;
   returned approval uses bf_native_run_personal / bf_native_personal_free. */
BFPersonalApproval *bf_native_personal_review_confirm(const BFPersonalReview *,const BFPersonalDetails *);
void bf_native_personal_review_free(BFPersonalReview *);

/* Invalidate first, before freeing or switching native account custody. */
void bf_native_personal_retire(const BFPersonalCustody *);
/* Receipt-only preflight on the selected account/installation. Host must
   already hold native/OS consent and a live policy for that exact viewer.
   Relay list is the protected configured JSON array (empty means direct only).
   Route is a PeerRoute JSON value from the existing paired Connect journal.
   All start/fetch calls block; use a native worker, retaining every handle. */
typedef struct BFPersonalPolicyServer BFPersonalPolicyServer;
BFPersonalPolicyServer *bf_native_personal_policy_listen(const BFPersonalCustody *,
    const BFPersonalPolicy *,const uint8_t *approved_relays,size_t relays_len);
size_t bf_native_personal_policy_server_route(const BFPersonalPolicyServer *,uint8_t *output,size_t capacity);
void bf_native_personal_policy_server_stop(const BFPersonalPolicyServer *);
void bf_native_personal_policy_server_free(BFPersonalPolicyServer *);
BFPersonalPolicy *bf_native_personal_fetch_policy(const BFPersonalCustody *,const BFPersonalPeer *expected_host,
    const uint8_t *paired_route,size_t route_len,const uint8_t *approved_relays,size_t relays_len,uint32_t timeout_ms);

/* Native Personal join for an EXISTING independently anchored account only.
   No root creation, NAS/login conversion or resource grant. Paths/keys/head
   come exclusively from native protected custody. All network calls block on
   a retained worker; timeout_ms is 1..120000. Cancel first, free only after
   outstanding borrowed calls return. Keep Pending through Offer/Enrollment,
   and Listener through HostReview. Cancellation never deletes pending keys. */
typedef struct BFPersonalJoinPending BFPersonalJoinPending;
typedef struct BFPersonalJoinOffer BFPersonalJoinOffer;
typedef struct BFPersonalJoinEnrollment BFPersonalJoinEnrollment;
typedef struct BFPersonalJoinListener BFPersonalJoinListener;
typedef struct BFPersonalJoinReview BFPersonalJoinReview;
typedef struct { BFPersonalCheckpoint current; BFPersonalPeer paired;
    uint8_t member[32]; uint8_t installation[32]; uint8_t decision[32]; } BFPersonalJoinDetails;
/* Stage performs durable native CAS old -> pending(next,public bytes) BEFORE
   Ledger mutation. Publish commits that exact independent pending tip AFTER
   durable Ledger mutation. Host bytes are one signed Change JSON; viewer
   bytes are verified {root,changes} JSON. Callbacks are serial, synchronous,
   borrowed only for this call and must not unwind. A post-stage error needs
   exact reconciliation; it must not be reported as a rolled-back approval. */
typedef bool (*BFPersonalJoinStage)(void *,const BFPersonalCheckpoint *,const BFPersonalCheckpoint *,const uint8_t *,size_t);
typedef bool (*BFPersonalJoinPublish)(void *,const BFPersonalCheckpoint *);
/* Person explicitly chooses this already trusted account + administrator.
   Prepare generates ONE local member and seals it before network effect.
   pending_path ends in pending-personal.sealed in a canonical private folder.
   Existing file requires load with the same protected key/anchor/pin. */
BFPersonalJoinPending *bf_native_personal_join_prepare(const uint8_t *installation,const uint8_t *wrapping,
    const uint8_t *pending_path,size_t path_len,const BFPersonalCheckpoint *trusted,const BFPersonalPeer *administrator);
BFPersonalJoinPending *bf_native_personal_join_load(const uint8_t *installation,const uint8_t *wrapping,
    const uint8_t *pending_path,size_t path_len,const BFPersonalCheckpoint *trusted,const BFPersonalPeer *administrator);
BFPersonalJoinOffer *bf_native_personal_join_begin(const BFPersonalJoinPending *,const uint8_t *paired_route,
    size_t route_len,const uint8_t *approved_relays,size_t relays_len,uint32_t timeout_ms);
bool bf_native_personal_join_offer_details(const BFPersonalJoinOffer *,BFPersonalJoinDetails *);
/* Fresh native verification and exact account/administrator confirmation first.
   Submit consumes the offer; wait runs while the administrator reviews natively. */
BFPersonalJoinEnrollment *bf_native_personal_join_submit(const BFPersonalJoinOffer *,const BFPersonalJoinDetails *,uint32_t timeout_ms);
bool bf_native_personal_join_commit(const BFPersonalJoinEnrollment *,const uint8_t *wrapping,
    const uint8_t *membership_path,size_t path_len,void *,BFPersonalJoinStage,BFPersonalJoinPublish,BFPersonalCheckpoint *output);
/* Administrator: retire/close Remote custody before exclusive Ledger mutation.
   Existing ordinary Connect endpoint can stay live using this SAME seed and
   relay allowlist. Opening requires an already authorized administrator ledger. */
BFPersonalJoinListener *bf_native_personal_join_host_listen(const uint8_t *installation,const uint8_t *wrapping,
    const uint8_t *membership_path,size_t path_len,const BFPersonalCheckpoint *trusted,const BFPersonalPeer *selected_joiner,
    const uint8_t *approved_relays,size_t relays_len);
size_t bf_native_personal_join_host_route(const BFPersonalJoinListener *,uint8_t *output,size_t capacity);
BFPersonalJoinReview *bf_native_personal_join_host_receive(const BFPersonalJoinListener *,uint32_t timeout_ms);
bool bf_native_personal_join_host_details(const BFPersonalJoinReview *,BFPersonalJoinDetails *);
/* Person verifies exact selected peer before confirm. Only Personal is issuable;
   neither a library account nor browser membership can select another role. */
bool bf_native_personal_join_host_confirm(const BFPersonalJoinReview *,const BFPersonalJoinDetails *,
    void *,BFPersonalJoinStage,BFPersonalJoinPublish,uint32_t timeout_ms,BFPersonalCheckpoint *output);
/* Resume ONLY a previously protected native pending transition, never records
   fetched from network or a head guessed from the database. */
bool bf_native_personal_join_reconcile_host(const uint8_t *installation,const uint8_t *wrapping,
    const uint8_t *membership_path,size_t path_len,const BFPersonalCheckpoint *prior,const BFPersonalCheckpoint *target,
    const uint8_t *protected_pending_change,size_t change_len,void *,BFPersonalJoinPublish,BFPersonalCheckpoint *output);
/* Browser membership only. Use the same host receive, cancellation and free
   functions as above. A server is the 64 lowercase hex bytes of the selected
   native mesh session's server identity. It never supplies account authority.
   Display and locally verify the exact pending details and target. On receipt
   retry, Publish must verify the unchanged independent tip even without Stage.
   Reconcile only the matching protected pending Browser transaction. */
BFPersonalJoinListener *bf_native_browser_join_host_listen(const uint8_t *installation,const uint8_t *wrapping,
    const uint8_t *membership_path,size_t path_len,const BFPersonalCheckpoint *trusted,const BFPersonalPeer *selected_browser,
    const uint8_t *approved_relays,size_t relays_len,const uint8_t *server,size_t server_len);
bool bf_native_browser_join_host_details(const BFPersonalJoinReview *,const uint8_t *server,size_t server_len,
    BFPersonalJoinDetails *);
bool bf_native_browser_join_host_confirm(const BFPersonalJoinReview *,const BFPersonalJoinDetails *,
    const uint8_t *server,size_t server_len,void *,BFPersonalJoinStage,BFPersonalJoinPublish,uint32_t timeout_ms,
    BFPersonalCheckpoint *output);
bool bf_native_browser_join_reconcile_host(const uint8_t *installation,const uint8_t *wrapping,
    const uint8_t *membership_path,size_t path_len,const BFPersonalCheckpoint *prior,const BFPersonalCheckpoint *target,
    const uint8_t *protected_pending_change,size_t change_len,void *,BFPersonalJoinPublish,BFPersonalCheckpoint *output);
bool bf_native_personal_join_recover_viewer(const BFPersonalJoinPending *,const uint8_t *wrapping,
    const uint8_t *membership_path,size_t path_len,const BFPersonalCheckpoint *target,
    const uint8_t *protected_public_enrollment,size_t public_len,void *,BFPersonalJoinPublish,BFPersonalCheckpoint *output);
void bf_native_personal_join_cancel(const BFPersonalJoinPending *);
void bf_native_personal_join_free(BFPersonalJoinPending *);
void bf_native_personal_join_offer_cancel(const BFPersonalJoinOffer *);
void bf_native_personal_join_offer_free(BFPersonalJoinOffer *);
void bf_native_personal_join_enrollment_cancel(const BFPersonalJoinEnrollment *);
void bf_native_personal_join_enrollment_free(BFPersonalJoinEnrollment *);
void bf_native_personal_join_host_cancel(const BFPersonalJoinListener *);
void bf_native_personal_join_host_free(BFPersonalJoinListener *);
void bf_native_personal_join_host_review_cancel(const BFPersonalJoinReview *);
void bf_native_personal_join_host_review_free(BFPersonalJoinReview *);

#endif
#if __APPLE__
#include <TargetConditionals.h>
#if TARGET_OS_OSX || TARGET_OS_MACCATALYST
/* One encoder per host call, used on one serial queue. Submission retains
   the immutable pixel buffer as needed. Positive means accepted for encoding,
   zero skips a raw frame, negative is terminal. Drain only a live stream.
   Stop revokes immediately. Freeing the encoder also retires its call. */
BFEncoder *bf_native_stream_encoder(const BFCall *,uint32_t,uint32_t,uint32_t,uint32_t);
int32_t bf_native_submit(BFEncoder *,void *,int64_t,bool);
uint64_t bf_native_discarded(const BFEncoder *);
bool bf_native_drain(BFEncoder *);
void bf_native_encoder_free(BFEncoder *);
#endif
#endif
#endif
